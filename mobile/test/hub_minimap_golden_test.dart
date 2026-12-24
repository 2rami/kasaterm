import 'dart:convert';

import 'inline_result_fonts.dart';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/harness_logo.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/main.dart';
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_walk.dart';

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

/// 허브를 [shape] 로 띄운다 — 허브는 목록과 배치도 중 하나만 보인다(`HubShape`).
Future<void> _pumpHub(WidgetTester tester, HubShape shape, {double height = 520}) async {
  FlutterSecureStorage.setMockInitialValues({'hub.shape': shape.name});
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
  // 칸 테두리가 상태를 말하고 일하는 중만 걷는 그림이다(design.md 「상태 테두리」). 걷기는 못 받아(404) 얼굴로 선다.
  testWidgets('허브 미니맵', (tester) async {
    await _pumpHub(tester, HubShape.map);
    // 지도 칸은 앞 탭(요이)을 보이고, 칸 글은 데스크톱 배치도 칸처럼 도는 표시를 뗀 창 이름이다.
    // 학생 이름은 글로 안 나온다.
    expect(find.text('탭 넘김 확인'), findsOneWidget);
    expect(find.text('권한 묻는 칸'), findsNWidgets(2), reason: '방 줄과 그 칸');
    expect(find.text('요이'), findsNothing);
    // 요이 칸은 제 백그라운드에 더해 뒤 탭의 스즈가 일하는 중이다 — 점선 테두리 하나. 권한 묻는 칸은 방 아이콘까지 부른다.
    expect(_signals(tester).nonNulls, unorderedEquals([PaneSignal.behind, PaneSignal.yours, PaneSignal.yours]));
    // 숨은 탭 학생은 지도 밑 「탭 안」 줄에, 별도창 학생은 「별도창」 줄에 선다.
    expect(find.text('탭 안'), findsOneWidget);
    expect(find.text('별도창'), findsOneWidget);
    await expectLater(
      find.byType(HubScreen),
      matchesGoldenFile('goldens/hub_minimap.png'),
    );
  });

  testWidgets('허브 목록', (tester) async {
    // 줄이 여섯이라 폰 한 화면 높이로 찍는다 — 뒤에서 도는 요이 줄이 아래에 있다.
    await _pumpHub(tester, HubShape.list, height: 844);
    // 목록 줄은 학생 이름 없이 세션 이름과 도는 시간만(데스크톱 사이드바 목록 줄과 같다).
    expect(find.text('스즈'), findsNothing);
    expect(find.text('폰 목록 줄'), findsOneWidget);
    expect(find.text('14분'), findsOneWidget);
    expect(find.text('shell'), findsWidgets);
    expect(find.byType(StudentWalk), findsOneWidget, reason: '일하는 스즈 줄');
    expect(_signals(tester).where((s) => s == PaneSignal.behind), hasLength(1), reason: '뒤에서 도는 요이 줄');
    // 캐릭터 없는 하네스 줄은 로고 — 일하는 나기 줄은 스파크가 움직인다.
    final rows = find.byWidgetPredicate((w) => '${w.key}'.contains('tile-'));
    expect(find.descendant(of: rows, matching: find.byType(HarnessLogo)), findsNWidgets(3));
    expect(find.byKey(const ValueKey('claude-spark-2')), findsOneWidget);
    await expectLater(
      find.byType(HubScreen),
      matchesGoldenFile('goldens/hub_list.png'),
    );
  });
}
