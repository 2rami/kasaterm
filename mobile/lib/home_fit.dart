/// 본진이 될 만한가(docs/home-base.md) — 기기마다 스스로 재 `/version` 의 `kasanet.home` 에 싣는다.
class HomeFit {
  const HomeFit({required this.power, this.reach});

  /// `always`·`lid`·`battery`·`unknown`.
  final String power;

  /// 다른 망에서 곧장 닿나. 아직 볼 기회가 없었으면 null.
  final bool? reach;

  bool get usable => power != 'battery' && reach != false;

  /// 못 쓰는 까닭, 쓸 수 있으면 형편 한 줄.
  String get note => switch ((power, reach)) {
    (_, false) => '밖에서 안 닿아요',
    ('battery', _) => '전원이 안 꽂혀 있어요',
    ('lid', _) => '덮으면 꺼져요',
    (_, null) => '밖에서 닿는지 아직 몰라요',
    ('always', _) => '늘 켜짐 · 밖에서 닿음',
    _ => '밖에서 닿음',
  };

  static HomeFit? fromJson(Object? raw) {
    if (raw is! Map) return null;
    return HomeFit(
      power: raw['power'] is String ? raw['power'] as String : 'unknown',
      reach: raw['reach'] is bool ? raw['reach'] as bool : null,
    );
  }
}
