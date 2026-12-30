/// 보는 기기의 색을 앱에 입히는 정도 — 데스크톱 설정 「연결 기기 · 기기 색 입히기」(`device_tint.rs`)가 계정으로 온다.
enum TintReach { off, sidebar, window }

class DeviceTint {
  const DeviceTint({this.reach = TintReach.window, this.depth = 50, this.pane = 50, this.light = 50});

  /// 계정 설정에 실리는 이름. 옵트인 키라 이름을 대야 관문이 싣는다.
  static const keys = ['device_tint', 'device_tint_depth', 'device_tint_pane', 'device_tint_light'];

  final TintReach reach;

  /// 눈금은 0–100 이고 50 이 처음 값이다.
  final int depth, pane, light;

  factory DeviceTint.parse(Object? settings) {
    final s = settings is Map ? settings : const {};
    int level(String key) => switch (s[key]) {
      final num n => n.round().clamp(0, 100),
      _ => 50,
    };
    return DeviceTint(
      reach: TintReach.values.where((r) => r.name == s[keys[0]]).firstOrNull ?? TintReach.window,
      depth: level(keys[1]),
      pane: level(keys[2]),
      light: level(keys[3]),
    );
  }

  /// 눈금 → 색 배수. 위쪽 절반은 화면이 못 내는 색까지 가지 않게 덜 가파르다.
  static double strength(int level) {
    final t = (level - 50) / 50;
    return 1 + (t < 0 ? t : t * 0.7);
  }

  /// 밝기 눈금 → -1–1.
  double get shade => (light - 50) / 50;

  @override
  bool operator ==(Object other) =>
      other is DeviceTint && other.reach == reach && other.depth == depth && other.pane == pane && other.light == light;

  @override
  int get hashCode => Object.hash(reach, depth, pane, light);
}
