import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'device_tint.dart';
import 'look.dart';
import 'machine_look.dart';

/// 지금 펴 둔 기기의 색 — 아이패드처럼 목록 바깥이 바탕을 그리는 자리가 읽는다. 기기가 하나뿐이거나 끊겼으면 없다.
final shownDeviceColor = ValueNotifier<Color?>(null);

/// 닿는 기기마다의 색(route → 색) — 연 칸은 목록에서 어느 기기를 펴 두었든 제 기기의 색이다. 기기가 하나뿐이면 빈다.
final deviceColors = ValueNotifier<Map<String?, Color>>(const {});

/// 물드는 자리 — 목록의 바탕과 판, 연 칸.
enum WashOf { rooms, plate, pane }

/// 보는 기기의 색을 바탕에 옮긴다. 데스크톱 `theme::grounds_of`·`washed` 와 같은 식이다 — 밝기를 눌러 깊게 하고 색조를 따로 정한다.
/// 색을 섞으면 회색이 끼어 흙빛이 된다.
Color washGround(Color base, Color tint, Brightness brightness, {DeviceTint how = const DeviceTint(), WashOf of = WashOf.rooms}) {
  final light = brightness == Brightness.light;
  // 마지막은 어두운 테마에서 가장 낮은 밝기다. 폰의 바탕은 데스크톱보다 한 단 어두워(`groundOf`) 그대로 누르면 색이 검정에 묻힌다 —
  // 물든 바탕은 데스크톱의 사이드바·칸과 같은 밝기로 선다.
  final (dark, bright, chroma, level, floor) = switch (of) {
    WashOf.rooms => (0.86, 0.95, 0.046, how.depth, 0.262),
    // 판은 물든 바탕에서 떠 보여야 해서 덜 누른다.
    WashOf.plate => (0.94, 0.97, 0.046, how.depth, 0.31),
    WashOf.pane => (0.80, 0.985, 0.028, how.pane, 0.225),
  };
  final (l, baseA, baseB) = _toOklab(base);
  final (_, a, b) = _toOklab(tint);
  var hue = math.atan2(b, a);
  if (!light) {
    // 어두운 색은 푸른 보라(285도) 쪽으로 조금 돌려야 맑다. 그대로 어둡게만 하면 민트는 숲색, 살구는 흙색이 된다.
    final turn = (285 - hue * 180 / math.pi + 540) % 360 - 180;
    hue += turn * 0.2 * math.pi / 180;
  }
  // 회색을 고른 기기는 색조가 없다.
  var reach = chroma * DeviceTint.strength(level) * (light ? 1.15 : 1) * math.min(math.sqrt(a * a + b * b) / 0.05, 1);
  final sway = math.min(reach / 0.02, 1.0);
  final scale = light ? bright * (1 + 0.04 * how.shade) : dark * (1 + 0.25 * how.shade);
  final pressed = l * (1 + (scale - 1) * sway);
  final deep = light ? math.min(pressed, 0.99) : math.max(pressed, l + (floor * (1 + 0.25 * how.shade) - l) * sway);
  (double, double, double) at(double c) =>
      (deep, baseA * (1 - sway) + math.cos(hue) * c, baseB * (1 - sway) + math.sin(hue) * c);
  // 화면이 못 내는 색은 한 채널이 0 으로 잘려 색조가 틀어진다 — 낼 수 있는 데까지 옅게 한다.
  while (reach > 0.004 && !_shows(at(reach))) {
    reach *= 0.95;
  }
  return _fromOklab(at(reach), base.a);
}

/// 바탕과 칸이 [tint] 로 물든 테마. 글자·신호 색은 그대로다. [pane] 이면 연 칸(터미널·대화)의 옅은 바탕이다.
ThemeData washedTheme(ThemeData theme, Color? tint, {DeviceTint how = const DeviceTint(), bool pane = false}) {
  if (tint == null || how.reach == TintReach.off || (pane && how.reach != TintReach.window)) return theme;
  final scheme = theme.colorScheme;
  Color wash(Color base, WashOf of) => washGround(base, tint, theme.brightness, how: how, of: of);
  final ground = wash(theme.scaffoldBackgroundColor, pane ? WashOf.pane : WashOf.rooms);
  final high = Color.alphaBlend(scheme.surfaceContainerHigh, theme.scaffoldBackgroundColor);
  return theme.copyWith(
    scaffoldBackgroundColor: ground,
    colorScheme: scheme.copyWith(surfaceContainerLowest: ground),
    appBarTheme: theme.appBarTheme.copyWith(backgroundColor: ground),
    extensions: [
      ...theme.extensions.values.where((e) => e is! TwinTone),
      TwinTone.on(
        brightness: theme.brightness,
        surfaceHigh: wash(high, pane ? WashOf.pane : WashOf.plate),
        background: ground,
      ),
    ],
  );
}

/// [child] 를 [tint] 로 물들인다. 기기를 바꾸면 색이 툭 갈리지 않고 번져 간다.
class DeviceWash extends StatelessWidget {
  const DeviceWash({super.key, required this.tint, this.pane = false, required this.child});

  /// 연 칸(터미널·대화)을 그 칸이 사는 기기의 색으로.
  static Widget ofPane({required String? route, required Widget child}) => ValueListenableBuilder(
    valueListenable: deviceColors,
    builder: (_, colors, child) => DeviceWash(tint: colors[route], pane: true, child: child!),
    child: child,
  );

  final Color? tint;
  final bool pane;
  final Widget child;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: machineLooks,
    builder: (context, looks, child) => AnimatedTheme(
      data: washedTheme(Theme.of(context), tint, how: looks.tint, pane: pane),
      duration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 260),
      curve: Curves.easeOutCubic,
      child: child!,
    ),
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

/// 색 공간의 한 점을 빛의 양으로. 0–1 을 벗어나면 화면이 못 내는 색이다.
(double, double, double) _lightOf((double, double, double) lab) {
  double cube(double v) => v * v * v;
  final (lightness, a, b) = lab;
  final l = cube(lightness + 0.3963377774 * a + 0.2158037573 * b);
  final m = cube(lightness - 0.1055613458 * a - 0.0638541728 * b);
  final s = cube(lightness - 0.0894841775 * a - 1.2914855480 * b);
  return (
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
  );
}

bool _shows((double, double, double) lab) {
  final (r, g, b) = _lightOf(lab);
  return [r, g, b].every((v) => v >= 0.0008 && v <= 1);
}

Color _fromOklab((double, double, double) lab, double alpha) {
  double shown(double v) {
    final c = v.clamp(0.0, 1.0);
    return c <= 0.0031308 ? c * 12.92 : 1.055 * math.pow(c, 1 / 2.4) - 0.055;
  }

  final (r, g, b) = _lightOf(lab);
  return Color.from(alpha: alpha, red: shown(r), green: shown(g), blue: shown(b));
}
