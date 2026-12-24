import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/mark_motion.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/status_face.dart';

Pane _pane(String status, {String? kind, String? error, int? pct, List<String> background = const [], int? doneUntilMs}) => Pane(
  id: '%1', name: 'kasa_suzu', slug: 'kasa_suzu', title: '', status: status, kind: kind, error: error, compactPct: pct,
  background: background, doneUntilMs: doneUntilMs, window: 0, cwd: '/w', harness: 'claude', color: '#7c9cff',
);

void main() {
  Future<void> show(WidgetTester tester, Pane pane, {double size = 40, bool live = true}) => tester.pumpWidget(MaterialApp(
    home: Center(child: StatusFace(pane: pane, size: size, live: live, heroTag: 'face')),
  ));
  PaneSignal? ring(WidgetTester tester) => tester.widget<SignalFrame>(find.byType(SignalFrame)).signal;

  testWidgets('하는 중은 도는 테와 입력 점, 좁은 머리에서는 테만', (tester) async {
    await show(tester, _pane('working'));
    expect(find.byType(TurningRing), findsOneWidget);
    expect(find.byType(TypingDots), findsOneWidget);
    await show(tester, _pane('working'), size: 28);
    expect(find.byType(TurningRing), findsOneWidget);
    expect(find.byType(TypingDots), findsNothing);
  });

  testWidgets('확인·오류·압축·백그라운드는 방 아이콘과 같은 테와 표식', (tester) async {
    for (final (pane, want) in [
      (_pane('waiting', kind: 'permission'), PaneSignal.yours),
      (_pane('idle', error: 'API Error'), PaneSignal.trouble),
      (_pane('compacting', pct: 62), PaneSignal.compacting),
      (_pane('idle', background: ['배포 감시']), PaneSignal.behind),
    ]) {
      await show(tester, pane);
      expect(ring(tester), want);
      expect(tester.widget<SignalMark>(find.byType(SignalMark)).signal, want);
    }
  });

  testWidgets('일이 끝나면 완료 테가 섰다가 사라진다', (tester) async {
    await show(tester, _pane('working'));
    await show(tester, _pane('idle'));
    expect(ring(tester), PaneSignal.done);
    await tester.pumpWidget(const SizedBox());
    await show(tester, _pane('idle'));
    expect(ring(tester), isNull);
  });

  testWidgets('이어지거나 실패한 끝은 완료로 보이지 않는다', (tester) async {
    await show(tester, _pane('working'));
    await show(tester, _pane('idle', doneUntilMs: 0));
    expect(ring(tester), isNull);
  });

  testWidgets('쉬거나 연결이 끊기면 사진만 남고 자리는 그대로다', (tester) async {
    await show(tester, _pane('idle'));
    final rest = tester.getSize(find.byType(StatusFace));
    expect(ring(tester), isNull);
    expect(find.byType(SignalMark), findsNothing);
    await show(tester, _pane('working'), live: false);
    expect(find.byType(TurningRing), findsNothing);
    expect(tester.getSize(find.byType(StatusFace)), rest);
  });
}
