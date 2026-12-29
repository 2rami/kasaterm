import 'inline_result_fonts.dart';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/contrast.dart';
import 'package:kasaterm_mobile/glass.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart';
import 'package:kasaterm_mobile/release_notice.dart';

void main() {
  setUpAll(() async {
    await loadInlineResultFonts();
    // iOS 모양으로 그릴 때의 시스템 글꼴과 기호는 시험 엔진에 없다.
    for (final family in ['CupertinoSystemText', 'CupertinoSystemDisplay']) {
      await (FontLoader(family)
            ..addFont(rootBundle.load('assets/fonts/Pretendard-Regular.otf'))
            ..addFont(rootBundle.load('assets/fonts/Pretendard-SemiBold.otf')))
          .load();
    }
    await (FontLoader('packages/cupertino_icons/CupertinoIcons')
          ..addFont(rootBundle.load('packages/cupertino_icons/assets/CupertinoIcons.ttf')))
        .load();
  });

  const life = Duration(seconds: 12);
  final action = find.byKey(const Key('release-notice-action'));
  final close = find.byKey(const Key('release-notice-close'));

  Future<OverlayState> host(WidgetTester tester, {Brightness brightness = Brightness.dark, Size size = const Size(390, 360)}) async {
    tester.view.physicalSize = size * 3;
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    final nav = GlobalKey<NavigatorState>();
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(brightness),
        navigatorKey: nav,
        debugShowCheckedModeBanner: false,
        home: Scaffold(
          appBar: AppBar(title: const Text('캐릭터')),
          body: ListView(
            children: [for (final n in ['스즈', '나기', '니지']) ListTile(title: Text(n), subtitle: const Text('일하는 중'))],
          ),
        ),
      ),
    );
    return nav.currentState!.overlay!;
  }

  ReleaseNotice offer(OverlayState overlay) => ReleaseNotice.show(
    overlay,
    title: '새 버전이 있어요',
    body: '설치하는 동안 앱이 닫혀요',
    action: '업데이트',
    badge: ReleaseBadge.fresh,
    duration: life,
  );

  for (final (name, brightness, size) in [
    ('dark', Brightness.dark, const Size(390, 360)),
    ('light', Brightness.light, const Size(390, 360)),
    ('pad', Brightness.dark, const Size(820, 360)),
  ]) {
    testWidgets('새 버전 알림은 위쪽 한 줄이다 · $name', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      debugDisableShadows = false;
      final overlay = await host(tester, brightness: brightness, size: size);
      await tester.runAsync(() => precacheImage(const AssetImage('assets/app_icons/original.png'), overlay.context));
      offer(overlay);
      await tester.pumpAndSettle();
      await expectLater(find.byType(MaterialApp), matchesGoldenFile('goldens/release_notice_$name.png'));
      expect(tester.getTopLeft(action).dy, greaterThan(tester.getBottomLeft(find.byType(AppBar)).dy), reason: '이름 줄을 덮지 않는다');
      expect(tester.getSize(close).height, greaterThanOrEqualTo(44));
      await tester.tap(close);
      await tester.pumpAndSettle();
      debugDefaultTargetPlatformOverride = null;
      debugDisableShadows = true;
    });
  }

  test('단추 바탕은 어느 강조색에서도 흰 글자가 읽힌다', () {
    for (final accent in [0xff7bb5ff, 0xff2f6fb5, 0xfff5c95a, 0xff3fb950, 0xffe57ab0, 0xff9a9a9a]) {
      final base = ReleaseButton.vivid(Color(accent));
      expect(contrastOf(luminance(base), 1), greaterThanOrEqualTo(4.5), reason: accent.toRadixString(16));
    }
    expect(HSLColor.fromColor(ReleaseButton.vivid(const Color(0xff7bb5ff))).saturation, greaterThan(0.8), reason: '옅은 하늘색도 또렷해진다');
  });

  test('판 뒤에 무엇이 걸려도 제목이 읽힌다', () {
    for (final brightness in Brightness.values) {
      final theme = buildTheme(brightness), scheme = theme.colorScheme;
      final tint = theme.extension<TwinTone>()!.card.withValues(alpha: Glass.thickTint(brightness == Brightness.dark));
      for (final behind in [Colors.white, Colors.black]) {
        final plate = Color.alphaBlend(tint, behind);
        expect(contrastOf(luminance(plate), luminance(scheme.onSurface)), greaterThanOrEqualTo(3.8), reason: '$brightness $behind');
      }
    }
  });

  testWidgets('단추는 눌렀다고 답하고, × 와 위로 밀기는 그냥 걷는다', (tester) async {
    final overlay = await host(tester);
    for (final (act, pressed) in [
      (() => tester.tap(action), true),
      (() => tester.tap(close), false),
      (() => tester.drag(find.text('새 버전이 있어요'), const Offset(0, -60)), false),
    ]) {
      final notice = offer(overlay);
      await tester.pumpAndSettle();
      await act();
      await tester.pumpAndSettle();
      expect(await notice.closed, pressed);
      expect(find.text('새 버전이 있어요'), findsNothing);
    }
  });

  testWidgets('조금 밀다 놓으면 제자리로 돌아온다', (tester) async {
    final overlay = await host(tester);
    offer(overlay);
    await tester.pumpAndSettle();
    final at = tester.getTopLeft(action);
    final hand = await tester.startGesture(tester.getCenter(find.text('새 버전이 있어요')));
    for (final (at, dy) in [(100, -10.0), (300, -6.0), (600, -4.0)]) {
      await hand.moveBy(Offset(0, dy), timeStamp: Duration(milliseconds: at));
    }
    await hand.up(timeStamp: const Duration(milliseconds: 900));
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(action), at);
    await tester.tap(close);
    await tester.pumpAndSettle();
  });

  testWidgets('시간이 다 되면 걷히고, 새 알림은 앞 알림을 대신한다', (tester) async {
    final overlay = await host(tester);
    final first = offer(overlay);
    await tester.pumpAndSettle();
    final second = offer(overlay);
    await tester.pumpAndSettle();
    expect(await first.closed, false);
    expect(action, findsOneWidget);
    await tester.pump(life);
    await tester.pumpAndSettle();
    expect(await second.closed, false);
    expect(action, findsNothing);
  });

  testWidgets('글자를 크게 해도 넘치지 않는다', (tester) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final overlay = await host(tester, size: const Size(320, 480));
    offer(overlay);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    await tester.tap(close);
    await tester.pumpAndSettle();
  });
}
