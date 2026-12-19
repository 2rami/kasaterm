import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/grid_select.dart';
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/screens/pane_info_sheet.dart';
import 'package:kasaterm_mobile/screens/shell_blocks_view.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

import 'mobile_terminal_qa_test.dart' show loadFonts;

const target = Pane(
  id: '%7',
  name: '츠유',
  title: '',
  status: 'idle',
  window: 0,
  cwd: '/',
  harness: 'claude',
);

String _said(String role, String text, String at) => '${jsonEncode({
      'type': role,
      'sessionId': 's1',
      'timestamp': at,
      'message': {
        'role': role,
        'content': role == 'user' ? text : [{'type': 'text', 'text': text}],
      },
    })}\n';

/// 폭보다 긴 코드 칸 하나가 든 대화.
final _transcript = _said(
  'assistant',
  '이렇게 돌려요\n\n```sh\n${'cargo build --release --features kasanet ' * 4}\n```',
  '2026-10-02T01:00:05Z',
);

/// 말풍선 둘 — 내 말과 마크다운 답.
final _twoBubbles = _said('user', '빌드 명령 알려 줘', '2026-10-02T01:00:00Z') + _transcript;

/// 칸이 많아 폭을 넘는 표.
final _wideTable = _said(
  'assistant',
  '표예요\n\n| 하나 | 둘 | 셋 | 넷 |\n|---|---|---|---|\n${'| ${'긴 칸 글자 ' * 8} ' * 4}|',
  '2026-10-02T01:00:05Z',
);

/// 화면이 받으려 한 그림 주소 — 얼굴을 누구 것으로 물었나.
final askedImages = <Uri>[];

class SwipeServer extends Server {
  SwipeServer({this.transcript}) : super(Uri.parse('https://example.com/'));
  final String? transcript;

  @override
  Future<Uint8List> imageBytes(Uri uri) async {
    askedImages.add(uri);
    throw const ServerException('시험 서버에는 그림이 없다');
  }

  @override
  Future<({String raw, int offset, bool reset, String source})?> transcriptRaw(
    String pane,
    int offset, {
    String? machine,
    int? waitMs,
    String source = '',
  }) async {
    final t = transcript;
    if (t == null) return null;
    final end = utf8.encode(t).length;
    return offset == 0
        ? (raw: t, offset: end, reset: true, source: 'swipe.jsonl')
        : (raw: '', offset: end, reset: false, source: 'swipe.jsonl');
  }

  @override
  Future<List<Pane>> panes({String? machine}) async => const [target];

  @override
  Future<Map<String, Object?>?> shellBlocks(
    String pane, {
    String? machine,
    int? since,
    int have = 0,
    int? block,
    int? waitMs,
  }) async => null;
}

class SwipeSession extends TermSession {
  SwipeSession(super.server, super.pane) {
    state = TermState.connected;
    // 격자 그대로 보기의 채움 배율이 서려면 데스크톱 pane 만 한 격자가 있어야 한다.
    grid.apply({
      'cols': 96,
      'rows': 30,
      'dirty': [
        for (var i = 0; i < 30; i++)
          [
            i,
            [
              ['줄 $i ${'─' * 40}', null, null, 0],
            ],
          ],
      ],
      'cursor': [29, 0],
      'cursorVisible': false,
    });
  }
  @override
  void connect() {}
  @override
  bool get canSend => !server.isClosed && state == TermState.connected;
  @override
  void sendText(String text) {}
  @override
  void sendBytes(List<int> bytes) {}
}

double _page(WidgetTester tester) =>
    tester.widget<PageView>(find.byType(PageView)).controller!.page!;

/// 앱바 오른쪽 단추들의 툴팁 — 왼쪽부터(뒤로 가기는 뺀다).
List<String?> _actions(WidgetTester tester) => [
  for (final b in tester.widgetList<IconButton>(
    find.descendant(of: find.byType(AppBar), matching: find.byType(IconButton)),
  ))
    if (b.tooltip != 'Back') b.tooltip,
];

/// [view] 가 없으면 앱처럼 열린다(첫 쪽은 화면이 고른다).
Future<void> _open(
  WidgetTester tester, {
  PaneView? view = PaneView.terminal,
  Pane pane = target,
  String? transcript,
  bool still = false,
}) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final server = SwipeServer(transcript: transcript);
  await tester.pumpWidget(
    MaterialApp(
      theme: ThemeData(platform: TargetPlatform.iOS),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: still),
        child: child!,
      ),
      home: Builder(
        builder: (context) => Scaffold(
          body: Center(
            child: TextButton(
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => TerminalScreen(
                    server: server,
                    pane: pane,
                    session: SwipeSession(server, pane),
                    initialView: view,
                  ),
                ),
              ),
              child: const Text('열기'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('열기'));
  await tester.pumpAndSettle();
}

/// 대화 쪽에서 터미널로 — 앱바의 칸 정보 시트 안 「터미널로 보기」.
Future<void> _toTerminal(WidgetTester tester) async {
  await tester.tap(find.byTooltip('칸 정보'));
  await tester.pumpAndSettle();
  await tester.tap(find.descendant(of: find.byType(PaneInfoSheet), matching: find.text('터미널로 보기')));
  await tester.pumpAndSettle();
}

Future<void> _close(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 3));
}

/// 손가락 하나로 [from] 에서 [by] 만큼 — 16ms 마다 나눠 움직여 판정 문턱과 튕김 속도를 실제처럼 낸다.
Future<void> _swipe(
  WidgetTester tester,
  Offset from,
  Offset by, {
  int steps = 10,
  bool settle = true,
}) async {
  var t = Duration.zero;
  const frame = Duration(milliseconds: 16);
  final g = await tester.createGesture();
  await g.down(from, timeStamp: t);
  for (var i = 1; i <= steps; i++) {
    t += frame;
    await g.moveBy(by / steps.toDouble(), timeStamp: t);
    await tester.pump(frame);
  }
  await g.up(timeStamp: t);
  if (settle) await tester.pumpAndSettle();
}

void main() {
  setUpAll(loadFonts);

  testWidgets('가로로 밀면 터미널 ↔ 대화, 전환 단추와 입력줄이 따라온다', (tester) async {
    await _open(tester);
    expect(_page(tester), 0);
    expect(find.byType(ChatComposer), findsNothing);

    await _swipe(tester, const Offset(300, 400), const Offset(-220, 0));
    expect(_page(tester), 1);
    expect(find.byType(ChatComposer), findsOneWidget);
    expect(_actions(tester), ['칸 정보', 'pane 닫기']);

    await _swipe(tester, const Offset(100, 400), const Offset(220, 0));
    expect(_page(tester), 0);
    expect(find.byType(ChatComposer), findsNothing);
    expect(_actions(tester), ['대화로 보기', 'pane 닫기']);

    await tester.tap(find.byTooltip('대화로 보기'));
    await tester.pumpAndSettle();
    expect(_page(tester), 1);
    await _close(tester);
  });

  testWidgets('34° 보다 비스듬한 밀기는 쪽을 넘기지 않는다', (tester) async {
    // 빈 대화 쪽 — 세로 스크롤이 없어 비스듬한 밀기를 가져갈 손이 없다. 그래도 안 넘긴다.
    await _open(tester, view: PaneView.chat);
    // 40° — 가로 18 을 먼저 지나지만 세로의 1.5배가 안 된다.
    await _swipe(tester, const Offset(100, 300), const Offset(200, 168));
    expect(_page(tester), 1);
    // 25° 는 넘긴다.
    await _swipe(tester, const Offset(100, 300), const Offset(220, 103));
    expect(_page(tester), 0);
    // 터미널 쪽 — 세로 스크롤이 있는 곳에서 40° 는 읽기 스크롤로 간다.
    await _swipe(tester, const Offset(300, 300), const Offset(-200, 168));
    expect(_page(tester), 0);
    await _close(tester);
  });

  testWidgets('왼쪽 가장자리에서 시작한 밀기는 뒤로 가기다', (tester) async {
    await _open(tester, view: PaneView.chat);
    await _swipe(tester, const Offset(6, 400), const Offset(300, 0));
    expect(find.byType(TerminalScreen), findsNothing);
    expect(find.text('열기'), findsOneWidget);
    await _close(tester);
  });

  testWidgets('코드 칸은 칸 폭에서 꺾는다 — 옆으로 밀리지 않고, 밀면 쪽이 넘어간다', (tester) async {
    await _open(tester, view: PaneView.chat, transcript: _transcript);
    await tester.pump(const Duration(milliseconds: 100));
    final code = find.textContaining('cargo build', findRichText: true);
    expect(code, findsOneWidget);
    expect(
      find.ancestor(
        of: code,
        matching: find.byWidgetPredicate(
          (w) => w is SingleChildScrollView && w.scrollDirection == Axis.horizontal,
        ),
      ),
      findsNothing,
    );
    final paragraph = tester.renderObject<RenderParagraph>(code);
    expect(paragraph.didExceedMaxLines, isFalse);
    expect(paragraph.size.height, greaterThan(paragraph.preferredLineHeight * 3), reason: '긴 줄이 꺾이지 않았다');
    expect(tester.getRect(code).right, lessThanOrEqualTo(390), reason: '코드가 화면 밖으로 나갔다');
    await _swipe(tester, tester.getRect(code).center, const Offset(220, 0));
    expect(_page(tester), 0, reason: '코드 칸이 가로 밀기를 가져갔다');
    await _close(tester);
  });

  testWidgets('표 안의 가로 밀기는 표가 가져간다', (tester) async {
    await _open(tester, view: PaneView.chat, transcript: _wideTable);
    await tester.pump(const Duration(milliseconds: 100));
    final cell = find.textContaining('긴 칸 글자', findRichText: true).first;
    final scroll = find.ancestor(
      of: cell,
      matching: find.byWidgetPredicate(
        (w) =>
            w is SingleChildScrollView && w.scrollDirection == Axis.horizontal,
      ),
    );
    expect(scroll, findsOneWidget);
    // 표 전체는 화면보다 넓다 — 보이는 표의 가운데를 민다.
    final box = tester.getRect(scroll);
    final pos = Scrollable.of(tester.element(cell)).position;
    expect(pos.maxScrollExtent, greaterThan(150));
    // 맨 왼쪽인 표를 오른쪽으로 — 더 갈 데가 없어도 표가 가져가 터미널로 안 넘어간다.
    await _swipe(tester, box.center, const Offset(150, 0));
    expect(_page(tester), 1, reason: '표를 밀었는데 쪽이 넘어갔다');
    await _swipe(tester, box.center, const Offset(-150, 0));
    expect(_page(tester), 1);
    expect(pos.axis, Axis.horizontal);
    expect(pos.pixels, greaterThan(0));
    await _close(tester);
  });

  testWidgets('쓰던 글과 붙인 사진은 쪽을 바꿔도 남고, 초점은 새 쪽 입력칸으로', (tester) async {
    await _open(tester, view: PaneView.chat);
    final chatField = find.descendant(
      of: find.byType(ChatComposer),
      matching: find.byType(TextField),
    );
    await tester.enterText(chatField, '아직 안 보낸 글');
    await tester.pump();
    expect(tester.widget<TextField>(chatField).focusNode!.hasFocus, isTrue);

    await _swipe(tester, const Offset(100, 400), const Offset(220, 0));
    expect(_page(tester), 0);
    final termField = find.byType(TextField);
    expect(termField, findsOneWidget);
    expect(tester.widget<TextField>(termField).focusNode!.hasFocus, isTrue);
    expect(
      tester.widget<TextField>(termField).controller!.text,
      isEmpty,
      reason: '대화 쪽 글이 바로 치기 칸으로 넘어가면 화면 입력상자에 들어간다',
    );

    await _swipe(tester, const Offset(300, 400), const Offset(-220, 0));
    expect(tester.widget<TextField>(chatField).controller!.text, '아직 안 보낸 글');
    expect(tester.widget<TextField>(chatField).focusNode!.hasFocus, isTrue);
    await _close(tester);
  });

  /// 대화 쪽에서 고른 글 — 말풍선 글 칸마다 고른 조각을 모은다.
  String chatSelected(WidgetTester tester) => [
    for (final p in tester.renderObjectList<RenderParagraph>(
      find.descendant(
        of: find.byType(ConversationView, skipOffstage: false),
        matching: find.byType(RichText, skipOffstage: false),
        skipOffstage: false,
      ),
    ))
      for (final s in p.selections)
        p.text.toPlainText().substring(s.start, s.end),
  ].join();

  testWidgets('대화 글도 길게 눌러 고르고 메뉴의 복사로 담는다 — 입력칸 초점은 그대로', (tester) async {
    String? clip;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          clip = (call.arguments as Map)['text'] as String?;
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await _open(tester, view: PaneView.chat, transcript: _transcript);
    await tester.pump(const Duration(milliseconds: 100));
    final chatField = find.descendant(
      of: find.byType(ChatComposer),
      matching: find.byType(TextField),
    );
    await tester.enterText(chatField, '쓰던 글');
    await tester.pump();

    final said = find.textContaining('이렇게 돌려요', findRichText: true);
    final g = await tester.startGesture(tester.getTopLeft(said) + const Offset(12, 10));
    await tester.pump(const Duration(milliseconds: 600));
    await g.up();
    await tester.pumpAndSettle();
    expect(chatSelected(tester), '이렇게');
    expect(find.text('복사'), findsOneWidget);
    expect(find.text('전체 선택'), findsOneWidget);
    expect(
      tester.widget<TextField>(chatField).focusNode!.hasFocus,
      isTrue,
      reason: '고르기가 초점을 가져가면 자판이 내려간다',
    );

    await tester.tap(find.text('복사'));
    await tester.pump();
    expect(clip, '이렇게');
    expect(find.text('복사했어요'), findsOneWidget);
    await _close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('말풍선 속 낱말을 고르면 메뉴의 「말풍선 복사」가 그 말풍선 원문을 담는다', (tester) async {
    String? clip;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          clip = (call.arguments as Map)['text'] as String?;
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await _open(tester, view: PaneView.chat, transcript: _twoBubbles);
    await tester.pump(const Duration(milliseconds: 100));

    final said = find.textContaining('이렇게 돌려요', findRichText: true);
    await tester.longPressAt(tester.getTopLeft(said) + const Offset(12, 10));
    await tester.pumpAndSettle();
    expect(find.text('복사'), findsOneWidget);
    await tester.tap(find.text('말풍선 복사'));
    await tester.pump();
    // 마크다운 원문 — 코드 울타리와 말 이름이 남는다.
    expect(clip, '이렇게 돌려요\n\n```sh\n${'cargo build --release --features kasanet ' * 4}\n```');
    expect(find.text('복사했어요'), findsOneWidget);
    expect(chatSelected(tester), isEmpty, reason: '담은 뒤에도 고름이 남았다');
    await tester.pump(const Duration(seconds: 5));

    // 내 말도 같은 손.
    final mine = find.textContaining('빌드 명령', findRichText: true);
    await tester.longPressAt(tester.getTopLeft(mine) + const Offset(8, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.text('말풍선 복사'));
    await tester.pump();
    expect(clip, '빌드 명령 알려 줘');
    await tester.pump(const Duration(seconds: 5));

    // 두 말풍선에 걸치면 어느 것인지 모른다 — 메뉴에 안 선다.
    await tester.longPressAt(tester.getTopLeft(said) + const Offset(12, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.text('전체 선택'));
    await tester.pumpAndSettle();
    expect(chatSelected(tester), contains('빌드 명령'));
    expect(find.text('복사'), findsOneWidget);
    expect(find.text('말풍선 복사'), findsNothing);
    await _close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('코드 칸 머리 줄(말 이름·복사)은 고르기에 안 든다', (tester) async {
    await _open(tester, view: PaneView.chat, transcript: _transcript);
    await tester.pump(const Duration(milliseconds: 100));
    final said = find.textContaining('이렇게 돌려요', findRichText: true);
    await tester.longPressAt(tester.getTopLeft(said) + const Offset(12, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.text('전체 선택'));
    await tester.pumpAndSettle();
    final picked = chatSelected(tester);
    expect(picked, contains('cargo build'));
    expect(picked, isNot(contains('sh')), reason: '말 이름이 고른 글에 섞였다');
    await _close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
    testWidgets('대화 글을 고른 채 가로로 밀어도 쪽이 넘어가고 고름은 걷힌다 ($platform)', (tester) async {
      await _open(tester, view: PaneView.chat, transcript: _transcript);
      await tester.pump(const Duration(milliseconds: 100));
      final said = find.textContaining('이렇게 돌려요', findRichText: true);
      await tester.longPressAt(tester.getTopLeft(said) + const Offset(12, 10));
      await tester.pumpAndSettle();
      expect(chatSelected(tester), isNotEmpty);
      // 고른 글 위에 뜬 복사 막대는 피해서 민다 — 막대 위에서 시작한 끌기는 막대의 것이다.
      await _swipe(tester, const Offset(100, 600), const Offset(220, 0));
      expect(_page(tester), 0);
      expect(chatSelected(tester), isEmpty);
      await _close(tester);
    }, variant: TargetPlatformVariant.only(platform));
  }

  testWidgets('대화 글을 고른 뒤 고른 글 바깥을 한 번 누르면 고름이 풀린다', (tester) async {
    await _open(tester, view: PaneView.chat, transcript: _transcript);
    await tester.pump(const Duration(milliseconds: 100));
    final said = find.textContaining('이렇게 돌려요', findRichText: true);
    await tester.longPressAt(tester.getTopLeft(said) + const Offset(12, 10));
    await tester.pumpAndSettle();
    expect(chatSelected(tester), '이렇게');

    // 고른 글 위를 누르면 그대로 — iOS 는 메뉴를 여닫는다.
    await tester.tapAt(tester.getTopLeft(said) + const Offset(12, 10));
    await tester.pumpAndSettle();
    expect(chatSelected(tester), '이렇게');

    await tester.tapAt(const Offset(195, 300));
    await tester.pumpAndSettle();
    expect(chatSelected(tester), isEmpty);
    expect(find.text('복사'), findsNothing);
    await _close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('터미널 글도 고른 글 바깥을 한 번 누르면 고름이 풀린다', (tester) async {
    await _open(tester, view: PaneView.terminal);
    final grid = find.byType(GridSelectable);
    String picked() => tester.renderObject<RenderGridSelectable>(grid).getSelectedContent()?.plainText ?? '';
    final box = tester.getRect(grid);
    final word = Offset(box.left + 30, box.top + box.height * 0.2);
    await tester.longPressAt(word);
    await tester.pumpAndSettle();
    expect(picked(), isNotEmpty);
    final chosen = picked();
    await tester.tapAt(word);
    await tester.pumpAndSettle();
    expect(picked(), chosen, reason: '고른 글 위를 누르면 그대로');
    await tester.tapAt(Offset(box.left + 30, box.top + box.height * 0.7));
    await tester.pumpAndSettle();
    expect(picked(), isEmpty);
    await _close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));

  testWidgets('쪽지는 보낸 학생 얼굴을 이름으로 물어 단다', (tester) async {
    askedImages.clear();
    final relayed = '${jsonEncode({
      'type': 'user',
      'sessionId': 's1',
      'timestamp': '2026-10-02T01:00:00Z',
      'message': {'role': 'user', 'content': '⟦쿠모⟧ 폰 판 구워서 올려'},
    })}\n';
    await _open(tester, view: PaneView.chat, transcript: relayed + _transcript);
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.textContaining('쿠모 · 쪽지', findRichText: true), findsOneWidget);
    expect(
      askedImages.map((u) => Uri.decodeComponent(u.path)),
      contains(endsWith('term/avatar/쿠모.png')),
    );
    await _close(tester);
  });

  testWidgets('대화 목록의 빈 곳을 누르면 자판이 내려간다', (tester) async {
    await _open(tester, view: PaneView.chat);
    final chatField = find.descendant(
      of: find.byType(ChatComposer),
      matching: find.byType(TextField),
    );
    await tester.enterText(chatField, '쓰던 글');
    await tester.pump();
    expect(tester.widget<TextField>(chatField).focusNode!.hasFocus, isTrue);
    await tester.tapAt(const Offset(195, 300));
    await tester.pump();
    expect(tester.widget<TextField>(chatField).focusNode!.hasFocus, isFalse);
    expect(tester.widget<TextField>(chatField).controller!.text, '쓰던 글');
    await _close(tester);
  });

  testWidgets('자판이 떠도 닫기 옆 보기 단추가 그 자리에서 바꾼다', (tester) async {
    await _open(tester);
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await tester.pumpAndSettle();
    expect(_actions(tester).last, 'pane 닫기');
    await tester.tap(find.byTooltip('대화로 보기'));
    await tester.pumpAndSettle();
    expect(_page(tester), 1);
    expect(find.byTooltip('칸 정보'), findsOneWidget);
    await _close(tester);
  });

  testWidgets('학생 칸은 열면 대화가 먼저, 닫기 옆 칸 정보 시트의 「터미널로 보기」로 오간다', (tester) async {
    await _open(tester, view: null);
    expect(_page(tester), 1);
    expect(find.byType(ChatComposer), findsOneWidget);
    expect(_actions(tester), ['칸 정보', 'pane 닫기']);
    final r = tester.getRect(find.widgetWithIcon(IconButton, Icons.info_outline));
    expect(r.width, greaterThanOrEqualTo(44));
    expect(r.height, greaterThanOrEqualTo(44));
    // 닫기 바로 왼쪽.
    final close = tester.getRect(find.widgetWithIcon(IconButton, Icons.close));
    expect(close.left, closeTo(r.right, 1));

    await _toTerminal(tester);
    expect(_page(tester), 0);
    expect(find.byType(ChatComposer), findsNothing);
    expect(_actions(tester), ['대화로 보기', 'pane 닫기']);
    expect(find.widgetWithIcon(IconButton, Icons.forum_outlined), findsOneWidget);

    await tester.tap(find.byTooltip('대화로 보기'));
    await tester.pumpAndSettle();
    expect(_page(tester), 1);
    expect(find.byType(ChatComposer), findsOneWidget);
    await _close(tester);
  });

  testWidgets('고른 쪽은 다음 칸으로 넘어가지 않는다 — 다시 열면 대화부터', (tester) async {
    await _open(tester, view: null);
    await _toTerminal(tester);
    expect(_page(tester), 0);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle();
    expect(_page(tester), 1);
    expect(find.byTooltip('칸 정보'), findsOneWidget);
    await _close(tester);
  });

  testWidgets('셸 칸은 명령 쪽이 먼저, 단추는 터미널 ↔ 명령', (tester) async {
    const shell = Pane(
      id: '%3',
      name: '',
      title: '',
      status: 'idle',
      window: 0,
      cwd: '/m',
    );
    await _open(tester, view: null, pane: shell);
    expect(_page(tester), 1);
    expect(find.byType(ShellBlocksView), findsOneWidget);
    expect(_actions(tester), ['터미널로 보기', 'pane 닫기']);
    await tester.tap(find.byTooltip('터미널로 보기'));
    await tester.pumpAndSettle();
    expect(_page(tester), 0);
    expect(find.widgetWithIcon(IconButton, Icons.view_agenda_outlined), findsOneWidget);
    await tester.tap(find.byTooltip('명령으로 보기'));
    await tester.pumpAndSettle();
    expect(_page(tester), 1);
    await _close(tester);
  });

  testWidgets('창 밖 셸도 데스크톱 셸처럼 명령 쪽이 먼저다', (tester) async {
    const web = Pane(
      id: 'web-1',
      name: '',
      title: '',
      status: 'idle',
      window: 0,
      cwd: '/m',
    );
    await _open(tester, view: null, pane: web);
    expect(_page(tester), 1);
    expect(find.byType(ShellBlocksView), findsOneWidget);
    expect(find.byTooltip('대화로 보기'), findsNothing);
    expect(_actions(tester), ['터미널로 보기', 'pane 닫기']);
    await _close(tester);
  });

  testWidgets('동작 줄이기면 단추·밀기 모두 미끄러지지 않고 바로 바뀐다', (tester) async {
    await _open(tester, still: true);
    await tester.tap(find.byTooltip('대화로 보기'));
    await tester.pump();
    expect(_page(tester), 1);

    await _swipe(
      tester,
      const Offset(100, 400),
      const Offset(144, 0),
      steps: 8,
      settle: false,
    );
    await tester.pump();
    expect(_page(tester), 0, reason: '놓은 그 프레임에 이미 터미널이어야 한다');
    await _close(tester);
  });
}
