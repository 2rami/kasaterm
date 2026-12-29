import 'package:flutter/material.dart';

/// 앱의 판이 모두 입는 결 하나 — 납작한 바탕색과 왼쪽 위가 밝은 머리카락 빛 테. 말풍선·방 칸·설정 묶음은 이것을 그대로,
/// 글 위에 떠 있는 판(`Glass`)은 뒤를 흐린 위에 이것을 얹는다.
class Plate extends Decoration {
  const Plate({required this.color, required this.radius, required this.dark, this.edge, this.floating = false});

  final Color color;
  final BorderRadius radius;
  final bool dark;

  /// 뜻이 있는 테(부르는 카드의 색). 없으면 빛 테다.
  final Color? edge;

  /// 유리 위에 얹는 판 — 그림자는 유리가 바깥에만 따로 그린다.
  final bool floating;

  @override
  Path getClipPath(Rect rect, TextDirection textDirection) => Path()..addRRect(radius.toRRect(rect));

  @override
  bool hitTest(Size size, Offset position, {TextDirection? textDirection}) =>
      radius.toRRect(Offset.zero & size).contains(position);

  @override
  Plate? lerpFrom(Decoration? a, double t) => a is Plate ? _lerp(a, this, t) : null;

  @override
  Plate? lerpTo(Decoration? b, double t) => b is Plate ? _lerp(this, b, t) : null;

  static Plate _lerp(Plate a, Plate b, double t) => Plate(
    color: Color.lerp(a.color, b.color, t)!,
    radius: BorderRadius.lerp(a.radius, b.radius, t)!,
    dark: t < 0.5 ? a.dark : b.dark,
    edge: Color.lerp(a.edge, b.edge, t),
    floating: b.floating,
  );

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) => _PlatePainter(this);

  @override
  bool operator ==(Object other) =>
      other is Plate && other.color == color && other.radius == radius && other.dark == dark && other.edge == edge && other.floating == floating;

  @override
  int get hashCode => Object.hash(color, radius, dark, edge, floating);
}

/// 빛 테 하나 — 왼쪽 위가 조금 밝은 머리카락 선. 유리와 이어 보이게 하는 것은 이것뿐이다. 윤기와 아래 그늘을 얹으면 판이
/// 도톰해져 뒤가 비치는 진짜 유리와 따로 논다.
void _hairline(Canvas canvas, Rect rect, RRect shape, bool dark) => canvas.drawRRect(
  shape.deflate(0.25),
  Paint()
    ..style = PaintingStyle.stroke
    ..strokeWidth = 0.5
    ..shader = LinearGradient(
      begin: Alignment.topLeft,
      end: Alignment.bottomRight,
      colors: [for (final a in dark ? const [0.26, 0.09, 0.15] : const [0.9, 0.4, 0.7]) Colors.white.withValues(alpha: a)],
      stops: const [0, 0.55, 1],
    ).createShader(rect),
);

class _PlatePainter extends BoxPainter {
  _PlatePainter(this.plate);

  final Plate plate;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final rect = offset & configuration.size!;
    final shape = plate.radius.toRRect(rect);
    // 밝은 바탕에서는 흰 테가 안 보여 옅은 그림자가 판을 띄운다.
    if (!plate.dark && !plate.floating) {
      canvas.drawRRect(
        shape.shift(const Offset(0, 2)),
        Paint()
          ..color = Colors.black.withValues(alpha: 0.05)
          ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 6),
      );
    }
    canvas.drawRRect(shape, Paint()..color = plate.color);
    if (plate.edge case final edge?) {
      canvas.drawRRect(
        shape.deflate(0.5),
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1
          ..color = edge,
      );
    } else {
      _hairline(canvas, rect, shape, plate.dark);
    }
  }
}

/// 누를 수 있는 판 — [Plate] 위에 물결·눌림이 그려질 자리를 둔다.
class PlateBox extends StatelessWidget {
  const PlateBox({super.key, required this.decoration, required this.child});

  final Plate decoration;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: decoration,
    child: Material(type: MaterialType.transparency, borderRadius: decoration.radius, clipBehavior: Clip.antiAlias, child: child),
  );
}

/// 테마로만 모양을 주는 판(메뉴·시트·확인 창)의 빛 테.
class PlateShape extends RoundedRectangleBorder {
  const PlateShape({super.borderRadius, required this.dark});

  final bool dark;

  @override
  void paint(Canvas canvas, Rect rect, {TextDirection? textDirection}) =>
      _hairline(canvas, rect, borderRadius.resolve(textDirection).toRRect(rect), dark);

  @override
  ShapeBorder scale(double t) => PlateShape(borderRadius: borderRadius * t, dark: dark);

  @override
  PlateShape copyWith({BorderSide? side, BorderRadiusGeometry? borderRadius}) =>
      PlateShape(borderRadius: borderRadius ?? this.borderRadius, dark: dark);

  @override
  bool operator ==(Object other) => other is PlateShape && other.borderRadius == borderRadius && other.dark == dark;

  @override
  int get hashCode => Object.hash(borderRadius, dark);
}
