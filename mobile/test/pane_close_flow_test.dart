import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:kasaterm_mobile/hub_actions.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/pane_actions.dart';
import 'package:kasaterm_mobile/server.dart';

import 'fixtures/hub_interactions.dart';

/// 허브 고정물에 원본이 주는 「멈추는 줄」과 새 방을 더한다.
class CloseFixture extends HubFixture {
  List<Map<String, dynamic>>? reasons;
  bool oldSource = false;

  http.Response _json(Object value, [int status = 200]) => http.Response.bytes(
    utf8.encode(jsonEncode(value)),
    status,
    headers: {'content-type': 'application/json'},
  );

  @override
  Future<http.Response> answer(http.Request request) async {
    if (request.url.path.endsWith('cmd')) {
      final body = jsonDecode(request.body) as Map<String, dynamic>;
      final method = body['method'];
      if (method == 'surface.close_idle_checked' && oldSource) {
        commands.add({...body, 'path': request.url.path});
        return _json({
          'ok': false,
          'error': 'unknown method: surface.close_idle_checked',
        });
      }
      if (method == 'surface.close_idle_checked' && requireConfirmation) {
        commands.add({...body, 'path': request.url.path});
        return _json({
          'ok': true,
          'result': {'requires_confirmation': true, 'reasons': ?reasons},
        });
      }
      if (method == 'window.new') {
        commands.add({...body, 'path': request.url.path});
        rows.add({
          'id': '%9',
          'surface_key': 'new-key',
          'name': '',
          'status': 'idle',
          'window': 1,
          'cwd': '/fixture',
        });
        return _json({'ok': true, 'result': {}});
      }
    }
    return super.answer(request);
  }
}

Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

/// [run] 을 단추 하나에 걸어 띄운다 — 확인 창과 알림이 실제 Scaffold 위에 선다.
Future<void> pumpButton(
  WidgetTester tester,
  CloseFixture fixture,
  Future<void> Function(BuildContext) run,
) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: buildTheme(Brightness.light),
      home: Scaffold(
        body: Builder(
          builder: (context) => Center(
            child: TextButton(
              onPressed: () => run(context),
              child: const Text('go'),
            ),
          ),
        ),
      ),
    ),
  );
  addTearDown(() async {
    await tester.pumpWidget(const SizedBox());
    fixture.server.close();
  });
  await tester.tap(find.text('go'));
  await settle(tester);
}

Pane pane(
  String id, {
  String name = '',
  String status = 'idle',
  String? harness,
  int window = 0,
}) => Pane.fromJson({
  'id': id,
  'name': name,
  'status': status,
  if (status == 'waiting') 'kind': 'question',
  'harness': ?harness,
  'window': window,
  'cwd': '/w',
});

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  test('close rows fold past four and keep the person\'s turn first', () {
    final rows = paneCloseReasons([
      pane('%1', name: '셸 안 학생', harness: 'claude'),
      pane('%2'),
      pane('%3', name: '하는 중', harness: 'claude', status: 'working'),
      pane('%4', name: '질문', harness: 'claude', status: 'waiting'),
    ]);
    expect(
      [for (final r in rows) r.state],
      [CloseState.waiting, CloseState.working, CloseState.running],
      reason:
          'a bare shell on the phone cannot tell what it runs, so it adds no row',
    );
    final four = [
      for (var i = 0; i < 4; i++) CloseReason('%$i', '$i', CloseState.running),
    ];
    expect(visibleCloseReasons(four).$2, 0);
    final six = [
      for (var i = 0; i < 6; i++) CloseReason('%$i', '$i', CloseState.running),
    ];
    final (shown, more) = visibleCloseReasons(six);
    expect((shown.length, more), (3, 3));
  });

  test('desktop rows keep its words and drop rows the phone cannot read', () {
    final row = CloseReason.fromJson({
      'surface_id': '%7',
      'name': 'vim',
      'state': 'unseen',
      'status': '아직 안 본 답이 있어요',
    })!;
    expect(
      (row.surface, row.state, row.words),
      ('%7', CloseState.unseen, '아직 안 본 답이 있어요'),
    );
    expect(CloseReason('%1', 'a', CloseState.waiting).words, '답을 기다리는 중');
    expect(
      CloseReason.fromJson({'surface_id': '%1', 'name': 'x', 'state': 'later'}),
      isNull,
    );
  });

  test('the close button names what actually closes', () {
    final a = pane('%1'), b = pane('%2'), c = pane('%3');
    final tabs = HubRoom(
      title: '탭 방',
      panes: [a, b],
      rects: const [
        PaneRect(surface: '%1', x: 0, y: 0, w: 100, h: 100, tabs: ['%1', '%2']),
      ],
    );
    final lone = HubRoom(
      title: '혼자',
      panes: [c],
      rects: const [PaneRect(surface: '%3', x: 0, y: 0, w: 100, h: 100)],
    );
    final split = HubRoom(
      title: '둘',
      panes: [a, c],
      rects: const [
        PaneRect(surface: '%1', x: 0, y: 0, w: 50, h: 100),
        PaneRect(surface: '%3', x: 50, y: 0, w: 50, h: 100),
      ],
    );
    expect(paneCloseScope(b, [tabs, lone]), CloseScope.tab);
    expect(paneCloseScope(c, [tabs, lone]), CloseScope.room);
    expect(
      paneCloseScope(c, [lone]),
      CloseScope.pane,
      reason: 'the last room stays',
    );
    expect(paneCloseScope(c, [split, tabs]), CloseScope.pane);
    expect(CloseScope.values.map((s) => s.label), ['탭 닫기', '칸 닫기', '방 닫기']);
    for (final s in CloseScope.values) {
      expect(
        s.question.contains('('),
        isFalse,
        reason: 'no bracketed particles',
      );
    }
  });

  test('a source without the idle check is asked instead of closed', () async {
    final fixture = CloseFixture()..oldSource = true;
    final actions = HubActions(fixture.server);
    final targets = await actions.prepare([fixture.pane(1)]);
    final result = await actions.close(targets, idleOnly: true, kind: 'tab');
    expect(result.needsConfirmation, isTrue);
    expect(fixture.rows, hasLength(2));
    fixture.server.close();
  });

  testWidgets('an idle shell closes without asking and undo brings it back', (
    tester,
  ) async {
    final fixture = CloseFixture();
    final target = fixture.pane(1);
    var closed = false;
    await pumpButton(tester, fixture, (context) async {
      closed = await closePaneFlow(
        context,
        server: fixture.server,
        pane: target,
      );
    });
    expect(find.byType(AlertDialog), findsNothing);
    expect(closed, isTrue);
    expect(fixture.commands.single['method'], 'surface.close_idle_checked');
    expect(fixture.commands.single['params']['kind'], 'tab');
    expect(find.text('닫았어요'), findsOneWidget);
    await tester.tap(find.text('되돌리기'));
    await settle(tester);
    expect(fixture.commands.last['method'], 'surface.reopen_checked');
    expect(fixture.rows.map((r) => r['id']), contains('%2'));
  });

  testWidgets('the undo toast leaves on its own after a few seconds', (
    tester,
  ) async {
    final fixture = CloseFixture();
    await pumpButton(tester, fixture, (context) async {
      await closePaneFlow(
        context,
        server: fixture.server,
        pane: fixture.pane(1),
      );
    });
    expect(find.text('되돌리기'), findsOneWidget);
    await tester.pump(Look.actionToast);
    await settle(tester);
    expect(find.text('되돌리기'), findsNothing);
  });

  testWidgets(
    'busy work is listed person-first and a row opens instead of closing',
    (tester) async {
      final fixture = CloseFixture()
        ..requireConfirmation = true
        ..reasons = [
          {
            'surface_id': '%1',
            'name': '알파',
            'state': 'waiting',
            'status': '답을 기다리는 중',
          },
        ];
      Pane? opened;
      await pumpButton(tester, fixture, (context) async {
        await closePaneFlow(
          context,
          server: fixture.server,
          pane: fixture.pane(0),
          onOpen: (p) => opened = p,
        );
      });
      expect(find.text('이 칸을 닫을까요?'), findsOneWidget);
      expect(find.text('답을 기다리는 중'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, '칸 닫기'), findsOneWidget);
      expect(find.textContaining('(를)'), findsNothing);
      await tester.tap(find.text('알파'));
      await settle(tester);
      expect(opened?.id, '%1');
      expect(fixture.commands.map((c) => c['method']), [
        'surface.close_idle_checked',
      ]);
      expect(fixture.rows, hasLength(2));
    },
  );

  testWidgets('confirming a busy pane closes it with a receipt', (
    tester,
  ) async {
    final fixture = CloseFixture()..requireConfirmation = true;
    await pumpButton(tester, fixture, (context) async {
      await closePaneFlow(
        context,
        server: fixture.server,
        pane: fixture.pane(0),
      );
    });
    expect(
      find.text('알파'),
      findsOneWidget,
      reason: 'an old source sends no rows, the phone fills in',
    );
    await tester.tap(find.widgetWithText(FilledButton, '칸 닫기'));
    await settle(tester);
    expect(fixture.commands.last['method'], 'surface.close_checked');
    expect(fixture.commands.last['params']['kind'], 'tab');
    expect(find.text('되돌리기'), findsOneWidget);
  });

  testWidgets('closing a room sends the whole room and its window', (
    tester,
  ) async {
    final fixture = CloseFixture()..requireConfirmation = true;
    final room = HubRoom(
      title: '검증 방',
      panes: [fixture.pane(0), fixture.pane(1)],
    );
    await pumpButton(tester, fixture, (context) async {
      await closePaneFlow(context, server: fixture.server, room: room);
    });
    expect(find.text('이 방을 닫을까요?'), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, '방 닫기'));
    await settle(tester);
    final sent = fixture.commands.last;
    expect(sent['method'], 'surface.close_checked');
    expect(sent['params']['kind'], 'room');
    expect(sent['params']['window'], 0);
    expect((sent['params']['addresses'] as List).length, 2);
  });

  testWidgets(
    'new room shows progress, ignores a second press and offers to open it',
    (tester) async {
      final fixture = CloseFixture();
      Pane? opened;
      late BuildContext ctx;
      await pumpButton(tester, fixture, (context) async {
        ctx = context;
      });
      final first = newRoom(
        ctx,
        server: fixture.server,
        machine: '~fixture',
        onChanged: () async {},
        deviceName: 'KASA',
        onOpen: (p) => opened = p,
      );
      await tester.pump();
      expect(find.text('KASA에 새 방을 만드는 중'), findsOneWidget);
      expect(newRoomBusy.value, contains('~fixture'));
      await newRoom(
        ctx,
        server: fixture.server,
        machine: '~fixture',
        onChanged: () async {},
      );
      await tester.pump(const Duration(seconds: 1));
      await first;
      await settle(tester);
      expect(
        fixture.commands.where((c) => c['method'] == 'window.new'),
        hasLength(1),
      );
      expect(newRoomBusy.value, isEmpty);
      expect(find.text('KASA에 새 방'), findsOneWidget);
      await tester.tap(find.text('열기'));
      expect(opened?.id, '%9');
    },
  );
}
