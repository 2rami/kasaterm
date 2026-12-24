import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/screens/settings.dart';
import 'package:kasaterm_mobile/push.dart';
import 'package:kasaterm_mobile/screens/controls.dart';
import 'package:kasaterm_mobile/screens/settings_general.dart';
import 'package:kasaterm_mobile/screens/settings_look.dart';
import 'package:kasaterm_mobile/screens/settings_notifications.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/wide_layout.dart';
import 'package:kasaterm_mobile/weather/model.dart';
import 'package:kasaterm_mobile/weather/sheet.dart';
import 'package:kasaterm_mobile/weather/store.dart';

import 'fixtures/settings.dart';

/// 폰 설정이 데스크톱 설정 옆 목록과 같은 묶음·이름인지(docs/design.md 「설정 화면」·「카사모바일 폰」 설정).
void main() {
  Future<void> phone(WidgetTester tester) async {
    tester.view.physicalSize = const Size(390 * 3, 1200 * 3);
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
  }

  Finder inGroup(String group, Finder row) => find.descendant(of: find.byKey(Key(group)), matching: row);

  testWidgets('첫 화면은 데스크톱 옆 목록과 같은 차례와 세 묶음', (tester) async {
    await phone(tester);
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(fx.screen());
    await tester.pumpAndSettle();

    const order = [
      'settings-general',
      'settings-devices',
      'settings-pc',
      'settings-look',
      'settings-work-mark',
      'settings-terminal',
      'claude-accounts',
      'character-picks',
      'settings-account',
      'settings-notifications',
    ];
    final ys = [for (final key in order) tester.getTopLeft(find.byKey(Key(key))).dy];
    expect(ys, orderedEquals([...ys]..sort()), reason: '데스크톱 옆 목록 차례');
    for (final (group, rows) in [
      ('group-app', ['settings-general', 'settings-devices', 'settings-pc']),
      ('group-look', ['settings-look', 'settings-work-mark']),
      (
        'group-work',
        ['settings-terminal', 'claude-accounts', 'character-picks', 'settings-account', 'settings-notifications'],
      ),
    ]) {
      for (final key in rows) {
        expect(inGroup(group, find.byKey(Key(key))), findsOneWidget, reason: '$group 안의 $key');
      }
    }
    expect(find.text('Google·아이디'), findsOneWidget, reason: '계정 줄은 이어진 로그인 방법을 값으로');
    String? value(String key) => tester.widget<SettingsRow>(find.byKey(Key(key))).value;
    expect(value('settings-devices'), '3대');
    expect(value('claude-accounts'), '2계정');
    expect(value('character-picks'), 'KASA');
    for (final row in tester.widgetList<SettingsRow>(find.byType(SettingsRow))) {
      expect(row.subtitle, isNull, reason: '첫 화면 줄은 이름과 값 한 줄이다: ${row.title}');
    }
    expect(find.byKey(const Key('release-banner')), findsNothing, reason: '새 버전이 없으면 버전 카드는 「앱 일반」 안에만');

    // 페이지 안의 줄은 첫 화면에 없다.
    for (final key in [
      'change-login',
      'work-permissions',
      'approval-key',
      'device-names',
      'phone-brightness',
      'app-release',
      'app-icon',
      'push-permission',
    ]) {
      expect(find.byKey(Key(key)), findsNothing, reason: key);
    }
  });

  testWidgets('작업 표시 페이지는 비·프로세스바·끔을 고르고, 나머지는 펴야 보인다', (tester) async {
    await phone(tester);
    final before = weather.settings.value;
    addTearDown(() => weather.settings.value = before);
    FlutterSecureStorage.setMockInitialValues({});
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(fx.screen());
    await tester.pumpAndSettle();
    // 비를 켜면 배경이 계속 움직여 pumpAndSettle 이 끝나지 않는다.
    Future<void> beat() async {
      for (var i = 0; i < 6; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    await tester.tap(find.byKey(const Key('settings-work-mark')));
    await beat();
    expect(find.widgetWithText(AppBar, '작업 표시'), findsOneWidget);
    Future<void> pick(String label) async {
      await tester.tap(find.byKey(const Key('work-mark')));
      await beat();
      await tester.tap(find.text(label).last);
      await beat();
    }

    for (final mark in WorkMark.values) {
      await pick(mark.label);
      expect(weather.settings.value.workMark, mark);
    }
    expect(find.text('바람'), findsNothing);
    await tester.tap(find.byKey(const Key('work-detail')));
    await beat();
    await tester.scrollUntilVisible(find.text('바람'), 160, scrollable: find.byType(Scrollable).last);
    await tester.scrollUntilVisible(find.byKey(const Key('work-mark')), -160, scrollable: find.byType(Scrollable).last);
    await pick('끔');
    expect(weather.settings.value.enabled, isFalse);
    expect(find.byKey(const Key('work-detail')), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('찾기는 페이지 안의 설정 이름까지 찾고 Enter 로 첫 결과를 연다', (tester) async {
    await phone(tester);
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(fx.screen());
    await tester.pumpAndSettle();

    final search = find.byKey(const Key('settings-search'));
    expect(search, findsNothing, reason: '찾기 칸은 머리줄 단추로 연다');
    await tester.tap(find.byKey(const Key('settings-find')));
    await tester.pump();
    await tester.enterText(search, '강조색');
    await tester.pump();
    expect(inGroup('settings-results', find.byKey(const Key('settings-look'))), findsOneWidget);
    expect(find.byKey(const Key('settings-account')), findsNothing);
    expect(find.byKey(const Key('account-card')), findsNothing, reason: '찾는 동안은 결과만');

    await tester.enterText(search, '없는 설정');
    await tester.pump();
    expect(find.byKey(const Key('settings-no-results')), findsOneWidget);

    await tester.enterText(search, '앱 아이콘');
    await tester.testTextInput.receiveAction(TextInputAction.search);
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, '앱 일반'), findsOneWidget);
    expect(find.byKey(const Key('app-release')), findsOneWidget, reason: '「앱 일반」 맨 위는 버전 카드');
  });

  testWidgets('앱 일반은 버전 카드가 맨 위, 설치 기록은 있을 때만', (tester) async {
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(
      MaterialApp(
        home: GeneralSettingsScreen(server: fx.server, release: Future.value(null), trail: Future.value(['a', 'b'])),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('개발 설치 · 새 버전을 알리지 않아요'), findsOneWidget);
    expect(find.byKey(const Key('release-install')), findsNothing);
    expect(find.text('2줄 · 눌러서 복사하거나 데스크톱으로 보내요'), findsOneWidget);
    expect(
      tester.getTopLeft(find.byKey(const Key('app-release'))).dy,
      lessThan(tester.getTopLeft(find.byKey(const Key('release-trail'))).dy),
    );

    await tester.pumpWidget(
      MaterialApp(
        home: GeneralSettingsScreen(
          key: UniqueKey(),
          server: fx.server,
          release: Future.value(null),
          trail: Future.value(const []),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('release-trail')), findsNothing);
  });

  testWidgets('알림 페이지는 iOS 허용 상태를 보이고, 모르면 누를 수 없다', (tester) async {
    await tester.pumpWidget(
      MaterialApp(home: NotificationSettingsScreen(permission: () async => const PushPermission(PushState.off))),
    );
    await tester.pumpAndSettle();
    expect(find.text('꺼짐 · iOS 설정에서 켜요'), findsOneWidget);
    expect(tester.widget<SettingsRow>(find.byKey(const Key('push-permission'))).onTap, isNotNull);

    await tester.pumpWidget(
      MaterialApp(
        home: NotificationSettingsScreen(key: UniqueKey(), permission: () async => null),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('이 기기에서는 알림을 받지 않아요'), findsOneWidget);
    expect(tester.widget<SettingsRow>(find.byKey(const Key('push-permission'))).onTap, isNull);
  });

  testWidgets('계정 페이지는 로그인 방법과 일 권한, 비밀 승인은 연결 기기 페이지', (tester) async {
    await phone(tester);
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(fx.screen());
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('settings-account')));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, '계정'), findsOneWidget);
    for (final key in ['link-google', 'link-github', 'change-login', 'change-password', 'work-permissions']) {
      expect(find.byKey(Key(key)), findsOneWidget, reason: key);
    }
    expect(find.byKey(const Key('linked-google')), findsOneWidget);
    expect(find.byKey(const Key('linked-github')), findsNothing);
    expect(
      tester.getTopLeft(find.text('로그인 방법')).dy,
      lessThan(tester.getTopLeft(find.text('일 권한')).dy),
      reason: '일 권한은 로그인 방법 아래',
    );
    expect(find.byKey(const Key('approval-key')), findsNothing, reason: 'Face ID 로 허락할 폰은 연결 기기');
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('settings-devices')));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, '연결 기기'), findsOneWidget);
    final groups = ['기기', '이 폰', '브라우저'];
    final ys = [for (final t in groups) tester.getTopLeft(find.text(t)).dy];
    expect(ys, orderedEquals([...ys]..sort()), reason: '데스크톱 연결 기기처럼 기기 → 폰 → 브라우저');
    for (final key in ['device-names', 'desktop-tools', 'approval-key', 'browser-device', 'dev-server']) {
      expect(find.byKey(Key(key)), findsOneWidget, reason: key);
    }
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const Key('settings-look')));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, '외형'), findsOneWidget);
    expect(find.byKey(const Key('phone-brightness')), findsOneWidget);
    expect(find.text('강조색'), findsOneWidget);
    expect(find.text('모서리'), findsOneWidget);
    expect(find.text('둥글게'), findsOneWidget);

    final preview = find.byKey(const Key('appearance-preview'));
    final before = tester.getRect(preview);
    final controls = find.descendant(
      of: find.byKey(const PageStorageKey('appearance-controls')),
      matching: find.byType(Scrollable),
    );
    await tester.scrollUntilVisible(find.text('색 고르기'), 160, scrollable: controls);
    expect(find.text('색 고르기').hitTestable(), findsOneWidget);
    expect(find.text('작업 중 표시'), findsNothing, reason: '작업 표시 페이지로 갔다');
    expect(find.widgetWithText(AppBar, '외형'), findsOneWidget);
    expect(tester.getRect(preview), before);
    expect(find.text('색과 모양'), findsNothing);
  });

  testWidgets('하나 고르기는 그 줄에서 메뉴가 펴지고, 고른 값이 줄 오른쪽에 선다', (tester) async {
    await phone(tester);
    var picked = 'a';
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => SettingsPick<String>(
              title: '모양',
              options: const [('a', '첫째'), ('b', '둘째')],
              selected: picked,
              onSelect: (v) => setState(() => picked = v),
            ),
          ),
        ),
      ),
    );
    expect(find.text('첫째'), findsOneWidget);
    expect(find.text('둘째'), findsNothing);
    await tester.tap(find.text('모양'));
    await tester.pumpAndSettle();
    final menu = tester.getRect(find.widgetWithText(PopupMenuItem<int>, '둘째'));
    expect(menu.right, greaterThan(300), reason: '값이 있는 오른쪽에서 펴진다');
    await tester.tap(find.text('둘째'));
    await tester.pumpAndSettle();
    expect(picked, 'b');
    expect(find.text('둘째'), findsOneWidget);
  });

  testWidgets('색판은 pane만 미리 바꾸고 적용할 때 데스크톱에 저장한다', (tester) async {
    tester.view.physicalSize = const Size(320, 420);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(MaterialApp(home: LookSettingsScreen(server: fx.server)));
    await tester.pumpAndSettle();

    final openPicker = find.byKey(const Key('appearance-custom-accent'));
    final preview = find.byKey(const Key('appearance-preview'));
    final plane = find.byKey(const Key('appearance-accent-plane'));
    final scroll = find.descendant(
      of: find.byKey(const PageStorageKey('appearance-controls')),
      matching: find.byWidgetPredicate((w) => w is Scrollable && w.axisDirection == AxisDirection.down),
    );
    final original = Theme.of(tester.element(preview)).colorScheme.primary;
    await tester.scrollUntilVisible(openPicker.hitTestable(), 110, scrollable: scroll);
    await tester.tap(openPicker);
    await tester.pumpAndSettle();
    expect(tester.widget<WeatherPreview>(preview).accentOutline, isTrue);
    expect(find.byKey(const Key('appearance-accent-hex')), findsNothing);

    await tester.scrollUntilVisible(plane.hitTestable(), 85, scrollable: scroll);
    final area = tester.getRect(plane);
    await tester.dragFrom(area.center, const Offset(42, -20));
    await tester.pumpAndSettle();
    expect(Theme.of(tester.element(preview)).colorScheme.primary, isNot(original));
    expect(fx.accent, 'Blue');
    expect(fx.paths.where((p) => p.endsWith('settings/action')), isEmpty);

    await tester.scrollUntilVisible(find.text('취소').hitTestable(), 130, scrollable: scroll);
    await tester.tap(find.text('취소'));
    await tester.pumpAndSettle();
    expect(Theme.of(tester.element(preview)).colorScheme.primary, original);
    expect(fx.accent, 'Blue');

    await tester.scrollUntilVisible(openPicker.hitTestable(), 85, scrollable: scroll);
    await tester.tap(openPicker);
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('HEX').hitTestable(), 130, scrollable: scroll);
    await tester.tap(find.text('HEX'));
    await tester.pumpAndSettle();
    final hex = find.byKey(const Key('appearance-accent-hex'));
    await tester.ensureVisible(hex);
    await tester.enterText(hex, 'nope');
    await tester.pumpAndSettle();
    expect(find.text('6자리 색상 코드를 입력하세요'), findsOneWidget);
    await tester.enterText(hex, '#12a4c8');
    await tester.pumpAndSettle();
    expect(Theme.of(tester.element(preview)).colorScheme.primary, const Color(0xff12a4c8));
    expect(fx.accent, 'Blue');
    await tester.scrollUntilVisible(find.text('적용').hitTestable(), 100, scrollable: scroll);
    await tester.tap(find.text('적용'));
    await tester.pumpAndSettle();
    expect(fx.accent, '#12a4c8');
    expect(plane, findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('계정 없이 붙은 주소 연결은 계정·캐릭터·기기 이름·비밀 승인을 감춘다', (tester) async {
    await phone(tester);
    final server = Server(Uri.parse('http://127.0.0.1:9/'));
    addTearDown(server.close);
    await tester.pumpWidget(
      MaterialApp(
        home: SettingsScreen(server: server, onChangeAddress: () async {}),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('settings-account')), findsNothing);
    expect(find.byKey(const Key('character-picks')), findsNothing);
    expect(find.byKey(const Key('claude-accounts')), findsOneWidget);
    expect(find.text('주소 바꾸기 · 지우기'), findsOneWidget);

    await tester.tap(find.byKey(const Key('settings-devices')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('device-names')), findsNothing);
    expect(find.byKey(const Key('approval-key')), findsNothing);
    expect(find.text('이 폰'), findsNothing);
    expect(find.byKey(const Key('desktop-tools')), findsOneWidget);
    expect(find.byKey(const Key('browser-device')), findsOneWidget);
  });

  Future<void> pad(WidgetTester tester, Size size) async {
    tester.view.physicalSize = size * 2;
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);
  }

  Finder chevronIn(String key) =>
      find.descendant(of: find.byKey(Key(key)), matching: find.byIcon(Icons.chevron_right_rounded));

  testWidgets('넓으면 왼쪽 목록 + 오른쪽 페이지 두 칸, 하위 화면도 오른쪽 칸 안에서', (tester) async {
    await pad(tester, const Size(1376, 1032)); // 아이패드 프로 13 가로 — 오른쪽 칸이 내용 열 상한보다 넓다
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(fx.screen());
    await tester.pumpAndSettle();

    expect(tester.getRect(find.byKey(const Key('group-look'))).right, lessThanOrEqualTo(settingsNavWidth));
    final general = find.byKey(const Key('app-release'));
    expect(general, findsOneWidget, reason: '처음은 목록 맨 위 「앱 일반」이 오른쪽에 열려 있다');
    final page = tester.getRect(general);
    expect(page.left, greaterThan(settingsNavWidth));
    expect(page.width, settingsPageMaxWidth, reason: '내용 열은 데스크톱 CONTENT_MAX_W 상한까지');
    final pane = (settingsNavWidth + 1 + 1376) / 2;
    expect(page.center.dx, closeTo(pane, 1), reason: '상한 폭 열은 오른쪽 칸 가운데');
    expect(chevronIn('settings-general'), findsNothing, reason: '두 칸이면 › 대신 연 페이지 강조');
    bool selected(String key) => find
        .descendant(
          of: find.byKey(Key(key)),
          matching: find.byWidgetPredicate((w) => w is Semantics && (w.properties.selected ?? false)),
        )
        .evaluate()
        .isNotEmpty;
    expect(selected('settings-general'), isTrue, reason: '연 페이지 줄은 선택 상태로 읽힌다');
    expect(selected('settings-account'), isFalse);

    await tester.tap(find.byKey(const Key('settings-account')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('change-login')), findsOneWidget);
    expect(general, findsNothing);
    expect(find.byKey(const Key('group-look')), findsOneWidget, reason: '목록은 그대로 남는다');

    await tester.tap(find.byKey(const Key('work-permissions')));
    await tester.pumpAndSettle();
    final work = find.widgetWithText(AppBar, '일 권한');
    expect(work, findsOneWidget);
    expect(tester.getTopLeft(work).dx, greaterThan(settingsNavWidth), reason: '하위 화면도 오른쪽 칸 안');
    expect(find.byKey(const Key('group-look')), findsOneWidget);

    await tester.tap(find.byKey(const Key('settings-look')));
    await tester.pumpAndSettle();
    final preview = find.byKey(const Key('appearance-preview'));
    expect(tester.getTopLeft(preview).dx, greaterThan(settingsNavWidth));
    final controls = find.descendant(
      of: find.byKey(const PageStorageKey('appearance-controls')),
      matching: find.byType(Scrollable),
    );
    await tester.scrollUntilVisible(find.text('색 고르기'), 160, scrollable: controls);
    expect(find.text('색 고르기').hitTestable(), findsOneWidget);
    expect(find.text('작업 중 표시'), findsNothing, reason: '작업 표시 페이지로 갔다');
    expect(selected('settings-look'), isTrue);
    expect(find.byType(BottomSheet), findsNothing);
    expect(find.widgetWithText(AppBar, '일 권한'), findsNothing);
  });

  testWidgets('좁은 스플릿 뷰는 폰 판 그대로 — 줄을 누르면 들어간다', (tester) async {
    await pad(tester, Size(settingsNavWidth + roomColumnMinWidth - 1, 1376));
    final fx = SettingsFixture();
    addTearDown(fx.server.close);
    await tester.pumpWidget(fx.screen());
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('phone-brightness')), findsNothing);
    expect(chevronIn('settings-account'), findsOneWidget);
    await tester.tap(find.byKey(const Key('settings-account')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('change-login')), findsOneWidget);
    expect(find.byKey(const Key('group-look')), findsNothing, reason: '페이지가 첫 화면을 덮는다');
  });
}
