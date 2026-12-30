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
  double faceLeft(WidgetTester tester) => tester.getTopLeft(find.descendant(of: peek(), matching: find.byType(StudentFace))).dx;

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

  testWidgets('살짝 나왔다 들어가고, 쑥 나왔다 숨는다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일')]);
    final hidden = faceLeft(tester);
    final seen = <double>[];
    for (var i = 0; i < 90; i++) {
      await tester.pump(const Duration(milliseconds: 100));
      seen.add(hidden - faceLeft(tester));
    }
    expect(seen.reduce((a, b) => a > b ? a : b), greaterThan(14), reason: '쑥 나온다');
    final first = seen.indexWhere((d) => d > 5);
    final full = seen.indexWhere((d) => d > 14);
    expect(seen.sublist(first, full).any((d) => d < 1), isTrue, reason: '나오려다 한 번 도로 들어간다');
    await tester.pumpAndSettle();
    expect((faceLeft(tester) - hidden).abs(), lessThan(0.5), reason: '숨으면 멈춰 장면을 부르지 않는다');
  });

  testWidgets('부르는 뒤 탭이 먼저 서고, 동작 줄이기면 나온 채 멈춘다', (tester) async {
    await show(tester, [_pane('%1', '앞 일'), _pane('%2', '뒤 일', status: 'waiting', kind: 'question')], still: true);
    expect(find.text('뒤 일'), findsOneWidget);
    final out = faceLeft(tester);
    await tester.pump(const Duration(seconds: 6));
    expect(faceLeft(tester), out);
    expect(tester.hasRunningAnimations, isFalse);
  });

  testWidgets('탭이 하나면 내다보는 얼굴이 없다', (tester) async {
    await show(tester, [_pane('%1', '앞 일')]);
    expect(peek(), findsNothing);
  });
}
