import 'dart:convert';

import 'inline_result_fonts.dart';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/harness_logo.dart';
import 'package:kasaterm_mobile/glyphs.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/main.dart';
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/server.dart';

/// 허브가 서버에 묻는 것마다 한 방 세 학생을 답한다 — 미니맵이 방 아래 붙는 모양을 굳힌다.
http.Response _answer(http.Request req) {
  final path = req.url.path;
  Object body;
  if (path.endsWith('term/panes')) {
    body = [
      {
        'id': '%1',
        'name': '스즈',
        'slug': 'kasa_ame',
        'title': '폰 미니맵',
        'session': '폰 목록 줄',
        'status': 'working',
        'busy_secs': 14 * 60,
        'window': 0,
        'cwd': '/w',
        'color': '#7c9cff',
      },
      {
        'id': '%2',
        'name': '니지',
        // 테마 캐릭터 없이 도는 하네스 칸 — 얼굴 자리에 그 로고가 선다.
        'harness': 'claude',
        'title': '◐ 권한 묻는 칸',
        'status': 'waiting',
        'kind': 'permission',
        'window': 0,
        'cwd': '/w',
        'color': '#ff9c7c',
      },
      {
        'id': '%3',
        'name': '',
        'title': '',
        'status': '',
        'window': 0,
        'cwd': '/w/shell',
      },
      // 스즈 자리의 둘째 탭 — 칸을 좌우로 넘겨 본다.
      {
        'id': '%6',
        'name': '요이',
        'slug': 'kasa_tsuyu',
        'title': '✳ 탭 넘김 확인',
        'status': 'idle',
        // 뒤에서 도는 일만 있다 — 지도 칸·목록 줄 얼굴 모서리에 점이 선다.
        'background': ['Monitor 배포 감시'],
        'window': 0,
        'cwd': '/w',
        'color': '#7cc4ff',
      },
      // 탭 안에 숨은 학생 — 옛 서버는 배치에 탭을 안 실어 어느 칸에도 없다.
      {
        'id': '%4',
        'name': '츠유',
        'harness': 'codex',
        'title': '',
        'status': 'waiting',
        'kind': 'question',
        'window': 0,
        'cwd': '/w',
        'color': '#b48cff',
      },
      // 별도 OS 창으로 뗀 학생 — 방은 그대로, 배치 칸엔 없다.
      {
        'id': '%7',
        'name': '나기',
        // 둘째 claude 로고 칸이라 순번 변형색이고, 일하는 중이라 스파크가 움츠러든다.
        'harness': 'claude',
        'title': '',
        'status': 'working',
        'window': 0,
        'cwd': '/w',
        'color': '#ffd27c',
        'undocked': true,
      },
    ];
  } else if (path.endsWith('sessions')) {
    body = {
      'labels': ['개발팀'],
    };
  } else if (path.endsWith('machines')) {
    body = {'machines': []};
  } else if (path.endsWith('windows')) {
    body = {
      'ok': true,
      'windows': [
        {
          'idx': 0,
          'active': true,
          'aspect': 1.9,
          'panes': [
            {
              'surface_id': '%1',
              'x': 0,
              'y': 0,
              'w': 60,
              'h': 100,
              'tabs': ['%1', '%6'],
              'tab_active': 1,
            },
            {'surface_id': '%2', 'x': 60, 'y': 0, 'w': 40, 'h': 55},
            {'surface_id': '%3', 'x': 60, 'y': 55, 'w': 20, 'h': 45},
            // 목록에 없는 pane(맨 셸) — 빈 상자가 아니라 터미널 글리프로.
            {'surface_id': '%5', 'x': 80, 'y': 55, 'w': 20, 'h': 45},
          ],
        },
      ],
    };
  } else {
    return http.Response('', 404);
  }
  return http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
}

Future<void> _pumpHub(WidgetTester tester, {double height = 520}) async {
  FlutterSecureStorage.setMockInitialValues({});
  tester.view.physicalSize = Size(390 * 3, height * 3);
  tester.view.devicePixelRatio = 3;
  addTearDown(tester.view.reset);
  final server = Server(
    Uri.parse('http://127.0.0.1:1/'),
    client: MockClient((r) async => _answer(r)),
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: buildTheme(Brightness.light),
      home: HubScreen(server: server, prefs: const HubPrefs(), onChangeAddress: () async {}),
    ),
  );
  await tester.pump();
  // 떠오르기(Appear)가 끝난 뒤를 찍는다 — 중간 프레임을 골든으로 굳히면 안 된다.
  await tester.pump(const Duration(milliseconds: 1200));
  // 번들 얼굴 그림은 진짜 시간에서 풀린다 — 가짜 시계에 두면 얼굴 자리가 비어 점만 뜬다.
  await tester.runAsync(() async {
    for (final e in find.byType(Image).evaluate()) {
      await precacheImage((e.widget as Image).image, e);
    }
  });
  await tester.pump();
  expect(find.text('개발팀'), findsOneWidget);
}

List<PaneSignal?> _signals(WidgetTester tester) =>
    [for (final f in tester.widgetList<SignalFrame>(find.byType(SignalFrame))) f.signal];

void main() {
  setUpAll(loadInlineResultFonts);
  setUp(HubModel.clearCache);
  setUp(() => logoClock = () => const Duration(milliseconds: 90 * 2));
  tearDown(() => logoClock = () => Duration(microseconds: DateTime.now().microsecondsSinceEpoch));
  testWidgets('방의 칸은 실제로 나뉜 모양 그대로 선다', (tester) async {
    await _pumpHub(tester);
    // 칸은 앞 탭(요이)을 보이고, 칸 글은 데스크톱 칸처럼 도는 표시를 뗀 창 이름이다. 학생 이름은 글로 안 나온다.
    expect(find.text('탭 넘김 확인'), findsOneWidget);
    expect(find.text('권한 묻는 칸'), findsOneWidget, reason: '하는 일은 한 번만 적는다');
    expect(find.text('요이'), findsNothing);
    expect(
      _signals(tester).nonNulls,
      unorderedEquals([PaneSignal.behind, PaneSignal.yours, PaneSignal.yours]),
      reason: '부르는 칸 둘은 실선, 뒤에서 도는 칸은 점선',
    );
    // 배치에 자리가 없는 숨은 탭·별도창 학생도 아래에 칸으로 선다.
    expect(find.byIcon(Glyphs.open_in_new), findsOneWidget);
    // 캐릭터 없는 하네스 칸은 로고다.
    expect(find.byType(HarnessLogo), findsWidgets);
    await expectLater(
      find.byType(HubScreen),
      matchesGoldenFile('goldens/hub_minimap.png'),
    );
  });

  testWidgets('목록으로 바꾸면 탭까지 한 줄씩 서고, 고른 모양은 다음에 켤 때도 남는다', (tester) async {
    await _pumpHub(tester, height: 640);
    await tester.tap(find.byKey(const Key('hub-menu-shape')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 600));
    final rows = [for (final c in tester.widgetList<HubCell>(find.byType(HubCell))) (c.row, c.pane?.id)];
    // 앞 탭 뒤에 있던 스즈(%1)도 제 줄이 있다. 목록에 없는 맨 셸(%5)은 이름이 없어 줄도 없다.
    expect(rows, [(true, '%1'), (true, '%6'), (true, '%2'), (true, '%3'), (true, '%4'), (true, '%7')]);
    expect(find.textContaining('요이'), findsOneWidget);
    expect((await const HubPrefs().load()).list, isTrue);
    await expectLater(find.byType(HubScreen), matchesGoldenFile('goldens/hub_list.png'));
    await tester.tap(find.byKey(const Key('hub-menu-shape')));
    await tester.pump();
    expect(tester.widgetList<HubCell>(find.byType(HubCell)).any((c) => c.row), isFalse);
  });
}
