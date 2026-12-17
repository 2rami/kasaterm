import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'look.dart';
import 'machine_look.dart';
import 'server.dart';
import 'glyphs.dart';

/// 학생 상태의 갈래 — 색·아이콘·말이 여기 하나로 묶인다. 데스크톱의 셋(내 차례 · 하는 중 · 쉬는 중)에
/// 닫힘 하나.
enum PaneMood { waiting, working, resting, closed }

/// 상태 하나 = 색 하나·아이콘 하나·말 한 마디. 허브 칩·미니맵 점·터미널 상태줄이
/// 전부 이걸 쓴다 — 자리마다 따로 칠하면 「기다림」이 어디선 주황이고 어디선
/// 파랑이 된다(2026-09-07 지시 「뱃지색은 통일해야지 상태는」). 판정·색은 데스크톱과 같다 —
/// 내 차례(승인·질문만) attention · 하는 중 accent · 쉬는 중 흐림.
class StatusStyle {
  const StatusStyle({
    required this.mood,
    required this.label,
    required this.icon,
    required this.color,
  });

  final PaneMood mood;
  final String label;
  final IconData icon;
  final Color color;

  /// 사람 손이 필요한가 — 칩을 꽉 채워 눈에 띄게 하는 기준.
  bool get needsYou => mood == PaneMood.waiting;

  /// 지금 움직이는가 — 점이 숨 쉬듯 깜빡인다.
  bool get live => mood == PaneMood.working;

  static const attention = Color(0xffFA8C2A);
  static const success = Color(0xff3FB950);

  /// 흰 바탕 위 글자·테두리용. 위 두 색은 점·띠에는 되지만 글자로는 대비가 모자란다(4.5:1 미만).
  static const attentionInk = Color(0xffB25A00);
  static const successInk = Color(0xff2A7D37);
  static Color successText(ColorScheme scheme) => machineInk(success, scheme.surface);

  static StatusStyle of(Pane p, ColorScheme scheme) {
    if (p.closed) {
      return StatusStyle(
        mood: PaneMood.closed,
        label: p.statusWord,
        icon: Glyphs.inventory_2_rounded,
        color: scheme.outline,
      );
    }
    if (p.needsYou) {
      return StatusStyle(
        mood: PaneMood.waiting,
        label: p.statusWord,
        icon: p.kind == 'permission' ? Glyphs.pan_tool_alt_rounded : Glyphs.help_rounded,
        color: attention,
      );
    }
    if (p.isBusy) {
      // 데스크톱 둘째 줄처럼 「낱말 · 사정」 — 낱말이 앞이라 칩이 잘려도 상태는 같은 말로 남는다.
      final detail = p.busyDetail;
      return StatusStyle(
        mood: PaneMood.working,
        label: detail == null ? p.statusWord : '${p.statusWord} · $detail',
        icon: p.isCompacting ? Glyphs.compress_rounded : Glyphs.bolt_rounded,
        color: scheme.primary,
      );
    }
    if (p.isStalled) {
      // 「쉬는 중」으로 두면 한도·로그인 만료로 멈춘 칸을 아무도 다시 보지 않는다 — 문구를 그대로 단다.
      return StatusStyle(
        mood: PaneMood.resting,
        label: '${p.statusWord} · ${p.error}',
        icon: Glyphs.error_outline_rounded,
        color: scheme.error,
      );
    }
    return StatusStyle(
      mood: PaneMood.resting,
      label: p.statusWord,
      icon: Glyphs.bedtime_rounded,
      color: scheme.onSurfaceVariant,
    );
  }
}

/// 숨 쉬는 점 — 「작업 중」의 표시. 크기와 진하기가 1.2초마다 오간다.
class PulseDot extends StatefulWidget {
  const PulseDot({
    super.key,
    required this.color,
    this.size = 8,
    this.live = true,
  });

  final Color color;
  final double size;

  /// false 면 멈춘 점 — 같은 자리에 같은 크기로 서서 목록이 안 흔들린다.
  final bool live;

  @override
  State<PulseDot> createState() => _PulseDotState();
}

class _PulseDotState extends State<PulseDot>
    with SingleTickerProviderStateMixin {
  late final AnimationController _ctl = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1200),
  );

  @override
  void initState() {
    super.initState();
    if (widget.live) _ctl.repeat(reverse: true);
  }

  @override
  void didUpdateWidget(PulseDot old) {
    super.didUpdateWidget(old);
    if (widget.live && !_ctl.isAnimating) _ctl.repeat(reverse: true);
    if (!widget.live && _ctl.isAnimating) _ctl.stop();
  }

  @override
  void dispose() {
    _ctl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final s = widget.size;
    return SizedBox(
      width: s * 1.6,
      height: s * 1.6,
      child: AnimatedBuilder(
        animation: _ctl,
        builder: (context, _) {
          final t = Curves.easeInOut.transform(_ctl.value);
          return Stack(
            alignment: Alignment.center,
            children: [
              // 바깥 물결 — 점 둘레로 번지며 옅어진다.
              if (widget.live)
                Container(
                  width: s * (1.0 + 0.6 * t),
                  height: s * (1.0 + 0.6 * t),
                  decoration: BoxDecoration(
                    color: widget.color.withValues(alpha: 0.35 * (1 - t)),
                    shape: BoxShape.circle,
                  ),
                ),
              // 점 자체가 커졌다 작아진다 — 물결만으론 칩 바탕에 묻혀 멈춘 점으로
              // 보였다(2026-09-08 지적 「커졌다가 작아지는 애니메이션 왜 안 해줘」).
              Container(
                width: widget.live ? s * (0.72 + 0.42 * t) : s,
                height: widget.live ? s * (0.72 + 0.42 * t) : s,
                decoration: BoxDecoration(
                  color: widget.color,
                  shape: BoxShape.circle,
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}

class Appear extends StatelessWidget {
  const Appear({super.key, required this.child, this.delayIndex = 0});

  final Widget child;

  /// 목록 순서 — 위부터 차례로 뜬다(한 칸 40ms).
  final int delayIndex;

  @override
  Widget build(BuildContext context) => Look.still(context)
      ? child
      : TweenAnimationBuilder<double>(
    tween: Tween(begin: 0, end: 1),
    duration: Duration(milliseconds: 320 + 40 * delayIndex.clamp(0, 8)),
    curve: Curves.easeOutCubic,
    builder: (context, t, child) => Opacity(
      opacity: t,
      child: Transform.translate(offset: Offset(0, 10 * (1 - t)), child: child),
    ),
    child: child,
  );
}

/// 「일하는 중」의 테두리 한 바퀴 — 학생색 빛 조각 하나가 칸 윤곽을 2초에 한 바퀴씩 돌고 꼬리가 옅어진다.
/// 데스크톱 pane 테두리와 같은 결이다(2026-10-07 「숨쉬는 거 헷갈리는데 선택이랑. 한 바퀴 도는 거로 하자
/// 아웃라인을」). 쉬면 아무것도 안 그린다. 동작 줄이기면 돌지 않고 윤곽 전체가 옅게 서 있는다.
/// [dashed] 면 「뒤에서 도는 중」(백그라운드 셸·Monitor) — 같은 윤곽을 흐르는 점선으로 긋는다(데스크톱
/// `Activity::Background`). 일하는 중이 이기므로 둘 다면 부르는 쪽이 한 바퀴를 고른다.
class OrbitEdge extends StatefulWidget {
  const OrbitEdge({
    super.key,
    required this.live,
    required this.color,
    required this.radius,
    required this.child,
    this.dashed = false,
  });

  final bool live;
  final bool dashed;
  final Color color;
  final BorderRadius radius;
  final Widget child;

  @override
  State<OrbitEdge> createState() => _OrbitEdgeState();
}

class _OrbitEdgeState extends State<OrbitEdge>
    with SingleTickerProviderStateMixin {
  late final AnimationController _ctl = AnimationController(
    vsync: this,
    duration: Look.orbitLap,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(OrbitEdge old) {
    super.didUpdateWidget(old);
    _sync();
  }

  void _sync() {
    final run = widget.live && !Look.still(context);
    _ctl.duration = widget.dashed ? Look.dashStep : Look.orbitLap;
    if (run && !_ctl.isAnimating) _ctl.repeat();
    if (!run && _ctl.isAnimating) _ctl.stop();
  }

  @override
  void dispose() {
    _ctl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.live) return widget.child;
    final still = Look.still(context);
    return CustomPaint(
      foregroundPainter: widget.dashed
          ? DashPainter(_ctl, color: widget.color, radius: widget.radius, still: still)
          : OrbitPainter(_ctl, color: widget.color, radius: widget.radius, still: still),
      child: widget.child,
    );
  }
}

/// 꼬리를 잘게 나눈 토막을 머리에서부터 굵고 진하게 긋는다 — 토막마다 굵기·진하기가 머리에서 꼬리 끝으로
/// 가늘고 옅어진다(데스크톱 셰이더와 같은 직선).
class OrbitPainter extends CustomPainter {
  OrbitPainter(
    this.t, {
    required this.color,
    required this.radius,
    required this.still,
  }) : super(repaint: t);

  final Animation<double> t;
  final Color color;
  final BorderRadius radius;
  final bool still;

  static const _pieces = 24;

  @override
  void paint(Canvas canvas, Size size) {
    if (still) {
      final rect = (Offset.zero & size).deflate(Look.orbitTailEnd / 2);
      canvas.drawRRect(
        radius.toRRect(rect),
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = Look.orbitTailEnd
          ..color = color.withValues(alpha: color.a * 0.6),
      );
      return;
    }
    // 안쪽으로 그린다 — 칸 밖으로 번지면 옆 칸 경계와 겹친다. 가장 굵은 머리 기준으로 한 번 줄인 윤곽을
    // 모든 토막이 같이 쓴다(토막마다 줄이면 굵기가 바뀌는 자리에서 선이 계단진다).
    final rect = (Offset.zero & size).deflate(Look.orbitHead / 2);
    final metric = _clockwise(radius.toRRect(rect)).computeMetrics().first;
    final len = metric.length;
    final head = t.value * len;
    final piece = Look.orbitTail * len / _pieces;
    for (var i = 0; i < _pieces; i++) {
      final k = 1 - i / _pieces;
      final paint = Paint()
        ..style = PaintingStyle.stroke
        ..strokeCap = i == 0 ? StrokeCap.round : StrokeCap.butt
        ..strokeWidth =
            Look.orbitTailEnd + (Look.orbitHead - Look.orbitTailEnd) * k
        ..color = color.withValues(alpha: color.a * k);
      final end = head - i * piece;
      final start = end - piece;
      for (final (a, b) in _wrap(start, end, len)) {
        canvas.drawPath(metric.extractPath(a, b), paint);
      }
    }
  }

  /// 왼쪽 위 직선 시작에서 시계 방향으로 — 데스크톱 셰이더와 같은 출발점·방향이라 두 화면이 같은 자리에서 돈다.
  /// `addRRect` 는 출발점이 모서리 모양에 따라 달라(직각이면 왼쪽 아래) 직접 긋는다.
  static Path _clockwise(RRect r) => Path()
    ..moveTo(r.left + r.tlRadiusX, r.top)
    ..lineTo(r.right - r.trRadiusX, r.top)
    ..arcToPoint(Offset(r.right, r.top + r.trRadiusY), radius: r.trRadius)
    ..lineTo(r.right, r.bottom - r.brRadiusY)
    ..arcToPoint(Offset(r.right - r.brRadiusX, r.bottom), radius: r.brRadius)
    ..lineTo(r.left + r.blRadiusX, r.bottom)
    ..arcToPoint(Offset(r.left, r.bottom - r.blRadiusY), radius: r.blRadius)
    ..lineTo(r.left, r.top + r.tlRadiusY)
    ..arcToPoint(Offset(r.left + r.tlRadiusX, r.top), radius: r.tlRadius)
    ..close();

  /// 둘레를 넘는 토막은 둘로 — 시작점(0)을 지나는 꼬리가 끊기지 않게.
  static List<(double, double)> _wrap(double a, double b, double len) {
    if (a >= 0) return [(a, b)];
    if (b <= 0) return [(a + len, b + len)];
    return [(a + len, len), (0, b)];
  }

  @override
  bool shouldRepaint(OrbitPainter o) =>
      o.color != color || o.radius != radius || o.still != still;
}

/// 흐르는 점선 — 데스크톱 셰이더(`FLAG_EDGE_DASH`)와 같이 둘레를 한 칸 길이에 가장 가까운 정수 칸으로 나눠
/// 출발점(왼쪽 위 직선 시작)에서 무늬가 끊기지 않고, 한 칸 시간마다 시계 방향으로 한 칸 간다. 동작 줄이기면
/// 멈춘 점선으로 선다 — 멈춰도 실선과 갈린다.
class DashPainter extends CustomPainter {
  DashPainter(
    this.t, {
    required this.color,
    required this.radius,
    required this.still,
  }) : super(repaint: t);

  final Animation<double> t;
  final Color color;
  final BorderRadius radius;
  final bool still;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = (Offset.zero & size).deflate(Look.dashThick / 2);
    final metric = OrbitPainter._clockwise(radius.toRRect(rect)).computeMetrics().first;
    final len = metric.length;
    final n = math.max((len / Look.dashCycle).round(), 1);
    final cyc = len / n;
    final on = Look.dashDuty * cyc;
    final shift = still ? 0.0 : t.value * cyc;
    final path = Path();
    for (var k = 0; k < n; k++) {
      final a = shift + k * cyc;
      final b = a + on;
      path.addPath(metric.extractPath(a, math.min(b, len)), Offset.zero);
      if (b > len) path.addPath(metric.extractPath(0, b - len), Offset.zero);
    }
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = Look.dashThick
        ..color = color.withValues(alpha: color.a * Look.dashAlpha),
    );
  }

  @override
  bool shouldRepaint(DashPainter o) =>
      o.color != color || o.radius != radius || o.still != still;
}

/// 도는 시간 — 데스크톱 배치도 칸·사이드바 목록 줄(`render::elapsed_mark`)과 같은 말·같은 단계.
/// 1분 미만은 없다(잠깐 도는 일에 숫자가 붙으면 정작 오래 도는 것이 묻힌다). 두 시간까지 분으로
/// 버틴다 — 한 시간에서 단위를 갈면 「99분」 다음이 「1시간」이 되어 숫자가 거꾸로 간다.
String? elapsedLabel(int? secs) {
  if (secs == null || secs < 60) return null;
  if (secs < 7200) return '${secs ~/ 60}분';
  return '${secs ~/ 3600}시간';
}

/// 오래 돌수록 눈에 띄게 — 10분 전 흐림, 30분 전 보조, 그 뒤 강조 굵게(데스크톱과 같은 문턱).
TextStyle elapsedStyle(int secs, ThemeData theme) {
  final scheme = theme.colorScheme;
  final base = theme.textTheme.bodySmall ?? const TextStyle(fontSize: Look.sub);
  if (secs < 600) return base.copyWith(color: scheme.onSurfaceVariant.withValues(alpha: 0.7));
  if (secs < 1800) return base.copyWith(color: scheme.onSurfaceVariant);
  return base.copyWith(color: scheme.primary, fontWeight: FontWeight.w600);
}

/// 우리가 붙인 세션 이름 — 데스크톱 pane 머리의 이름 옆 자리와 같다. 허브 타일과
/// 터미널 화면 머리가 같은 모양으로 단다.
class SessionTag extends StatelessWidget {
  const SessionTag(this.name, {super.key});

  final String name;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Text(
      name,
      style: theme.textTheme.labelSmall?.copyWith(
        color: theme.colorScheme.primary,
        fontWeight: FontWeight.w600,
      ),
      overflow: TextOverflow.ellipsis,
    );
  }
}

/// 「이 자리는 저 기계 pane 의 거울」 — 기기색 작은 칩. 이름 옆에 붙는다.
class MirrorTag extends StatelessWidget {
  const MirrorTag(this.machine, {super.key});

  final String machine;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: machineLooks,
    builder: (context, looks, _) {
      final theme = Theme.of(context);
      final color = looks.color(machine);
      return Container(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
        decoration: ShapeDecoration(
          shape: StadiumBorder(side: BorderSide(color: color)),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(looks.icon(machine), size: 11, color: color),
            const SizedBox(width: 3),
            Text(
              looks.name(machine),
              style: theme.textTheme.labelSmall?.copyWith(
                color: machineInk(color, theme.colorScheme.surface),
                fontWeight: FontWeight.w600,
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ],
        ),
      );
    },
  );
}
