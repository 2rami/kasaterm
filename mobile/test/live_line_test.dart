import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

const _open = {
  'live': true,
  'seq': 1,
  'session': 's1',
  'turn_open': true,
  'tools': [
    {'tool': 'Bash', 'label': '지연 구간 확인'},
  ],
};

http.Response _json(Object? body) => http.Response(jsonEncode(body), 200, headers: {'content-type': 'application/json; charset=utf-8'});

void main() {
  /// 쉬는 칸인데 원본이 한 번 「하는 중」이라 답한 뒤 [then] 으로 답한다.
  Future<void> show(WidgetTester tester, Future<http.Response> Function(bool waits) then) async {
    var asked = 0;
    final server = Server(
      Uri.parse('http://127.0.0.1:1/'),
      client: MockClient((request) async {
        if (request.url.path.endsWith('term/mod-live')) return asked++ == 0 ? _json(_open) : then(request.url.queryParameters.containsKey('seq'));
        if (request.url.path.endsWith('transcript-raw')) {
          if (request.url.queryParameters['offset'] != '0') return Completer<http.Response>().future;
          final said = jsonEncode({
            'type': 'assistant',
            'sessionId': 's1',
            'message': {
              'role': 'assistant',
              'content': [
                {'type': 'text', 'text': '다 됐어.'},
              ],
            },
          });
          return _json({'ok': true, 'raw': '$said\n', 'offset': 10, 'reset': true, 'source': 's'});
        }
        return http.Response('', 404);
      }),
    );
    const pane = Pane(id: '%1', name: '나기', title: '메모리 확인', status: 'idle', window: 0, cwd: '/', harness: 'claude');
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(Brightness.light),
        home: Scaffold(body: ConversationView(server: server, pane: pane, session: TermSession(server, pane), accent: Colors.green, onTerminal: () {})),
      ),
    );
    for (var i = 0; i < 6; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect(find.textContaining('다 됐어', findRichText: true), findsOneWidget);
    addTearDown(server.close);
  }

  /// 화면을 걷고 매달린 물음의 시간 상한까지 흘려 보낸다.
  Future<void> leave(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(minutes: 1));
  }

  final line = find.textContaining('지연 구간 확인', findRichText: true);

  testWidgets('원본이 그 칸을 모른다고 답하면 지난 「하는 중」을 걷고, 나중에 다시 묻는다', (tester) async {
    var refused = true;
    await show(tester, (waits) async {
      if (refused) return http.Response('', 404);
      return waits ? Completer<http.Response>().future : _json({..._open, 'seq': 9});
    });
    expect(line, findsNothing);
    refused = false;
    await tester.pump(const Duration(seconds: 31));
    await tester.pump();
    expect(line, findsOneWidget, reason: '앱이 다시 켜지는 잠깐의 거절로 영영 그만두지 않는다');
    await leave(tester);
  });

  testWidgets('답이 끊기면 칸의 상태만 믿는다', (tester) async {
    await show(tester, (_) => Completer<http.Response>().future);
    expect(line, findsOneWidget);
    await tester.pump(const Duration(seconds: 10));
    expect(line, findsOneWidget, reason: '원본이 답을 쥐고 있는 동안은 그대로다');
    await tester.pump(const Duration(seconds: 11));
    expect(line, findsNothing);
    await leave(tester);
  });
}
