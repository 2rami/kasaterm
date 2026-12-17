import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/key_bar_prefs.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/conversation_view.dart' show PaneView;
import 'package:kasaterm_mobile/screens/controls.dart';
import 'package:kasaterm_mobile/screens/settings_terminal.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';

import 'mobile_terminal_qa_test.dart' show FixtureServer, FixtureSession, fixturePane, loadFonts;

const _before = [
  TermKey.esc,
  TermKey.tab,
  TermKey.ctrl,
  TermKey.interrupt,
  TermKey.left,
  TermKey.down,
  TermKey.up,
  TermKey.right,
  TermKey.backspace,
  TermKey.newline,
  TermKey.enter,
];

/// 키 줄 칩 차례 — 화면 왼쪽부터.
List<String> chipNames(WidgetTester tester) {
  final chips = find.byType(KeyChip).evaluate().map((e) => e.widget as KeyChip).toList();
  final placed = [
    for (final (i, e) in find.byType(KeyChip).evaluate().indexed)
      (tester.getTopLeft(find.byWidget(e.widget)).dx, chips[i].semanticLabel ?? chips[i].label ?? ''),
  ]..sort((a, b) => a.$1.compareTo(b.$1));
  return [for (final p in placed) p.$2];
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadFonts);
  tearDown(() => keyBarLayout.value = KeyBarLayout.standard);

  group('KeyBarLayout', () {
    test('기본은 ⌘ 뒤에 편집 전 키 줄 그대로, 더한 키는 숨김', () {
      final s = KeyBarLayout.standard;
      expect(s.shown, [TermKey.palette, ..._before]);
      expect(s.hidden, containsAll([TermKey.backTab, TermKey.home, TermKey.end, TermKey.pageUp, TermKey.pageDown, TermKey.delete]));
      expect(s.order.toSet().length, TermKey.values.length);
      expect(s.isStandard, isTrue);
    });

    test('옮기기는 ReorderableListView 번호 그대로 — 아래로 옮기면 빼기 전 자리', () {
      final s = KeyBarLayout.standard;
      final down = s.moved(1, 4); // esc 를 ctrl 뒤로
      expect(down.order.take(4), [TermKey.palette, TermKey.tab, TermKey.ctrl, TermKey.esc]);
      final up = s.moved(3, 0); // ctrl 을 맨 앞으로
      expect(up.order.take(3), [TermKey.ctrl, TermKey.palette, TermKey.esc]);
      expect(s.moved(2, 3), s);
      expect(s.moved(2, 2), s);
      expect(down.isStandard, isFalse);
    });

    test('숨기기·보이기', () {
      final s = KeyBarLayout.standard.toggled(TermKey.esc).toggled(TermKey.home);
      expect(s.shown.contains(TermKey.esc), isFalse);
      expect(s.shown.last, TermKey.home);
      expect(s.toggled(TermKey.esc).toggled(TermKey.home), KeyBarLayout.standard);
    });

    test('저장본 왕복, 망가진 저장본은 기본', () {
      final s = KeyBarLayout.standard.moved(10, 1).toggled(TermKey.tab).toggled(TermKey.pageUp);
      expect(KeyBarLayout.decode(s.encode()), s);
      expect(KeyBarLayout.decode(null), KeyBarLayout.standard);
      expect(KeyBarLayout.decode('not json'), KeyBarLayout.standard);
      expect(KeyBarLayout.decode('[1,2]'), KeyBarLayout.standard);
    });

    test('저장 뒤에 생긴 키는 기본 차례의 앞 키 뒤에, 모르는 이름은 버린다', () {
      // ⌘·home 이 없던 판의 저장본 — 사람이 enter 를 맨 앞에 두고 tab 을 숨겼다.
      final saved = jsonEncode({
        'order': ['enter', 'esc', 'tab', 'ctrl', 'ctrl-c', 'left', 'down', 'up', 'right', 'backspace', 'newline', 'shift-tab', 'gone-key', 'end', 'page-up', 'page-down', 'delete'],
        'hidden': ['tab', 'shift-tab', 'end', 'page-up', 'page-down', 'delete', 'gone-key'],
      });
      final s = KeyBarLayout.decode(saved);
      expect(s.order.first, TermKey.palette);
      expect(s.order[1], TermKey.enter);
      expect(s.order.indexOf(TermKey.home), s.order.indexOf(TermKey.backTab) + 1);
      expect(s.hidden, contains(TermKey.home));
      expect(s.hidden, contains(TermKey.tab));
      expect(s.hidden.contains(TermKey.palette), isFalse);
      expect(s.order.toSet().length, TermKey.values.length);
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
    final esc = tester.getRect(find.text('esc'));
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
    final esc = tester.getRect(find.text('esc'));
    expect(field.top, greaterThanOrEqualTo(esc.bottom));
    expect(field.bottom, lessThanOrEqualTo(874 - 336));
  });

  testWidgets('키 줄은 설정을 따르고, 더한 키도 보낸다', (tester) async {
    final session = await pumpTerminal(tester, const Size(402, 874));
    expect(chipNames(tester).take(3), ['찾기 · ⌘', 'Esc', 'Tab']);
    keyBarLayout.set(KeyBarLayout.standard.toggled(TermKey.esc).toggled(TermKey.home).moved(11, 1).moved(13, 2));
    await tester.pump();
    final names = chipNames(tester);
    expect(names.contains('Esc'), isFalse);
    expect(names.take(4), ['찾기 · ⌘', '엔터', '줄 처음 · Home', 'Tab']);
    await tester.tap(find.text('home'));
    await tester.pump();
    expect(session.sent.last, '\x1b[H');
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

  testWidgets('설정: 스위치로 숨기고 손잡이로 옮기고 기본값으로 되돌린다', (tester) async {
    tester.view.physicalSize = const Size(402, 874);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(MaterialApp(theme: buildTheme(Brightness.dark), home: const TerminalSettingsScreen()));
    await tester.pumpAndSettle();
    final reset = find.byKey(const Key('key-bar-reset'));
    expect(keyBarLayout.value.isStandard, isTrue);

    await tester.tap(find.descendant(
      of: find.ancestor(of: find.text('Esc'), matching: find.byType(MergeSemantics)),
      matching: find.byType(Switch),
    ));
    await tester.pump();
    expect(keyBarLayout.value.hidden, contains(TermKey.esc));

    final handle = find.byTooltip('Tab 옮기기');
    final from = tester.getCenter(handle);
    final gesture = await tester.startGesture(from);
    await tester.pump();
    for (var i = 0; i < 14; i++) {
      await gesture.moveBy(const Offset(0, -10));
      await tester.pump(const Duration(milliseconds: 50));
    }
    await gesture.up();
    await tester.pumpAndSettle();
    expect(keyBarLayout.value.order.first, TermKey.tab);

    await tester.dragUntilVisible(reset, find.byType(CustomScrollView), const Offset(0, -300));
    await tester.pumpAndSettle();
    expect(tester.widget<ButtonStyleButton>(reset).onPressed, isNotNull);
    await tester.tap(reset);
    await tester.pump();
    expect(keyBarLayout.value, KeyBarLayout.standard);
  });
}
