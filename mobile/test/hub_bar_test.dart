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

  group('거르기 판 자리', () {
    const screen = Size(390, 844);
    const pill = Rect.fromLTRB(250, 728, 318, 780);

    test('오른쪽 끝을 알약에 맞추고 바닥을 줄 위 틈에 둔다', () {
      final at = hubMenuOrigin(screen: screen, safe: EdgeInsets.zero, anchor: pill, menu: const Size(220, 400));
      expect(at, Offset(pill.right - 220, pill.top - Look.dockGap - 400));
    });

    test('넓은 판은 안쪽 여백까지 밀고, 높으면 위 안전 영역 아래에서 멈춘다', () {
      const safe = EdgeInsets.only(top: 59, left: 0);
      final at = hubMenuOrigin(screen: screen, safe: safe, anchor: pill, menu: const Size(340, 900));
      expect(at.dx, Look.pagePad);
      expect(at.dy, 59 + Look.dockGap);
      expect(hubMenuMaxHeight(safe: safe, anchor: pill), pill.top - Look.dockGap - 59 - Look.dockGap);
    });
  });

  testWidgets('아래 줄은 화면 맨 아래 — 설정 · 찾기·거르기·모양 알약 · 문서·활동, 탭 띠는 없고 단추는 모두 누름 44', (tester) async {
    await pumpTabs(tester);
    final bar = tester.getRect(find.byKey(const Key('hub-bar')));
    expect(find.byType(NavigationBar), findsNothing);
    expect(bar.bottom, 844 - Look.dockGap);
    expect(bar.left, Look.pagePad);
    expect(bar.right, 390 - Look.pagePad);
    final settings = tester.getRect(find.byKey(const Key('hub-settings')));
    final search = tester.getRect(find.byKey(const Key('hub-search')));
    final filter = tester.getRect(find.byKey(const Key('hub-filter')));
    final shape = tester.getRect(find.byKey(const Key('hub-shape')));
    final docs = tester.getRect(find.byKey(const Key('hub-docs')));
    final activity = tester.getRect(find.byKey(const Key('hub-activity')));
    for (final r in [settings, search, filter, shape, docs, activity]) {
      expect(r.size, const Size.square(Look.tap));
    }
    expect(settings.left, lessThan(search.left));
    expect(search.right, lessThanOrEqualTo(filter.left));
    expect(filter.right, lessThanOrEqualTo(shape.left));
    expect(shape.right, lessThan(docs.left));
    expect(docs.right, lessThanOrEqualTo(activity.left));
    expect(
      find.descendant(of: find.byType(AppBar), matching: find.byType(IconButton)),
      findsOneWidget,
      reason: '앱바엔 쌍둥이와 쪽지 종만',
    );
    expect(find.byKey(const Key('hub-filter-dot')), findsNothing);
  });

  testWidgets('거르기는 줄 위로 펴고, 기기를 고르면 거르기 쪽에 강조색 점', (tester) async {
    final f = HubFixture();
    f.machines.add({'label': '검증 맥', 'route': '~remote', 'online': true, 'panes': []});
    await pumpTabs(tester, fixture: f);
    final bar = tester.getRect(find.byKey(const Key('hub-bar')));
    await tester.tap(find.byKey(const Key('hub-filter')));
    await flush(tester);
    final menu = tester.getRect(find.byKey(const Key('hub-filter-menu')));
    expect(menu.bottom, lessThanOrEqualTo(bar.top - Look.dockGap));
    expect(menu.right, lessThanOrEqualTo(390 - Look.pagePad));
    expect(find.text('목록 순서'), findsOneWidget);
    await tester.tap(find.widgetWithText(CheckedPopupMenuItem<VoidCallback>, '검증 맥'));
    await flush(tester);
    expect(find.byKey(const Key('hub-filter-menu')), findsNothing);
    expect(find.byKey(const Key('hub-filter-dot')), findsOneWidget);
    expect(find.byTooltip('보기 · 검증 맥'), findsOneWidget);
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

  testWidgets('가로 화면에서도 줄은 화면 안에 서고 거르기 판은 줄을 덮지 않는다', (tester) async {
    await pumpTabs(tester, size: const Size(844, 390));
    final bar = tester.getRect(find.byKey(const Key('hub-bar')));
    expect(bar.bottom, lessThanOrEqualTo(390));
    await tester.tap(find.byKey(const Key('hub-filter')));
    await flush(tester);
    final menu = tester.getRect(find.byKey(const Key('hub-filter-menu')));
    expect(menu.top, greaterThanOrEqualTo(0));
    expect(menu.bottom, lessThanOrEqualTo(bar.top - Look.dockGap));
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

  testWidgets('목록과 배치도는 함께 서지 않고 아래 줄 단추로 오간다', (tester) async {
    await pumpTabs(tester);
    expect(find.byKey(const Key('hub-shape')), findsOneWidget);
    expect(find.byTooltip('배치도로 보기'), findsOneWidget);
    final listRows = find.byKey(ValueKey('tile-${HubFixture().pane(1).machine}-${HubFixture().pane(1).id}'));
    expect(listRows, findsOneWidget, reason: '처음은 목록');
    await tester.tap(find.byKey(const Key('hub-shape')));
    await flush(tester);
    expect(find.byTooltip('목록으로 보기'), findsOneWidget);
    expect(listRows, findsNothing, reason: '배치도일 땐 목록 줄이 없다');
  });
}
