import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/hub_activity.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/activity_list.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/status_style.dart';
import 'package:kasaterm_mobile/student_walk.dart';

Pane _pane(String id, String status, {String? kind}) => Pane(
  id: id,
  name: '스즈',
  title: '',
  status: status,
  window: 0,
  cwd: '/w',
  slug: 'suzu',
  kind: kind,
);

void main() {
  test('상태 테두리는 급한 쪽이 이기고, 하는 중은 테두리가 없다', () {
    Pane p({String status = 'idle', String? kind, String? error, List<String> background = const []}) => Pane(
      id: '%1', name: '스즈', title: '', status: status, window: 0, cwd: '/w', kind: kind, error: error,
      background: background,
    );
    expect(paneSignalOf(p(status: 'waiting', kind: 'permission'), unseen: true), PaneSignal.yours);
    expect(paneSignalOf(p(status: 'compacting'), unseen: true), PaneSignal.compacting);
    expect(paneSignalOf(p(status: 'working'), unseen: true, behindTab: true), isNull);
    expect(paneSignalOf(p(error: 'API Error'), unseen: true), PaneSignal.trouble);
    expect(paneSignalOf(p(background: ['감시']), unseen: true), PaneSignal.done);
    expect(paneSignalOf(p(background: ['감시'])), PaneSignal.behind);
    expect(paneSignalOf(p(), behindTab: true), PaneSignal.behind);
    expect(paneSignalOf(p()), isNull);
  });

  testWidgets('끝남은 강조색, 내 차례는 주황 — 숨은 움직임 줄이기에서 멈춘다', (tester) async {
    Widget frame(PaneSignal signal, {bool still = false}) => MaterialApp(
      theme: buildTheme(Brightness.light),
      home: MediaQuery(
        data: MediaQueryData(disableAnimations: still),
        child: Center(child: SignalFrame(signal: signal, radius: 8, child: const SizedBox(width: 60, height: 60))),
      ),
    );
    await tester.pumpWidget(frame(PaneSignal.done));
    final scheme = Theme.of(tester.element(find.byType(SignalFrame))).colorScheme;
    expect(PaneSignal.done.tone(scheme), scheme.primary);
    expect(PaneSignal.yours.tone(scheme), StatusStyle.attention);
    expect(PaneSignal.yours.period! < PaneSignal.done.period!, isTrue);
    expect(tester.hasRunningAnimations, isTrue);
    await tester.pumpWidget(frame(PaneSignal.done, still: true));
    // 테마가 갈리는 움직임이 끝난 뒤를 본다.
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    expect(tester.hasRunningAnimations, isFalse);
  });

  testWidgets('활동 목록의 일하는 줄은 테두리 없이 걷는 그림으로 선다', (tester) async {
    final server = Server(
      Uri.parse('http://127.0.0.1:1/'),
      client: MockClient((_) async => http.Response('', 404)),
    );
    addTearDown(server.close);
    const section = HubSection(machine: null, online: true, rooms: []);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(Brightness.light),
      home: Scaffold(
        body: ActivityBoard(
          server: server,
          groups: [
            ActivityGroup(ActivityState.waiting, [
              ActivityRow(pane: _pane('%1', 'waiting', kind: 'permission'), section: section, room: null,
                  state: ActivityState.waiting),
            ]),
            ActivityGroup(ActivityState.working, [
              ActivityRow(pane: _pane('%2', 'working'), section: section, room: null, state: ActivityState.working),
            ]),
          ],
          deviceName: (_) => '맥',
          onOpen: (_) {},
          onBack: () {},
        ),
      ),
    ));
    await tester.pump();
    final walk = find.byType(StudentWalk);
    expect(walk, findsOneWidget);
    final working = _pane('%2', 'working');
    expect(find.descendant(of: find.byKey(ValueKey('activity-${working.viewKey}')), matching: walk), findsOneWidget);
    expect(find.byKey(const Key('behind-dot')), findsNothing);
  });
}
