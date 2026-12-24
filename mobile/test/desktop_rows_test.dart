import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/screens/desktop_settings.dart';
import 'package:kasaterm_mobile/server.dart';

void main() {
  testWidgets('데스크톱이 설명해 준 줄을 그대로 그리고, 고른 값을 그 줄 이름으로 돌려보낸다', (tester) async {
    tester.view.physicalSize = const Size(1200, 4000);
    addTearDown(tester.view.reset);
    var volume = 40;
    var mark = 'rain';
    var sound = true;
    final sent = <Map<String, Object?>>[];
    final server = Server(
      Uri.parse('http://127.0.0.1:1/'),
      client: MockClient((r) async {
        if (r.url.path.endsWith('settings/action')) {
          final body = (jsonDecode(r.body) as Map).cast<String, Object?>();
          sent.add(body);
          if (body['id'] == 'notify.sound') sound = body['label'] == 'true';
          if (body['id'] == 'work.mark') mark = '${body['label']}';
          return http.Response('{"ok":true}', 200, headers: {'content-type': 'application/json'});
        }
        return http.Response.bytes(
          utf8.encode(jsonEncode({
            'rows': [
              {'group': 'PC 알림', 'id': 'notify.sound', 'title': '소리', 'kind': 'toggle', 'value': sound},
              {'group': 'PC 알림', 'id': 'notify.volume', 'title': '음량', 'kind': 'slider', 'value': volume, 'range': [0, 100, 5], 'unit': '%'},
              {'group': '창과 움직임', 'id': 'work.mark', 'title': '작업 중 표시', 'kind': 'choice', 'value': mark, 'choices': [['rain', '비'], ['bar', '프로세스바']]},
              {'group': '창과 움직임', 'id': 'next', 'title': '모르는 줄', 'kind': 'color', 'value': '#fff'},
            ],
          })),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    await tester.pumpWidget(MaterialApp(home: DesktopSettingsScreen(server: server, title: '맥북')));
    await tester.pumpAndSettle();
    expect(find.text('PC 알림'), findsOneWidget);
    expect(find.text('40%'), findsOneWidget);
    expect(find.text('비'), findsOneWidget);
    expect(find.text('모르는 줄'), findsNothing);

    await tester.tap(find.widgetWithText(SwitchListTile, '소리'));
    await tester.pumpAndSettle();
    expect((sent.last['action'], sent.last['id'], sent.last['label']), ('row', 'notify.sound', 'false'));

    await tester.tap(find.text('작업 중 표시'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('프로세스바').last);
    await tester.pumpAndSettle();
    expect((sent.last['id'], sent.last['label']), ('work.mark', 'bar'));
    expect(find.text('프로세스바'), findsOneWidget);

    volume = 45;
    await tester.drag(find.byType(Slider), const Offset(300, 0));
    await tester.pumpAndSettle();
    expect(sent.last['id'], 'notify.volume');
    expect(int.parse('${sent.last['label']}') % 5, 0);
  });
}
