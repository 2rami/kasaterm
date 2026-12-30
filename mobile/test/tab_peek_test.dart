import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_art.dart';
import 'package:kasaterm_mobile/tab_peek.dart';

import 'view_swipe_test.dart' show SwipeServer;

Pane _pane(String id, String title, {String status = 'idle', String? kind}) =>
    Pane(id: id, name: '츠유', title: title, status: status, kind: kind, window: 0, cwd: '/', harness: 'claude');

void main() {
  late List<String> opened;

  Future<void> show(WidgetTester tester, List<Pane> tabs, {int active = 0, double width = 300, bool still = false}) async {
    opened = [];
    await tester.pumpWidget(
      MaterialApp(
        home: MediaQuery(
          data: MediaQueryData(disableAnimations: still),
          child: Center(
            child: SizedBox(
              width: width,
              height: 52,
              child: HubCell(server: SwipeServer(), pane: tabs.first, tabs: tabs, tabActive: active, onOpen: (p) => opened.add(p.id)),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
  }

  Finder peek() => find.byType(TabPeek);
  double faceTop(WidgetTester tester) => tester.getTopLeft(find.descendant(of: peek(), matching: find.byType(StudentFace))).dy;

  testWidgets('다음 탭이 내다보고, 누르면 넘어가며, 칸을 누르면 보던 탭이 열린다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일')]);
    expect(find.text('앞 일'), findsOneWidget);
    expect(tester.widget<TabPeek>(peek()).pane.id, '%2');

    await tester.tap(peek());
    await tester.pumpAndSettle();
    expect(opened, isEmpty, reason: '넘기는 것은 보기만 바꾼다');
    expect(find.text('뒤 일'), findsOneWidget);
    expect(tester.widget<TabPeek>(peek()).pane.id, '%1');

    await tester.tap(find.text('뒤 일'));
    expect(opened, ['%2']);
  });

  testWidgets('맥 독처럼 낮게 한 번, 높이 두 번 튀고 바닥에서 쉰다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일')]);
    final floor = faceTop(tester);
    final up = <double>[];
    for (var i = 0; i < 480; i++) {
      await tester.pump(const Duration(milliseconds: 16));
      up.add(floor - faceTop(tester));
    }
    final tops = [
      for (var i = 1; i < up.length - 1; i++)
        if (up[i] > 3 && up[i] >= up[i - 1] && up[i] > up[i + 1]) up[i],
    ];
    expect(tops.take(4).map((h) => (h / 24 * 10).round()), [4, 10, 10, 3]);
    expect(up.last, 0, reason: '쉴 때는 바닥에 머리끝만 남는다');
  });

  testWidgets('부르는 뒤 탭이 먼저 서고, 동작 줄이기면 나온 채 멈춘다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일', status: 'waiting', kind: 'question')], still: true);
    expect(find.text('뒤 일'), findsOneWidget);
    final out = faceTop(tester);
    await tester.pump(const Duration(seconds: 6));
    expect(faceTop(tester), out);
    expect(tester.hasRunningAnimations, isFalse);
  });

  testWidgets('글이 쌓여 서는 칸은 이름이 먼저라 튈 자리를 비우지 않는다', (tester) async {
    expect(TabPeek.nookOf(300), greaterThan(0));
    expect(TabPeek.nookOf(183), 0);
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일')], width: 130);
    expect(tester.takeException(), isNull);
    expect(peek(), findsOneWidget);
  });

  testWidgets('탭이 하나면 내다보는 얼굴이 없다', (tester) async {
    await show(tester, [_pane('%1', '앞 일')]);
    expect(peek(), findsNothing);
  });
}
