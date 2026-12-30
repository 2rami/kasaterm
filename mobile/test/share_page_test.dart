import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/hub_menu.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/conversation_view.dart' show ChatComposer, PaneView;
import 'package:kasaterm_mobile/screens/hub.dart';
import 'package:kasaterm_mobile/screens/share_page.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';
import 'package:kasaterm_mobile/share_link.dart';
import 'package:web_socket_channel/web_socket_channel.dart';

import 'mobile_terminal_qa_test.dart' show FixtureServer, FixtureSession, fixturePane;

class _Line implements ShareLine {
  final asked = <String>[];

  @override
  final access = ShareAccess();

  @override
  late final http.Client client = MockClient((request) async {
    asked.add('${request.method} ${request.url.path}');
    final body = switch (request.url.path) {
      '/term/panes' => [
        {'id': '%1', 'surface_key': 'a', 'window': 0, 'title': '바다 소개', 'name': '', 'status': 'idle', 'cwd': '/', 'harness': 'claude'},
      ],
      '/sessions' => {'labels': ['작업방']},
      '/windows' => {'windows': <Object>[]},
      '/machines' => {'machines': <Object>[]},
      '/mobile/me' => {'name': '', 'owner': false, 'machine': '회사 맥북'},
      _ => null,
    };
    return body == null ? http.Response('', 404) : http.Response.bytes(utf8.encode(jsonEncode(body)), 200, headers: {'content-type': 'application/json'});
  });

  @override
  WebSocketChannel socket(Uri uri) => throw UnimplementedError();
}

class _SharedServer extends FixtureServer {
  @override
  final ShareAccess share = ShareAccess()..apply({'state': 'open', 'scope': 'pane', 'allow': {'reply': false, 'touch': false}});
}

Widget _app(Widget home) => MaterialApp(theme: buildTheme(Brightness.dark), home: home);

void main() {
  setUp(() {
    HubModel.clearCache();
    FlutterSecureStorage.setMockInitialValues({});
  });

  void phone(WidgetTester tester) {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  testWidgets('허락 전에는 숫자만 보이고 아무것도 묻지 않는다', (tester) async {
    phone(tester);
    final line = _Line();
    await tester.pumpWidget(_app(SharePage(line: line)));
    expect(find.textContaining('컴퓨터에 붙는 중'), findsOneWidget);
    line.access.apply({'state': 'waiting', 'number': 47, 'scope': 'computer'});
    await tester.pump();
    expect(find.text('47'), findsOneWidget);
    expect(find.text('컴퓨터에서 허락해 주세요'), findsOneWidget);
    expect(line.asked, isEmpty);
    line.access.apply({'state': 'over', 'why': 'refused'});
    await tester.pump();
    expect(find.text('47'), findsNothing);
    expect(find.text('컴퓨터에서 거절했어요'), findsOneWidget);
  });

  testWidgets('끝난 까닭마다 다른 말을 한다', (tester) async {
    phone(tester);
    for (final (why, title) in [('taken', '다른 폰이 먼저 열었어요'), ('gone', '컴퓨터에 닿지 못했어요'), ('closed', '닫힌 링크예요')]) {
      await tester.pumpWidget(_app(ShareNotice.over(why)));
      expect(find.text(title), findsOneWidget);
    }
  });

  testWidgets('넓은 링크는 허브로 열리고, 고치는 단추가 없다', (tester) async {
    phone(tester);
    final line = _Line()..access.apply({'state': 'open', 'scope': 'computer', 'allow': {'reply': true, 'touch': false}});
    await tester.pumpWidget(_app(SharePage(line: line)));
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.byType(HubScreen), findsOneWidget);
    expect(find.text('답하기까지'), findsOneWidget);
    for (final item in HubMenuItem.values.where((item) => item != HubMenuItem.shape)) {
      expect(find.byTooltip(item.label), findsNothing, reason: item.name);
    }
    expect(line.asked.where((path) => !path.startsWith('GET ')), isEmpty);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('보기만이면 입력줄 대신 켜는 곳을 말하고, 켜면 입력줄이 선다', (tester) async {
    phone(tester);
    final server = _SharedServer();
    final pane = fixturePane('claude');
    final session = FixtureSession(server, pane);
    await tester.pumpWidget(_app(TerminalScreen(server: server, pane: pane, session: session, initialView: PaneView.chat)));
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('보기만'), findsOneWidget);
    expect(find.text('답하려면 컴퓨터에서 켜 주세요'), findsOneWidget);
    expect(find.byType(ChatComposer), findsNothing);
    expect(find.byTooltip('pane 닫기'), findsNothing);
    server.share.apply({'state': 'open', 'allow': {'reply': true, 'touch': false}});
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('답하기까지'), findsOneWidget);
    expect(find.byType(ChatComposer), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });
}
