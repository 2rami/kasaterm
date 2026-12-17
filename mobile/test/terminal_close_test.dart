import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/conversation_view.dart' show PaneView;
import 'package:kasaterm_mobile/screens/terminal.dart';

import 'mobile_terminal_qa_test.dart' show FixtureServer, FixtureSession, fixturePane;

class _ClosingServer extends FixtureServer {
  final closed = <String>[];

  @override
  Future<void> closePane(String pane, {String? machine}) async => closed.add(pane);
}

void main() {
  testWidgets('칸 화면의 닫기는 허브와 같은 닫기 길 — 묻고, 닫으면 허브로', (tester) async {
    tester.view.physicalSize = const Size(402, 874);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final server = _ClosingServer();
    final pane = fixturePane('claude');
    final session = FixtureSession(server, pane);
    await tester.pumpWidget(
      MaterialApp(
        theme: buildTheme(Brightness.dark),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (_) => TerminalScreen(server: server, pane: pane, session: session, initialView: PaneView.terminal),
              ),
            ),
            child: const Text('허브'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('허브'));
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('pane 닫기'));
    await tester.pumpAndSettle();
    expect(find.text('이 칸을 닫을까요?'), findsOneWidget);
    await tester.tap(find.text('취소'));
    await tester.pumpAndSettle();
    expect(server.closed, isEmpty);
    expect(find.byType(TerminalScreen), findsOneWidget);

    await tester.tap(find.byTooltip('pane 닫기'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, '칸 닫기'));
    await tester.pumpAndSettle();
    expect(server.closed, ['%7']);
    expect(find.byType(TerminalScreen), findsNothing, reason: '닫으면 허브로 돌아간다');
    expect(find.text('허브'), findsOneWidget);
  });
}
