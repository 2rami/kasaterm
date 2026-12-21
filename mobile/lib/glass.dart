import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'apple_look.dart';
import 'look.dart';
import 'weather/store.dart';

/// 아이폰의 떠 있는 조작판(아래 줄·앱바 동그라미·입력 카드)을 iOS 26 처럼 유리로 세운다(design.md 「유리」).
/// 뒤를 흐릴 때 판 안쪽만 표본으로 써서(bounded) 옆 내용이 번지지 않게 하고, 채도를 살짝 올려 비친 색이 죽지 않게 한다.
/// 판 색은 옅게 깔아 글자 대비를 지키고, 테에는 왼쪽 위가 밝은 빛을 건다. 그림자는 판 바깥에만 —
/// 판 밑에 그리면 유리가 그림자를 비쳐 탁해진다. 안드로이드와 「투명도 줄이기」·고대비는 같은 자리에 불투명 카드다.
class Glass extends StatelessWidget {
  const Glass({super.key, required this.radius, required this.child, this.shadow = true});

  final BorderRadius radius;
  final Widget child;
  final bool shadow;

  static final ImageFilterConfig _frost = ImageFilterConfig.compose(
    outer: ImageFilterConfig(ui.ColorFilter.matrix(_saturate(1.6))),
    inner: const ImageFilterConfig.blur(sigmaX: 14, sigmaY: 14, bounded: true),
  );

  static List<double> _saturate(double s) {
    const r = 0.2126, g = 0.7152, b = 0.0722;
    final i = 1 - s;
    return [
      r * i + s, g * i, b * i, 0, 0, //
      r * i, g * i + s, b * i, 0, 0,
      r * i, g * i, b * i + s, 0, 0,
      0, 0, 0, 1, 0,
    ];
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<bool>(
    valueListenable: weather.reduceTransparency,
    builder: (context, reduce, _) {
      if (!isApple(context) || reduce || MediaQuery.highContrastOf(context)) {
        return DecoratedBox(
          decoration: TwinTone.of(context).cardBox().copyWith(borderRadius: radius),
          child: child,
        );
      }
      final theme = Theme.of(context);
      final dark = theme.brightness == Brightness.dark;
      return CustomPaint(
        painter: shadow ? _Shade(radius, Colors.black.withValues(alpha: dark ? 0.32 : 0.12)) : null,
        child: ClipRRect(
          borderRadius: radius,
          child: BackdropFilter(
            backdropGroupKey: BackdropGroup.of(context)?.backdropKey,
            filterConfig: _frost,
            child: CustomPaint(painter: _Pane(radius, theme.colorScheme.surface, dark), child: child),
          ),
        ),
      );
    },
  );
}

/// 판 색 · 위쪽 윤기 · 테 빛.
class _Pane extends CustomPainter {
  _Pane(this.radius, this.surface, this.dark);

  final BorderRadius radius;
  final Color surface;
  final bool dark;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    final shape = radius.toRRect(rect);
    canvas.drawRRect(shape, Paint()..color = surface.withValues(alpha: dark ? 0.48 : 0.58));
    canvas.drawRRect(
      shape,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.center,
          colors: [
            Colors.white.withValues(alpha: dark ? 0.07 : 0.22),
            Colors.white.withValues(alpha: 0),
          ],
        ).createShader(rect),
    );
    canvas.drawRRect(
      shape.deflate(0.5),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..shader = LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [
            Colors.white.withValues(alpha: dark ? 0.34 : 0.75),
            Colors.white.withValues(alpha: dark ? 0.04 : 0.12),
            Colors.white.withValues(alpha: dark ? 0.14 : 0.4),
          ],
          stops: const [0, 0.55, 1],
        ).createShader(rect),
    );
  }

  @override
  bool shouldRepaint(_Pane old) => old.radius != radius || old.surface != surface || old.dark != dark;
}

/// 판 바깥으로만 번지는 그림자.
class _Shade extends CustomPainter {
  _Shade(this.radius, this.color);

  final BorderRadius radius;
  final Color color;

  static const _blur = 9.0;
  static const _drop = Offset(0, 5);

  @override
  void paint(Canvas canvas, Size size) {
    final shape = radius.toRRect(Offset.zero & size);
    canvas.save();
    canvas.clipPath(
      Path()
        ..fillType = PathFillType.evenOdd
        ..addRect((Offset.zero & size).inflate(_blur * 4))
        ..addRRect(shape),
    );
    canvas.drawRRect(
      shape.shift(_drop),
      Paint()
        ..color = color
        ..maskFilter = const MaskFilter.blur(BlurStyle.normal, _blur),
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(_Shade old) => old.radius != radius || old.color != color;
}

/// 앱바의 유리 동그라미(36) — 뒤로·닫기와 오른쪽 단추가 한 결이다.
class GlassDisc extends StatelessWidget {
  const GlassDisc({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: Look.appleBarButton,
    child: Glass(
      radius: BorderRadius.circular(Look.appleBarButton / 2),
      child: Center(child: child),
    ),
  );
}
