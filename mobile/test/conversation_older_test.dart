
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/last_screen.dart';
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

import 'conversation_fixtures.dart';

/// 첫 답은 꼬리(512KB 넘는 파일의 끝)만, 저장본 창구는 처음부터 준다 — 원본 기기와 같은 약속.
class LongSource extends Server {
  LongSource() : super(Uri.parse('https://source.invalid/'), client: MockClient((_) async => http.Response('{}', 404)));

  final head = message('user', 'very first question');
  final middle = message('assistant', 'middle answer');
  final tail = message('assistant', 'latest answer');
  int get end => 600 * 1024;
  bool pageFails = false;

  /// 끝 쪽부터 한 쪽씩 세 쪽.
  final asked = <int?>[];

  @override
  Future<({String raw, int offset, bool reset, String source, int start})> conversationArchivePage(
    Pane pane, {
    int? before,
    String source = '',
  }) async {
    if (pageFails) throw const ServerException('기기 앱이 이전 버전이에요');
    asked.add(before);
    final third = end ~/ 3;
    return switch (before) {
      null => (raw: tail, offset: end, reset: true, source: 'one.jsonl', start: third * 2),
      final b when b == third * 2 => (raw: middle, offset: b, reset: false, source: 'one.jsonl', start: third),
      _ => (raw: head, offset: third, reset: false, source: 'one.jsonl', start: 0),
    };
  }

  @override
  Future<({String raw, int offset, bool reset, String source})?> transcriptRaw(
    String pane,
    int offset, {
    String? machine,
    int? waitMs,
    String source = '',
  }) async =>
      (raw: offset == 0 ? tail : '', offset: end, reset: offset == 0, source: 'one.jsonl');
}

const pane = Pane(id: '%1', name: 'Assistant', title: 'conversation', status: 'idle', window: 0,
    cwd: '/fixture', surfaceKey: 'key', harness: 'claude');

Future<(LongSource, TermSession)> _open(WidgetTester tester, {bool pageFails = false}) async {
  final server = LongSource()..pageFails = pageFails;
  LastScreens.bind(server, LastScreens(server, disk: MemoryLastScreenDisk()));
  final session = TermSession(server, pane);
  await tester.pumpWidget(MaterialApp(home: Scaffold(body: ConversationView(
    server: server, pane: pane, session: session, accent: Colors.blue, onTerminal: () {},
  ))));
  for (var i = 0; i < 10; i++) { await tester.pump(const Duration(milliseconds: 10)); }
  return (server, session);
}

Future<void> _close(WidgetTester tester, LongSource server, TermSession session) async {
  await tester.pumpWidget(const SizedBox());
  session.dispose();
  server.close();
}

/// 앞 쪽은 화면 스레드 밖에서 편다(진짜 isolate).
Future<void> _settle(WidgetTester tester, bool Function() ready) async {
  for (var i = 0; i < 50 && !ready(); i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump(const Duration(milliseconds: 10));
  }
  await tester.pump(const Duration(milliseconds: 10));
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final first = find.textContaining('very first question', findRichText: true);

  testWidgets('a short tail fills itself with earlier pages in order, one page at a time', (tester) async {
    final (server, session) = await _open(tester);
    await _settle(tester, () => first.evaluate().isNotEmpty);
    expect(find.text('앞 대화 보기'), findsNothing, reason: '처음까지 받았다');
    final top = tester.getTopLeft(first).dy;
    final mid = tester.getTopLeft(find.textContaining('middle answer', findRichText: true)).dy;
    final last = tester.getTopLeft(find.textContaining('latest answer', findRichText: true)).dy;
    expect(top, lessThan(mid));
    expect(mid, lessThan(last));
    expect(find.textContaining('latest answer', findRichText: true), findsOneWidget, reason: '끝 쪽과 꼬리가 겹쳐 서지 않는다');
    final third = server.end ~/ 3;
    expect(server.asked, [null, third * 2, third], reason: '끝 쪽부터 한 쪽씩');
    await _close(tester, server, session);
  });

  testWidgets('a failed earlier load leaves the button, shows the reason on a tap and can retry', (tester) async {
    final (server, session) = await _open(tester, pageFails: true);
    expect(find.textContaining('latest answer', findRichText: true), findsOneWidget);
    expect(find.text('기기 앱이 이전 버전이에요'), findsNothing, reason: '청하지 않은 받기는 말없이');
    await tester.tap(find.text('앞 대화 보기'));
    for (var i = 0; i < 5; i++) { await tester.pump(const Duration(milliseconds: 10)); }
    expect(find.text('기기 앱이 이전 버전이에요'), findsOneWidget);

    server.pageFails = false;
    await tester.tap(find.text('다시 받기'));
    await _settle(tester, () => first.evaluate().isNotEmpty);
    expect(first, findsOneWidget);
    await _close(tester, server, session);
  });
}
