import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import 'apple_look.dart';
import 'look.dart';
import 'plate.dart';
import 'weather/store.dart';

/// 아이폰의 떠 있는 조작판(아래 줄·앱바 동그라미·입력 카드)을 iOS 26 처럼 유리로 세운다(design.md 「유리」).
/// 뒤를 흐릴 때 판 안쪽만 표본으로 써서(bounded) 옆 내용이 번지지 않게 하고, 채도를 살짝 올려 비친 색이 죽지 않게 한다.
/// 판 색은 옅게 깔아 글자 대비를 지키고, 테에는 왼쪽 위가 밝은 빛을 건다. 그림자는 판 바깥에만 —
/// 판 밑에 그리면 유리가 그림자를 비쳐 탁해진다. 안드로이드와 「투명도 줄이기」·고대비는 같은 자리에 불투명 카드다.
class Glass extends StatelessWidget {
  const Glass({super.key, required this.radius, required this.child, this.shadow = true, this.thick = false, this.tint});

  final BorderRadius radius;
  final Widget child;
  final bool shadow;

  /// 글이 빽빽한 화면 위에 서서 저도 글을 싣는 판 — 뒤의 색은 비치되 글자 꼴은 남지 않게 더 흐린다.
  final bool thick;

  /// 유리에 입히는 색 — 내가 친 말의 띠처럼 뜻이 있는 판.
  final Color? tint;

  /// 시스템 유리(굴절·빛 테·밝기 맞춤을 iOS 가 한다)를 쓸 수 있나 — iOS 26 부터다.
  static final bool system = !kIsWeb && Platform.isIOS &&
      (int.tryParse(RegExp(r'(\d+)').firstMatch(Platform.operatingSystemVersion)?.group(1) ?? '') ?? 0) >= 26;

  /// 두꺼운 판이 덮는 만큼 — 뒤가 온통 새하얗거나 새까매도 제목이 3.8:1 아래로 안 내려간다. 4.5:1 까지 덮으면 유리로 안 보인다.
  static double thickTint(bool dark) => dark ? 0.64 : 0.58;

  static ImageFilterConfig _frosted(double sigma) => ImageFilterConfig.compose(
    outer: ImageFilterConfig(ui.ColorFilter.matrix(_saturate(1.2))),
    inner: ImageFilterConfig.blur(sigmaX: sigma, sigmaY: sigma, bounded: true),
  );

  static final _frost = _frosted(14), _thickFrost = _frosted(26);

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
          decoration: TwinTone.of(context).plate(radius),
          child: child,
        );
      }
      final theme = Theme.of(context);
      final dark = theme.brightness == Brightness.dark;
      if (system) {
        final params = {'radius': radius.topLeft.x, 'dark': dark, if (tint case final tint?) 'tint': tint.toARGB32()};
        return Stack(
          fit: StackFit.passthrough,
          children: [
            Positioned.fill(
              child: IgnorePointer(
                child: UiKitView(
                  key: ValueKey(Object.hashAll(params.values)),
                  viewType: 'kasaterm/glass',
                  creationParams: params,
                  creationParamsCodec: const StandardMessageCodec(),
                  hitTestBehavior: PlatformViewHitTestBehavior.transparent,
                ),
              ),
            ),
            child,
          ],
        );
      }
      return CustomPaint(
        painter: shadow ? _Shade(radius, Colors.black.withValues(alpha: dark ? 0.32 : 0.12)) : null,
        child: ClipRRect(
          borderRadius: radius,
          child: BackdropFilter(
            backdropGroupKey: BackdropGroup.of(context)?.backdropKey,
            filterConfig: thick ? _thickFrost : _frost,
            child: DecoratedBox(
              decoration: Plate(
                color: TwinTone.of(context).card.withValues(alpha: thick ? thickTint(dark) : (dark ? 0.6 : 0.58)),
                radius: radius,
                dark: dark,
                floating: true,
              ),
              child: child,
            ),
          ),
        ),
      );
    },
  );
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
