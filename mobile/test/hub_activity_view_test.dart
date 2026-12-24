import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_head.dart';
import 'package:kasaterm_mobile/screens/pane_actions.dart' show newRoomBusy;

import 'fixtures/hub_interactions.dart';

Future<void> flush(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<HubFixture> pumpHub(WidgetTester tester, {HubFixture? given}) async {
  final fixture = given ?? HubFixture();
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: buildTheme(Brightness.light),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: true),
        child: child!,
      ),
      home: HubScreen(
        server: fixture.server,
        prefs: const HubPrefs(scope: 'fixture'),
        onChangeAddress: () async {},
      ),
    ),
  );
  await flush(tester);
  addTearDown(() async {
    await tester.pumpWidget(const SizedBox());
    fixture.server.close();
  });
  return fixture;
}

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  test('목록 아래 여백은 동작 판을 비켜 선다', () {
    expect(hubListBottom(actionDock: false), Look.groupGap);
    expect(hubListBottom(actionDock: true), Look.groupGap + 160);
  });

  testWidgets('답을 기다리는 칸이 있으면 종에 점이 서고, 누르면 지금 손이 갈 칸이 쪽지 위에 선다', (tester) async {
    await pumpHub(tester);
    final bell = find.byKey(const Key('hub-menu-bell'));
    expect(find.descendant(of: bell, matching: find.byType(Badge)), findsOneWidget);
    await tester.tap(bell);
    await flush(tester);
    final board = find.byKey(const Key('activity-board'));
    expect(find.descendant(of: board, matching: find.text('확인')), findsOneWidget);
    expect(find.descendant(of: board, matching: find.text('계획 검토')), findsOneWidget);
    // 쉬는 칸(화면 구현)은 없다.
    expect(find.descendant(of: board, matching: find.text('화면 구현')), findsNothing);
    await tester.tapAt(const Offset(200, 20));
    await flush(tester);
    expect(board, findsNothing);
  });

  testWidgets('일하는 중인 칸은 알림에 서지 않는다', (tester) async {
    final fixture = HubFixture();
    fixture.rows[1]['status'] = 'working';
    await pumpHub(tester, given: fixture);
    await tester.tap(find.byKey(const Key('hub-menu-bell')));
    await flush(tester);
    final board = find.byKey(const Key('activity-board'));
    expect(find.descendant(of: board, matching: find.text('계획 검토')), findsOneWidget);
    expect(find.descendant(of: board, matching: find.text('화면 구현')), findsNothing);
    expect(find.descendant(of: board, matching: find.text('작업')), findsNothing);
  });

  testWidgets('새 방을 만드는 동안 이름 줄의 「+」는 돌고 눌리지 않는다', (tester) async {
    addTearDown(() => newRoomBusy.value = const {});
    await pumpHub(tester);
    newRoomBusy.value = {''};
    await tester.pump();
    expect(tester.widget<IconButton>(find.byKey(const Key('hub-menu-newRoom'))).onPressed, isNull);
    expect(find.byTooltip('새 방을 만드는 중'), findsOneWidget);
    newRoomBusy.value = const {};
    await tester.pump();
    expect(find.byTooltip('새 방'), findsOneWidget);
  });

  testWidgets('찾기 단추는 찾기 판을 열고, 세션 이름으로 그 칸을 찾는다', (tester) async {
    await pumpHub(tester);
    await tester.tap(find.byKey(const Key('hub-menu-find')));
    await flush(tester);
    expect(find.byKey(const Key('palette')), findsOneWidget);
    expect(find.text('알림'), findsWidgets);
    await tester.enterText(find.byKey(const Key('palette-query')), '화면');
    await flush(tester);
    final palette = find.byKey(const Key('palette'));
    expect(find.descendant(of: palette, matching: find.text('화면 구현')), findsOneWidget);
    expect(find.descendant(of: palette, matching: find.text('계획 검토')), findsNothing);
  });
}
