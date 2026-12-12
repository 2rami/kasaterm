import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/attachments.dart';
import 'package:kasaterm_mobile/screens/share_target.dart';
import 'package:kasaterm_mobile/server.dart';

Pane _pane(String id, String name, {String? machine}) =>
    Pane(id: id, name: name, title: '', status: 'idle', window: 0, cwd: '/w/kasaterm', harness: 'claude', machine: machine);

class _Server extends Server {
  _Server() : super(Uri.parse('https://example.com/'));

  @override
  Future<List<Pane>> panes({String? machine}) async => [
    _pane('%1', '세이아'),
    // 셸 칸은 받을 입력상자가 없다.
    const Pane(id: '%2', name: '', title: '', status: 'idle', window: 0, cwd: '/'),
  ];

  @override
  Future<List<Machine>> machines() async => [
    Machine(label: '맥북', online: true, panes: [_pane('%7', '아로나', machine: '맥북')]),
    Machine(label: '꺼진 기계', online: false, panes: [_pane('%9', '프라나', machine: '꺼진 기계')]),
  ];
}

void main() {
  testWidgets('받을 학생을 기계별로 늘어놓고, 고르면 그 학생을 돌려준다', (tester) async {
    Pane? picked;
    final server = _Server();
    await tester.pumpWidget(MaterialApp(
      home: Builder(
        builder: (context) => TextButton(
          onPressed: () async => picked = await Navigator.push<Pane>(
            context,
            MaterialPageRoute(
              builder: (_) => ShareTargetScreen(
                server: server,
                drop: const SharedDrop(text: '이거 봐', files: [LocalFile('a.png', '/t/a.png', image: true), LocalFile('b.pdf', '/t/b.pdf')]),
              ),
            ),
          ),
          child: const Text('열기'),
        ),
      ),
    ));
    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle();
    expect(find.text('사진 1장 · 파일 1개 · 이거 봐'), findsOneWidget);
    expect(find.text('이 기계'), findsOneWidget);
    expect(find.text('맥북'), findsOneWidget);
    expect(find.text('세이아'), findsOneWidget);
    expect(find.text('셸'), findsNothing);
    expect(find.text('프라나'), findsNothing, reason: '꺼진 기계는 받지 못한다');
    await tester.tap(find.text('아로나'));
    await tester.pumpAndSettle();
    expect(picked?.id, '%7');
    expect(picked?.machine, '맥북');
    server.close();
  });
}
