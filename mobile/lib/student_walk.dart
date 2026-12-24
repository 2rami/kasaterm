import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'harness_logo.dart';
import 'look.dart';
import 'server.dart';

/// 움직임 한 벌 — 데스크톱 사이드바가 그리는 프레임 그대로(같은 크기)와 한 프레임의 길이.
class WalkSheet {
  const WalkSheet(this.frames, this.frameMs);
  final List<ui.Image> frames;
  final int frameMs;

  int frameAt(double seconds) => frameMs < 1 ? 0 : (seconds * 1000 ~/ frameMs) % frames.length;
}

/// 받은 걷기는 주소마다 한 번 받아 잘라 둔다 — 칸이 일을 시작·멈출 때마다 새로 받으면 터널 너머에서 얼굴과
/// 걷기가 번갈아 깜빡인다. 데스크톱이 테마를 갈아입으면 같은 주소가 다른 학생 그림이 되므로 서버 캐시와 같은
/// 1분만 쥔다. 못 받은 답(옛 서버의 404)도 같이 쥔다 — 칸마다 매번 다시 묻지 않는다.
class WalkSheets {
  WalkSheets({this.keep = const Duration(minutes: 1), DateTime Function()? now})
      : _now = now ?? DateTime.now;

  final Duration keep;
  final DateTime Function() _now;
  final _got = <String, _Got>{};

  _Got? _fresh(Server server, String slug, String? machine, String motion) {
    final hit = _got[_uri(server, slug, machine, motion).toString()];
    return hit != null && _now().difference(hit.at) < keep ? hit : null;
  }

  /// 이미 받아 둔 것 — 첫 그림부터 걷게 한다(비동기로만 받으면 칸이 다시 설 때마다 한 장은 얼굴이다).
  WalkSheet? ready(Server server, String slug, String? machine, {String motion = 'walk'}) =>
      _fresh(server, slug, machine, motion)?.sheet;

  Future<WalkSheet?> load(Server server, String slug, String? machine, {String motion = 'walk'}) {
    final hit = _fresh(server, slug, machine, motion);
    if (hit != null) return hit.done;
    final got = _Got(_now(), _fetch(server, slug, machine, motion));
    got.done.then((s) => got.sheet = s);
    _got[_uri(server, slug, machine, motion).toString()] = got;
    return got.done;
  }

  static Uri _uri(Server server, String slug, String? machine, String motion) => motion == 'idle'
      ? server.standing(slug, machine: machine)
      : server.walk(slug, machine: machine, motion: motion);

  static Future<WalkSheet?> _fetch(Server server, String slug, String? machine, String motion) async {
    try {
      if (motion == 'idle') return await _standing(await server.imageBytes(server.standing(slug, machine: machine)));
      final got = await server.walkSheet(slug, machine: machine, motion: motion);
      if (got == null) return null;
      final sheet = await decodeImageFromList(got.png);
      if (sheet.width % got.frames != 0) return null;
      final w = sheet.width ~/ got.frames;
      // 한 장째로 잘라 그리면 줄여 그릴 때 이웃 프레임 가장자리가 번진다 — 미리 프레임마다 떼어 둔다.
      return WalkSheet([
        for (var i = 0; i < got.frames; i++)
          await _crop(sheet, Rect.fromLTWH((i * w).toDouble(), 0, w.toDouble(), sheet.height.toDouble())),
      ], got.frameMs);
    } catch (_) {
      return null;
    }
  }

  /// 서 있는 그림은 시트 길이 없어(이전 데스크톱도 있다) GIF 로 받는다. 512 칸에 여백이 넓어 데스크톱
  /// `student_sprite_frames` 처럼 모든 프레임의 합집합으로 잘라야 같은 크기로 선다.
  static Future<WalkSheet?> _standing(Uint8List gif) async {
    final codec = await ui.instantiateImageCodec(gif, targetHeight: 256);
    final raw = <ui.Image>[];
    var ms = 0;
    Rect? box;
    for (var i = 0; i < codec.frameCount; i++) {
      final f = await codec.getNextFrame();
      raw.add(f.image);
      ms = math.max(ms, f.duration.inMilliseconds);
      final ink = await _ink(f.image);
      if (ink != null) box = box?.expandToInclude(ink) ?? ink;
    }
    codec.dispose();
    if (box == null) return null;
    final frames = [for (final f in raw) await _crop(f, box)];
    for (final f in raw) {
      f.dispose();
    }
    return WalkSheet(frames, math.max(ms, 100));
  }

  static Future<Rect?> _ink(ui.Image image) async {
    final data = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
    if (data == null) return null;
    var (l, t, r, b) = (image.width, image.height, -1, -1);
    for (var y = 0; y < image.height; y++) {
      for (var x = 0; x < image.width; x++) {
        if (data.getUint8((y * image.width + x) * 4 + 3) < 16) continue;
        l = math.min(l, x);
        r = math.max(r, x);
        t = math.min(t, y);
        b = y;
      }
    }
    return r < 0 ? null : Rect.fromLTRB(l.toDouble(), t.toDouble(), r + 1.0, b + 1.0);
  }

  static Future<ui.Image> _crop(ui.Image sheet, Rect r) {
    final rec = ui.PictureRecorder();
    Canvas(rec).drawImageRect(sheet, r, Offset.zero & r.size, Paint()..filterQuality = FilterQuality.none);
    return rec.endRecording().toImage(r.width.toInt(), r.height.toInt());
  }
}

class _Got {
  _Got(this.at, this.done);
  final DateTime at;
  final Future<WalkSheet?> done;
  WalkSheet? sheet;
}

final walkSheets = WalkSheets();

/// 하는 중인 칸은 얼굴 자리에서 걷고, 아니면 [face] — 지도 칸·학생 줄·활동 목록·대화 보기가 같이 쓴다. 테마 캐릭터
/// 없이 도는 하네스 칸은 그 로고가 일하는 움직임을 하고, 셸은 얼굴 그대로다.
Widget walkingFace(Widget face, {required bool working, required Server server, required Pane pane, required double size}) {
  if (!working) return face;
  if (showsHarnessLogo(pane)) return HarnessLogo(pane: pane, size: size, working: true);
  final slug = pane.slug;
  if (slug == null || pane.isShell) return face;
  return StudentWalk(server: server, slug: slug, machine: pane.machine, size: size, fallback: face);
}

/// 상태를 말하는 몸짓(`wave`·`cheer`)으로 서는 학생. 캐릭터가 없는 칸은 얼굴 그대로다.
Widget posingFace(Widget face, {required String? motion, required Server server, required Pane pane, required double size}) {
  final slug = pane.slug;
  if (motion == null || slug == null || pane.isShell || showsHarnessLogo(pane)) return face;
  return StudentWalk(server: server, slug: slug, machine: pane.machine, size: size, motion: motion, fallback: face);
}

/// 일하는 학생 — 데스크톱 사이드바처럼 얼굴 상자 안에서 제자리걸음한다. 걷기를 받기 전·못 받으면(옛 서버·외형을
/// 끈 데스크톱·그림 없는 학생) [fallback](얼굴)이 그 자리에 선다.
class StudentWalk extends StatefulWidget {
  const StudentWalk({
    super.key,
    required this.server,
    required this.slug,
    this.machine,
    required this.size,
    this.motion = 'walk',
    required this.fallback,
    this.sheets,
  });

  final Server server;
  final String slug;
  final String? machine;
  final double size;
  final String motion;
  final Widget fallback;

  /// 시험이 캐시를 따로 쓴다 — 없으면 앱 전체가 함께 쓰는 [walkSheets].
  final WalkSheets? sheets;

  @override
  State<StudentWalk> createState() => _StudentWalkState();
}

class _StudentWalkState extends State<StudentWalk> with SingleTickerProviderStateMixin {
  late final AnimationController _clock = AnimationController(vsync: this)..addListener(_tick);
  final _frame = ValueNotifier(0);
  WalkSheet? _sheet;

  WalkSheets get _sheets => widget.sheets ?? walkSheets;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(StudentWalk old) {
    super.didUpdateWidget(old);
    if (old.server != widget.server || old.slug != widget.slug || old.machine != widget.machine || old.motion != widget.motion) {
      _load();
      _sync();
    }
  }

  void _load() {
    final (server, slug, machine, motion) = (widget.server, widget.slug, widget.machine, widget.motion);
    _sheet = _sheets.ready(server, slug, machine, motion: motion);
    if (_sheet != null) return;
    _sheets.load(server, slug, machine, motion: motion).then((s) {
      if (!mounted || s == null) return;
      if (server != widget.server || slug != widget.slug || machine != widget.machine || motion != widget.motion) return;
      setState(() => _sheet = s);
      _sync();
    });
  }

  /// 움직임 줄이기에서는 첫 프레임에 서 있다 — 걷는 자세가 「하는 중」을 말한다.
  void _sync() {
    final s = _sheet;
    if (s == null || s.frames.length < 2 || Look.still(context)) {
      _clock.stop();
      _frame.value = 0;
      return;
    }
    final lap = Duration(milliseconds: s.frames.length * s.frameMs);
    if (_clock.duration != lap || !_clock.isAnimating) {
      _clock.duration = lap;
      _clock.repeat();
    }
  }

  void _tick() {
    final n = _sheet?.frames.length ?? 0;
    if (n > 0) _frame.value = (_clock.value * n).floor() % n;
  }

  @override
  void dispose() {
    _clock.dispose();
    _frame.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final s = _sheet;
    if (s == null) return widget.fallback;
    // 데스크톱 `fit_terminal_art`(전경)와 같은 자리 — 비율을 지켜 상자에 담고 가로 가운데·바닥에 세운다.
    return SizedBox.square(
      dimension: widget.size,
      child: ValueListenableBuilder<int>(
        valueListenable: _frame,
        builder: (_, i, _) => RawImage(
          image: s.frames[i],
          fit: BoxFit.contain,
          alignment: Alignment.bottomCenter,
          filterQuality: FilterQuality.medium,
        ),
      ),
    );
  }
}
