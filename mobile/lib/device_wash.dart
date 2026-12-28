import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'look.dart';

/// 지금 펴 둔 기기의 색 — 아이패드처럼 목록 바깥이 바탕을 그리는 자리가 읽는다. 기기가 하나뿐이거나 끊겼으면 없다.
final shownDeviceColor = ValueNotifier<Color?>(null);

/// 보는 기기의 색을 바탕에 옮긴다(데스크톱 `theme::washed`). 어두운 바탕은 밝기를 그대로 두고 색조만 기기색 쪽으로 옮긴다 —
/// 색을 섞으면 회색이 끼어 흙빛이 된다. 살구·노랑은 어두워지면 갈색이라 절반쯤만 옮긴다.
Color washGround(Color base, Color tint, Brightness brightness) {
  if (brightness == Brightness.light) return Color.lerp(base, tint, 0.17)!;
  final (l, _, _) = _toOklab(base);
  final (_, a, b) = _toOklab(tint);
  final warm = (1 - ((math.atan2(b, a) * 180 / math.pi) - 60).abs() / 50).clamp(0.0, 1.0);
  final strength = 0.042 * (1 - 0.55 * math.sqrt(warm)) / math.max(math.sqrt(a * a + b * b), 0.02);
  return _fromOklab(l, a * strength, b * strength, base.a);
}

/// 바탕과 칸이 [tint] 로 물든 테마. 글자·신호 색은 그대로다.
ThemeData washedTheme(ThemeData theme, Color? tint) {
  if (tint == null) return theme;
  final scheme = theme.colorScheme;
  final ground = washGround(theme.scaffoldBackgroundColor, tint, theme.brightness);
  final high = Color.alphaBlend(scheme.surfaceContainerHigh, theme.scaffoldBackgroundColor);
  return theme.copyWith(
    scaffoldBackgroundColor: ground,
    colorScheme: scheme.copyWith(surfaceContainerLowest: ground),
    appBarTheme: theme.appBarTheme.copyWith(backgroundColor: ground),
    extensions: [
      ...theme.extensions.values.where((e) => e is! TwinTone),
      TwinTone.on(
        brightness: theme.brightness,
        surfaceHigh: washGround(high, tint, theme.brightness),
        background: ground,
        outline: scheme.outline,
      ),
    ],
  );
}

/// [child] 를 [tint] 로 물들인다. 기기를 바꾸면 색이 툭 갈리지 않고 번져 간다.
class DeviceWash extends StatelessWidget {
  const DeviceWash({super.key, required this.tint, required this.child});

  final Color? tint;
  final Widget child;

  @override
  Widget build(BuildContext context) => AnimatedTheme(
    data: washedTheme(Theme.of(context), tint),
    duration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 260),
    curve: Curves.easeOutCubic,
    child: child,
  );
}

(double, double, double) _toOklab(Color c) {
  double linear(double v) => v <= 0.04045 ? v / 12.92 : math.pow((v + 0.055) / 1.055, 2.4).toDouble();
  double root(double v) => math.pow(v, 1 / 3).toDouble();
  final (r, g, b) = (linear(c.r), linear(c.g), linear(c.b));
  final l = root(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  final m = root(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  final s = root(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return (
    0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
  );
}

Color _fromOklab(double lightness, double a, double b, double alpha) {
  double cube(double v) => v * v * v;
  final l = cube(lightness + 0.3963377774 * a + 0.2158037573 * b);
  final m = cube(lightness - 0.1055613458 * a - 0.0638541728 * b);
  final s = cube(lightness - 0.0894841775 * a - 1.2914855480 * b);
  double shown(double v) {
    final c = v.clamp(0.0, 1.0);
    return c <= 0.0031308 ? c * 12.92 : 1.055 * math.pow(c, 1 / 2.4) - 0.055;
  }

  return Color.from(
    alpha: alpha,
    red: shown(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
    green: shown(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
    blue: shown(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
  );
}
