import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/cell_tabs.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/server.dart';

import 'view_swipe_test.dart' show SwipeServer;

Pane _pane(String id, String title, {String status = 'idle', String? kind}) =>
    Pane(id: id, name: '츠유', title: title, status: status, kind: kind, window: 0, cwd: '/', harness: 'claude');

void main() {
  late List<String> opened;

  Future<void> show(WidgetTester tester, List<Pane> tabs, {int active = 0, Size cell = const Size(300, 70)}) async {
    opened = [];
    await tester.pumpWidget(
      MaterialApp(
        home: Center(
          child: SizedBox.fromSize(
            size: cell,
            child: HubCell(server: SwipeServer(), pane: tabs.first, tabs: tabs, tabActive: active, onOpen: (p) => opened.add(p.id)),
          ),
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 400));
  }

  Finder tab(String title) => find.byWidgetPredicate((w) => w is Semantics && w.properties.label == '탭, $title');

  testWidgets('다른 탭을 누르면 그 탭이 보이고, 보고 있는 탭을 누르면 칸이 열린다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일')]);
    expect(find.text('앞 일'), findsOneWidget);
    expect(find.text('뒤 일'), findsNothing);

    await tester.tap(tab('뒤 일'));
    await tester.pumpAndSettle();
    expect(opened, isEmpty, reason: '넘기는 것은 보기만 바꾼다');
    expect(find.text('뒤 일'), findsOneWidget);

    await tester.tap(tab('뒤 일'));
    expect(opened, ['%2']);
  });

  testWidgets('부르는 뒤 탭이 먼저 선다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일', status: 'waiting', kind: 'question')]);
    expect(find.text('뒤 일'), findsOneWidget);
    expect(tester.widget<CellTabs>(find.byType(CellTabs)).at, 1);
  });

  testWidgets('탭이 많거나 칸이 작아도 넘치지 않고, 보는 탭은 늘 줄에 있다', (tester) async {
    final many = [for (var i = 1; i <= 9; i++) _pane('%$i', '일 $i')];
    await show(tester, many, active: 7, cell: const Size(120, 88));
    expect(tester.takeException(), isNull);
    expect(tab('일 8'), findsOneWidget);
    expect(tab('일 1'), findsNothing);
    await show(tester, many, cell: const Size(56, 88));
    expect(find.byType(CellTabs), findsNothing);
    await show(tester, many, cell: const Size(300, 40));
    expect(find.byType(CellTabs), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('탭이 하나면 탭 줄이 없다', (tester) async {
    await show(tester, [_pane('%1', '앞 일')]);
    expect(find.byType(CellTabs), findsNothing);
  });

  test('탭이 있는 방은 줄마다 탭 줄만큼 크다', () {
    PaneRect at(int x, int y, int w, int h, [List<String> tabs = const []]) => PaneRect(surface: '%1', x: x, y: y, w: w, h: h, tabs: tabs);
    expect(
      roomMapHeight([
            at(0, 0, 100, 100, ['%1', '%2']),
          ]) -
          roomMapHeight([at(0, 0, 100, 100)]),
      CellTabs.height,
    );
    final two = [
      at(0, 0, 100, 50, ['%1', '%2']),
      at(0, 50, 100, 50),
    ];
    expect(roomMapHeight(two) - roomMapHeight([at(0, 0, 100, 50), at(0, 50, 100, 50)]), 2 * CellTabs.height);
  });
}
