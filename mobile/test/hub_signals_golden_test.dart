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
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_walk.dart';

const _states = [
  ('%1', 'kasa_suzu', '로그인 수정', {'status': 'working', 'busy_secs': 720}),
  ('%2', 'kasa_ame', '서버 감시', {'status': 'idle', 'background': ['Monitor 배포 감시']}),
  ('%3', 'kasa_kaze', '배포 확인', {'status': 'waiting', 'kind': 'permission'}),
  ('%4', 'kasa_tsuyu', '이미지 변환', {'status': 'idle', 'error': 'API Error'}),
  ('%5', 'kasa_kosame', '테스트 통과', {'status': 'idle'}),
  ('%6', 'kasa_suzu', '긴 대화 정리', {'status': 'compacting', 'compact_pct': 62}),
];

http.Response _sheet(String file, int frames, int ms) => http.Response.bytes(
  File('test/fixtures/$file').readAsBytesSync(), 200,
  headers: {'content-type': 'image/png', 'x-kasa-walk-frames': '$frames', 'x-kasa-walk-ms': '$ms'},
);

http.Response _answer(http.Request req) {
  final path = req.url.path;
  if (path.endsWith('term/walk/kasa_suzu.png')) return _sheet('walk_kasa_suzu.png', 6, 70);
  if (path.endsWith('term/pose/wave/kasa_kaze.png')) return _sheet('pose_wave.png', 4, 250);
  if (path.endsWith('term/pose/cheer/kasa_kosame.png')) return _sheet('pose_cheer.png', 4, 333);
  final Object body;
  if (path.endsWith('term/panes')) {
    body = [
      for (final (id, slug, title, state) in _states)
        {'id': id, 'name': slug, 'slug': slug, 'title': title, 'session': title, 'window': 0, 'cwd': '/w',
          'color': '#7c9cff', ...state},
    ];
  } else if (path.endsWith('term/notes')) {
    body = [
      {'id': 7, 'pane': '%5', 'character': '', 'kind': 'done', 'summary': '시험이 다 통과했어요', 'when': 1, 'read': false},
    ];
  } else if (path.endsWith('sessions')) {
    body = {'labels': ['개발팀']};
  } else if (path.endsWith('machines')) {
    body = {'machines': []};
  } else if (path.endsWith('windows')) {
    body = {
      'ok': true,
      'windows': [
        {'idx': 0, 'active': true, 'aspect': 1.9, 'panes': [
          for (final (i, s) in _states.indexed)
            {'surface_id': s.$1, 'x': (i % 3) * 33.33, 'y': (i ~/ 3) * 50, 'w': 33.33, 'h': 50},
        ]},
      ],
    };
  } else {
    return http.Response('', 404);
  }
  return http.Response(jsonEncode(body), 200, headers: {'content-type': 'application/json; charset=utf-8'});
}

void main() {
  setUpAll(loadInlineResultFonts);
  setUp(HubModel.clearCache);

  for (final (shape, size) in [
    (HubShape.map, const Size(390, 420)),
    (HubShape.list, const Size(390, 660)),
    // 아이패드 폭 — 같은 부품이 넓은 칸에서도 같은 말을 한다.
    (HubShape.map, const Size(744, 420)),
  ]) {
    final name = '${shape.name}_${size.width.toInt()}';
    testWidgets('상태 여섯이 테두리와 몸짓으로 갈린다 — $name', (tester) async {
      FlutterSecureStorage.setMockInitialValues({'hub.shape': shape.name});
      tester.view.physicalSize = size * 3;
      tester.view.devicePixelRatio = 3;
      addTearDown(tester.view.reset);
      final server = Server(Uri.parse('http://127.0.0.1:1/'), client: MockClient((r) async => _answer(r)));
      await tester.runAsync(() => Future.wait([
        walkSheets.load(server, 'kasa_suzu', null),
        walkSheets.load(server, 'kasa_kaze', null, motion: 'wave'),
        walkSheets.load(server, 'kasa_kosame', null, motion: 'cheer'),
      ]));
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(Brightness.dark),
        home: HubScreen(server: server, prefs: const HubPrefs(), onChangeAddress: () async {}),
      ));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 1300));
      await tester.runAsync(() async {
        for (final e in find.byType(Image).evaluate()) {
          await precacheImage((e.widget as Image).image, e);
        }
      });
      await tester.pump();
      final shown = {for (final f in tester.widgetList<SignalFrame>(find.byType(SignalFrame))) f.signal};
      expect(shown, {null, ...PaneSignal.values});
      expect(find.text('62%'), findsOneWidget);
      expect(find.text('12분'), findsOneWidget);
      expect(tester.widgetList<StudentWalk>(find.byType(StudentWalk)).map((w) => w.motion),
          unorderedEquals(['walk', 'wave', 'cheer', 'walk', 'wave']), reason: '부르는 칸이 있는 방은 방 아이콘도 손을 흔든다');
      await expectLater(find.byType(HubScreen), matchesGoldenFile('goldens/hub_signals_$name.png'));
    });
  }
}
