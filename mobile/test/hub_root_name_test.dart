import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/hub_snapshot.dart';
import 'package:kasaterm_mobile/server.dart';

import 'conversation_fixtures.dart';

Pane _pane(String id, String route) =>
    Pane(id: id, name: '미쿠', title: '작업', status: 'idle', window: 0, cwd: '/w', machine: route);

/// 계정 관문처럼 기준 기기가 바뀌는 서버 — [hub] 가 지금 관문이 고른 기기다.
class _Gate extends Server {
  _Gate() : super(Uri.parse('http://127.0.0.1:9/'));

  static const names = {'mac': '모묘모의 MacBook Pro', 'desk': '2R4MI'};
  String hub = 'mac';

  @override
  Future<List<Pane>> panes({String? machine}) async => [_pane('%0', '~$hub')];

  @override
  Future<List<String>> sessions() async => ['방'];

  @override
  Future<List<WindowLayout>> windows({String? machine}) async => const [];

  @override
  Future<List<Machine>> machines() async => const [];

  @override
  Future<List<Note>> notes({String? machine}) async => const [];

  @override
  Future<String?> machineId() async => hub;

  @override
  Future<Me> me() async => Me(name: 'miku', owner: true, machine: names[hub]);

  @override
  Future<Changes> changes({String? machine, required int since, int wait = Changes.longPollSecs}) =>
      Completer<Changes>().future;
}

void main() {
  setUp(HubModel.clearCache);

  test('기준 칸 줄의 route 에서 기기 id 를 읽는다', () {
    expect(HubModel.rootIdOf([_pane('%0', '~abc')]), 'abc');
    expect(HubModel.rootIdOf([_pane('%0', 'mini')]), isNull, reason: '주소 연결 줄');
    expect(HubModel.rootIdOf(const []), isNull);
    expect(HubModel.rootIdOf([_pane('%0', '~')]), isNull);
  });

  test('쓰는 중에 기준 기기가 바뀌면 기준 칸 이름을 새 기기 것으로 다시 받는다', () async {
    final gate = _Gate();
    final snapshots = HubSnapshots.memory();
    final model = HubModel(gate, snapshots: snapshots)..start();
    addTearDown(model.dispose);
    await pumpEventQueue();
    expect(model.rootName, '모묘모의 MacBook Pro');
    expect(snapshots.peek(gate.resumeScope)!.rootId, 'mac');

    gate.hub = 'desk';
    await model.refresh();
    await pumpEventQueue();
    expect(model.rootName, '2R4MI');
    final saved = snapshots.peek(gate.resumeScope)!;
    expect((saved.rootName, saved.rootId), ('2R4MI', 'desk'));
  });

  test('스냅숏 이름은 id 와 함께 되읽고, 계정 연결에서 id 없는 옛 이름은 믿지 않는다', () {
    final snap = HubSnapshot(rootPanes: [_pane('%0', '~mac')], rootName: '모묘모의 MacBook Pro', rootId: 'mac');
    final back = HubSnapshot.fromJson(snap.toJson())!;
    expect((back.rootName, back.rootId), ('모묘모의 MacBook Pro', 'mac'));

    final account = Server.account(fixtureAccount(), connectDirect: false);
    addTearDown(account.close);
    HubModel seeded(HubSnapshot s) {
      final snapshots = HubSnapshots.memory()..put(account.resumeScope, s);
      final m = HubModel(account, snapshots: snapshots, offline: true);
      addTearDown(m.dispose);
      return m;
    }

    expect(seeded(snap).rootName, '모묘모의 MacBook Pro');
    expect(seeded(HubSnapshot(rootPanes: [_pane('%0', '~mac')], rootName: '모묘모의 MacBook Pro')).rootName, isNull);
  });
}
