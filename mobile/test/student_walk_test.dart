import 'dart:convert';
import 'dart:io';

import 'inline_result_fonts.dart';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/main.dart';
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_walk.dart';
import 'package:kasaterm_mobile/term_session.dart';

/// 데스크톱 `/term/walk` 가 주는 꼴 그대로 — 사이드바 프레임(합집합 크롭)을 가로로 이은 여섯 장.
final _sheet = File('test/fixtures/walk_kasa_suzu.png').readAsBytesSync();

http.Response? _walk(http.Request req) {
  final path = req.url.path;
  if (path.endsWith('term/walk/kasa_suzu.png')) {
    return http.Response.bytes(_sheet, 200, headers: {
      'content-type': 'image/png',
      'x-kasa-walk-frames': '6',
      'x-kasa-walk-ms': '140',
    });
  }
  // 프레임 수를 안 실은 답 — 시트를 몇 장으로 자를지 모르니 걷지 않는다.
  if (path.endsWith('term/walk/bare.png')) {
    return http.Response.bytes(_sheet, 200, headers: {'content-type': 'image/png'});
  }
  return null;
}

Server _server([http.Response Function(http.Request)? rest]) => Server(
  Uri.parse('http://127.0.0.1:1/'),
  client: MockClient((r) async => _walk(r) ?? rest?.call(r) ?? http.Response('', 404)),
);

http.Response _json(Object body) =>
    http.Response(jsonEncode(body), 200, headers: {'content-type': 'application/json'});

void main() {
  setUpAll(loadInlineResultFonts);

  test('걷기 시트는 프레임 수·간격과 함께 오고, 옛 서버·헤더 없는 답은 얼굴로 돌린다', () async {
    final server = _server();
    final got = await server.walkSheet('kasa_suzu');
    expect(got, isNotNull);
    expect((got!.frames, got.frameMs), (6, 140));
    expect(got.png, _sheet);
    expect(await server.walkSheet('old'), isNull, reason: '길이 없는 옛 서버는 404');
    expect(await server.walkSheet('bare'), isNull);
    // 다른 기기 칸은 그 기기로 건너가는 문으로 묻는다 — 얼굴(`avatar`)과 같은 길.
    expect(server.walk('kasa_suzu', machine: 'mini').path, '/m/mini/term/walk/kasa_suzu.png');
  });

  testWidgets('받기 전엔 얼굴, 받으면 사이드바 박자로 걷고 움직임 줄이기에선 첫 걸음에 선다', (tester) async {
    final server = _server();
    final sheets = WalkSheets();
    Widget walker(String slug, {bool still = false}) => MaterialApp(
      home: MediaQuery(
        data: MediaQueryData(disableAnimations: still),
        child: Center(
          child: StudentWalk(
            server: server,
            slug: slug,
            size: 30,
            fallback: const Text('얼굴'),
            sheets: sheets,
          ),
        ),
      ),
    );
    // 그림 풀기는 가짜 시계로는 안 끝난다 — 받기를 실제 시간 쪽에서 시작만 해 두고, 위젯은 그 받기를 기다린다.
    late Future<WalkSheet?> kasa_suzu, old;
    await tester.runAsync(() async {
      kasa_suzu = sheets.load(server, 'kasa_suzu', null);
      old = sheets.load(server, 'old', null);
    });
    await tester.pumpWidget(walker('kasa_suzu'));
    expect(find.text('얼굴'), findsOneWidget);
    final sheet = (await tester.runAsync(() => kasa_suzu))!;
    expect(sheet.frames, hasLength(6));
    expect({for (final f in sheet.frames) (f.width, f.height)}, {(248, 468)});
    await tester.pump();
    expect(find.text('얼굴'), findsNothing);
    final frames = sheet.frames;
    RawImage shown() => tester.widget<RawImage>(find.byType(RawImage));
    expect(shown().image, frames[0]);
    expect(shown().alignment, Alignment.bottomCenter);
    expect(tester.getSize(find.byType(RawImage)), const Size(30, 30));
    await tester.pump(const Duration(milliseconds: 150));
    expect(shown().image, frames[1]);
    await tester.pump(const Duration(milliseconds: 140 * 5));
    expect(shown().image, frames[0], reason: '여섯 걸음이 한 바퀴');

    await tester.pumpWidget(walker('kasa_suzu', still: true));
    await tester.pump(const Duration(milliseconds: 500));
    expect(shown().image, frames[0]);

    // 걷기 그림이 없는 학생·옛 서버 — 받기를 끝내도 얼굴 그대로다.
    expect(await tester.runAsync(() => old), isNull);
    await tester.pumpWidget(walker('old'));
    await tester.pump();
    expect(find.text('얼굴'), findsOneWidget);
    expect(find.byType(RawImage), findsNothing);
  });

  testWidgets('대화 보기 — 하는 중 줄의 학생이 걷는다', (tester) async {
    tester.view.physicalSize = const Size(390 * 3, 360 * 3);
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    final raw = [
      {
        'type': 'user', 'sessionId': 's1', 'timestamp': '2026-11-13T03:10:00Z',
        'message': {'role': 'user', 'content': '폰에서도 걷게 해 줘'},
      },
    ].map(jsonEncode).join('\n');
    final server = _server((req) => req.url.path.endsWith('transcript-raw')
        ? _json({'ok': true, 'raw': raw, 'offset': 10, 'reset': true})
        : http.Response('', 404));
    const pane = Pane(
      id: '%1',
      name: '스즈',
      slug: 'kasa_suzu',
      title: '',
      status: 'working',
      window: 0,
      cwd: '/m',
      doing: 'Bash flutter test',
    );
    final session = TermSession(server, pane)..state = TermState.connected;
    await tester.runAsync(() => walkSheets.load(server, 'kasa_suzu', null));
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(Brightness.light),
        home: Scaffold(
          appBar: AppBar(title: const Text('스즈')),
          body: ConversationView(
            server: server,
            pane: pane,
            session: session,
            accent: const Color(0xff7c9cff),
            onTerminal: () {},
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    expect(find.text('하는 중'), findsOneWidget);
    expect(find.byType(StudentWalk), findsOneWidget);
    expect(find.descendant(of: find.byType(StudentWalk), matching: find.byType(RawImage)), findsOneWidget);
    await expectLater(find.byType(Scaffold), matchesGoldenFile('goldens/conversation_walk.png'));
    await tester.pumpWidget(const SizedBox());
    session.dispose();
  });
}
