import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'look.dart';

/// 상태 그림의 움직임 — 일이 도는 것만 움직인다. 작업은 시계 바늘이 돌고, 백그라운드는 겹친 장이 차례로 밝아지고, 압축은
/// 위아래 꺾쇠가 모인다. 데스크톱 `mark_motion.rs` 와 같은 그림·같은 박자다.
enum MarkMotion {
  clock(6),
  layers(1.8),
  squeeze(1.4);

  const MarkMotion(this.period);

  /// 한 바퀴 초.
  final double period;
}

/// 모든 상태 그림이 함께 보는 시계. 화면 주사율로 다시 그리면 가만히 둔 목록이 배터리를 먹어 초당 열두 번만 넘기고, 보는 그림이
/// 없으면 멈춘다.
class _Beat extends ChangeNotifier {
  static const _step = Duration(milliseconds: 83);
  Timer? _timer;
  int _ticks = 0;

  double get seconds => _ticks * _step.inMilliseconds / 1000;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    _timer ??= Timer.periodic(_step, (_) {
      _ticks++;
      notifyListeners();
    });
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (hasListeners) return;
    _timer?.cancel();
    _timer = null;
    _ticks = 0;
  }
}

final _beat = _Beat();

/// 도는 상태의 그림. 동작 줄이기거나 안 보이는 탭이면 멈춰 선다.
class MovingMark extends StatelessWidget {
  const MovingMark(this.motion, {super.key, required this.size, required this.color});

  final MarkMotion motion;
  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: CustomPaint(painter: _MarkPainter(motion, color, _moves(context) ? _beat : null)),
  );
}

bool _moves(BuildContext context) => !Look.still(context) && TickerMode.valuesOf(context).enabled;

/// 하는 중 — 메신저의 「입력 중」처럼 세 점이 0.3초씩 차례로 밝아지는 알약(데스크톱 `room_row::typing`).
class TypingDots extends StatelessWidget {
  const TypingDots({super.key, required this.color, required this.ink});

  final Color color, ink;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: 25,
    height: 15,
    child: CustomPaint(painter: _TypingPainter(color, ink, _moves(context) ? _beat : null)),
  );
}

class _TypingPainter extends CustomPainter {
  _TypingPainter(this.color, this.ink, this.beat) : super(repaint: beat);

  final Color color, ink;
  final _Beat? beat;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRRect(RRect.fromRectAndRadius(Offset.zero & size, Radius.circular(size.height / 2)), Paint()..color = color);
    final lit = beat == null ? null : (beat!.seconds / 0.3).floor() % 4;
    for (var i = 0; i < 3; i++) {
      final up = lit == i ? 1.2 : 0.0;
      canvas.drawCircle(
        Offset(size.width / 2 + (i - 1) * 6.4, size.height / 2 - up),
        1.8,
        Paint()..color = lit == null || lit == i ? ink : ink.withValues(alpha: 0.47),
      );
    }
  }

  @override
  bool shouldRepaint(_TypingPainter old) => old.color != color || old.ink != ink || old.beat != beat;
}

/// 사람을 부르는 그림이 1.6초에 한 번 콩콩 뛴다.
class HoppingMark extends StatelessWidget {
  const HoppingMark({super.key, required this.child});

  final Widget child;

  static double _up(double t) {
    final at = t % 1.6;
    if (at < 0.3) return 2.4 * math.sin(at / 0.3 * math.pi);
    if (at < 0.52) return 1.1 * math.sin((at - 0.3) / 0.22 * math.pi);
    return 0;
  }

  @override
  Widget build(BuildContext context) => _moves(context)
      ? ListenableBuilder(
          listenable: _beat,
          child: child,
          builder: (_, child) => Transform.translate(offset: Offset(0, -_up(_beat.seconds)), child: child),
        )
      : child;
}

class _MarkPainter extends CustomPainter {
  _MarkPainter(this.motion, this.color, this.beat) : super(repaint: beat);

  final MarkMotion motion;
  final Color color;
  final _Beat? beat;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(size.width / 24, size.height / 24);
    // 멈춘 그림은 바늘이 열두 시와 네 시에 선 시계, 다 밝은 겹친 장, 벌어진 꺾쇠다.
    final t = beat == null ? 0.0 : (beat!.seconds / motion.period) % 1;
    final pen = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    void line(List<Offset> points, {double dy = 0, double strength = 1, bool close = false}) {
      canvas.drawPath(
        Path()..addPolygon([for (final p in points) p.translate(0, dy)], close),
        Paint.from(pen)..color = color.withValues(alpha: color.a * strength),
      );
    }

    switch (motion) {
      case MarkMotion.clock:
        const center = Offset(12, 12);
        canvas.drawCircle(center, 10, pen);
        for (final (turn, long) in [(t, 6.2), (1 / 3, 4.2)]) {
          final a = turn * 2 * math.pi;
          canvas.drawLine(center, center + Offset(math.sin(a), -math.cos(a)) * long, pen);
        }
      case MarkMotion.layers:
        double near(int k) {
          if (beat == null) return 1;
          final away = (t * 3 - k) % 3;
          return 0.38 + 0.62 * math.max(0, 1 - math.min(away, 3 - away));
        }
        line(const [Offset(12, 2.2), Offset(21.6, 7), Offset(12, 11.8), Offset(2.4, 7)], strength: near(0), close: true);
        line(const [Offset(2, 12), Offset(12, 16.9), Offset(22, 12)], strength: near(1));
        line(const [Offset(2, 17), Offset(12, 21.9), Offset(22, 17)], strength: near(2));
      case MarkMotion.squeeze:
        final by = 3.2 * (1 - math.cos(t * 2 * math.pi)) / 2 - 1.6;
        line(const [Offset(7, 4), Offset(12, 9), Offset(17, 4)], dy: by);
        line(const [Offset(7, 20), Offset(12, 15), Offset(17, 20)], dy: -by);
    }
  }

  @override
  bool shouldRepaint(_MarkPainter old) => old.motion != motion || old.color != color || old.beat != beat;
}
