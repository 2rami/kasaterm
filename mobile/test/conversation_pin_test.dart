import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/archive_repository.dart';
import 'package:kasaterm_mobile/conversation_cache.dart';
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

import 'archive_fixtures.dart';

/// 두 턴 — 턴마다 사람 말 하나와 화면 몇 장 길이의 답.
class TwoTurns extends Server {
  TwoTurns([String? raw])
      : raw = raw ?? _turns,
        super(Uri.parse('https://source.invalid/'), client: MockClient((_) async => http.Response('{}', 404)));

  static String answer(String tag) => List.generate(150, (i) => '$tag 답 문단 $i').join('\n\n');

  final String raw;
  static final _turns = message('user', '첫 질문') + message('assistant', answer('첫')) +
      message('user', '둘째 질문은 길어서\n두 줄로 쳤다') + message('assistant', answer('둘째')) +
      message('user', '⟦나기⟧ 쪽지로 연 턴') + message('assistant', answer('셋째'));

  /// 다음 받기에 덧붙을 줄.
  String next = '';
  String _sent = '';

  @override
  Future<({String raw, int offset, bool reset, String source})?> transcriptRaw(
    String pane,
    int offset, {
    String? machine,
    int? waitMs,
    String source = '',
  }) async {
    if (offset == 0) _sent = raw;
    final add = _sent.length == offset ? next : '';
    _sent += add;
    next = '';
    return (raw: offset == 0 ? raw : add, offset: _sent.length, reset: offset == 0, source: 'one.jsonl');
  }
}

const pane = Pane(id: '%1', name: 'Assistant', title: 'conversation', status: 'idle', window: 0,
    cwd: '/fixture', surfaceKey: 'key', harness: 'claude');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('just after a new prompt the working line does not borrow the last turn\'s tool', (tester) async {
    final tool = '${jsonEncode({
      'type': 'assistant',
      'sessionId': 'fixture-session',
      'message': {'role': 'assistant', 'content': [
        {'type': 'tool_use', 'id': 'edit-1', 'name': 'Edit', 'input': {'file_path': '/fixture/old_turn.rs'}},
      ]},
    })}\n';
    final server = TwoTurns(message('user', '앞 턴') + tool);
    final cache = ConversationCache(server, repository: ArchiveRepository(server, store: MemoryArchiveStore()));
    ConversationCache.bind(server, cache);
    const busy = Pane(id: '%1', name: 'Assistant', title: 'conversation', status: 'working', window: 0,
        cwd: '/fixture', surfaceKey: 'key', harness: 'claude', doing: 'Bash cargo test 앞턴표시');
    final session = TermSession(server, busy);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ConversationView(
      server: server, pane: busy, session: session, accent: Colors.blue, onTerminal: () {},
    ))));
    for (var i = 0; i < 10; i++) { await tester.pump(const Duration(milliseconds: 10)); }
    expect(find.textContaining('앞턴표시', findRichText: true), findsOneWidget, reason: '답을 쓰는 턴이면 마지막 도구가 지금 일이다');

    server.next = message('user', '새로 보낸 말');
    await tester.pump(const Duration(seconds: 2));
    for (var i = 0; i < 10; i++) { await tester.pump(const Duration(milliseconds: 10)); }
    expect(find.textContaining('새로 보낸 말', findRichText: true), findsOneWidget);
    expect(find.textContaining('앞턴표시', findRichText: true), findsNothing, reason: '새 말 뒤엔 앞 턴의 도구다');

    await tester.pumpWidget(const SizedBox());
    session.dispose();
    cache.dispose();
    server.close();
  });

  testWidgets('scrolled up, the prompt of the turn at the top stays pinned and a tap brings it back', (tester) async {
    final server = TwoTurns();
    final cache = ConversationCache(server, repository: ArchiveRepository(server, store: MemoryArchiveStore()));
    ConversationCache.bind(server, cache);
    final session = TermSession(server, pane);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ConversationView(
      server: server, pane: pane, session: session, accent: Colors.blue, onTerminal: () {},
    ))));
    for (var i = 0; i < 10; i++) { await tester.pump(const Duration(milliseconds: 10)); }
    final pinned = find.textContaining('둘째 질문은 길어서 두 줄로 쳤다', findRichText: true);
    expect(pinned, findsNothing, reason: '맨 아래에선 붙이지 않는다');

    // 쪽지로 연 셋째 턴 가운데 — 붙는 것은 쪽지가 아니라 그 위로 가장 가까운 내가 친 말이다.
    final list = find.byType(Scrollable).first;
    await tester.drag(list, const Offset(0, 900));
    await tester.pumpAndSettle();
    expect(find.textContaining('셋째 답 문단', findRichText: true), findsWidgets);
    expect(find.textContaining('쪽지로 연 턴', findRichText: true), findsNothing);
    expect(pinned, findsOneWidget, reason: '쪽지는 내가 친 말이 아니다');

    // 둘째 답 가운데까지 올린다 — 둘째 질문은 화면 위로 밀렸다.
    await tester.drag(list, const Offset(0, 4000));
    await tester.pumpAndSettle();
    expect(find.textContaining('둘째 답 문단', findRichText: true), findsWidgets);
    expect(pinned, findsOneWidget);

    final position = tester.state<ScrollableState>(list).position;
    await tester.tap(pinned);
    final passed = <int>{};
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 16));
      passed.add(position.pixels.round());
    }
    expect(passed.length, greaterThan(5), reason: '뛰어 옮기지 않고 굴러 올라간다');
    await tester.pumpAndSettle(const Duration(milliseconds: 16));
    expect(pinned, findsNothing, reason: '그 말이 맨 위에 섰으니 걷는다');
    final bubble = find.textContaining('둘째 질문은 길어서', findRichText: true);
    expect(bubble, findsOneWidget);
    final top = tester.getTopLeft(find.byType(ConversationView)).dy;
    expect(tester.getTopLeft(bubble).dy - top, lessThan(40));
    final flashed = find.byWidgetPredicate((w) => w.runtimeType.toString() == '_ArrivalFlash' && (w as dynamic).tick > 0);
    expect(flashed, findsOneWidget, reason: '도착한 말이 한 번 반짝인다');
    expect(find.ancestor(of: bubble, matching: flashed), findsOneWidget);

    // 첫 턴의 답 가운데까지 올리면 그 턴의 말로 바뀐다.
    await tester.drag(list, const Offset(0, 1200));
    await tester.pumpAndSettle();
    expect(find.textContaining('첫 답 문단', findRichText: true), findsWidgets);
    expect(find.textContaining('둘째 질문', findRichText: true), findsNothing);
    expect(find.text('첫 질문', findRichText: true), findsOneWidget, reason: '붙은 것은 첫 턴의 말');

    await tester.pumpWidget(const SizedBox());
    session.dispose();
    cache.dispose();
    server.close();
  });
}
