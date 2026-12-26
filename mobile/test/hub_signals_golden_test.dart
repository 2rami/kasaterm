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

  // 아이패드 폭에서도 같은 부품이 같은 말을 한다.
  for (final size in const [Size(390, 420), Size(744, 420)]) {
    final name = '${size.width.toInt()}';
    testWidgets('상태 여섯이 그림과 낱말로 갈리고 색은 부르는 칸에만 선다 — $name', (tester) async {
      FlutterSecureStorage.setMockInitialValues({});
      tester.view.physicalSize = size * 3;
      tester.view.devicePixelRatio = 3;
      addTearDown(tester.view.reset);
      final server = Server(Uri.parse('http://127.0.0.1:1/'), client: MockClient((r) async => _answer(r)));
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(Brightness.dark),
        // 걷는 그림이 어느 걸음에 찍힐지는 그림을 받는 때에 달려 있다 — 첫 걸음에 세워 비교한다.
        builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(disableAnimations: true), child: child!),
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
      // 걷는 그림은 진짜 시간으로 풀린다 — 기계가 바쁘면 얼굴이 선 채 찍히므로 올 때까지 기다린다.
      final walked = find.descendant(of: find.byType(StudentWalk), matching: find.byType(RawImage));
      for (var i = 0; i < 100 && walked.evaluate().isEmpty; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
        await tester.pump();
      }
      expect(walked, findsOneWidget);
      final framed = {for (final f in tester.widgetList<SignalFrame>(find.byType(SignalFrame))) f.signal};
      expect(framed, {null, PaneSignal.yours, PaneSignal.trouble, PaneSignal.compacting, PaneSignal.behind});
      expect(find.text('62%'), findsOneWidget);
      expect(find.text('12분'), findsOneWidget);
      for (final word in ['확인', '오류', '완료']) {
        expect(find.text(word), findsOneWidget);
      }
      expect(find.byType(StudentWalk), findsOneWidget, reason: '하는 중인 칸만 걷고 나머지는 얼굴이 가만히 있다');
      await expectLater(find.byType(HubScreen), matchesGoldenFile('goldens/hub_signals_$name.png'));
    });
  }
}
