import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'look.dart';
import 'mark_motion.dart';
import 'pane_signal.dart';
import 'server.dart';
import 'status_style.dart';
import 'student_art.dart';

/// 칸 화면 머리의 프사 — 사진은 그대로 두고 둘레 테와 모서리 표식이 상태를 따라간다. 판정·색·표식은 방 아이콘과 같고, 하는
/// 중에는 캐릭터색 빛이 테를 돈다.
class StatusFace extends StatefulWidget {
  const StatusFace({super.key, required this.pane, required this.size, this.server, this.live = true, required this.heroTag, this.ring});

  final Pane pane;
  final Server? server;
  final double size;

  /// 연결이 끊긴 화면의 상태는 옛것이라 사진만 남긴다.
  final bool live;
  final Object heroTag;

  /// 하는 중에 도는 빛의 색 — 화면 테두리와 같은 캐릭터 색을 받는다. 없으면 강조색.
  final Color? ring;

  /// 사진과 테 사이 틈까지 더한 폭. 상태가 없어도 자리를 쥐어 이름이 옆으로 밀리지 않는다.
  static const rim = 3.0;

  @override
  State<StatusFace> createState() => _StatusFaceState();
}

class _StatusFaceState extends State<StatusFace> {
  static const _doneFor = 6000;
  int _seenDoneUntil = 0;
  Timer? _expiry;

  int get _doneUntil => switch (widget.pane.doneUntilMs) {
    0 => 0,
    final told => math.max(told ?? 0, _seenDoneUntil),
  };

  bool get _justDone => _doneUntil > DateTime.now().millisecondsSinceEpoch;

  @override
  void initState() {
    super.initState();
    _watchExpiry();
  }

  @override
  void didUpdateWidget(StatusFace old) {
    super.didUpdateWidget(old);
    if (old.pane.viewKey != widget.pane.viewKey || widget.pane.isBusy) {
      _seenDoneUntil = 0;
    } else if (old.pane.isBusy && !widget.pane.bgActive) {
      // 목록은 5초마다 와서 원본이 준 끝남 시한이 이미 지났을 수 있다 — 본 때부터 센다.
      _seenDoneUntil = DateTime.now().millisecondsSinceEpoch + _doneFor;
    }
    _watchExpiry();
  }

  void _watchExpiry() {
    _expiry?.cancel();
    final left = _doneUntil - DateTime.now().millisecondsSinceEpoch;
    if (left > 0) _expiry = Timer(Duration(milliseconds: left), () => setState(() {}));
  }

  @override
  void dispose() {
    _expiry?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final pane = widget.pane;
    final scheme = Theme.of(context).colorScheme;
    final signal = widget.live ? paneSignalOf(pane, unseen: _justDone || UnseenDone.of(context, pane)) : null;
    final working = widget.live && signal == null && pane.isBusy;
    final outer = widget.size + StatusFace.rim * 2;
    final small = widget.size < 36;
    final ground = Theme.of(context).appBarTheme.backgroundColor ?? scheme.surface;
    final photo = Padding(
      padding: const EdgeInsets.all(StatusFace.rim),
      child: Hero(tag: widget.heroTag, child: StudentFace.of(pane, server: widget.server, size: widget.size)),
    );
    final Widget? badge = signal != null
        ? SignalMark(signal, size: small ? 12 : 15)
        : working && !small
        ? const TypingDots(color: StatusStyle.success, ink: Color(0xff16181d))
        : null;
    return SizedBox.square(
      dimension: outer,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          working
              ? TurningRing(color: widget.ring ?? scheme.primary, child: photo)
              : SignalFrame(signal: signal, radius: outer / 2, percent: pane.compactPct, child: photo),
          if (badge != null)
            Positioned(
              right: -2,
              bottom: -2,
              child: DecoratedBox(
                decoration: BoxDecoration(color: ground, borderRadius: BorderRadius.circular(12)),
                child: Padding(padding: const EdgeInsets.all(2), child: badge),
              ),
            ),
        ],
      ),
    );
  }
}

/// [child] 둘레를 도는 빛. 동작 줄이기에서는 멈춘 테로 선다.
class TurningRing extends StatefulWidget {
  const TurningRing({super.key, required this.color, required this.child});

  final Color color;
  final Widget child;

  @override
  State<TurningRing> createState() => _TurningRingState();
}

class _TurningRingState extends State<TurningRing> with SingleTickerProviderStateMixin {
  late final _turn = AnimationController(vsync: this, duration: const Duration(milliseconds: 2400));

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    Look.still(context) ? _turn.stop() : _turn.repeat();
  }

  @override
  void dispose() {
    _turn.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(
    foregroundPainter: _RingPainter(widget.color, _turn, still: Look.still(context)),
    child: widget.child,
  );
}

class _RingPainter extends CustomPainter {
  _RingPainter(this.color, this.turn, {required this.still}) : super(repaint: turn);

  final Color color;
  final Animation<double> turn;
  final bool still;

  static const _edge = 2.0;

  @override
  void paint(Canvas canvas, Size size) {
    final box = (Offset.zero & size).deflate(_edge / 2);
    final pen = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = _edge
      ..color = still ? color : color.withValues(alpha: 0.28);
    canvas.drawOval(box, pen);
    if (still) return;
    final head = turn.value * math.pi * 2;
    canvas.drawOval(
      box,
      pen
        ..color = color
        ..shader = SweepGradient(
          colors: [color.withValues(alpha: 0), color.withValues(alpha: 0), color],
          stops: const [0, 0.25, 1],
          transform: GradientRotation(head),
        ).createShader(box),
    );
  }

  @override
  bool shouldRepaint(_RingPainter old) => old.color != color || old.still != still || old.turn != turn;
}
