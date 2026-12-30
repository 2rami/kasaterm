import 'dart:ui';

import 'package:flutter/foundation.dart' show TargetPlatform, defaultTargetPlatform;

/// 화면 네 귀의 둥근 정도(논리 px). 화면 가장자리에 두르는 테(`_StudentFrame`)가 이
/// 값과 다르면 귀퉁이가 비거나 테가 화면 밖으로 잘린다(2026-09-08 지적 「꼭짓점 쪽이
/// 비어 있음」 — 46 으로 박아 뒀는데 iPhone 16 Pro 는 62). iOS 는 이 값을 안 알려 주므로
/// 논리 크기로 기종을 가른다. 모르는 크기는 요즘 기종의 흔한 값 55, 아이패드는 18.
/// 스플릿 뷰의 아이패드 창은 폰만큼 좁아도 키는 1000 을 넘는다(가장 큰 폰이 956).
double screenCornerRadius(Size logical) {
  final short = logical.shortestSide.round();
  final long = logical.longestSide.round();
  return switch ((short, long)) {
    (402, 874) || (440, 956) => 62, // 16 Pro · 16 Pro Max
    (393, 852) || (430, 932) => 55, // 14 Pro·15·15 Pro·16 / Plus·Pro Max
    (390, 844) => 47, // 12·13·14
    (428, 926) => 53, // 12·13 Pro Max · 14 Plus
    (375, 812) => 44, // 12·13 mini (X·XS 는 39 — 지금 쓰는 기기가 아니다)
    (414, 896) => 41, // XR·11
    (744, 1133) => 21.5, // iPad mini 6·7
    _ when short >= 600 || long >= 1000 => 18, // 그 밖의 홈 버튼 없는 아이패드
    _ => 55,
  };
}

/// 다른 기기의 허락 카드와 기기 목록에 설 이름. iOS 는 사람이 붙인 이름을 앱에 알려 주지 않는다.
String phoneLabel() => switch (defaultTargetPlatform) {
  TargetPlatform.iOS => originFrom() == 'tablet' ? 'iPad' : 'iPhone',
  _ => originFrom() == 'tablet' ? '태블릿' : '폰',
};

/// 데스크톱이 보낸 말 끝에 붙이는 출처(`from`) — 아이패드면 `tablet`(「⟦태블릿⟧」), 아니면 `phone`(「⟦폰⟧」).
/// 창이 아니라 기기 화면으로 가른다 — 스플릿 뷰의 아이패드 창은 폰만큼 좁아진다. 판정 문턱은 [screenCornerRadius] 와 같다.
String originFrom() {
  final views = PlatformDispatcher.instance.views;
  if (views.isEmpty) return 'phone';
  final display = views.first.display;
  final logical = display.size / display.devicePixelRatio;
  return logical.shortestSide >= 600 || logical.longestSide >= 1000 ? 'tablet' : 'phone';
}
