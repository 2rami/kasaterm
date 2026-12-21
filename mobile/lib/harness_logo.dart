import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_svg/flutter_svg.dart';

import 'look.dart';
import 'server.dart';

/// 하네스 로고 이름 — 데스크톱 `sprites::harness_logo` 와 같은 짝. 학생 하네스가 아니면 null.
String? harnessLogo(String? harness) => switch (harness) {
  'claude' => 'claude',
  'codex' => 'codex',
  'agy' => 'antigravity',
  _ => null,
};

/// 이 칸의 얼굴 자리에 하네스 로고가 서는가 — 테마 캐릭터 없이 claude·codex·agy 가 도는 칸.
bool showsHarnessLogo(Pane pane) => pane.slug == null && !pane.isShell && harnessLogo(pane.harness) != null;

/// 로고 움직임의 시계. 모든 칸이 같은 시계를 봐 같은 위상으로 움직인다(데스크톱 크롬 시계와 같은 뜻).
@visibleForTesting
Duration Function() logoClock = () => Duration(microseconds: DateTime.now().microsecondsSinceEpoch);

/// 얼굴 상자 안 로고 여백 — 데스크톱 목록 줄·배치도 칸이 얼굴 상자에서 2px 물러서 그리는 비율.
const _logoInset = 0.08;

/// 테마 캐릭터가 없는 학생 칸의 얼굴 — 하네스 로고(design.md 「얼굴이 없는 학생 칸」). 같은 하네스 칸이 여럿이면
/// 칸 번호 순으로 `accent` 의 순번 변형색이라 어느 칸인지 가린다. [working] 이면 그 하네스가 일하는 동안의 움직임을
/// 따른다 — claude 는 claude.ai 가 답을 쓰는 동안의 스파크, codex 는 Codex CLI 「Working」 글자의 빛줄기. 학생 칸이
/// 걷는 자리라 로고 칸도 움직여야 쉬는 칸과 갈린다. agy 는 공식 움직임이 없어 그대로다. 동작 줄이기면 멈춘다.
class HarnessLogo extends StatefulWidget {
  const HarnessLogo({super.key, required this.pane, required this.size, this.working = false});

  final Pane pane;
  final double size;
  final bool working;

  @override
  State<HarnessLogo> createState() => _HarnessLogoState();
}

class _HarnessLogoState extends State<HarnessLogo> {
  Timer? _next;
  _Seat? _seat;

  /// claude 는 스파크 장(0~7), codex 는 빛줄기 장(0~16). 멈춘 로고·띠가 로고 밖이면 null.
  int? _frame;

  String? get _logo => harnessLogo(widget.pane.harness);

  @override
  void initState() {
    super.initState();
    _sit();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(HarnessLogo old) {
    super.didUpdateWidget(old);
    final p = widget.pane, o = old.pane;
    if (p.machine != o.machine || p.id != o.id || p.harness != o.harness) {
      _seats.leave(_seat);
      _sit();
    }
    _sync();
  }

  void _sit() {
    final logo = _logo;
    _seat = logo == null ? null : (machine: widget.pane.machine ?? '', logo: logo, pane: widget.pane.id);
    _seats.take(_seat);
  }

  void _sync() {
    _next?.cancel();
    _next = null;
    final logo = _logo;
    if (!widget.working || Look.still(context) || (logo != 'claude' && logo != 'codex')) {
      _frame = null;
      return;
    }
    final (frame, left) = logo == 'claude' ? claudeSparkAt(logoClock()) : codexShineAt(logoClock());
    _frame = frame;
    _next = Timer(left, () {
      if (!mounted) return;
      setState(_sync);
    });
  }

  @override
  void dispose() {
    _next?.cancel();
    _seats.leave(_seat);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final logo = _logo;
    if (logo == null) return SizedBox.square(dimension: widget.size);
    final seat = _seat!;
    final inner = widget.size * (1 - _logoInset * 2);
    return SizedBox.square(
      dimension: widget.size,
      child: Center(
        child: ListenableBuilder(
          listenable: _seats,
          builder: (context, _) {
            final color = accentVariant(Theme.of(context).colorScheme.primary, _seats.ordinal(seat));
            return switch (logo) {
              'claude' => CustomPaint(
                key: ValueKey('claude-spark-${_frame ?? 'still'}'),
                size: Size.square(inner),
                painter: _ClaudePainter(_frame, color),
              ),
              'codex' => _codex(inner, color),
              _ => _svg(logo, inner, color),
            };
          },
        ),
      ),
    );
  }

  Widget _codex(double size, Color color) {
    final frame = _frame;
    final logo = _svg('codex', size, color);
    if (frame == null) return logo;
    return Stack(
      children: [
        logo,
        ShaderMask(
          key: ValueKey('codex-shine-$frame'),
          blendMode: BlendMode.srcIn,
          shaderCallback: (rect) => codexShineGradient(frame).createShader(rect),
          child: _svg('codex', size, Colors.white),
        ),
      ],
    );
  }

  static Widget _svg(String logo, double size, Color color) => SvgPicture.asset(
    'assets/icons/harness/$logo.svg',
    width: size,
    height: size,
    colorFilter: ColorFilter.mode(color, BlendMode.srcIn),
  );
}

/// 같은 하네스 로고 칸 가운데 순번을 세는 자리 — 데스크톱 `logo_ordinal` 처럼 지금 그려진 칸만 칸 번호 순으로 센다.
/// 한 칸이 지도·목록 두 곳에 서도 한 자리다. 닫힌 칸은 그려지지 않아 빠지고 뒷 순번이 당겨진다.
typedef _Seat = ({String machine, String logo, String pane});

class _Seats extends ChangeNotifier {
  final _taken = <_Seat, int>{};
  bool _pending = false;

  void take(_Seat? seat) {
    if (seat == null) return;
    _taken[seat] = (_taken[seat] ?? 0) + 1;
    _changed();
  }

  void leave(_Seat? seat) {
    if (seat == null) return;
    final n = (_taken[seat] ?? 0) - 1;
    if (n > 0) {
      _taken[seat] = n;
    } else {
      _taken.remove(seat);
    }
    _changed();
  }

  int ordinal(_Seat seat) {
    int num(String p) => int.tryParse(p.replaceFirst('%', '')) ?? 1 << 30;
    final panes = [
      for (final s in _taken.keys)
        if (s.machine == seat.machine && s.logo == seat.logo) s.pane,
    ]..sort((a, b) => num(a) != num(b) ? num(a).compareTo(num(b)) : a.compareTo(b));
    return math.max(panes.indexOf(seat.pane), 0);
  }

  // 자리는 세우고 걷는 중(빌드·정리 안)에 바뀐다 — 알림은 그 장이 끝난 뒤 한 번.
  void _changed() {
    if (_pending) return;
    _pending = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _pending = false;
      notifyListeners();
    });
    SchedulerBinding.instance.ensureVisualUpdate();
  }
}

final _seats = _Seats();

/// 같은 색 여러 칸의 순번 변형 — 데스크톱 `theme::accent_variant` 와 같은 사다리. 0 은 원색, 밝은 원색은 딥톤만,
/// 나머지는 홀수 파스텔·짝수 딥톤으로 회차마다 더 멀어진다.
Color accentVariant(Color base, int ordinal) {
  if (ordinal == 0) return base;
  final lum = (0.299 * base.r + 0.587 * base.g + 0.114 * base.b) * 255;
  const dark = Color(0xff181a22);
  if (lum > 170) return Color.lerp(base, dark, math.min(0.35 + 0.25 * (ordinal - 1), 0.75))!;
  if (ordinal.isOdd) return Color.lerp(base, Colors.white, math.min(0.45 + 0.20 * ((ordinal - 1) ~/ 2), 0.8))!;
  return Color.lerp(base, dark, math.min(0.40 + 0.20 * (ordinal ~/ 2 - 1), 0.8))!;
}

// ── claude 스파크 — 데스크톱 `claude_spark.rs` 를 옮긴 것. 공식 그림은 손으로 그린 여덟 장(장마다 90ms)이고, 장마다
// 이웃한 빛살 서너 개가 몸통 쪽으로 움츠러들며 그 자리가 한 바퀴를 여덟 걸음에 시계 방향으로 돈다. 그림을 들이지
// 않고 공식 `claude.svg` 한 장의 빛살을 그 박자·깊이대로 줄였다 늘인다. 값의 내력은 데스크톱 파일에 있다.

const _sparkFrame = Duration(milliseconds: 90);
const _dipDeg = [71.0, 122.0, 178.0, 216.0, 253.0, 320.0, 353.0, 35.0];
const _center = Offset(50.1, 47.9);
const _core = 12.3;
const _rayFrom = 22.0;
const _depth = 0.557;
const _leadDeg = 15.0;
const _trailDeg = 95.0;
const _swell = 0.07;
const _swellAtDeg = 38.0;
const _swellWidthDeg = 20.0;

/// 지금 시계의 스파크 장과 다음 장까지 남은 시간.
(int, Duration) claudeSparkAt(Duration clock) {
  final us = clock.inMicroseconds, step = _sparkFrame.inMicroseconds;
  return ((us ~/ step) % _dipDeg.length, Duration(microseconds: step - us % step));
}

/// Anthropic 프레스킷 「Claude Spark」 원본 path(데스크톱 `assets/icons/claude.svg` 와 한 글자도 다르지 않다). viewBox 94.
const claudeSparkPath =
    'M18.7657 62.4437L37.1822 52.1167L37.4857 51.2122L37.1822 50.7085H36.2715L33.1852 50.5208L22.6615 50.2391'
    'L13.5545 49.8636L4.70044 49.3942L2.47428 48.9248L0.399902 46.1553L0.602281 44.794L2.47428 43.5266'
    'L5.15579 43.7613L11.0754 44.1837L19.98 44.794L26.4055 45.1695L35.9679 46.1553H37.4857L37.6881 45.545'
    'L37.1822 45.1695L36.7774 44.794L27.5692 38.5508L17.6021 31.9791L12.3908 28.1769L9.60812 26.2524'
    'L8.19147 24.4686L7.58433 20.5256L10.1141 17.7091L13.5545 17.9438L14.4146 18.1785L17.9056 20.8542'
    'L25.343 26.6279L35.0572 33.7629L36.4739 34.9364L37.0443 34.5514L37.1316 34.2792L36.4739 33.1996'
    'L31.212 23.6706L25.596 13.9539L23.0663 9.91695L22.4086 7.52296'
    'C22.1538 6.51831 22.0038 5.68714 22.0038 4.65957L24.8877 0.716544L26.5067 0.200195L30.4025 0.716544'
    'L32.0215 2.12477L34.4501 7.66379L38.3458 16.3478L44.4172 28.1769L46.188 31.6975L47.1493 34.9364'
    'L47.5035 35.9222H48.1106V35.3589L48.6166 28.6933L49.5273 20.5256L50.438 10.0108L50.7415 7.05356'
    'L52.2088 3.48605L55.1433 1.56148L57.42 2.64112L59.292 5.31674L59.039 7.05356L57.926 14.2824L55.7504 25.5952'
    'L54.3337 33.1996H55.1433L56.1046 32.2138L59.9497 27.1442L66.3752 19.0704L69.2085 15.8784L72.5478 12.3579'
    'L74.6728 10.668H78.7203L81.6548 15.0804L80.3394 19.6337L76.1906 24.8911L72.7502 29.3504L67.8172 35.9595'
    'L64.7562 41.2734L65.0307 41.7118L65.7681 41.6489L76.8989 39.255L82.9197 38.1753L90.1041 36.9549'
    'L93.3422 38.457L93.6963 40.006L92.4315 43.151L84.7411 45.0287L75.7353 46.8594L62.3244 50.0164'
    'L62.1759 50.1358L62.3512 50.3958L68.399 50.9432L70.9794 51.084H77.3037L89.0922 51.9759L92.1785 53.9944'
    'L93.9999 56.4822L93.6963 58.4068L88.9404 60.8008L82.5655 59.2987L67.6401 55.7312L62.5301 54.4638H61.8217'
    'V54.8862L66.0717 59.064L73.9139 66.1051L83.6786 75.2116L84.1845 77.4648L82.9197 79.2485L81.6042 79.0608'
    'L73.0032 72.5829L69.6639 69.6726L62.1759 63.3356H61.67V63.9928L63.3902 66.5276L72.5478 80.2812'
    'L73.0032 84.5059L72.3454 85.8672L69.9675 86.7121L67.3871 86.2427L61.9735 78.6852L56.4587 70.2359'
    'L52.0064 62.6315L51.4687 62.971L48.8189 91.2654L47.6047 92.7206L44.7714 93.8002L42.3934 92.0164'
    'L41.1286 89.1061L42.3934 83.3324L43.9113 75.8219L45.1255 69.8604L46.2386 62.4437L46.9184 59.9661'
    'L46.8583 59.8003L46.3153 59.8916L40.7238 67.5603L32.2239 79.0608L25.4948 86.2427L23.8758 86.8999'
    'L21.0931 85.4447L21.3461 82.863L22.9145 80.5629L32.2239 68.7338L37.8399 61.3641L41.4594 57.1337'
    'L41.4242 56.5218L41.2244 56.5048L16.489 72.6299L12.0873 73.1932L10.1647 71.4094L10.4176 68.4991'
    'L11.3283 67.5603L18.7657 62.4437Z';

/// 절대 좌표 M·L·H·V·C·Z 만 읽는다 — 원본이 쓰는 것이 그뿐이다. 점 목록: M·L 은 하나, C 는 셋, Z 는 빈 목록.
List<(String, List<Offset>)> _parse(String d) {
  final toks = RegExp(r'[MLHVCZ]|-?(?:\d+\.?\d*|\.\d+)').allMatches(d).map((m) => m[0]!).toList();
  final segs = <(String, List<Offset>)>[];
  var cur = Offset.zero;
  var cmd = 'M';
  var i = 0;
  double next() => double.parse(toks[i++]);
  while (i < toks.length) {
    if (RegExp(r'^[MLHVCZ]$').hasMatch(toks[i])) cmd = toks[i++];
    final (String, List<Offset>) seg;
    switch (cmd) {
      case 'M':
        seg = ('M', [Offset(next(), next())]);
        cmd = 'L';
      case 'L':
        seg = ('L', [Offset(next(), next())]);
      case 'H':
        seg = ('L', [Offset(next(), cur.dy)]);
      case 'V':
        seg = ('L', [Offset(cur.dx, next())]);
      case 'C':
        seg = ('C', [Offset(next(), next()), Offset(next(), next()), Offset(next(), next())]);
      case 'Z':
        seg = ('Z', const []);
      default:
        throw FormatException('claude path command $cmd');
    }
    if (seg.$2.isNotEmpty) cur = seg.$2.last;
    segs.add(seg);
    if (cmd == 'Z' && i < toks.length && !RegExp(r'^[MLHVCZ]$').hasMatch(toks[i])) {
      throw const FormatException('number after Z');
    }
  }
  return segs;
}

double _wrap(double deg) => (deg + 180) % 360 - 180;

(double, double) _polar(Offset p) {
  final v = p - _center;
  return (v.distance, math.atan2(v.dy, v.dx) * 180 / math.pi);
}

/// 빛살마다 몸통 밖 길이에 곱할 값. [delta] 는 움츠러든 자리에서 그 빛살까지(양수 = 도는 방향 앞쪽).
double _reach(double delta) {
  final width = delta >= 0 ? _leadDeg : _trailDeg;
  final dip = math.exp(-math.pow(delta / width, 2));
  final swell = math.exp(-math.pow((delta - _swellAtDeg) / _swellWidthDeg, 2));
  return 1 - _depth * dip + _swell * swell;
}

/// 꼭짓점마다 그것이 속한 빛살의 끝 방향 — 몸통 밖으로 이어진 꼭짓점 묶음이 한 빛살이고 그중 가장 먼 것이 끝이다.
/// 빛살 사이 골짜기 꼭짓점은 가장 가까운 끝을 따른다.
List<double> _rayOfVertices(List<Offset> ends) {
  final pol = ends.map(_polar).toList();
  final n = pol.length;
  final start = pol.indexWhere((p) => p.$1 < _rayFrom);
  final ray = List<double>.filled(n, double.nan);
  final tips = <double>[];
  final run = <int>[];
  void close() {
    if (run.isEmpty) return;
    final far = run.reduce((a, b) => pol[a].$1 >= pol[b].$1 ? a : b);
    for (final i in run) {
      ray[i] = pol[far].$2;
    }
    tips.add(pol[far].$2);
    run.clear();
  }
  for (var k = 0; k < n; k++) {
    final i = (start + k) % n;
    if (pol[i].$1 >= _rayFrom) {
      run.add(i);
    } else {
      close();
    }
  }
  close();
  for (var i = 0; i < n; i++) {
    if (ray[i].isNaN) {
      final a = pol[i].$2;
      ray[i] = tips.reduce((x, y) => _wrap(a - x).abs() <= _wrap(a - y).abs() ? x : y);
    }
  }
  return ray;
}

/// 빛살 축을 따라서만 줄인다 — 옆 두께는 그대로 둬야 움츠러든 빛살이 공식 장처럼 뭉툭한 토막으로 남는다.
Offset _pull(Offset p, double tipDeg, double scale) {
  final u = Offset(math.cos(tipDeg * math.pi / 180), math.sin(tipDeg * math.pi / 180));
  final v = p - _center;
  var along = v.dx * u.dx + v.dy * u.dy;
  final side = v - u * along;
  if (along > _core) along = _core + (along - _core) * scale;
  return _center + u * along + side;
}

final _spark = () {
  final segs = _parse(claudeSparkPath);
  final ends = [for (final s in segs) if (s.$2.isNotEmpty) s.$2.last];
  return (segs: segs, rays: _rayOfVertices(ends));
}();

/// 빛살 끝 방향들 — 원본은 열두 빛살이다.
@visibleForTesting
List<double> get claudeSparkTips => _spark.rays.toSet().toList()..sort();

/// 원본(맨 앞)과 여덟 장. 처음 그릴 때 한 번 짓는다.
final List<ui.Path> _sparkPaths = () {
  final (:segs, :rays) = _spark;
  ui.Path build(double? dip) {
    final path = ui.Path();
    var k = 0;
    for (final (cmd, pts) in segs) {
      if (cmd == 'Z') {
        path.close();
        continue;
      }
      final tip = rays[k++];
      final s = dip == null ? 1.0 : _reach(_wrap(tip - dip));
      final q = [for (final p in pts) _pull(p, tip, s)];
      switch (cmd) {
        case 'M':
          path.moveTo(q[0].dx, q[0].dy);
        case 'L':
          path.lineTo(q[0].dx, q[0].dy);
        default:
          path.cubicTo(q[0].dx, q[0].dy, q[1].dx, q[1].dy, q[2].dx, q[2].dy);
      }
    }
    return path;
  }
  return [build(null), for (final dip in _dipDeg) build(dip)];
}();

/// 스파크 장의 빛살 끝 거리(몸통 중심에서) — 시험이 공식 장과 같은 깊이로 줄었는지 잰다.
@visibleForTesting
double claudeSparkReach(int? frame, double tipDeg) {
  final metric = _sparkPaths[frame == null ? 0 : frame + 1].computeMetrics();
  var far = 0.0;
  for (final m in metric) {
    for (var t = 0.0; t <= m.length; t += 0.25) {
      final (r, a) = _polar(m.getTangentForOffset(t)!.position);
      if (_wrap(a - tipDeg).abs() < 4) far = math.max(far, r);
    }
  }
  return far;
}

class _ClaudePainter extends CustomPainter {
  _ClaudePainter(this.frame, this.color);

  final int? frame;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 94, size.height / 94);
    canvas.drawPath(_sparkPaths[frame == null ? 0 : frame! + 1], Paint()..color = color);
  }

  @override
  bool shouldRepaint(_ClaudePainter o) => o.frame != frame || o.color != color;
}

// ── codex 빛줄기 — 데스크톱 `codex_shine.rs` 를 옮긴 것. Codex CLI 가 일하는 동안 「Working」 글자 위로 지나가게 하는
// shimmer 를 로고에 얹는다: 로고를 일곱 글자 폭으로 보고 양옆 10글자 여백, 2초에 한 번 왼쪽에서 오른쪽으로 한 글자씩
// 끊어(74ms) 쓴다. 띠는 반폭 5글자 코사인, 한가운데서 흰색을 90% 섞는다.

const _wordChars = 7;
const _padding = 10;
const _steps = _wordChars + _padding * 2;
const _sweepUs = 2000000;
const _bandHalf = 5.0;
const _maxMix = 0.9;
const _firstLit = 5;
const _lit = 17;

/// codex 모양의 가로 범위(viewBox 721 안) — 원본 path 를 자르는 clipPath 사각형. 데스크톱은 그라데이션을 패스
/// 경계 상자(objectBoundingBox)에 맞추므로 폰도 이 폭에 맞춘다.
const _codexLeft = 118.557 / 721;
const _codexRight = (118.557 + 484.139) / 721;

/// 지금 시계에 얹을 빛줄기 장(띠가 로고 밖이면 null)과 그림이 다음에 바뀌기까지 남은 시간.
(int?, Duration) codexShineAt(Duration clock) {
  final us = clock.inMicroseconds;
  final step = us * _steps ~/ _sweepUs;
  final at = step % _steps;
  final lit = at >= _firstLit && at < _firstLit + _lit;
  // 띠가 로고 밖이면 다음 쓸기의 첫 걸음까지 깨울 것이 없다.
  final next = lit ? step + 1 : step - at + (at < _firstLit ? _firstLit : _steps + _firstLit);
  final left = (next * _sweepUs + _steps - 1) ~/ _steps - us;
  return (lit ? at - _firstLit : null, Duration(microseconds: left));
}

/// 띠 가운데에서 [dist] 글자 떨어진 자리의 세기(0~1).
double _band(double dist) => dist.abs() > _bandHalf ? 0 : 0.5 * (1 + math.cos(math.pi * dist / _bandHalf));

/// 빛줄기 장 [frame] 의 가로 그라데이션 — 한 글자를 네 칸으로 나눠 띠를 부드럽게 잇는다.
LinearGradient codexShineGradient(int frame) {
  final center = (frame + _firstLit - _padding).toDouble();
  const cells = _wordChars * 4;
  return LinearGradient(
    begin: const Alignment(_codexLeft * 2 - 1, 0),
    end: const Alignment(_codexRight * 2 - 1, 0),
    colors: [
      for (var k = 0; k <= cells; k++) Colors.white.withValues(alpha: _maxMix * _band(k / 4 - 0.5 - center)),
    ],
    stops: [for (var k = 0; k <= cells; k++) k / cells],
  );
}
