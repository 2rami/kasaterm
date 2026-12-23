import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/mark_motion.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/server.dart';

Pane pane({List<String> background = const [], List<String> subagents = const [], String status = 'idle'}) => Pane(
  id: '%1',
  name: '시오',
  title: '',
  status: status,
  window: 0,
  cwd: '/',
  background: background,
  subagents: subagents,
);

Future<void> show(WidgetTester tester, Pane p, {double width = 200, bool still = false, bool shown = true}) => tester.pumpWidget(
  MaterialApp(
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: still),
      child: TickerMode(
        enabled: shown,
        child: Center(child: SizedBox(width: width, child: CellMark.of(p, paneSignalOf(p, behindTab: true)))),
      ),
    ),
  ),
);

/// 도는 일은 이름으로 적고, 도는 그림만 움직인다(docs/design.md 「상태 테두리」).
void main() {
  testWidgets('뒤에서 도는 칸은 그 일의 이름과 나머지 개수', (tester) async {
    await show(tester, pane(background: ['배포 감시\n자세한 말', ' '], subagents: ['검토']));
    expect(find.text('배포 감시'), findsOneWidget);
    expect(find.text(' +1'), findsOneWidget);
    expect(find.text('백그라운드'), findsNothing);
    await show(tester, pane());
    expect(find.text('뒤 탭'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('좁으면 이름을 잘라 적고, 더 좁으면 그림만', (tester) async {
    final p = pane(background: ['Watch until the preview build is published', '둘째']);
    await show(tester, p, width: 80);
    expect(tester.getRect(find.textContaining('Watch')).width, lessThanOrEqualTo(80));
    expect(find.text(' +1'), findsNothing);
    await show(tester, p, width: 40);
    expect(find.textContaining('Watch'), findsNothing);
    expect(find.byType(MovingMark), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('그림은 도는 동안만 움직인다 — 동작 줄이기와 안 보이는 탭에서는 멈춘다', (tester) async {
    Future<bool> moves({bool still = false, bool shown = true}) async {
      await tester.pumpWidget(const SizedBox());
      await show(tester, pane(status: 'working'), still: still, shown: shown);
      await tester.pump();
      expect(tester.binding.hasScheduledFrame, isFalse);
      // 프레임을 그리지 않고 시계만 넘긴다.
      await tester.binding.delayed(const Duration(milliseconds: 200));
      return tester.binding.hasScheduledFrame;
    }

    expect(await moves(), isTrue);
    expect(await moves(still: true), isFalse);
    expect(await moves(shown: false), isFalse);
    await tester.pumpWidget(const SizedBox());
  });
}
