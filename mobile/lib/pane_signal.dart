import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'look.dart';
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

extension PaneSignalLook on PaneSignal {
  Color tone(ColorScheme scheme) => switch (this) {
    PaneSignal.yours => StatusStyle.attention,
    PaneSignal.trouble => scheme.error,
    PaneSignal.done || PaneSignal.behind => scheme.primary,
    PaneSignal.compacting => Color.lerp(scheme.primary, scheme.onSurface, 0.45)!,
  };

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
    this.inset = EdgeInsets.zero,
    required this.child,
  });

  final PaneSignal? signal;
  final double radius;

  /// 압축 진행률(0–100). 모르면 옅은 둘레만 선다.
  final int? percent;
  final bool fill;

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
            ? _FillPainter(signal, tone, widget.radius, widget.inset, _breath, still: Look.still(context))
            : null,
        foregroundPainter: _EdgePainter(signal, tone, widget.radius, widget.inset, widget.percent),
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

class _FillPainter extends CustomPainter {
  _FillPainter(this.signal, this.tone, this.radius, this.inset, this.breath, {required this.still})
    : super(repaint: breath);

  final PaneSignal signal;
  final Color tone;
  final double radius;
  final EdgeInsets inset;
  final Animation<double> breath;
  final bool still;

  @override
  void paint(Canvas canvas, Size size) {
    final alpha = switch (signal) {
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
      old.signal != signal || old.tone != tone || old.radius != radius || old.inset != inset || old.still != still;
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

/// 칸 모서리의 표식 — 내 차례는 느낌표, 오류는 삼각형.
class SignalBadge extends StatelessWidget {
  const SignalBadge(this.signal, {super.key});

  final PaneSignal signal;

  static bool shows(PaneSignal? s) => s == PaneSignal.yours || s == PaneSignal.trouble;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: Look.signalBadge,
    child: CustomPaint(painter: _BadgePainter(signal, signal.tone(Theme.of(context).colorScheme))),
  );
}

class _BadgePainter extends CustomPainter {
  const _BadgePainter(this.signal, this.tone);
  final PaneSignal signal;
  final Color tone;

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
  bool shouldRepaint(_BadgePainter old) => old.signal != signal || old.tone != tone;
}
