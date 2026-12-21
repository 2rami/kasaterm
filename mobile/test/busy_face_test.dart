import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/hub_activity.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/activity_list.dart';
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
  testWidgets('뒤에서 도는 점은 얼굴 오른쪽 아래 — 지름 6 강조색, 둘레 1.5 바탕색 테', (tester) async {
    const ground = Color(0xff123456);
    Widget face(bool on) => MaterialApp(
      theme: buildTheme(Brightness.light),
      home: Center(
        child: BehindDot(
          on: on,
          ground: ground,
          child: const SizedBox(key: Key('face'), width: 32, height: 32),
        ),
      ),
    );
    await tester.pumpWidget(face(false));
    expect(find.byKey(const Key('behind-dot')), findsNothing);

    await tester.pumpWidget(face(true));
    final dot = find.byKey(const Key('behind-dot'));
    final box = tester.getRect(dot);
    final faceBox = tester.getRect(find.byKey(const Key('face')));
    expect(box.size, const Size.square(Look.behindDot + Look.behindRim * 2));
    expect(box.bottomRight, faceBox.bottomRight);
    final rim = tester.widget<Container>(dot).decoration! as BoxDecoration;
    expect(rim.color, ground);
    final inner = tester.widget<Container>(
      find.descendant(of: dot, matching: find.byType(Container)).last,
    );
    expect(inner.constraints?.maxWidth, Look.behindDot);
    final theme = Theme.of(tester.element(dot));
    expect((inner.decoration! as BoxDecoration).color, theme.colorScheme.primary);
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
