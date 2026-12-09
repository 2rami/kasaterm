import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../look.dart';

/// 허브에서 끄는 기기 묶음. 칸 끌기([HubDragData])의 놓을 곳이 받지 않도록 타입을 나눈다.
class HubDeviceDrag {
  const HubDeviceDrag(this.key);
  final String key;
}

/// 손가락 높이 [y] 가 기기 묶음 사이 몇 번째 틈인가(0 = 맨 위, 길이 = 맨 아래).
/// [blocks] 는 화면 순서의 (위, 아래) 전역 좌표다. 스크롤 밖이라 안 그린 묶음은 null 이다.
/// 그려진 묶음보다 앞의 null 은 위로 지나간 것이라 센다.
int hubDeviceSlot(List<(double, double)?> blocks, double y) {
  var slot = 0;
  var seen = false;
  for (final block in blocks) {
    if (block == null) {
      if (!seen) slot++;
      continue;
    }
    seen = true;
    if ((block.$1 + block.$2) / 2 < y) slot++;
  }
  return slot;
}

/// [moving] 을 [slot] 틈에 놓은 새 순서. 제자리(원래 바로 위·아래 틈)면 null.
List<String>? hubDeviceReorder(List<String> keys, String moving, int slot) {
  final from = keys.indexOf(moving);
  if (from < 0 || slot == from || slot == from + 1) return null;
  final next = [...keys]..removeAt(from);
  next.insert(slot > from ? slot - 1 : slot, moving);
  return next;
}

/// 끄는 동안 묶음 위에 얹는 표시 — 원래 자리의 점선 테두리와 놓일 틈의 점선.
class HubDeviceMarks extends CustomPainter {
  const HubDeviceMarks({
    required this.color,
    this.origin = false,
    this.lineAbove = false,
    this.lineBelow = false,
  });

  final Color color;

  /// 끌고 있는 묶음 자신이다.
  final bool origin;
  final bool lineAbove;
  final bool lineBelow;

  /// 묶음 위쪽은 머리글의 바깥 여백이라 비어 있다. 테두리는 머리글 바로 위에서 시작한다.
  static const _headTop = Look.groupGap - 6;

  @override
  void paint(Canvas canvas, Size size) {
    final pen = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round;
    if (origin) {
      final box = RRect.fromRectAndRadius(
        Rect.fromLTRB(-6, _headTop, size.width + 6, size.height + 4),
        const Radius.circular(14),
      );
      _dash(canvas, Path()..addRRect(box), pen..strokeWidth = 1.6, 6, 4);
    }
    pen.strokeWidth = 3;
    if (lineAbove) _line(canvas, size, _headTop / 2, pen);
    if (lineBelow) _line(canvas, size, size.height + _headTop / 2, pen);
  }

  void _line(Canvas canvas, Size size, double y, Paint pen) => _dash(
    canvas,
    Path()
      ..moveTo(0, y)
      ..lineTo(size.width, y),
    pen,
    10,
    6,
  );

  static void _dash(
    Canvas canvas,
    Path path,
    Paint pen,
    double on,
    double off,
  ) {
    for (final metric in path.computeMetrics()) {
      var at = 0.0;
      while (at < metric.length) {
        canvas.drawPath(
          metric.extractPath(at, math.min(at + on, metric.length)),
          pen,
        );
        at += on + off;
      }
    }
  }

  @override
  bool shouldRepaint(HubDeviceMarks old) =>
      old.color != color ||
      old.origin != origin ||
      old.lineAbove != lineAbove ||
      old.lineBelow != lineBelow;
}
