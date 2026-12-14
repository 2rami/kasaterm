import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/conversation.dart';
import 'package:kasaterm_mobile/my_prompts.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

import 'codex_mobile_test.dart' show CodexFixtureSession, host, viewport;
import 'fixtures/codex_mobile.dart';
import 'mobile_terminal_qa_test.dart' show loadFonts;

/// codex 의 대화 기록을 [raw] 로 주고, 대화 입력 길(`term/chat-send`)로 보낸 글을 [chats] 에 적는 서버.
({Server server, List<String> chats}) queueServer(String raw) {
  final chats = <String>[];
  final server = Server(
    Uri.parse('https://codex-queue.invalid/'),
    client: MockClient((request) async {
      final Object body;
      if (request.url.path.endsWith('/transcript-raw')) {
        body = {'ok': true, 'raw': raw, 'offset': 100, 'reset': true};
      } else if (request.url.path.endsWith('/term/panes')) {
        body = [codexPaneJson(CodexScene.progress)];
      } else if (request.url.path.endsWith('term/chat-send')) {
        chats.add((jsonDecode(request.body) as Map)['text'] as String);
        body = {'ok': true};
      } else {
        return http.Response('', 404);
      }
      return http.Response(jsonEncode(body), 200, headers: {'content-type': 'application/json; charset=utf-8'});
    }),
  );
  return (server: server, chats: chats);
}

class QueueSession extends CodexFixtureSession {
  QueueSession(Server server, List<String> rows)
      : super(server, codexPane(CodexScene.progress), CodexScene.progress) {
    setRows(rows);
  }

  void show(List<String> rows) {
    setRows(rows);
    notifyListeners();
  }
}

const _open = '\x1b[1;2D';

/// 카드의 「직접 입력」 칸에 쳐서 보낸다 — 칸은 카드 높이 상한 밑으로 굴러 있을 수 있다.
Future<void> answerTyped(WidgetTester tester, String text) async {
  final field = find.widgetWithText(TextField, '직접 입력');
  await tester.ensureVisible(field);
  await tester.enterText(field, text);
  await tester.testTextInput.receiveAction(TextInputAction.send);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(loadFonts);

  Map<String, Object?> event(String type, Map<String, Object?> payload) => {'type': type, 'payload': payload};
  Map<String, Object?> typed(String text) => event('event_msg', {
        'type': 'item_completed',
        'item': {
          'type': 'UserMessage',
          'content': [
            {'type': 'text', 'text': text},
          ],
        },
      });

  group('rollout', () {
    test('an accepted async call is pending per question until its own reply', () {
      final c = Conversation()..apply(codexQueueRollout(), reset: true, next: 100);
      expect(c.codexPending.map((a) => (a.title, a.options.join('|'))), [
        ('Pick a fruit', 'Apple|Banana'),
        ('Pick a pet', 'Cat|Dog'),
        ('Any comment?', ''),
      ]);
      expect(c.items.whereType<ChatTool>(), isEmpty, reason: 'the question bubble already shows the call');

      final answered = Conversation()..apply(codexQueueRollout(answered: true), reset: true, next: 100);
      expect(answered.codexPending.map((a) => a.title), ['Pick a pet', 'Any comment?']);
      final card = answered.items.whereType<ChatAnswered>().single;
      expect(card.pairs, [('Pick a fruit', 'Banana')]);
      expect(answered.items.whereType<ChatBubble>().where((b) => b.text.contains('question_reply')), isEmpty);
      expect(myPrompts(answered.items).map((p) => p.asked), ['Pick a fruit', null]);
    });

    test('the turn ending keeps them; the person typing or an interrupt drops them', () {
      final done = event('event_msg', {'type': 'task_complete'});
      final kept = Conversation()
        ..apply(codexQueueRollout(then: [done, typed('<environment_context>\n</environment_context>')]),
            reset: true, next: 100);
      expect(kept.codexPending, hasLength(3), reason: 'an injected block is not the person moving on');

      final moved = Conversation()..apply(codexQueueRollout(then: [done, typed('다른 일 해 줘')]), reset: true, next: 100);
      expect(moved.codexPending, isEmpty);

      final aborted = Conversation()
        ..apply(codexQueueRollout(then: [event('event_msg', {'type': 'turn_aborted'})]), reset: true, next: 100);
      expect(aborted.codexPending, isEmpty);
    });

    test('an unaccepted call is not a question', () {
      final raw = codexQueueRollout().replaceFirst('{\\"accepted\\":true}', '{\\"accepted\\":false}');
      expect((Conversation()..apply(raw, reset: true, next: 100)).codexPending, isEmpty);
    });
  });

  group('screen', () {
    test('folded queue counts its questions and is not a menu', () {
      expect(codexQueuedQuestions(codexQueueFoldedRows), 3);
      expect(parsePromptMenu(codexQueueFoldedRows, codex: true), isNull);
      expect(codexQueuedQuestions(codexQueueFoldedRows.take(12).toList()), isNull);
    });

    test('opened queue reads the question, its options and the trailing Other as a text slot', () {
      final fruit = parsePromptMenu(codexQueueFruitRows, codex: true)!;
      expect(fruit.queued, isTrue);
      expect(fruit.title, 'Pick a fruit');
      expect(fruit.context, ['질문 1/3']);
      expect(fruit.options.map((o) => (o.label, o.input)), [('Apple', false), ('Banana', false), ('직접 입력', true)]);
      expect(fruit.cursor, 0);
      expect(menuStep(fruit, 1), (moves: 1, text: '', enter: true));
      expect(menuStep(fruit, 2, text: 'Mango'), (moves: 2, text: 'Mango', enter: true));
      expect(menuStep(fruit, 2), isNull, reason: 'an empty Other is not an answer');

      final comment = parsePromptMenu(codexQueueCommentRows, codex: true)!;
      expect(comment.title, 'Any comment?');
      expect(comment.options.single.input, isTrue);
      expect(menuStep(comment, 0, text: '좋아요'), (moves: 0, text: '좋아요', enter: true));
    });

    test('a long Korean title wrapped by the pane still matches the asked question', () {
      final session = QueueSession(queueServer('').server, codexQueueLongRows);
      final rows = [for (final row in session.grid.lines) row.map((c) => c.text).join()];
      expect(rows.indexWhere((r) => r.contains('필요해.')), greaterThan(rows.indexWhere((r) => r.contains('모델 학습'))));
      final menu = parsePromptMenu(rows, codex: true)!;
      expect(menu.context, isEmpty);
      expect(menu.cursor, 3);
      expect(menu.options.map((o) => o.label).take(3), ['오리지널 데이터로 계획 승인', '권한 확보된 기존 자료 사용 (출처 알려주기)', '학습은 보류하고 운영 개선 먼저']);
      expect(codexAskShown(menu, CodexAsk('c', 0, codexQueueLongTitle, const [])), isTrue);
      expect(codexAskShown(menu, CodexAsk('c', 0, 'Pick a fruit', const [])), isFalse);
      expect(codexAskShown(const PromptMenu('모델 학습 계획 승인: Qwen3…', []), CodexAsk('c', 0, codexQueueLongTitle, const [])), isTrue);
    });
  });

  testWidgets('a folded question opens the queue and picks only once that question shows', (tester) async {
    viewport(tester, 390);
    final rig = queueServer(codexQueueRollout());
    final session = QueueSession(rig.server, codexQueueFoldedRows);
    await tester.pumpWidget(host(rig.server, session, Brightness.light));
    await tester.pump(const Duration(milliseconds: 200));

    expect(find.text('질문 1/3'), findsOneWidget);
    final banana = find.widgetWithText(OutlinedButton, '2. Banana');
    expect(tester.getSize(banana).height, greaterThanOrEqualTo(44));
    await tester.tap(banana);
    await tester.pump();
    expect(session.sent, [_open], reason: 'no arrow before the queue shows which question it opened');

    session.show(codexQueueFruitRows);
    await tester.pump();
    await tester.pump();
    expect(session.sent, [_open, '\x1b[B']);
    await tester.pump(TermSession.enterGap);
    expect(session.sent, [_open, '\x1b[B', '\r']);

    // 창이 닫히고 답 봉투가 기록에 닿기 전 — 방금 고른 질문을 말로 다시 묻지 않는다.
    session.show(codexTerminalRows(CodexScene.complete));
    await tester.pump(const Duration(milliseconds: 1300));
    expect(find.widgetWithText(OutlinedButton, '1. Apple'), findsNothing);
    expect(find.widgetWithText(OutlinedButton, '1. Cat'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    rig.server.close();
  });

  testWidgets('a folded question skipped past in the queue is found with the next-question key', (tester) async {
    viewport(tester, 390);
    final rig = queueServer(codexQueueRollout(answered: true));
    final session = QueueSession(rig.server, codexQueueFoldedRows.map((r) => r.replaceFirst('3 questions', '2 questions')).toList());
    await tester.pumpWidget(host(rig.server, session, Brightness.light));
    await tester.pump(const Duration(milliseconds: 200));

    expect(find.text('Pick a pet'), findsWidgets);
    await answerTyped(tester, 'Hamster');
    await tester.pump();
    expect(session.sent, [_open]);

    // 창이 다른 질문을 먼저 열었다 — 고르지 않고 다음 질문으로 넘긴다.
    session.show(codexQueueCommentRows);
    await tester.pump();
    await tester.pump();
    expect(session.sent, [_open, _open]);

    session.show(codexQueuePetRows);
    await tester.pump();
    await tester.pump();
    expect(session.sent, [_open, _open, '\x1b[B', '\x1b[B']);
    await tester.pump(TermSession.enterGap);
    await tester.pump(TermSession.enterGap);
    expect(session.sent, [_open, _open, '\x1b[B', '\x1b[B', 'Hamster', '\r']);
    await tester.pumpWidget(const SizedBox());
    rig.server.close();
  });

  testWidgets('with the queue gone the card collects every answer and sends one chat line', (tester) async {
    viewport(tester, 390);
    final rig = queueServer(codexQueueRollout(answered: true, then: [event('event_msg', {'type': 'task_complete'})]));
    final session = QueueSession(rig.server, codexTerminalRows(CodexScene.complete));
    await tester.pumpWidget(host(rig.server, session, Brightness.light));
    await tester.pump(const Duration(milliseconds: 200));

    expect(find.text('질문에 답함'), findsOneWidget, reason: 'the queue reply reads as an answered card');
    expect(find.text('질문 1/2'), findsOneWidget);
    expect(find.text('답 창이 닫혀 고른 답을 말로 보내요'), findsOneWidget);
    await tester.tap(find.widgetWithText(OutlinedButton, '2. Dog'));
    await tester.pump();
    expect(find.text('질문 2/2'), findsOneWidget);
    expect(rig.chats, isEmpty);

    await answerTyped(tester, '없어요');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    expect(rig.chats, ['Pick a pet → Dog\nAny comment? → 없어요']);
    expect(session.sent, isEmpty, reason: 'no screen keys while the queue is gone');
    expect(find.text('질문 2/2'), findsNothing);
    await tester.pumpWidget(const SizedBox());
    rig.server.close();
  });

  testWidgets('later hides the card for the questions it showed', (tester) async {
    viewport(tester, 390);
    final rig = queueServer(codexQueueRollout(then: [event('event_msg', {'type': 'task_complete'})]));
    final session = QueueSession(rig.server, codexTerminalRows(CodexScene.complete));
    await tester.pumpWidget(host(rig.server, session, Brightness.light));
    await tester.pump(const Duration(milliseconds: 200));

    await tester.tap(find.widgetWithText(TextButton, '나중에'));
    await tester.pump();
    expect(find.widgetWithText(OutlinedButton, '1. Apple'), findsNothing);
    await tester.pumpWidget(const SizedBox());
    rig.server.close();
  });
}
