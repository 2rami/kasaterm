import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/pane_signal.dart';
import 'package:kasaterm_mobile/room_faces.dart';
import 'package:kasaterm_mobile/screens/pad_split.dart';
import 'package:kasaterm_mobile/screens/terminal.dart';
import 'package:kasaterm_mobile/server.dart';

import 'mobile_terminal_qa_test.dart' show loadFonts;
import 'view_swipe_test.dart' show SwipeServer, SwipeSession;

Pane _pane(String id, {String status = 'idle', String? kind}) =>
    Pane(id: id, name: '츠유', title: '일 $id', status: status, kind: kind, window: 0, cwd: '/', harness: 'claude');

PaneRect _rect(String surface, int x, int y, {List<String> tabs = const [], int? active}) =>
    PaneRect(surface: surface, x: x, y: y, w: 50, h: 50, tabs: tabs, tabActive: active);

class _Host implements RoomHost {
  _Host(this.mates);

  List<Pane> mates;
  final visited = <String>[];
  final changes = ValueNotifier(0);

  @override
  Listenable get roomChanges => changes;
  @override
  List<Pane> roomMates(String viewKey) => mates;
  @override
  Set<String> get unseenMates => const {};
  @override
  void visitMate(Pane pane) => visited.add(pane.id);
  @override
  void arrived(Pane pane) {}
}

Widget _screen(Pane pane) {
  final server = SwipeServer();
  return TerminalScreen(key: ValueKey(pane.viewKey), server: server, pane: pane, session: SwipeSession(server, pane));
}

Future<void> _pump(WidgetTester tester, Size size, Widget home, {double keyboard = 0}) async {
  tester.view
    ..physicalSize = size
    ..devicePixelRatio = 1
    ..viewInsets = FakeViewPadding(bottom: keyboard);
  addTearDown(tester.view.reset);
  await tester.pumpWidget(MaterialApp(home: home));
  await tester.pump(const Duration(milliseconds: 400));
}

void main() {
  setUpAll(loadFonts);
  setUp(TerminalScreen.forgetDrafts);

  _Host host(List<Pane> mates) {
    final host = _Host(mates);
    RoomHost.current = host;
    addTearDown(() => RoomHost.current = null);
    return host;
  }

  test('같은 방의 다른 칸은 배치 차례로, 한 자리의 탭은 앞 탭만', () {
    final panes = [for (final id in ['%1', '%2', '%3', '%4', '%5', '%6']) _pane(id)];
    final room = HubRoom(title: '방', panes: panes, rects: [
      _rect('%4', 50, 50),
      _rect('%1', 0, 0),
      _rect('%2', 50, 0, tabs: ['%2', '%3'], active: 1),
    ]);
    List<String> ids(String of) => [for (final p in room.mates(panes.firstWhere((p) => p.id == of).viewKey)) p.id];
    expect(ids('%1'), ['%3', '%4', '%5', '%6'], reason: '자리를 모르는 칸은 뒤에');
    expect(ids('%2'), ['%1', '%4', '%5', '%6'], reason: '뒤 탭을 열어도 제 자리는 빠진다');
    expect(HubRoom(title: '방', panes: [panes.first]).mates(panes.first.viewKey), isEmpty);
  });

  testWidgets('폰은 제목 아래 한 줄로 서고, 누르면 그 칸으로 간다', (tester) async {
    final h = host([_pane('%2'), _pane('%3', status: 'waiting', kind: 'question')]);
    await _pump(tester, const Size(390, 844), _screen(_pane('%1')));
    final row = tester.getRect(find.byType(RoomFaces));
    expect(row.width, 390);
    expect(row.height, RoomFaces.extent);
    expect(find.descendant(of: find.byType(RoomFaces), matching: find.byType(CellMark)), findsOneWidget,
        reason: '그림표는 부르는 칸에만');
    await tester.tap(find.byTooltip('일 %3'));
    expect(h.visited, ['%3']);

    h.mates = const [];
    h.changes.value++;
    await tester.pump();
    expect(find.byType(RoomFaces), findsNothing, reason: '혼자 남은 방에는 줄이 없다');
  });

  testWidgets('자판이 뜨면 글에 자리를 내준다', (tester) async {
    host([_pane('%2')]);
    await _pump(tester, const Size(390, 844), _screen(_pane('%1')), keyboard: 320);
    expect(find.byType(RoomFaces), findsNothing);
  });

  testWidgets('아이패드는 목록을 접었을 때만 오른쪽에 선다', (tester) async {
    host([_pane('%2'), _pane('%3')]);
    await _pump(tester, const Size(1376, 1032), const PadSplit(list: SizedBox.expand()));
    PadSplit.open('a', (_) => _screen(_pane('%1')));
    await tester.pump(const Duration(milliseconds: 600));
    await tester.pump(const Duration(milliseconds: 600));
    expect(find.byType(RoomFaces), findsNothing, reason: '배치도가 옆에 보인다');

    await tester.tap(find.byTooltip('목록 접기'));
    await tester.pump(const Duration(milliseconds: 600));
    await tester.pump(const Duration(milliseconds: 600));
    final strip = tester.getRect(find.byType(RoomFaces));
    expect(strip.width, RoomFaces.extent);
    expect(strip.right, 1376);
  });

  testWidgets('옆 칸에 다녀와도 쓰던 글이 남는다', (tester) async {
    host([_pane('%2')]);
    await _pump(tester, const Size(390, 844), _screen(_pane('%1')));
    await tester.enterText(find.byType(TextField).last, '쓰던 글');
    await tester.pumpWidget(MaterialApp(home: _screen(_pane('%2'))));
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('쓰던 글'), findsNothing);
    await tester.pumpWidget(MaterialApp(home: _screen(_pane('%1'))));
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('쓰던 글'), findsOneWidget);
  });
}
