import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/connection.dart';
import 'package:kasaterm_mobile/device_roster.dart';
import 'package:kasaterm_mobile/kasanet.dart';
import 'package:kasaterm_mobile/relay_account.dart';
import 'package:kasaterm_mobile/screens/device_join.dart';
import 'package:kasaterm_mobile/server.dart';

import 'connection_test.dart' show MemoryStore;
import 'relay_account_test.dart' show session;

class FakeNode implements KasanetNative, KasanetSigner {
  final List<String> signed = [];
  @override
  String? get id => 'a' * 64;
  @override
  String? prove(String account, String device) => 'proof:$account:$device';
  @override
  String? statement(String ask) {
    signed.add(ask);
    return jsonEncode({'signed': jsonDecode(ask)});
  }

  @override
  int open(String peerJson) => -1;
  @override
  KasanetPath? state(int port) => null;
  @override
  void networkChanged() {}
  @override
  String? get lastError => null;
}

/// 관문 하나 — 폰이 허락을 기다리는지와 명단을 든다.
class FakeGate {
  bool waiting = true;

  /// 이 열쇠를 전에 허락한 적이 있다.
  bool known = false;
  final List<(String, Map<String, dynamic>?)> calls = [];
  List<Map<String, dynamic>> devices = [];

  http.Response answer(http.Request request) {
    final path = request.url.path;
    calls.add((path, request.body.isEmpty ? null : jsonDecode(request.body) as Map<String, dynamic>));
    http.Response json(Object body, [int status = 200]) =>
        http.Response(jsonEncode(body), status, headers: {'content-type': 'application/json; charset=utf-8'});
    if (path == '/relay/whoami') {
      return json({'ok': true, 'account': 'fixture', 'device_id': 'phone-fixture', 'kind': 'phone', 'waiting': waiting});
    }
    if (path == '/relay/roster/node') {
      if (known) waiting = false;
      return json({'ok': true, 'waiting': waiting});
    }
    if (path == '/relay/roster') {
      return json(waiting
          ? {'ok': true, 'state': 'waiting', 'asked': [{'label': '회사 맥북', 'kind': 'desktop', 'online': true}, {'label': '맥미니', 'online': false}]}
          : {'ok': true, 'state': 'member', 'devices': devices});
    }
    if (path.startsWith('/relay/roster/devices/')) {
      devices.removeWhere((d) => d['device_id'] == path.split('/').last);
      return json({'ok': true});
    }
    if (waiting) return json({'ok': false, 'error': 'approval_pending'}, 503);
    return json({'ok': true, 'devices': []});
  }

  RelayAccountApi api(Uri origin, AccountSession? credentials) =>
      RelayAccountApi(origin, session: credentials, client: MockClient((request) async => answer(request)));

  ConnectionController connection(MemoryStore store) => ConnectionController(
    store: store,
    relayFactory: api,
    node: FakeNode.new,
    serverFactory: (session) => Server.account(session,
        client: MockClient((_) async => waiting ? http.Response('{"error":"approval_pending"}', 503) : http.Response('{"name":"desktop","owner":true}', 200))),
  );
}

Map<String, dynamic> row(String id, {int? waiting, String kind = 'desktop', String label = '거실 PC', bool node = true, bool current = false}) => {
  'device_id': id,
  'kind': kind,
  'label': label,
  'machine_id': 'machine-$id',
  'last_seen': DateTime.now().millisecondsSinceEpoch ~/ 1000,
  'online': true,
  'current': current,
  'waiting': waiting,
  'node': node ? {'id': 'b' * 64} : null,
};

void main() {
  testWidgets('a new phone waits, says whom it asked and walks in when allowed', (tester) async {
    final gate = FakeGate();
    // 저장 차례는 만든 구역의 마이크로태스크로 돈다 — 가짜 시계 안에서 만들면 runAsync 안에서 영영 안 끝난다.
    late final ConnectionController connection;
    await tester.runAsync(() async {
      connection = gate.connection(MemoryStore());
      await connection.adopt(session());
    });
    expect(connection.phase, ConnectionPhase.waiting);
    expect(connection.asked, [('회사 맥북', true), ('맥미니', false)]);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: ApprovalWaitingBody(connection: connection))));
    expect(find.text('허락을 기다려요'), findsOneWidget);
    expect(find.text('회사 맥북에 물어봤어요'), findsOneWidget);
    gate.waiting = false;
    await tester.runAsync(connection.retry);
    expect(connection.phase, ConnectionPhase.ready);
    expect(connection.asked, isNull);
    connection.dispose();
  });

  test('a phone that was allowed before proves its key and is not asked about again', () async {
    final gate = FakeGate()..known = true;
    final connection = gate.connection(MemoryStore());
    await connection.adopt(session());
    expect(connection.phase, ConnectionPhase.ready);
    final proof = gate.calls.firstWhere((c) => c.$1 == '/relay/roster/node').$2!;
    expect(proof['proof'], 'proof:fixture:phone-fixture');
    connection.dispose();
  });

  test('allowing signs the device that was shown and a refusal signs a removal', () async {
    final gate = FakeGate()
      ..waiting = false
      ..devices = [row('dev_new', waiting: 5), row('dev_old', waiting: 6, node: false), row('dev_me', kind: 'phone', current: true)];
    final node = FakeNode();
    final joins = DeviceJoins(api: (s) => gate.api(s.origin, s), node: () => node, every: const Duration(minutes: 9));
    final heard = <String>[];
    joins.onNew = (d) => heard.add(d.id);
    joins.bind(session());
    await joins.refresh();
    expect(heard, ['dev_new', 'dev_old'], reason: '한 기기는 한 번만 알린다');

    await joins.decide(joins.waiting.first, true);
    final sent = gate.calls.lastWhere((c) => c.$1 == '/relay/roster/devices/dev_new').$2!;
    expect(sent['allow'], true);
    final ask = (sent['statement'] as Map)['signed'] as Map;
    expect((ask['act'], ask['account'], (ask['subject'] as Map)['id'], (ask['subject'] as Map)['label']), ('add', 'fixture', 'b' * 64, '거실 PC'));

    await joins.decide(joins.waiting.single, false);
    final refused = gate.calls.lastWhere((c) => c.$1 == '/relay/roster/devices/dev_old').$2!;
    expect(refused, {'allow': false}, reason: '주소를 안 알린 옛 버전은 서명할 것이 없다');
    expect(joins.waiting, isEmpty);
    joins.dispose();
  });

  testWidgets('settings list who is at the door and cut a device only after asking', (tester) async {
    final gate = FakeGate()
      ..waiting = false
      ..devices = [row('dev_new', waiting: 5), row('dev_office', label: '회사 맥북'), row('dev_me', kind: 'phone', label: 'iPhone', current: true)];
    final joins = DeviceJoins(api: (s) => gate.api(s.origin, s), node: FakeNode.new, every: const Duration(minutes: 9));
    await tester.runAsync(() async {
      joins.bind(session());
      await joins.refresh();
    });
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SingleChildScrollView(child: DeviceRosterGroups(joins: joins)))));
    expect(find.text('「거실 PC」 기기가 들어오려고 해요'), findsOneWidget);
    expect(find.text('사용 중 · 이 기기'), findsOneWidget);
    await tester.tap(find.byKey(const Key('member-dev_office')));
    await tester.pumpAndSettle();
    expect(find.text('「회사 맥북」 기기를 끊을까요?'), findsOneWidget);
    await tester.tap(find.text('취소'));
    await tester.pumpAndSettle();
    expect(gate.calls.where((c) => c.$1.endsWith('dev_office')), isEmpty);
    await tester.tap(find.byKey(const Key('join-dev_new')));
    await tester.pumpAndSettle();
    await tester.runAsync(() async {
      await tester.tap(find.text('허락'));
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pumpAndSettle();
    expect(gate.calls.where((c) => c.$1.endsWith('dev_new')).single.$2!['allow'], true);
    joins.dispose();
  });

  test('a gateway without the roster is left alone', () async {
    final joins = DeviceJoins(
      api: (s) => RelayAccountApi(s.origin, session: s, client: MockClient((_) async => http.Response('', 404))),
      node: FakeNode.new,
    );
    joins.bind(session());
    expect(await joins.refresh(), false);
    expect(joins.roster.devices, isEmpty);
    joins.dispose();
  });
}
