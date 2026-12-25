import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_walk.dart';

Pane _pane({String status = 'idle', List<String> background = const []}) =>
    Pane(id: '%1', name: '이토', slug: 'ito', title: '일', status: status, window: 0, cwd: '/', background: background);

Future<void> _show(WidgetTester tester, Pane pane, {bool unseen = false, String? current}) async {
  final server = Server(Uri.parse('http://127.0.0.1:1/'), client: MockClient((_) async => http.Response('', 404)));
  await tester.pumpWidget(
    MaterialApp(
      home: Center(
        child: SizedBox(
          width: 180,
          height: 52,
          child: UnseenDone(
            panes: {if (unseen) pane.viewKey},
            child: HubCell(server: server, pane: pane, onOpen: (_) {}, current: current),
          ),
        ),
      ),
    ),
  );
  await tester.pump(const Duration(milliseconds: 300));
}

void main() {
  PaneSignal? edge(WidgetTester tester) => tester.widget<SignalFrame>(find.byType(SignalFrame)).signal;

  testWidgets('하는 중인 칸은 걷고, 쉬는 칸은 얼굴로 선다', (tester) async {
    await _show(tester, _pane(status: 'working'));
    expect(find.byType(StudentWalk), findsOneWidget);
    await _show(tester, _pane());
    expect(find.byType(StudentWalk), findsNothing);
  });

  testWidgets('뒤에서 도는 칸은 점선이고, 못 본 끝남에도 점선이 남는다', (tester) async {
    await _show(tester, _pane(background: const ['배포 감시']));
    expect(edge(tester), PaneSignal.behind);
    await _show(tester, _pane(background: const ['배포 감시']), unseen: true);
    expect(edge(tester), PaneSignal.behind);
    expect(find.text('완료'), findsOneWidget);
    await _show(tester, _pane(), unseen: true);
    expect(edge(tester), isNull);
  });

  testWidgets('보는 칸의 점선은 보는 테두리와 겹치지 않는다', (tester) async {
    final pane = _pane(background: const ['배포 감시']);
    await _show(tester, pane, current: pane.viewKey);
    expect(tester.widget<SignalFrame>(find.byType(SignalFrame)).inset, const EdgeInsets.all(3));
  });
}
