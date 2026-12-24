import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/key_bar_prefs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/conversation_view.dart' show PaneView;
import 'package:kasaterm_mobile/screens/controls.dart';
import 'package:kasaterm_mobile/screens/settings_terminal.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';

import 'mobile_terminal_qa_test.dart' show FixtureServer, FixtureSession, fixturePane, loadFonts;

const _usual = [
  TermKey.esc,
  TermKey.tab,
  TermKey.ctrl,
  TermKey.interrupt,
  TermKey.background,
  TermKey.left,
  TermKey.down,
  TermKey.up,
  TermKey.right,
  TermKey.backspace,
  TermKey.newline,
  TermKey.enter,
];

/// 키 줄 차례 — 화면 왼쪽부터 읽어 주는 이름으로.
List<String> chipNames(WidgetTester tester) {
  final placed = [
    for (final e in find.byType(KeyPadButton).evaluate())
      (tester.getTopLeft(find.byWidget(e.widget)).dx, (e.widget as KeyPadButton).name),
  ]..sort((a, b) => a.$1.compareTo(b.$1));
  return [for (final p in placed) p.$2];
}

Finder keyButton(TermKey key) => find.byWidgetPredicate((w) => w is KeyPadButton && w.termKey == key);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadFonts);
  tearDown(() => keyBarLayout.value = KeyBarLayout.standard);

  group('KeyBarLayout', () {
    test('기본은 ⌘ 뒤에 자주 쓰는 키, 나머지는 「더 넣을 키」', () {
      final s = KeyBarLayout.standard;
      expect(s.shown, [TermKey.palette, ..._usual]);
      expect(s.hidden, [TermKey.backTab, TermKey.home, TermKey.end, TermKey.pageUp, TermKey.pageDown, TermKey.delete]);
      expect(s.isStandard, isTrue);
    });

    test('옮기기는 뺀 줄 기준 자리로', () {
      final s = KeyBarLayout.standard;
      expect(s.moved(TermKey.esc, 3).shown.take(4), [TermKey.palette, TermKey.tab, TermKey.ctrl, TermKey.esc]);
      expect(s.moved(TermKey.ctrl, 0).shown.take(3), [TermKey.ctrl, TermKey.palette, TermKey.esc]);
      expect(s.moved(TermKey.esc, 1), s);
      expect(s.moved(TermKey.home, 0), s, reason: '키 줄에 없는 키는 못 옮긴다');
      expect(s.moved(TermKey.esc, 99).shown.last, TermKey.esc);
    });

    test('빼면 「더 넣을 키」로, 넣으면 키 줄 끝에', () {
      final s = KeyBarLayout.standard.removed(TermKey.esc).added(TermKey.home);
      expect(s.shown.contains(TermKey.esc), isFalse);
      expect(s.hidden.first, TermKey.esc, reason: '「더 넣을 키」는 기본 차례대로');
      expect(s.shown.last, TermKey.home);
      expect(s.added(TermKey.home), s);
      final back = s.removed(TermKey.home).added(TermKey.esc);
      expect(back.shown.last, TermKey.esc);
      expect(back.isStandard, isFalse);
    });

    test('알약 판은 고른 차례대로, 뜻 묶음이 바뀌는 자리에서만 끊는다', () {
      expect(keyPads(KeyBarLayout.standard.shown), [
        [TermKey.palette],
        [TermKey.esc, TermKey.tab, TermKey.ctrl, TermKey.interrupt, TermKey.background],
        [TermKey.left, TermKey.down, TermKey.up, TermKey.right],
        [TermKey.backspace, TermKey.newline, TermKey.enter],
      ]);
      final edited = KeyBarLayout.standard.moved(TermKey.enter, 0).added(TermKey.home).added(TermKey.end);
      final pads = keyPads(edited.shown);
      expect(pads.first, [TermKey.enter], reason: '맨 앞으로 옮긴 엔터는 혼자 판');
      expect(pads.sublist(pads.length - 2), [
        [TermKey.backspace, TermKey.newline],
        [TermKey.home, TermKey.end],
      ], reason: '끝에 붙인 home·end 는 화살표 판과 떨어져 저희끼리 판');
      expect(keyPads(const []), isEmpty);
    });

    test('키마다 그림이 있다', () {
      for (final key in TermKey.values) {
        expect(File(key.asset).existsSync(), isTrue, reason: key.asset);
      }
    });

    test('저장본 왕복, 망가진 저장본은 기본', () {
      final s = KeyBarLayout.standard.moved(TermKey.enter, 1).removed(TermKey.tab).added(TermKey.pageUp);
      expect(KeyBarLayout.decode(s.encode()), s);
      expect((jsonDecode(s.encode()) as Map)['order'], hasLength(TermKey.values.length), reason: '뺀 키도 적어 둔다');
      expect(KeyBarLayout.decode(null), KeyBarLayout.standard);
      expect(KeyBarLayout.decode('not json'), KeyBarLayout.standard);
      expect(KeyBarLayout.decode('[1,2]'), KeyBarLayout.standard);
    });

    test('저장 뒤에 생긴 키는 기본대로 끼우고, 모르는 이름은 버린다', () {
      // ⌘·home 이 없던 버전의 저장본 — 사람이 enter 를 맨 앞에 두고 tab 을 뺐다.
      final saved = jsonEncode({
        'order': ['enter', 'esc', 'tab', 'ctrl', 'ctrl-c', 'left', 'down', 'up', 'right', 'backspace', 'newline', 'shift-tab', 'gone-key', 'end', 'page-up', 'page-down', 'delete'],
        'hidden': ['tab', 'shift-tab', 'end', 'page-up', 'page-down', 'delete', 'gone-key'],
      });
      final s = KeyBarLayout.decode(saved);
      expect(s.shown.take(3), [TermKey.palette, TermKey.enter, TermKey.esc]);
      expect(s.hidden, contains(TermKey.home));
      expect(s.hidden, contains(TermKey.tab));
    });
  });

  group('눕힌 폰', () {
    test('한 줄 입력은 낮은 가로 화면만', () {
      expect(flatComposer(const Size(874, 402)), isTrue); // iPhone 17 Pro 가로
      expect(flatComposer(const Size(402, 874)), isFalse);
      expect(flatComposer(const Size(1194, 834)), isFalse); // 아이패드 가로
    });

    test('돌린 뒤 자판 높이 0 은 폰에서 입력칸이 초점일 때만 다시 받는다', () {
      expect(keyboardLostOnTurn(screen: const Size(874, 402), focused: true, inset: 0), isTrue);
      expect(keyboardLostOnTurn(screen: const Size(874, 402), focused: true, inset: 163), isFalse);
      expect(keyboardLostOnTurn(screen: const Size(874, 402), focused: false, inset: 0), isFalse);
      expect(keyboardLostOnTurn(screen: const Size(1194, 834), focused: true, inset: 0), isFalse);
    });
  });

  Future<FixtureSession> pumpTerminal(WidgetTester tester, Size size, {double keyboard = 0}) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetViewInsets);
    final server = FixtureServer();
    final pane = fixturePane('claude');
    final session = FixtureSession(server, pane);
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(Brightness.dark),
        home: TerminalScreen(server: server, pane: pane, session: session, initialView: PaneView.terminal),
      ),
    );
    await tester.pumpAndSettle();
    return session;
  }

  testWidgets('가로에 자판이 떠도 입력칸과 키 줄이 자판 바로 위 한 줄에 선다', (tester) async {
    await pumpTerminal(tester, const Size(874, 402), keyboard: 163);
    expect(tester.takeException(), isNull);
    final field = tester.getRect(find.byType(TextField));
    final esc = tester.getRect(keyButton(TermKey.esc));
    expect(field.bottom, lessThanOrEqualTo(402 - 163));
    expect(esc.bottom, lessThanOrEqualTo(402 - 163));
    expect(esc.left, greaterThan(field.right), reason: '키 줄은 입력칸 오른쪽');
    expect((esc.center.dy - field.center.dy).abs(), lessThan(4), reason: '같은 줄');
    // 머리는 앱바 한 줄로 접힌다 — 글 보이는 높이가 남는다.
    final canvas = tester.getRect(find.byType(SelectionArea).first);
    expect(canvas.height, greaterThan(100));
  });

  testWidgets('세로는 키 줄 아래 입력줄 그대로', (tester) async {
    await pumpTerminal(tester, const Size(402, 874), keyboard: 336);
    final field = tester.getRect(find.byType(TextField));
    final esc = tester.getRect(keyButton(TermKey.esc));
    expect(field.top, greaterThanOrEqualTo(esc.bottom));
    expect(field.bottom, lessThanOrEqualTo(874 - 336));
  });

  testWidgets('키 줄은 설정을 따르고, 더한 키도 보낸다', (tester) async {
    final session = await pumpTerminal(tester, const Size(402, 874));
    expect(chipNames(tester).take(3), ['찾기 · ⌘', 'Esc', 'Tab']);
    keyBarLayout.set(
      KeyBarLayout.standard.removed(TermKey.esc).added(TermKey.home).moved(TermKey.enter, 1).moved(TermKey.home, 2),
    );
    await tester.pump();
    final names = chipNames(tester);
    expect(names.contains('Esc'), isFalse);
    expect(names.take(4), ['찾기 · ⌘', '엔터', '줄 처음 · Home', 'Tab']);
    await tester.ensureVisible(keyButton(TermKey.home));
    await tester.tap(keyButton(TermKey.home));
    await tester.pump();
    expect(session.sent.last, '\x1b[H');
    await tester.ensureVisible(keyButton(TermKey.background));
    await tester.tap(keyButton(TermKey.background));
    await tester.pump();
    expect(session.sent.last, '\x02');
  });

  testWidgets('⌘ 는 찾기 판을 열고 이 칸 동작을 맨 앞에 싣는다', (tester) async {
    await pumpTerminal(tester, const Size(402, 874));
    await tester.tap(find.bySemanticsLabel('찾기 · ⌘'));
    await tester.pumpAndSettle();
    expect(find.text('이 칸'), findsOneWidget);
    expect(find.text('대화로 보기'), findsOneWidget);
    expect(find.text('키 줄 바꾸기'), findsOneWidget);
    await tester.tap(find.text('키 줄 바꾸기'));
    await tester.pumpAndSettle();
    expect(find.byType(TerminalSettingsScreen), findsOneWidget);
  });

  testWidgets('설정: 칩을 눌러 빼고 넣고, 꾹 끌어 옮기고, 기본값으로', (tester) async {
    tester.view.physicalSize = const Size(402, 874);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(Brightness.dark), home: const TerminalSettingsScreen()));
    await tester.pumpAndSettle();
    expect(find.byType(Switch), findsOneWidget, reason: '키마다 스위치를 달지 않는다 — 하나는 글자 크기 자동');
    final reset = find.byKey(const Key('key-bar-reset'));
    expect(tester.widget<ButtonStyleButton>(reset).onPressed, isNull);

    await tester.tap(keyButton(TermKey.esc));
    await tester.pump();
    expect(keyBarLayout.value.shown.contains(TermKey.esc), isFalse);
    expect(tester.getRect(keyButton(TermKey.esc)).top, greaterThan(tester.getRect(find.text('더 넣을 키')).top), reason: '아래로 빠진다');

    await tester.tap(keyButton(TermKey.home));
    await tester.pump();
    expect(keyBarLayout.value.shown.last, TermKey.home);

    // tab 을 꾹 눌러 ⌘ 칩의 앞 반쪽으로 끈다.
    final tab = tester.getCenter(keyButton(TermKey.tab));
    final palette = tester.getRect(keyButton(TermKey.palette));
    final gesture = await tester.startGesture(tab);
    await tester.pump(const Duration(milliseconds: 700));
    final to = Offset(palette.left + 4, palette.center.dy);
    for (var i = 1; i <= 10; i++) {
      await gesture.moveTo(Offset.lerp(tab, to, i / 10)!);
      await tester.pump(const Duration(milliseconds: 30));
    }
    expect(find.text('Tab'), findsOneWidget, reason: '끄는 동안 말풍선에 키 이름');
    await gesture.up();
    await tester.pumpAndSettle();
    expect(keyBarLayout.value.shown.first, TermKey.tab);

    await tester.tap(reset);
    await tester.pump();
    expect(keyBarLayout.value, KeyBarLayout.standard);
  });
}
