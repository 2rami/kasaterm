import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/room_faces.dart';
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_devices.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/screens/pad_split.dart';
import 'package:kasaterm_mobile/server.dart';

import 'fixtures/hub_interactions.dart';

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  /// 다른 기기의 칸을 알림으로 연다.
  Future<Pane> arrive(WidgetTester tester, Size size) async {
    final f = HubFixture()..machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final nav = GlobalKey<NavigatorState>();
    await tester.pumpWidget(
      MaterialApp(
        navigatorKey: nav,
        theme: buildTheme(Brightness.light),
        builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(disableAnimations: true), child: child!),
        home: PadSplit(list: HubScreen(server: f.server, prefs: const HubPrefs(scope: 'fixture'), onChangeAddress: () async {})),
      ),
    );
    Future<void> settle() async {
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    await settle();
    expect(tester.widget<HubDeviceTabs>(find.byType(HubDeviceTabs)).shown, isNot('검증 맥'));
    final pane = Pane.fromJson(f.rows[0], machine: '~remote');
    RoomHost.current!.arrived(pane);
    PadSplit.openOrPush(nav.currentState!, pane.viewKey, (_) => const Material(child: Text('연 칸')));
    await settle();
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox());
      f.server.close();
    });
    return pane;
  }

  testWidgets('태블릿에서 알림을 누르면 목록 옆에 열리고, 목록도 그 기기와 칸을 가리킨다', (tester) async {
    final pane = await arrive(tester, const Size(1376, 1032));
    expect(find.text('연 칸'), findsOneWidget);
    expect(tester.getTopLeft(find.text('연 칸')).dx, greaterThanOrEqualTo(340));
    expect(tester.widget<HubDeviceTabs>(find.byType(HubDeviceTabs)).shown, '검증 맥');
    final cells = tester.widgetList<HubCell>(find.byType(HubCell));
    expect(cells.where((c) => c.current == c.pane?.viewKey).map((c) => c.pane!.viewKey), [pane.viewKey]);
  });

  testWidgets('폰에서는 화면을 다 쓴다', (tester) async {
    await arrive(tester, const Size(390, 844));
    expect(find.text('연 칸'), findsOneWidget);
    expect(find.byType(HubDeviceTabs), findsNothing);
  });
}
