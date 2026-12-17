import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_bar.dart';
import 'package:kasaterm_mobile/screens/pane_actions.dart' show newRoomBusy;

import 'fixtures/hub_interactions.dart';

Future<void> flush(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<HubFixture> pumpHub(WidgetTester tester) async {
  final fixture = HubFixture();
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

  test('목록 아래 여백은 아래 줄을 비켜 선다', () {
    expect(hubListBottom(actionDock: false), Look.groupGap + Look.tap + Look.dockPad * 2 + Look.dockGap);
    expect(hubListBottom(actionDock: true), Look.groupGap + 160);
  });

  testWidgets('활동 단추는 답을 기다리는 칸이 있으면 점, 누르면 지도 대신 묶음 목록 — 다시 누르면 지도', (tester) async {
    await pumpHub(tester);
    expect(find.byKey(const Key('hub-search')), findsOneWidget);
    expect(find.byKey(const Key('hub-activity-dot')), findsOneWidget);
    final dock = tester.getRect(find.byKey(const Key('hub-activity')));
    expect(dock.width, greaterThanOrEqualTo(Look.tap));
    expect(dock.right, lessThanOrEqualTo(390 - Look.pagePad));

    await tester.tap(find.byKey(const Key('hub-activity')));
    await flush(tester);
    expect(find.byKey(const Key('activity-board')), findsOneWidget);
    expect(find.text('답을 기다리는 중'), findsOneWidget);
    expect(find.text('계획 검토'), findsOneWidget);
    // 쉬는 칸(화면 구현)은 활동에 없다.
    expect(find.text('화면 구현'), findsNothing);
    expect(find.byTooltip('지도로 돌아가기'), findsOneWidget);

    await tester.tap(find.byKey(const Key('hub-activity')));
    await flush(tester);
    expect(find.byKey(const Key('activity-board')), findsNothing);
    expect(find.text('화면 구현'), findsWidgets);
  });

  testWidgets('새 방을 만드는 동안 그 기기 머리의 「+」는 돌고 눌리지 않는다', (tester) async {
    addTearDown(() => newRoomBusy.value = const {});
    await pumpHub(tester);
    expect(find.byKey(const ValueKey('hub-add-busy')), findsNothing);
    newRoomBusy.value = {''};
    await tester.pump();
    final busy = find.byKey(const ValueKey('hub-add-busy'));
    expect(busy, findsOneWidget);
    expect(tester.widget<IconButton>(busy).onPressed, isNull);
    expect(find.byTooltip('새 방을 만드는 중'), findsOneWidget);
    newRoomBusy.value = const {};
    await tester.pump();
    expect(busy, findsNothing);
    expect(find.byTooltip('새 방'), findsOneWidget);
  });

  testWidgets('찾기 단추는 찾기 판을 열고, 세션 이름으로 그 칸을 찾는다', (tester) async {
    await pumpHub(tester);
    await tester.tap(find.byKey(const Key('hub-search')));
    await flush(tester);
    expect(find.byKey(const Key('palette')), findsOneWidget);
    expect(find.text('활동 보기'), findsWidgets);
    await tester.enterText(find.byKey(const Key('palette-query')), '화면');
    await flush(tester);
    final palette = find.byKey(const Key('palette'));
    expect(find.descendant(of: palette, matching: find.text('화면 구현')), findsOneWidget);
    expect(find.descendant(of: palette, matching: find.text('계획 검토')), findsNothing);
  });
}
