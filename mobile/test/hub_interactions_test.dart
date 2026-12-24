import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_actions.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_devices.dart';
import 'package:kasaterm_mobile/screens/hub_drag.dart';
import 'package:kasaterm_mobile/server.dart';

import 'fixtures/hub_interactions.dart';

Future<void> flush(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Finder tile(Pane pane) =>
    find.byKey(ValueKey('hub-drag-${pane.viewKey}')).first;

/// 닫기 확인 창의 닫기 단추 — 단추 이름(탭·칸·방 닫기)은 닫는 범위를 따른다.
final confirmClose = find.descendant(
  of: find.byType(AlertDialog),
  matching: find.byType(FilledButton),
);

/// 묻지 않고 닫는 길(`close_idle_checked`)이 아닌 진짜 닫기가 나갔나.
bool closeSent(HubFixture fixture) =>
    fixture.commands.any((c) => c['method'] == 'surface.close_checked');

Future<void> dragTo(WidgetTester tester, Pane pane, Finder target) async {
  final gesture = await tester.startGesture(tester.getCenter(tile(pane)));
  await tester.pump(const Duration(milliseconds: 600));
  await gesture.moveTo(tester.getCenter(target));
  await tester.pump(const Duration(milliseconds: 100));
  await gesture.up();
  await flush(tester);
}

Future<void> pumpHub(
  WidgetTester tester,
  HubFixture fixture, {
  double width = 390,
  double scale = 1,
}) async {
  tester.view.physicalSize = Size(width, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: buildTheme(Brightness.light),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(
          disableAnimations: true,
          textScaler: TextScaler.linear(scale),
        ),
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
}

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  test(
    'hidden state persists by source identity, independent of name and recycled pane ID',
    () async {
      final fixture = HubFixture();
      final pane = fixture.pane(0);
      final renamed = Pane.fromJson({
        ...fixture.rows.first,
        'name': '새 이름',
        'session': '새 제목',
      }, machine: '~fixture');
      final recycled = Pane.fromJson({
        ...fixture.rows.first,
        'surface_key': 'new-key',
      }, machine: '~fixture');
      final prefs = HubPrefs(scope: 'fixture');
      await prefs.save(HubView(hidden: {pane.viewKey, 'e:legacy'}));
      final loaded = await prefs.load();
      expect(loaded.hidden, {renamed.viewKey});
      expect(loaded.hidden.contains(recycled.viewKey), isFalse);
      expect((await const HubPrefs(scope: 'other').load()).hidden, isEmpty);
    },
  );

  test(
    'hiding an active tab reveals remaining tabs without changing desktop geometry',
    () {
      final a = Pane.fromJson({'id': '%1', 'surface_key': 'a'});
      final b = Pane.fromJson({'id': '%2', 'surface_key': 'b'});
      final room = HubRoom(
        title: '방',
        panes: [a, b],
        rects: const [
          PaneRect(
            surface: '%1',
            x: 0,
            y: 0,
            w: 100,
            h: 100,
            tabs: ['%1', '%2'],
            tabActive: 0,
          ),
        ],
      );
      final visible = room.visible({a.viewKey});
      expect(visible.panes.single.id, '%2');
      expect(visible.rects.single.surface, '%2');
      expect(visible.rects.single.tabs, ['%2']);
      expect(visible.rects.single.w, 100);
      expect(room.panes, hasLength(2));
    },
  );

  test('device and room order survive storage and always retain new entries', () async {
    final fixture = HubFixture();
    final prefs = HubPrefs(scope: 'fixture');
    final model = HubModel(fixture.server, prefs: prefs);
    addTearDown(() {
      model.dispose();
      fixture.server.close();
    });
    final rooms = HubModel.rooms(
      [Pane.fromJson({...fixture.rows[0], 'window': 0}), Pane.fromJson({...fixture.rows[1], 'window': 1})],
      ['같은 방', '같은 방'],
    );
    expect(rooms[0].layoutKey, isNot(rooms[1].layoutKey));
    final root = HubSection(machine: null, online: true, rooms: rooms);
    const remote = HubSection(machine: '검증 맥', route: 'id:remote', online: true, rooms: []);
    const added = HubSection(machine: '새 기기', route: 'id:new', online: true, rooms: []);
    model.sections = [root, remote, added];
    await model.orderDevices([remote.layoutKey, '사라진 기기', root.layoutKey]);
    await model.orderRooms(root.layoutKey, [rooms[1].layoutKey, rooms[0].layoutKey]);
    expect(model.openRoomsOf(root), [rooms[1].layoutKey], reason: '고른 적이 없으면 맨 앞 방');
    await model.openRoom(root, rooms[0]);
    await model.show(remote);
    model.view = await prefs.load();

    expect(model.orderedSections, [remote, root, added]);
    expect(model.shown, remote);
    expect(model.orderedRooms(root), rooms.reversed);
    expect(model.openRoomsOf(root), [rooms[1].layoutKey, rooms[0].layoutKey], reason: '먼저 편 방은 그대로, 나중에 연 방이 뒤');
    expect(model.openRoomsOf(remote), isEmpty);
    await model.openRoom(root, rooms[1], open: false);
    expect(model.openRoomsOf(root), [rooms[0].layoutKey]);
    await model.openRoom(root, rooms[0], open: false);
    expect(model.openRoomsOf(root), isEmpty, reason: '다 접어 둔 것도 기억한다');
    model.sections = [root, added];
    expect(model.shown, root, reason: '고른 기기가 사라지면 맨 앞 기기');
    model.sections = [root, remote, added];
    expect(model.shown, remote, reason: '다시 붙으면 돌아온다');
  });

  test('a device tab dropped in its own gaps stays put', () {
    expect(hubDeviceReorder(['a', 'b', 'c'], 'c', 0), ['c', 'a', 'b']);
    expect(hubDeviceReorder(['a', 'b', 'c'], 'a', 3), ['b', 'c', 'a']);
    expect(hubDeviceReorder(['a', 'b', 'c'], 'b', 1), isNull);
    expect(hubDeviceReorder(['a', 'b', 'c'], 'b', 2), isNull);
  });

  Future<HubFixture> twoDevices(WidgetTester tester) async {
    final fixture = HubFixture();
    fixture.machines.add({'label': '검증 맥', 'route': 'id:remote', 'online': true, 'panes': []});
    await const HubPrefs(scope: 'fixture').save(const HubView(shape: HubShape.list));
    await pumpHub(tester, fixture);
    return fixture;
  }

  Finder tab(String name) => find.descendant(of: find.byKey(const Key('hub-devices')), matching: find.text(name));

  testWidgets('long pressing a device tab drags it before another device', (tester) async {
    final fixture = await twoDevices(tester);
    expect(tester.getCenter(tab('검증 기기')).dx, lessThan(tester.getCenter(tab('검증 맥')).dx));

    final gesture = await tester.startGesture(tester.getCenter(tab('검증 맥')));
    await tester.pump(const Duration(milliseconds: 600));
    await gesture.moveBy(const Offset(-20, 0));
    await tester.pump();
    await gesture.moveTo(tester.getCenter(tab('검증 기기')) - const Offset(30, 0));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await flush(tester);

    expect(tester.getCenter(tab('검증 맥')).dx, lessThan(tester.getCenter(tab('검증 기기')).dx));
    expect((await const HubPrefs(scope: 'fixture').load()).deviceOrder, ['id:remote', '']);
    expect(fixture.commands, isEmpty);
  });

  testWidgets('dropping a device tab back in place keeps the order', (tester) async {
    await twoDevices(tester);
    final gesture = await tester.startGesture(tester.getCenter(tab('검증 맥')));
    await tester.pump(const Duration(milliseconds: 600));
    await gesture.moveBy(const Offset(25, 0));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await flush(tester);
    expect((await const HubPrefs(scope: 'fixture').load()).deviceOrder, isEmpty);
  });

  testWidgets('several rooms stay open, and rooms reorder while folded', (tester) async {
    final fixture = HubFixture();
    fixture.rows[1]['window'] = 1;
    for (final (i, window) in [0, 1].indexed) {
      fixture.rows.add({...fixture.rows[window], 'id': '%9$i', 'surface_key': 'extra-$i', 'window': window});
    }
    await const HubPrefs(scope: 'fixture').save(const HubView(shape: HubShape.list));
    await pumpHub(tester, fixture);

    expect(tile(fixture.pane(0)), findsOneWidget, reason: '맨 앞 방은 펴져 있다');
    expect(find.byKey(ValueKey('hub-drag-${fixture.pane(1).viewKey}')), findsNothing);
    await tester.tap(find.text('방 2'));
    await flush(tester);
    expect(tile(fixture.pane(0)), findsOneWidget, reason: '다른 방을 펴도 그대로');
    expect(tile(fixture.pane(1)), findsOneWidget);
    await tester.tap(find.text('검증 방'));
    await flush(tester);
    expect(find.byKey(ValueKey('hub-drag-${fixture.pane(0).viewKey}')), findsNothing);
    expect(tile(fixture.pane(1)), findsOneWidget);

    await tester.tap(find.byKey(const Key('hub-filter')));
    await flush(tester);
    await tester.tap(find.text('목록 순서'));
    await flush(tester);
    final handle = tester.getCenter(find.byTooltip('검증 방 순서 이동'));
    final gesture = await tester.startGesture(handle);
    await gesture.moveBy(const Offset(0, 26));
    await tester.pump();
    await gesture.moveBy(const Offset(0, 86));
    await tester.pump(const Duration(milliseconds: 200));
    await gesture.up();
    await flush(tester);
    final reorderList = find.byType(ReorderableListView);
    expect(
      tester.getTopLeft(find.descendant(of: reorderList, matching: find.text('방 2'))).dy,
      lessThan(tester.getTopLeft(find.descendant(of: reorderList, matching: find.text('검증 방'))).dy),
    );
    await tester.tapAt(const Offset(20, 100));
    await flush(tester);

    expect(tester.getTopLeft(find.text('방 2')).dy, lessThan(tester.getTopLeft(find.text('검증 방')).dy));
    expect(find.byKey(ValueKey('hub-drag-${fixture.pane(0).viewKey}')), findsNothing);
    await tester.tap(find.text('검증 방'));
    await flush(tester);
    expect(tile(fixture.pane(0)), findsOneWidget);
    expect(fixture.commands, isEmpty);
  });

  testWidgets('resting a dragged pane on a folded room opens it until the drag ends', (tester) async {
    final fixture = HubFixture();
    fixture.rows[1]['window'] = 1;
    fixture.rows.add({...fixture.rows[1], 'id': '%9', 'surface_key': 'extra', 'window': 1});
    await const HubPrefs(scope: 'fixture').save(const HubView(shape: HubShape.list));
    await pumpHub(tester, fixture);
    final inside = find.byKey(ValueKey('hub-drag-${fixture.pane(1).viewKey}'));
    expect(inside, findsNothing);

    final gesture = await tester.startGesture(tester.getCenter(tile(fixture.pane(0))));
    await tester.pump(const Duration(milliseconds: 600));
    await gesture.moveBy(const Offset(0, 10));
    await tester.pump();
    await gesture.moveTo(tester.getCenter(find.text('방 2')));
    await tester.pump(const Duration(milliseconds: 300));
    expect(inside, findsNothing);
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pump(const Duration(milliseconds: 300));
    expect(inside, findsOneWidget);
    await gesture.moveTo(const Offset(195, 60));
    await tester.pump();
    await gesture.up();
    await flush(tester);
    expect(inside, findsNothing, reason: '놓으면 도로 접힌다');
    expect(fixture.commands, isEmpty);
  });

  testWidgets('live hub app bar keeps only search and notes; settings sit in the tab bar', (tester) async {
    await pumpHub(tester, HubFixture());
    final bar = find.byType(AppBar);
    expect(find.descendant(of: bar, matching: find.byTooltip('캐릭터 쪽지')), findsOneWidget);
    expect(find.descendant(of: bar, matching: find.byTooltip('찾기')), findsOneWidget);
    expect(find.descendant(of: bar, matching: find.byType(IconButton)), findsNWidgets(2));
    expect(find.descendant(of: find.byKey(const Key('hub-bar')), matching: find.byKey(const Key('hub-settings'))), findsOneWidget);
    expect(find.byTooltip('저장한 대화'), findsNothing);
    expect(find.byTooltip('클립보드'), findsNothing);
    expect(find.byIcon(Icons.offline_pin_outlined), findsNothing);
    expect(find.byIcon(Icons.content_paste_outlined), findsNothing);
  });

  testWidgets('long press, hide drop and restore never close the PC pane', (
    tester,
  ) async {
    final fixture = HubFixture();
    final pane = fixture.pane(0);
    await pumpHub(tester, fixture);
    await dragTo(tester, pane, find.byKey(const ValueKey('hub-drop-hide')));
    expect(find.byKey(ValueKey('hub-drag-${pane.viewKey}')), findsNothing);
    expect(fixture.commands, isEmpty);
    await tester.tap(find.byKey(const Key('hub-hidden')));
    await flush(tester);
    await tester.tap(find.byKey(ValueKey('hub-restore-${pane.viewKey}')));
    await flush(tester);
    await tester.tapAt(const Offset(10, 100));
    await flush(tester);
    expect(tile(pane), findsOneWidget);
    expect(fixture.commands, isEmpty);
  });

  testWidgets(
    'Pinterest selection accepts multiple panes and hides them together',
    (tester) async {
      final fixture = HubFixture();
      final a = fixture.pane(0), b = fixture.pane(1);
      await pumpHub(tester, fixture);
      await dragTo(tester, a, find.byKey(const ValueKey('hub-drop-select')));
      await tester.tap(tile(b));
      await flush(tester);
      expect(find.text('2개 선택'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('hub-drop-hide')));
      await flush(tester);
      expect(find.byKey(ValueKey('hub-drag-${a.viewKey}')), findsNothing);
      expect(find.byKey(ValueKey('hub-drag-${b.viewKey}')), findsNothing);
      expect(fixture.commands, isEmpty);
    },
  );

  testWidgets('trashing every pane of a room asks to close the room', (
    tester,
  ) async {
    final fixture = HubFixture()..requireConfirmation = true;
    final a = fixture.pane(0), b = fixture.pane(1);
    await pumpHub(tester, fixture);
    await dragTo(tester, a, find.byKey(const ValueKey('hub-drop-select')));
    await tester.tap(tile(b));
    await flush(tester);
    await tester.tap(find.byKey(const ValueKey('hub-drop-trash')));
    await flush(tester);
    expect(find.text('이 방을 닫을까요?'), findsOneWidget);
    await tester.tap(confirmClose);
    await flush(tester);
    expect(closeSent(fixture), isTrue);
    expect(fixture.rows, isEmpty);
  });

  testWidgets('dragging to another pane moves beside the exact destination', (
    tester,
  ) async {
    final fixture = HubFixture();
    final a = fixture.pane(0), b = fixture.pane(1);
    await pumpHub(tester, fixture);
    final gesture = await tester.startGesture(tester.getCenter(tile(a)));
    await tester.pump(const Duration(milliseconds: 600));
    final destination = tester.getRect(
      find.byKey(ValueKey('hub-destination-${b.viewKey}')).first,
    );
    await gesture.moveTo(destination.centerRight - const Offset(4, 0));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await flush(tester);
    final command = fixture.commands.single;
    expect(command['method'], 'surface.move');
    expect(command['path'], '/relay/account/m/~fixture/cmd');
    expect(command['params'], {
      'surface_id': '%1',
      'target': '%2',
      'direction': 'right',
    });
  });

  testWidgets(
    'trash on one pane asks through the shared close flow and supports receipt-based undo',
    (tester) async {
      final fixture = HubFixture()..requireConfirmation = true;
      final pane = fixture.pane(0);
      await pumpHub(tester, fixture);
      await dragTo(tester, pane, find.byKey(const ValueKey('hub-drop-trash')));
      expect(fixture.commands.single['method'], 'surface.close_idle_checked');
      await tester.tap(confirmClose);
      await flush(tester);
      expect(fixture.commands.last['method'], 'surface.close_checked');
      expect(fixture.commands.last['params']['addresses'], [
        {
          'machine_id': 'fixture',
          'surface_id': '%1',
          'surface_key': 'alpha-key',
          'instance_id': 'fixture-instance',
          'session_id': 'alpha-key-session',
        },
      ]);
      await tester.tap(find.text('되돌리기'));
      await flush(tester);
      expect(fixture.commands.last['method'], 'surface.reopen_checked');
      expect(tile(pane), findsOneWidget);
    },
  );

  testWidgets('recycled identity rejects trash without sending a close', (
    tester,
  ) async {
    final fixture = HubFixture();
    final pane = fixture.pane(0);
    await pumpHub(tester, fixture);
    fixture.replacedKey = 'replacement';
    await dragTo(tester, pane, find.byKey(const ValueKey('hub-drop-trash')));
    expect(fixture.commands, isEmpty);
    expect(find.text('칸이 바뀌었어요. 새 목록에서 다시 골라 주세요.'), findsOneWidget);
  });

  test(
    'idle-only close requests confirmation instead of silently closing a running shell',
    () async {
      final fixture = HubFixture()..requireConfirmation = true;
      final actions = HubActions(fixture.server);
      final targets = await actions.prepare([fixture.pane(0)]);
      final result = await actions.close(targets, idleOnly: true);
      expect(result.needsConfirmation, isTrue);
      expect(fixture.rows, hasLength(2));
      expect(fixture.commands.single['method'], 'surface.close_idle_checked');
      fixture.server.close();
    },
  );

  test(
    'partial close retains undo receipts for panes that already closed',
    () async {
      final fixture = HubFixture()..partialClose = true;
      final actions = HubActions(fixture.server);
      final targets = await actions.prepare([fixture.pane(0), fixture.pane(1)]);
      try {
        await actions.close(targets, idleOnly: false);
        fail('partial close must report an error');
      } on HubCloseException catch (error) {
        expect(error.restores, hasLength(1));
        expect(fixture.rows, hasLength(1));
        await actions.restore(error.restores);
        expect(fixture.rows, hasLength(2));
      } finally {
        fixture.server.close();
      }
    },
  );

  testWidgets(
    'plan-mode waiting parent exposes live subagents and removes finished work',
    (tester) async {
      final fixture = HubFixture();
      final pane = fixture.pane(0);
      // 하위 작업 표와 줄은 배치도 쪽 표시다 — 목록에선 줄 안의 「하위 작업 N개」 글로만 보인다.
      await const HubPrefs(scope: 'fixture').save(const HubView(shape: HubShape.map));
      await pumpHub(tester, fixture);
      expect(
        find.byKey(ValueKey('subagent-badge-${pane.viewKey}')),
        findsOneWidget,
      );
      expect(find.byKey(ValueKey('subagents-${pane.viewKey}')), findsOneWidget);
      await tester.tap(find.byKey(ValueKey('subagents-${pane.viewKey}')));
      await flush(tester);
      expect(find.text('실행 중인 서브에이전트 2개'), findsOneWidget);
      expect(find.text('구조 검토'), findsOneWidget);
      fixture.rows.first['subagents'] = [];
      await tester.pump(const Duration(seconds: 6));
      await flush(tester);
      expect(find.text('실행 중인 하위 작업이 없어요.'), findsOneWidget);
      expect(
        find.byKey(ValueKey('subagent-badge-${pane.viewKey}')),
        findsNothing,
      );
    },
  );

  testWidgets('drag dock fits a narrow phone with large text', (tester) async {
    final fixture = HubFixture();
    final pane = fixture.pane(0);
    await pumpHub(tester, fixture, width: 320, scale: 2);
    await dragTo(tester, pane, find.byKey(const ValueKey('hub-drop-select')));
    expect(find.byType(HubActionDock), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('room hide and show-all stay local to the phone', (tester) async {
    final fixture = HubFixture();
    final alpha = fixture.pane(0);
    await pumpHub(tester, fixture);
    await tester.tap(find.byTooltip('방 메뉴').first);
    await flush(tester);
    await tester.tap(find.text('이 폰에서 방 숨기기'));
    await flush(tester);
    expect(find.byKey(ValueKey('hub-drag-${alpha.viewKey}')), findsNothing);
    expect(fixture.rows, hasLength(2));
    expect(fixture.commands, isEmpty);
    await tester.tap(find.byKey(const Key('hub-hidden')));
    await flush(tester);
    await tester.tap(find.text('전부 다시 보이기'));
    await flush(tester);
    await tester.tapAt(const Offset(10, 100));
    await flush(tester);
    expect(tile(alpha), findsOneWidget);
  });

  testWidgets('cancelling a trash confirmation leaves every pane running', (
    tester,
  ) async {
    final fixture = HubFixture()..requireConfirmation = true;
    final alpha = fixture.pane(0);
    await pumpHub(tester, fixture);
    await dragTo(tester, alpha, find.byKey(const ValueKey('hub-drop-trash')));
    await tester.tap(find.widgetWithText(TextButton, '취소'));
    await flush(tester);
    expect(closeSent(fixture), isFalse);
    expect(fixture.rows, hasLength(2));
    expect(tile(alpha), findsOneWidget);
  });

  testWidgets('an undo snackbar cannot intercept the next drag action', (
    tester,
  ) async {
    final fixture = HubFixture()..requireConfirmation = true;
    final alpha = fixture.pane(0);
    await pumpHub(tester, fixture);
    ScaffoldMessenger.of(tester.element(find.byType(HubScreen))).showSnackBar(
      const SnackBar(content: Text('이전 작업 안내'), duration: Duration(minutes: 1)),
    );
    await flush(tester);
    await dragTo(tester, alpha, find.byKey(const ValueKey('hub-drop-trash')));
    expect(confirmClose, findsOneWidget);
    expect(closeSent(fixture), isFalse);
  });
}
