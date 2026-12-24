import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/documents/documents_tab.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_bar.dart';
import 'package:kasaterm_mobile/screens/pad_split.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';
import 'package:kasaterm_mobile/server.dart';

import 'fixtures/hub_interactions.dart';

Future<void> flush(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

/// 실제 앱처럼 허브 껍데기 안에 허브를 띄운다.
Future<HubFixture> pumpTabs(WidgetTester tester, {Size size = const Size(390, 844), HubFixture? fixture}) async {
  final f = fixture ?? HubFixture();
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: buildTheme(Brightness.light),
      builder: (context, child) =>
          MediaQuery(data: MediaQuery.of(context).copyWith(disableAnimations: true), child: child!),
      home: MobileTabs(
        server: f.server,
        students: HubScreen(
          server: f.server,
          prefs: const HubPrefs(scope: 'fixture'),
          onChangeAddress: () async {},
        ),
      ),
    ),
  );
  await flush(tester);
  addTearDown(() async {
    await tester.pumpWidget(const SizedBox());
    f.server.close();
  });
  return f;
}

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  group('거르기 기기 목록', () {
    test('같은 기기는 하나로 합친다 — id 가 같거나, id 를 모르면 제 이름이 같다', () {
      final choices = deviceChoices([
        (key: '', name: '맥북', label: '맥북', id: 'mac'),
        (key: '맥북 사본', name: '맥북', label: '맥북 사본', id: 'mac'),
        (key: '미니', name: '미니', label: '미니', id: null),
        (key: '미니', name: '미니', label: '미니\u00a0', id: null),
      ]);
      expect(choices, [(key: '', label: '맥북'), (key: '미니', label: '미니')]);
    });

    test('다른 기기인데 이름이 같으면 기준 기기 · 제 이름 · id 앞 네 자로 가른다', () {
      final choices = deviceChoices([
        (key: '', name: '모묘모의 MacBook Pro', label: '모묘모의 MacBook Pro', id: '4ecd0ad5'),
        (key: 'nachoneko', name: 'nachoneko', label: 'nachoneko', id: '4af3d95d'),
        (key: '개인맥북', name: '모묘모의 MacBook\u00a0Pro', label: '개인맥북', id: '6596dfc8'),
        (key: '모묘모의 MacBook Pro', name: '모묘모의 MacBook Pro', label: '모묘모의 MacBook Pro', id: '1234abcd'),
      ]);
      expect(choices.map((c) => c.label), [
        '모묘모의 MacBook Pro · 기준 기기',
        'nachoneko',
        '모묘모의 MacBook\u00a0Pro · 개인맥북',
        '모묘모의 MacBook Pro · 1234',
      ]);
      expect(choices.map((c) => c.key), ['', 'nachoneko', '개인맥북', '모묘모의 MacBook Pro']);
    });
  });

  testWidgets('탭 막대는 화면 맨 아래 — 방 · 활동 · 문서 · 설정이 같은 폭으로, 이름을 달고 선다', (tester) async {
    await pumpTabs(tester);
    final bar = tester.getRect(find.byKey(const Key('hub-bar')));
    expect(find.byType(NavigationBar), findsNothing);
    expect(bar.bottom, 844 - Look.dockGap);
    expect(bar.left, Look.pagePad);
    expect(bar.right, 390 - Look.pagePad);
    var left = bar.left;
    for (final (key, label) in [('rooms', '방'), ('activity', '활동'), ('docs', '문서'), ('settings', '설정')]) {
      final tab = find.byKey(Key('hub-$key'));
      final r = tester.getRect(tab);
      expect(r.left, greaterThanOrEqualTo(left), reason: label);
      expect(r.height, greaterThanOrEqualTo(Look.tap));
      expect(r.width, greaterThanOrEqualTo(Look.tap));
      expect(find.descendant(of: tab, matching: find.text(label)), findsOneWidget);
      left = r.right;
    }
  });

  testWidgets('탭은 화면을 그 자리에서 바꾸고, 뒤로 가면 방으로 온다', (tester) async {
    await pumpTabs(tester);
    final rooms = find.byKey(const Key('hub-filter'));
    expect(rooms, findsOneWidget);
    await tester.tap(find.byKey(const Key('hub-settings')));
    await flush(tester);
    expect(find.byKey(const Key('settings-general')), findsOneWidget);
    expect(rooms, findsNothing);
    expect(find.byKey(const Key('hub-bar')), findsOneWidget, reason: '탭을 옮겨도 막대는 남는다');
    await tester.tap(find.byKey(const Key('hub-docs')));
    await flush(tester);
    expect(find.widgetWithText(AppBar, '문서'), findsOneWidget);
    expect(find.byKey(const Key('settings-general')), findsNothing);

    await tester.binding.handlePopRoute();
    await flush(tester);
    expect(rooms, findsOneWidget);
    expect(find.widgetWithText(AppBar, '문서'), findsNothing);
  });

  testWidgets('활동의 알약은 명사와 수, 누르면 그 묶음', (tester) async {
    await pumpTabs(tester);
    expect(find.byKey(const Key('hub-tally-waiting')), findsNothing, reason: '방 화면에서는 방 줄의 수가 말한다');
    await tester.tap(find.byKey(const Key('hub-activity')));
    await flush(tester);
    final chip = find.byKey(const Key('hub-tally-waiting'));
    expect(find.descendant(of: chip, matching: find.text('확인 1')), findsOneWidget);
    expect(tester.getRect(chip).height, greaterThanOrEqualTo(Look.tap));
    await tester.tap(chip);
    await flush(tester);
    expect(find.byKey(const Key('activity-waiting')), findsOneWidget);
  });

  testWidgets('기기 탭은 고른 기기의 방만 펴고, 활동은 모든 기기를 본다', (tester) async {
    final f = HubFixture();
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    await pumpTabs(tester, fixture: f);
    final tabs = find.byKey(const Key('hub-devices'));
    final title = find.byKey(const Key('hub-filter'));
    final row = find.byKey(ValueKey('tile-${f.pane(1).machine}-${f.pane(1).id}'));
    expect(find.descendant(of: title, matching: find.text('검증 기기')), findsOneWidget);
    expect(row, findsOneWidget);
    for (final name in ['검증 기기', '검증 맥']) {
      final tab = find.descendant(of: tabs, matching: find.text(name));
      expect(tester.getSize(find.ancestor(of: tab, matching: find.byType(GestureDetector)).first).height, greaterThanOrEqualTo(Look.tap));
    }

    await tester.tap(find.descendant(of: tabs, matching: find.text('검증 맥')));
    await flush(tester);
    expect(find.descendant(of: title, matching: find.text('검증 맥')), findsOneWidget);
    expect(row, findsNothing, reason: '다른 기기 방은 그 탭에');
    expect((await const HubPrefs(scope: 'fixture').load()).machine, '검증 맥');

    await tester.tap(find.byKey(const Key('hub-activity')));
    await flush(tester);
    expect(tabs, findsNothing);
    expect(find.byKey(const Key('activity-waiting')), findsOneWidget);
  });

  testWidgets('아이패드에서 기기를 고르면 오른쪽 판도 그 기기로 가고, 돌아오면 보던 칸이다', (tester) async {
    // 칸을 열면 소켓을 건다 — 시험용 응답은 소켓을 못 받아 던지므로 진짜 길로 두고 닿지 않게 한다.
    final overrides = HttpOverrides.current;
    HttpOverrides.global = null;
    addTearDown(() => HttpOverrides.global = overrides);
    final f = HubFixture();
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    tester.view.physicalSize = const Size(1194, 834);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await const HubPrefs(scope: 'fixture').save(const HubView(shape: HubShape.list));
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(Brightness.dark),
      home: PadSplit(
        list: HubScreen(server: f.server, prefs: const HubPrefs(scope: 'fixture'), onChangeAddress: () async {}),
      ),
    ));
    await flush(tester);
    Pane? shown() => tester.widgetList<TerminalScreen>(find.byType(TerminalScreen)).map((t) => t.pane).firstOrNull;
    Future<void> pick(String name) async {
      await tester.tap(find.descendant(of: find.byKey(const Key('hub-devices')), matching: find.text(name)));
      await flush(tester);
    }

    expect(shown(), isNull);
    await tester.tap(find.byKey(ValueKey('tile-${f.pane(1).machine}-${f.pane(1).id}')));
    await flush(tester);
    expect(shown()?.id, f.pane(1).id);
    final home = shown()!.machine;
    await pick('검증 맥');
    expect(shown()?.machine, isNot(home), reason: '처음 가는 기기는 펴 둔 방의 첫 칸');
    await pick('검증 기기');
    expect((shown()?.id, shown()?.machine), (f.pane(1).id, home), reason: '돌아오면 마지막으로 보던 칸');
    await tester.pumpWidget(const SizedBox());
    // 소켓이 붙기를 기다리던 시한까지 보낸다.
    await tester.pump(const Duration(seconds: 16));
  });

  testWidgets('기기가 하나면 탭이 없다', (tester) async {
    await pumpTabs(tester);
    expect(find.byKey(const Key('hub-devices')), findsNothing);
    expect(find.byTooltip('새 방'), findsOneWidget);
  });

  testWidgets('아이패드에선 설정이 허브를 뒤에 둔 채 가운데 뜨고, 바깥이나 닫기로 걷힌다', (tester) async {
    for (final size in const [Size(1194, 834), Size(834, 1194), Size(744, 1133)]) {
      await pumpTabs(tester, size: size);
      await tester.tap(find.byKey(const Key('hub-settings')));
      await flush(tester);
      final window = find.byKey(const Key('settings-close'));
      expect(window, findsOneWidget, reason: '$size');
      expect(find.byKey(const Key('hub-filter')), findsOneWidget, reason: '허브는 뒤에 그대로');
      expect(find.byKey(const Key('app-release')), findsOneWidget, reason: '두 칸 — 처음은 앱 일반');
      expect(find.byTooltip('뒤로'), findsNothing);

      await tester.tap(find.byKey(const Key('settings-look')));
      await flush(tester);
      expect(find.byKey(const Key('phone-brightness')), findsOneWidget);
      expect(find.byKey(const Key('appearance-preview')), findsNothing, reason: '뒤 화면이 곧 미리보기다');

      await tester.tap(window);
      await flush(tester);
      expect(find.byKey(const Key('settings-look')), findsNothing);
      await tester.tap(find.byKey(const Key('hub-settings')));
      await flush(tester);
      await tester.tapAt(const Offset(4, 400));
      await flush(tester);
      expect(window, findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('목록 끝까지 올리면 마지막 줄이 아래 줄 위에 선다', (tester) async {
    final f = HubFixture();
    for (var i = 0; i < 14; i++) {
      f.rows.add({
        'id': '%${10 + i}',
        'surface_key': 'row-$i',
        'name': '줄$i',
        'session': '줄 $i',
        'harness': 'claude',
        'status': 'idle',
        'window': 0,
        'cwd': '/fixture',
      });
    }
    await const HubPrefs(scope: 'fixture').save(const HubView(shape: HubShape.list));
    await pumpTabs(tester, fixture: f);
    final scroll = tester.state<ScrollableState>(find.byType(Scrollable).first).position;
    scroll.jumpTo(scroll.maxScrollExtent);
    await flush(tester);
    final last = tester.getRect(find.text('줄 13'));
    expect(last.bottom, lessThanOrEqualTo(tester.getRect(find.byKey(const Key('hub-bar'))).top));
  });

  testWidgets('가로 화면에서도 막대는 화면 안에 서고 보기 메뉴가 화면을 넘지 않는다', (tester) async {
    await pumpTabs(tester, size: const Size(844, 390));
    final bar = tester.getRect(find.byKey(const Key('hub-bar')));
    expect(bar.bottom, lessThanOrEqualTo(390));
    expect(bar.width, lessThanOrEqualTo(Look.tabBarMax));
    await tester.tap(find.byKey(const Key('hub-filter')));
    await flush(tester);
    expect(tester.getRect(find.text('PC 기능')).bottom, lessThanOrEqualTo(390));
  });

  testWidgets('칸을 끌거나 고르는 동안은 동작 판이 줄 자리를 쓰고, 끝나면 줄이 돌아온다', (tester) async {
    final f = await pumpTabs(tester);
    final gesture = await tester.startGesture(
      tester.getCenter(find.byKey(ValueKey('hub-drag-${f.pane(1).viewKey}')).first),
    );
    await tester.pump(const Duration(milliseconds: 600));
    await gesture.moveBy(const Offset(0, 40));
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byKey(const Key('hub-bar')), findsNothing);
    await gesture.moveTo(tester.getCenter(find.byKey(const ValueKey('hub-drop-select'))));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await flush(tester);
    expect(find.text('1개 선택'), findsOneWidget);
    expect(find.byKey(const Key('hub-bar')), findsNothing);
    await tester.tap(find.byTooltip('선택 끝내기'));
    await flush(tester);
    expect(find.byKey(const Key('hub-bar')), findsOneWidget);
    expect(f.commands, isEmpty);
  });

  testWidgets('목록과 배치도는 함께 서지 않고 스위치에서 고른다', (tester) async {
    await pumpTabs(tester);
    final listRows = find.byKey(ValueKey('tile-${HubFixture().pane(1).machine}-${HubFixture().pane(1).id}'));
    expect(listRows, findsOneWidget, reason: '처음은 목록');
    await tester.tap(find.byKey(const Key('hub-shape-map')));
    await flush(tester);
    expect(listRows, findsNothing, reason: '배치도일 땐 목록 줄이 없다');
  });
}
