import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'contrast.dart';
import 'glyphs.dart';
import 'look.dart';
import 'mark_motion.dart';
import 'server.dart';
import 'status_style.dart';

/// 칸의 상태를 테두리로 말한다 — 데스크톱 `pane_signal.rs` 와 같은 판정·같은 그림(design.md 「상태 테두리」).
/// 하는 중은 테두리 없이 걷는 캐릭터와 비가 말해서 null 이다.
enum PaneSignal { yours, compacting, trouble, done, behind }

/// 급한 쪽이 이긴다. [unseen] 은 안 읽은 끝냄 보고가 있는 칸, [behindTab] 은 같은 칸 뒤 탭에서 학생이 일하는 중.
PaneSignal? paneSignalOf(Pane p, {bool unseen = false, bool behindTab = false}) {
  if (p.closed || p.offline) return null;
  if (p.needsYou) return PaneSignal.yours;
  if (p.isCompacting) return PaneSignal.compacting;
  if (p.isBusy) return null;
  if (p.isStalled) return PaneSignal.trouble;
  if (unseen) return PaneSignal.done;
  if (p.bgActive || behindTab) return PaneSignal.behind;
  return null;
}

/// 사람을 부르는 상태 가운데 가장 급한 것 — 기기 탭의 표식. 압축·백그라운드는 부르지 않는다.
PaneSignal? mostUrgent(Iterable<PaneSignal?> signals) {
  const order = [PaneSignal.yours, PaneSignal.trouble, PaneSignal.done];
  return order.where(signals.toSet().contains).firstOrNull;
}

extension PaneSignalLook on PaneSignal {
  Color tone(ColorScheme scheme) => switch (this) {
    PaneSignal.yours => StatusStyle.attention,
    PaneSignal.trouble => scheme.error,
    PaneSignal.done || PaneSignal.behind => scheme.primary,
    PaneSignal.compacting => Color.lerp(scheme.primary, scheme.onSurface, 0.45)!,
  };

  /// 상태를 말하는 명사.
  String get word => switch (this) {
    PaneSignal.yours => '확인',
    PaneSignal.trouble => '오류',
    PaneSignal.done => '완료',
    PaneSignal.compacting => '압축',
    PaneSignal.behind => '백그라운드',
  };

  /// 사람을 부르는 상태.
  bool get calls => this == PaneSignal.yours || this == PaneSignal.trouble || this == PaneSignal.done;

  /// 안쪽 판이 숨쉬는 주기. 내 차례가 끝남보다 두 배 빠르다.
  Duration? get period => switch (this) {
    PaneSignal.yours => const Duration(seconds: 1),
    PaneSignal.done => const Duration(seconds: 2),
    _ => null,
  };

  /// 얼굴 대신 서는 몸짓. 없으면 얼굴 그대로다.
  String? get pose => switch (this) {
    PaneSignal.yours => 'wave',
    PaneSignal.done => 'cheer',
    _ => null,
  };
}

/// 안 읽은 끝냄 보고가 있는 칸들 — 허브가 쪽지에서 추려 내려보내고, 지도 칸과 학생 줄이 읽는다.
class UnseenDone extends InheritedWidget {
  const UnseenDone({super.key, required this.panes, required super.child});

  final Set<String> panes;

  static bool of(BuildContext context, Pane pane) =>
      context.dependOnInheritedWidgetOfExactType<UnseenDone>()?.panes.contains(pane.viewKey) ?? false;

  @override
  bool updateShouldNotify(UnseenDone old) =>
      old.panes.length != panes.length || !old.panes.containsAll(panes);
}

/// [child] 둘레에 상태 테두리를 두르고, [fill] 이면 안쪽 판도 칠한다. 상태가 없으면 [child] 그대로다.
class SignalFrame extends StatefulWidget {
  const SignalFrame({
    super.key,
    required this.signal,
    required this.radius,
    this.percent,
    this.fill = true,
    this.plate = false,
    this.inset = EdgeInsets.zero,
    required this.child,
  });

  final PaneSignal? signal;
  final double radius;

  /// 압축 진행률(0–100). 모르면 옅은 둘레만 선다.
  final int? percent;
  final bool fill;

  /// 방 목록의 칸 — 부르는 상태는 테 없이 판만 그 색으로 숨쉰다(데스크톱 `PaneSignal::glow`).
  final bool plate;

  /// 테두리를 [child] 안쪽으로 들인다 — 판 가장자리까지 차는 줄에서 이웃 줄과 겹치지 않게.
  final EdgeInsets inset;
  final Widget child;

  @override
  State<SignalFrame> createState() => _SignalFrameState();
}

class _SignalFrameState extends State<SignalFrame> with TickerProviderStateMixin {
  late final _breath = AnimationController(vsync: this);
  late final _shake = AnimationController(vsync: this, duration: const Duration(milliseconds: 500), value: 1);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _sync();
  }

  @override
  void didUpdateWidget(SignalFrame old) {
    super.didUpdateWidget(old);
    if (old.signal != widget.signal && widget.signal == PaneSignal.trouble && !Look.still(context)) {
      _shake.forward(from: 0);
    }
    _sync();
  }

  void _sync() {
    final period = widget.fill ? widget.signal?.period : null;
    if (period == null || Look.still(context)) {
      _breath.stop();
      return;
    }
    if (_breath.duration != period || !_breath.isAnimating) {
      _breath.duration = period;
      _breath.repeat();
    }
  }

  @override
  void dispose() {
    _breath.dispose();
    _shake.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final signal = widget.signal;
    if (signal == null) return widget.child;
    final tone = signal.tone(Theme.of(context).colorScheme);
    return AnimatedBuilder(
      animation: _shake,
      builder: (_, child) => Transform.translate(
        offset: Offset(math.sin(_shake.value * math.pi * 8) * 4 * (1 - _shake.value), 0),
        child: child,
      ),
      child: CustomPaint(
        painter: widget.fill
            ? _FillPainter(
                signal,
                tone,
                // 칸의 판은 보는 테두리 밑까지 찬다.
                widget.plate ? widget.radius + widget.inset.left : widget.radius,
                widget.plate ? EdgeInsets.zero : widget.inset,
                _breath,
                still: Look.still(context),
                plate: widget.plate,
              )
            : null,
        foregroundPainter: widget.plate && signal.calls ? null : _EdgePainter(signal, tone, widget.radius, widget.inset, widget.percent),
        child: widget.child,
      ),
    );
  }
}

/// 오르내림 사이에 꼭대기와 바닥에서 쉬는 숨 — 데스크톱 `sprites::pulse` 와 같은 꼴.
double pulseAt(double x) {
  double ease(double k) => k * k * (3 - 2 * k);
  if (x < 0.25) return ease(x * 4);
  if (x < 0.5) return 1;
  if (x < 0.75) return 1 - ease((x - 0.5) * 4);
  return 0;
}

/// 방 목록 칸의 판에 상태 색을 섞는 몫. [beat] 는 숨의 자리(0–1).
double glowAt(PaneSignal signal, double beat) => switch (signal) {
  PaneSignal.yours || PaneSignal.done => 0.10 + 0.32 * beat,
  PaneSignal.trouble => 0.18,
  _ => 0,
};

class _FillPainter extends CustomPainter {
  _FillPainter(this.signal, this.tone, this.radius, this.inset, this.breath, {required this.still, required this.plate})
    : super(repaint: breath);

  final PaneSignal signal;
  final Color tone;
  final double radius;
  final EdgeInsets inset;
  final Animation<double> breath;
  final bool still, plate;

  @override
  void paint(Canvas canvas, Size size) {
    final alpha = plate ? glowAt(signal, still ? 1 : pulseAt(breath.value)) : switch (signal) {
      PaneSignal.yours || PaneSignal.done => still ? 90 / 255 : (30 + 120 * pulseAt(breath.value)) / 255,
      PaneSignal.trouble => 38 / 255,
      _ => 0.0,
    };
    if (alpha == 0) return;
    canvas.drawRRect(
      RRect.fromRectAndRadius(inset.deflateRect(Offset.zero & size), Radius.circular(radius)),
      Paint()..color = tone.withValues(alpha: alpha),
    );
  }

  @override
  bool shouldRepaint(_FillPainter old) =>
      old.signal != signal || old.tone != tone || old.radius != radius || old.inset != inset || old.still != still || old.plate != plate;
}

class _EdgePainter extends CustomPainter {
  const _EdgePainter(this.signal, this.tone, this.radius, this.inset, this.percent);

  final PaneSignal signal;
  final Color tone;
  final double radius;
  final EdgeInsets inset;
  final int? percent;

  @override
  void paint(Canvas canvas, Size size) {
    final box = inset.deflateRect(Offset.zero & size).deflate(Look.signalEdge / 2);
    if (box.isEmpty) return;
    final ring = RRect.fromRectAndRadius(box, Radius.circular(math.max(0, radius - Look.signalEdge / 2)));
    final pen = Paint()
      ..color = tone
      ..style = PaintingStyle.stroke
      ..strokeWidth = Look.signalEdge;
    switch (signal) {
      case PaneSignal.yours || PaneSignal.trouble || PaneSignal.done:
        canvas.drawRRect(ring, pen);
      case PaneSignal.behind:
        final path = ui.Path()..addRRect(ring);
        for (final m in path.computeMetrics()) {
          final n = math.max(1, (m.length / 9).round());
          final step = m.length / n;
          for (var i = 0; i < n; i++) {
            canvas.drawPath(m.extractPath(i * step, i * step + step * 5 / 9), pen);
          }
        }
      case PaneSignal.compacting:
        canvas.drawRRect(ring, Paint.from(pen)..color = tone.withValues(alpha: 0.28));
        final share = (percent ?? 0).clamp(0, 100) / 100;
        if (share == 0) return;
        final r = ring.tlRadiusX;
        // 왼쪽 위에서 시계 방향으로 찬다. addRRect 의 시작점은 정해져 있지 않아 손수 잇는다.
        final path = ui.Path()
          ..moveTo(box.left + r, box.top)
          ..lineTo(box.right - r, box.top)
          ..arcToPoint(Offset(box.right, box.top + r), radius: Radius.circular(r))
          ..lineTo(box.right, box.bottom - r)
          ..arcToPoint(Offset(box.right - r, box.bottom), radius: Radius.circular(r))
          ..lineTo(box.left + r, box.bottom)
          ..arcToPoint(Offset(box.left, box.bottom - r), radius: Radius.circular(r))
          ..lineTo(box.left, box.top + r)
          ..arcToPoint(Offset(box.left + r, box.top), radius: Radius.circular(r));
        for (final m in path.computeMetrics()) {
          canvas.drawPath(m.extractPath(0, m.length * share), pen);
        }
    }
  }

  @override
  bool shouldRepaint(_EdgePainter old) =>
      old.signal != signal || old.tone != tone || old.radius != radius || old.inset != inset || old.percent != percent;
}

/// 칸이 상태를 말하는 그림과 낱말 — 낱말은 명사 하나이고, 뒤에서 도는 칸은 그 일의 이름이다. 데스크톱 `sidebar_map::Mark` 와 같은
/// 말·같은 그림이다.
class CellMark extends StatelessWidget {
  const CellMark._(this.word, {this.signal, this.icon, this.motion, this.tone, this.more = 0, this.strong = false, this.wordless = false});

  final String word;

  /// 직접 그리는 표식(확인 느낌표 · 오류 삼각형 · 완료 동그라미). 없으면 [icon] 이다.
  final PaneSignal? signal;
  final IconData? icon;
  final MarkMotion? motion;

  /// 뒤에서 도는 나머지 일의 개수. 이름이 먼저라 자리가 남을 때만 「+2」로 선다.
  final int more;

  /// 그림 색. 없으면 흐린 글자색.
  final Color Function(ColorScheme)? tone;
  final bool strong, wordless;

  /// 쉬는 맨 셸은 말할 것이 없다.
  static CellMark? of(Pane p, PaneSignal? signal) => switch (signal) {
    // 묻는 칸은 기다린 시간을 말한다. 갓 물었거나 시간을 안 주는 이전 버전 기기는 낱말이다.
    PaneSignal.yours => CellMark._(elapsedLabel(p.waitingSecs) ?? signal!.word, signal: signal, strong: true),
    PaneSignal.trouble || PaneSignal.done => CellMark._(signal!.word, signal: signal, strong: true),
    PaneSignal.compacting => CellMark._(p.compactPct == null ? '압축' : '${p.compactPct}%',
        motion: MarkMotion.squeeze, tone: PaneSignal.compacting.tone, strong: true),
    PaneSignal.behind => _behind(p),
    null when p.isBusy => CellMark._(elapsedLabel(p.busySecs) ?? '작업', motion: MarkMotion.clock, tone: StatusStyle.successText),
    null => p.isShell || p.closed || p.offline ? null : CellMark._('휴식', icon: Glyphs.dark_mode_outlined, tone: (s) => s.onSurfaceVariant.withValues(alpha: 0.75)),
  };

  static CellMark _behind(Pane p) {
    final names = p.behindNames;
    // 이 칸의 일이 없으면 같은 칸 뒤 탭에서 도는 중이다.
    return CellMark._(names.firstOrNull ?? '뒤 탭',
        motion: MarkMotion.layers, tone: PaneSignal.behind.tone, more: math.max(0, names.length - 1));
  }

  static const _gap = 4.0;

  /// 도는 일의 이름을 잘라서라도 적을 가장 좁은 폭.
  static const _nameMin = 34.0;

  CellMark iconOnly() => CellMark._(word, signal: signal, icon: icon, motion: motion, tone: tone, more: more, strong: strong, wordless: true);

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final quiet = tone?.call(scheme) ?? scheme.onSurfaceVariant;
    const size = Look.signalBadge + 1;
    final Widget glyph = switch ((signal, motion)) {
      (PaneSignal.yours, _) => const HoppingMark(child: SignalGlyph(PaneSignal.yours)),
      (final signal?, _) => SignalGlyph(signal),
      (_, final motion?) => MovingMark(motion, size: size, color: quiet),
      _ => Icon(icon, size: size, color: quiet),
    };
    if (wordless) return Semantics(label: word, child: glyph);
    final ink = switch (signal) {
      final signal? => enforceContrast(signal.tone(scheme), TwinTone.of(context).card, 4.5),
      _ when motion == MarkMotion.layers => scheme.onSurfaceVariant,
      _ => quiet,
    };
    final style = theme.textTheme.labelSmall?.copyWith(color: ink, fontWeight: strong ? FontWeight.w700 : null);
    final tail = more > 0 ? ' +$more' : '';
    return LayoutBuilder(builder: (context, box) {
      final room = box.maxWidth - size - _gap;
      bool fit(String text) {
        final painter = TextPainter(
          text: TextSpan(text: text, style: style),
          textDirection: TextDirection.ltr,
          textScaler: MediaQuery.textScalerOf(context),
        )..layout();
        final fits = painter.width <= room;
        painter.dispose();
        return fits;
      }
      // 낱말이 안 들어가는 좁은 칸은 자르지 않고 그림만 남긴다. 일의 이름은 앞머리만으로도 무엇인지 알아 잘라 적는다.
      if (!fit(word) && (motion != MarkMotion.layers || room < _nameMin)) {
        return Align(alignment: Alignment.centerLeft, widthFactor: 1, child: Semantics(label: '$word$tail', child: glyph));
      }
      return Row(mainAxisSize: MainAxisSize.min, children: [
        glyph,
        const SizedBox(width: _gap),
        Flexible(child: Text(word, maxLines: 1, softWrap: false, overflow: TextOverflow.ellipsis, style: style)),
        if (tail.isNotEmpty && fit('$word$tail')) Text(tail, maxLines: 1, style: style),
      ]);
    });
  }
}

/// 확인·오류·완료의 그림만 — 기기 목록과 기기 줄이 쓴다.
class SignalGlyph extends StatelessWidget {
  const SignalGlyph(this.signal, {super.key, this.size = Look.signalBadge + 1});

  final PaneSignal signal;
  final double size;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox.square(
      dimension: size,
      child: CustomPaint(painter: _BadgePainter(signal, signal.tone(scheme), scheme.onPrimary)),
    );
  }
}

/// 얼굴 모서리에 앉는 상태 표식 — 방 아이콘과 칸 화면 프사가 함께 쓴다. 뒤에서 도는 것과 압축은 부르는 표식이 아니라 지도 칸과
/// 같은 그림을 동그라미에 앉힌다.
class SignalMark extends StatelessWidget {
  const SignalMark(this.signal, {super.key, this.size = 15});

  final PaneSignal signal;
  final double size;

  @override
  Widget build(BuildContext context) {
    final motion = switch (signal) {
      PaneSignal.behind => MarkMotion.layers,
      PaneSignal.compacting => MarkMotion.squeeze,
      _ => null,
    };
    if (motion == null) return SignalGlyph(signal, size: size);
    final scheme = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(color: signal.tone(scheme), shape: BoxShape.circle),
      child: Padding(
        padding: EdgeInsets.all(size / 6),
        child: MovingMark(motion, size: size * 2 / 3, color: scheme.onPrimary),
      ),
    );
  }
}

class _BadgePainter extends CustomPainter {
  const _BadgePainter(this.signal, this.tone, this.ink);
  final PaneSignal signal;
  final Color tone, ink;

  @override
  void paint(Canvas canvas, Size size) {
    final d = size.width;
    void mark(Color ink, double top, double long) {
      final pen = Paint()..color = ink;
      final w = d * 0.14;
      canvas.drawRRect(
        RRect.fromRectAndRadius(Rect.fromLTWH((d - w) / 2, top, w, long), Radius.circular(w / 2)), pen);
      canvas.drawCircle(Offset(d / 2, top + long + d * 0.14), w * 0.58, pen);
    }

    if (signal == PaneSignal.yours) {
      canvas.drawCircle(Offset(d / 2, d / 2), d / 2, Paint()..color = tone);
      mark(const Color(0xff261a0c), d * 0.2, d * 0.38);
      return;
    }
    if (signal == PaneSignal.done) {
      canvas.drawCircle(Offset(d / 2, d / 2), d / 2, Paint()..color = tone);
      canvas.drawPath(
        ui.Path()
          ..moveTo(d * 0.28, d * 0.52)
          ..lineTo(d * 0.44, d * 0.67)
          ..lineTo(d * 0.73, d * 0.35),
        Paint()
          ..color = ink
          ..style = PaintingStyle.stroke
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round
          ..strokeWidth = d * 0.13);
      return;
    }
    final edge = d * 0.12;
    final path = ui.Path()
      ..moveTo(d / 2, edge)
      ..lineTo(d - edge, d - edge)
      ..lineTo(edge, d - edge)
      ..close();
    canvas.drawPath(path, Paint()
      ..color = tone
      ..style = PaintingStyle.stroke
      ..strokeJoin = StrokeJoin.round
      ..strokeWidth = edge);
    mark(tone, d * 0.38, d * 0.22);
  }

  @override
  bool shouldRepaint(_BadgePainter old) => old.signal != signal || old.tone != tone || old.ink != ink;
}
