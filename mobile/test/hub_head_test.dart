import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/device_wash.dart';
import 'package:kasaterm_mobile/documents/documents_tab.dart';
import 'package:kasaterm_mobile/hub_menu.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/machine_look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_head.dart';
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

  Finder menu(String name) => find.byKey(Key('hub-menu-$name'));
  final name = find.byKey(const Key('hub-device-name'));

  testWidgets('이름 줄에 찾기 · 알림 · 설정 · 새 방이 차례로 서고 아래 막대는 없다', (tester) async {
    await pumpTabs(tester);
    var left = tester.getRect(name).right;
    for (final item in ['find', 'bell', 'settings', 'newRoom']) {
      final r = tester.getRect(menu(item));
      expect(r.left, greaterThanOrEqualTo(left), reason: item);
      expect(r.height, greaterThanOrEqualTo(Look.tap));
      left = r.right;
    }
    expect(left, lessThanOrEqualTo(390));
    expect(menu('docs'), findsNothing);
    expect(find.byKey(const Key('hub-bar')), findsNothing);
  });

  testWidgets('좁으면 뒤의 메뉴부터 빠지고 이름은 남는다', (tester) async {
    await const HubPrefs(scope: 'fixture').save(HubView(menu: const HubMenu().show(HubMenuItem.docs, true).show(HubMenuItem.tools, true).show(HubMenuItem.order, true)));
    await pumpTabs(tester, size: const Size(320, 640));
    expect(menu('find'), findsOneWidget);
    expect(menu('order'), findsNothing);
    expect(tester.getSize(name).width, greaterThan(40));
    expect(tester.takeException(), isNull);
  });

  testWidgets('설정은 밀어 열고 뒤로 오면 방이다', (tester) async {
    await pumpTabs(tester);
    await tester.tap(menu('settings'));
    await flush(tester);
    expect(find.byKey(const Key('settings-general')), findsOneWidget);
    await tester.binding.handlePopRoute();
    await flush(tester);
    expect(find.byKey(const Key('settings-general')), findsNothing);
    expect(name, findsOneWidget);
  });

  testWidgets('기기가 둘 이상이면 한 줄로 서고, 설정 「방 화면」에서 메뉴를 켜고 이름 뒤로 접으면 바로 바뀌고 저장된다', (tester) async {
    final f = HubFixture();
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    await pumpTabs(tester, fixture: f);
    expect(find.byKey(const Key('hub-devices')), findsOneWidget);
    await tester.tap(menu('settings'));
    await flush(tester);
    await tester.tap(find.byKey(const Key('settings-hub')));
    await flush(tester);
    await tester.tap(find.descendant(of: find.byKey(const Key('hub-device-row')), matching: find.text('이름')));
    await flush(tester);
    await tester.tap(find.descendant(of: find.byKey(const ValueKey('hub-menu-row-docs')), matching: find.byType(Switch)));
    await flush(tester);
    for (var i = 0; i < 2; i++) {
      await tester.binding.handlePopRoute();
      await flush(tester);
    }
    expect(find.byKey(const Key('hub-devices')), findsNothing);
    expect(menu('docs'), findsOneWidget);
    final saved = await const HubPrefs(scope: 'fixture').load();
    expect((saved.deviceRow, saved.fold, saved.menu.shown.last), (false, false, HubMenuItem.docs));
  });

  testWidgets('이름을 누르면 기기 목록이 열리고, 고른 기기의 방만 선다', (tester) async {
    final f = HubFixture();
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    await const HubPrefs(scope: 'fixture').save(const HubView(deviceRow: false));
    await pumpTabs(tester, fixture: f);
    final cell = find.byKey(ValueKey('hub-drag-${f.pane(1).viewKey}'));
    expect(find.descendant(of: name, matching: find.text('검증 기기')), findsOneWidget);
    expect(cell, findsOneWidget);
    await tester.tap(name);
    await flush(tester);
    final list = tester.getRect(find.byKey(const Key('hub-device-list')));
    expect(list.left, greaterThan(0));
    expect(list.right, lessThan(390));
    await tester.tap(find.byKey(const ValueKey('hub-device-검증 맥')));
    await flush(tester);
    expect(find.byKey(const Key('hub-device-list')), findsNothing);
    expect(find.descendant(of: name, matching: find.text('검증 맥')), findsOneWidget);
    expect(cell, findsNothing, reason: '다른 기기 방은 그 기기에');
    expect(find.byKey(const Key('hub-device-calls')), findsOneWidget, reason: '두고 온 기기가 부른다');
    expect((await const HubPrefs(scope: 'fixture').load()).machine, '검증 맥');
  });

  testWidgets('보는 기기의 색이 바탕에 번지고, 아이패드의 오른쪽 판은 옅게 따라온다', (tester) async {
    addTearDown(() => machineLooks.value = const MachineLooks());
    final f = HubFixture()
      ..appearance = {
        'device_colors': [
          {'label': '검증 기기', 'local': true, 'hex': '#ff7fb2'},
          {'label': '검증 맥', 'local': false, 'hex': '#34d0b6'},
        ],
      };
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    Color ground() => Theme.of(tester.element(name)).scaffoldBackgroundColor;
    final plain = buildTheme(Brightness.light).scaffoldBackgroundColor;
    await pumpTabs(tester, fixture: f);
    final here = ground();
    expect(here, isNot(plain));
    await tester.tap(find.descendant(of: find.byKey(const Key('hub-devices')), matching: find.text('검증 맥')));
    await flush(tester);
    expect(ground(), isNot(anyOf(plain, here)), reason: '기기마다 다른 색이다');

    tester.view.physicalSize = const Size(1194, 834);
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(Brightness.light),
      home: PadSplit(list: HubScreen(server: f.server, prefs: const HubPrefs(scope: 'fixture'), onChangeAddress: () async {})),
    ));
    await flush(tester);
    await flush(tester);
    expect(ground(), washGround(plain, const Color(0xff34d0b6), Brightness.light), reason: '두 번 물들지 않는다');
    expect(Theme.of(tester.element(find.text('왼쪽에서 칸을 고르면 여기 열려요'))).scaffoldBackgroundColor,
        washGround(plain, const Color(0xff34d0b6), Brightness.light, of: WashOf.pane));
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
    await const HubPrefs(scope: 'fixture').save(const HubView(deviceRow: true));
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
    await tester.tap(find.byKey(ValueKey('hub-drag-${f.pane(1).viewKey}')));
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

  testWidgets('기기가 하나면 고를 것이 보이지 않는다', (tester) async {
    await const HubPrefs(scope: 'fixture').save(const HubView(deviceRow: true));
    await pumpTabs(tester);
    await tester.tap(name);
    await flush(tester);
    expect(find.byKey(const Key('hub-device-list')), findsNothing);
    expect(find.descendant(of: name, matching: find.byType(Icon)), findsNothing);
    expect(find.byKey(const Key('hub-devices')), findsNothing);
    expect(find.byTooltip('새 방'), findsOneWidget);
  });

  testWidgets('아이패드에선 설정이 허브를 뒤에 둔 채 가운데 뜨고, 바깥이나 닫기로 걷힌다', (tester) async {
    for (final size in const [Size(1194, 834), Size(834, 1194), Size(744, 1133)]) {
      await pumpTabs(tester, size: size);
      await tester.tap(menu('settings'));
      await flush(tester);
      final window = find.byKey(const Key('settings-close'));
      expect(window, findsOneWidget, reason: '$size');
      expect(name, findsOneWidget, reason: '허브는 뒤에 그대로');
      expect(find.byKey(const Key('app-release')), findsOneWidget, reason: '두 칸 — 처음은 앱 일반');
      expect(find.byTooltip('뒤로'), findsNothing);

      await tester.tap(find.byKey(const Key('settings-look')));
      await flush(tester);
      expect(find.byKey(const Key('phone-brightness')), findsOneWidget);
      expect(find.byKey(const Key('appearance-preview')), findsNothing, reason: '뒤 화면이 곧 미리보기다');

      await tester.tap(window);
      await flush(tester);
      expect(find.byKey(const Key('settings-look')), findsNothing);
      await tester.tap(menu('settings'));
      await flush(tester);
      await tester.tapAt(const Offset(4, 400));
      await flush(tester);
      expect(window, findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('목록 끝까지 올리면 마지막 칸이 화면 안에 선다', (tester) async {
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
    await pumpTabs(tester, fixture: f);
    final scroll = tester.state<ScrollableState>(find.byType(Scrollable).first).position;
    scroll.jumpTo(scroll.maxScrollExtent);
    await flush(tester);
    final last = tester.getRect(find.text('줄 13'));
    expect(last.bottom, lessThanOrEqualTo(844));
  });

  testWidgets('가로 화면에서도 기기 목록이 화면을 넘지 않는다', (tester) async {
    final f = HubFixture();
    for (var i = 0; i < 9; i++) {
      f.machines.add({'label': '맥 $i', 'route': '~m$i', 'online': true, 'panes': []});
    }
    await const HubPrefs(scope: 'fixture').save(const HubView(deviceRow: false));
    await pumpTabs(tester, size: const Size(844, 390), fixture: f);
    await tester.tap(name);
    await flush(tester);
    expect(tester.getRect(find.byKey(const Key('hub-device-list'))).bottom, lessThanOrEqualTo(390));
  });

  testWidgets('칸을 끌거나 고르는 동안은 동작 판이 뜨고, 끝나면 걷힌다', (tester) async {
    final f = await pumpTabs(tester);
    final gesture = await tester.startGesture(
      tester.getCenter(find.byKey(ValueKey('hub-drag-${f.pane(1).viewKey}')).first),
    );
    await tester.pump(const Duration(milliseconds: 600));
    await gesture.moveBy(const Offset(0, 40));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.moveTo(tester.getCenter(find.byKey(const ValueKey('hub-drop-select'))));
    await tester.pump(const Duration(milliseconds: 100));
    await gesture.up();
    await flush(tester);
    expect(find.text('1개 선택'), findsOneWidget);
    await tester.tap(find.byTooltip('선택 끝내기'));
    await flush(tester);
    expect(find.text('1개 선택'), findsNothing);
    expect(f.commands, isEmpty);
  });
}
