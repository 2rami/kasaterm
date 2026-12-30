import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/attachments.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_prefs.dart';
import 'package:kasaterm_mobile/screens/hub_rooms.dart';
import 'package:kasaterm_mobile/screens/share_target.dart';
import 'package:kasaterm_mobile/server.dart';

http.Response _answer(http.Request req) {
  final path = req.url.path;
  http.Response json(Object body) =>
      http.Response(jsonEncode(body), 200, headers: {'content-type': 'application/json; charset=utf-8'});
  Map<String, Object?> pane(String id, String name, String title, {String? harness = 'claude', String? mirror}) => {
    'id': id, 'name': name, 'title': title, 'session': title, 'status': 'idle', 'window': 0, 'cwd': '/w', 'harness': ?harness, 'mirror_of': ?mirror,
  };
  final remote = path.contains('/m/');
  if (path.endsWith('term/panes')) {
    return json(remote
        ? [pane('%7', '쿠모', '카드 색 정리')]
        : [pane('%1', '츠유', '첫 화면'), pane('%2', '', '', harness: null)]);
  }
  if (path.endsWith('sessions')) return json({'labels': [remote ? '미니 방' : '카사텀']});
  if (path.endsWith('machines')) {
    return json({'machines': [
      {'label': '맥미니', 'online': true, 'machine_id': 'mini', 'route': '~mini'},
      {'label': '꺼진 맥', 'online': false, 'machine_id': 'off', 'route': '~off'},
    ]});
  }
  if (path.endsWith('windows')) {
    Map<String, Object?> cell(String id, num x, num w) => {'surface_id': id, 'x': x, 'y': 0, 'w': w, 'h': 100};
    return json({'ok': true, 'windows': [
      {'idx': 0, 'active': true, 'aspect': 1.9, 'panes': remote ? [cell('%7', 0, 100)] : [cell('%1', 0, 50), cell('%2', 50, 50)]},
    ]});
  }
  return http.Response('', 404);
}

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  Future<Pane? Function()> open(WidgetTester tester) async {
    Pane? picked;
    final server = Server(Uri.parse('http://127.0.0.1:1/'), client: MockClient((r) async => _answer(r)));
    addTearDown(server.close);
    await tester.pumpWidget(MaterialApp(
      builder: (context, child) => MediaQuery(data: MediaQuery.of(context).copyWith(disableAnimations: true), child: child!),
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () async => picked = await Navigator.push<Pane>(
            context,
            MaterialPageRoute(
              builder: (_) => ShareTargetScreen(
                server: server,
                prefs: const HubPrefs(scope: 'share'),
                drop: const SharedDrop(text: '이거 봐', files: [LocalFile('a.png', '/t/a.png', image: true), LocalFile('b.pdf', '/t/b.pdf')]),
              ),
            ),
          ),
          child: const Text('열기'),
        ),
      ),
    ));
    await tester.tap(find.text('열기'));
    for (var i = 0; i < 12; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    return () => picked;
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  testWidgets('방의 나뉜 모양 그대로 서고, 셸 칸은 눌리지 않는다', (tester) async {
    final picked = await open(tester);
    expect(find.text('사진 1장 · b.pdf'), findsOneWidget);
    expect(find.text('이거 봐'), findsOneWidget);
    expect(find.text('카사텀'), findsOneWidget);
    expect(find.byType(HubCell), findsNWidgets(2));
    await tester.tap(find.byType(HubCell).last, warnIfMissed: false);
    await settle(tester);
    expect(picked(), isNull, reason: '셸에는 받을 입력상자가 없다');
    await tester.tap(find.text('첫 화면'));
    await settle(tester);
    expect(picked()?.id, '%1');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('다른 기기로 바꿔 그 기기의 칸을 고른다', (tester) async {
    final picked = await open(tester);
    expect(find.text('카드 색 정리'), findsNothing);
    await tester.tap(find.text('맥미니'));
    await settle(tester);
    await tester.tap(find.text('카드 색 정리'));
    await settle(tester);
    expect(picked()?.machine, '~mini');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('꺼진 기기에는 보낼 수 없다고 말한다', (tester) async {
    await open(tester);
    await tester.tap(find.text('꺼진 맥'));
    await settle(tester);
    expect(find.text('지금 닿지 않는 기기예요'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
