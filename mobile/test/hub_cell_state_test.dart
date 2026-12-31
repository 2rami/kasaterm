import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_walk.dart';

Pane _pane({String status = 'idle', List<String> background = const [], String? kind, String? asks, int? waited}) => Pane(
  id: '%1', name: '이토', slug: 'ito', title: '일', status: status, window: 0, cwd: '/',
  background: background, kind: kind, waitingFor: asks, waitingSecs: waited,
);

Future<void> _show(WidgetTester tester, Pane pane, {bool unseen = false, String? current, double width = 180}) async {
  final server = Server(Uri.parse('http://127.0.0.1:1/'), client: MockClient((_) async => http.Response('', 404)));
  await tester.pumpWidget(
    MaterialApp(
      home: Center(
        child: SizedBox(
          width: width,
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

/// 칸 바깥을 두르는 판과 테두리.
Iterable<BoxDecoration> _boxes(WidgetTester tester) => tester
    .widgetList<DecoratedBox>(
      find.ancestor(of: find.byType(SignalFrame), matching: find.descendant(of: find.byType(HubCell), matching: find.byType(DecoratedBox))),
    )
    .map((box) => box.decoration)
    .whereType<BoxDecoration>();

void main() {
  List<PaneSignal?> frames(WidgetTester tester) => [for (final f in tester.widgetList<SignalFrame>(find.byType(SignalFrame))) f.signal];

  testWidgets('하는 중인 칸은 걷고, 쉬는 칸은 얼굴로 선다', (tester) async {
    await _show(tester, _pane(status: 'working'));
    expect(find.byType(StudentWalk), findsOneWidget);
    await _show(tester, _pane());
    expect(find.byType(StudentWalk), findsNothing);
  });

  testWidgets('뒤에서 도는 칸은 점선이고, 못 본 끝남에도 점선이 남는다', (tester) async {
    await _show(tester, _pane(background: const ['배포 감시']));
    expect(frames(tester), [PaneSignal.behind]);
    await _show(tester, _pane(background: const ['배포 감시']), unseen: true);
    expect(frames(tester), [PaneSignal.done, PaneSignal.behind]);
    expect(find.text('완료'), findsOneWidget);
    await _show(tester, _pane(), unseen: true);
    expect(frames(tester), [PaneSignal.done]);
  });

  testWidgets('판은 보는 칸에만 서고, 부르는 칸은 제 색으로 찬다', (tester) async {
    bool plated() => _boxes(tester).any((box) => box.color != null);
    await _show(tester, _pane());
    expect(plated(), isFalse, reason: '쉬는 칸');
    final pane = _pane(status: 'working');
    await _show(tester, pane);
    expect(plated(), isFalse, reason: '하는 중인 칸은 걷는 캐릭터와 비가 말한다');
    await _show(tester, pane, current: pane.viewKey);
    expect(plated(), isTrue);
    expect(glowAt(PaneSignal.done, 1), closeTo(0.42, 0.001));
    expect(glowAt(PaneSignal.behind, 1), 0);
  });

  testWidgets('조용한 칸은 옅은 테두리를, 보는 칸은 굵은 테두리를 두르고, 점선 칸에는 겹쳐 긋지 않는다', (tester) async {
    double edge() => _boxes(tester).map((box) => box.border?.top.width ?? 0).reduce((a, b) => a > b ? a : b);
    await _show(tester, _pane());
    expect(edge(), 1);
    final pane = _pane();
    await _show(tester, pane, current: pane.viewKey);
    expect(edge(), 2);
    await _show(tester, _pane(background: const ['배포 감시']));
    expect(edge(), 0);
  });

  testWidgets('묻는 칸은 무엇을 묻는지와 기다린 시간을 말한다', (tester) async {
    await _show(tester, _pane(status: 'waiting', kind: 'question', asks: '\n테스트도 같이 고칠까요?\n1. 응', waited: 260), width: 320);
    expect(find.text('테스트도 같이 고칠까요?'), findsOneWidget);
    expect(find.text('4분'), findsOneWidget);
    await _show(tester, _pane(status: 'waiting', kind: 'permission'), width: 320);
    expect(find.text('승인 대기'), findsOneWidget);
    expect(find.text('확인'), findsOneWidget, reason: '시간을 안 주는 이전 버전 기기');
  });

  testWidgets('보는 칸의 점선은 보는 테두리와 겹치지 않는다', (tester) async {
    final pane = _pane(background: const ['배포 감시']);
    await _show(tester, pane, current: pane.viewKey);
    expect(tester.widget<SignalFrame>(find.byType(SignalFrame)).inset, const EdgeInsets.all(3));
  });
}
