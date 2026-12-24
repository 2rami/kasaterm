import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/home_widget.dart';
import 'package:kasaterm_mobile/hub_activity.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/student_walk.dart';

const _channel = MethodChannel('kasaterm/widget');
final _walk = File('test/fixtures/walk_kasa_suzu.png').readAsBytesSync();

Pane _pane(String id, String name, String status, {String? kind, String? slug = 'kasa_suzu'}) => Pane.fromJson({
  'id': id,
  'name': name,
  'title': '$name의 일',
  'status': status,
  'kind': ?kind,
  'slug': ?slug,
}, machine: 'mini');

List<ActivityGroup> _groups(List<Pane> panes) => [
  for (final (state, want) in [(ActivityState.waiting, true), (ActivityState.working, false)])
    ActivityGroup(state, [
      for (final p in panes)
        if (p.needsYou == want)
          ActivityRow(
            pane: p,
            section: HubSection(machine: 'mini', route: 'mini', online: true, rooms: const [], webShells: const []),
            room: '작업실',
            state: state,
            preview: want ? '폴더를 지워도 될까요' : null,
          ),
    ]),
];

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;
  late DateTime now;
  late HomeWidgetFeed feed;
  final server = Server(
    Uri.parse('http://127.0.0.1:1/'),
    client: MockClient((r) async => r.url.path.endsWith('term/walk/kasa_suzu.png')
        ? http.Response.bytes(_walk, 200, headers: {'x-kasa-walk-frames': '6', 'x-kasa-walk-ms': '140'})
        : http.Response('', 404)),
  );

  setUp(() {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    calls = [];
    now = DateTime.fromMillisecondsSinceEpoch(1000000);
    feed = HomeWidgetFeed(sheets: WalkSheets(), now: () => now);
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call);
      return null;
    });
  });
  tearDown(() {
    debugDefaultTargetPlatformOverride = null;
    messenger.setMockMethodCallHandler(_channel, null);
  });

  Map<String, Object?> state(MethodCall c) =>
      (jsonDecode((c.arguments as Map)['state'] as String) as Map).cast<String, Object?>();

  test('기다리는 칸은 까닭과 물음을, 일하는 칸은 제목을 넘긴다', () async {
    await feed.putNow(server, _groups([
      _pane('%1', '아메', 'waiting', kind: 'permission'),
      _pane('%2', '스즈', 'working'),
    ]));
    final s = state(calls.single);
    expect(s['at'], 1000);
    final ask = (s['waiting']! as List).single as Map;
    expect((ask['name'], ask['ask'], ask['title'], ask['pane'], ask['machine']), ('아메', '승인', '폴더를 지워도 될까요', '%1', 'mini'));
    final work = (s['working']! as List).single as Map;
    expect((work['name'], work['title'], work.containsKey('ask')), ('스즈', '스즈의 일', false));
    // 같은 캐릭터 그림은 한 번만, 걷는 한 장짜리 PNG 로.
    final art = (calls.single.arguments as Map)['art'] as Map;
    expect(art.keys, ['kasa_suzu']);
    expect((art['kasa_suzu'] as Uint8List).take(4), [0x89, 0x50, 0x4e, 0x47]);
  });

  test('같은 내용은 10분 안에 다시 넘기지 않고, 바뀌면 바로 넘긴다', () async {
    final one = _groups([_pane('%2', '스즈', 'working')]);
    await feed.putNow(server, one);
    await feed.putNow(server, one);
    expect(calls, hasLength(1));
    now = now.add(const Duration(minutes: 11));
    await feed.putNow(server, one);
    expect(calls, hasLength(2));
    expect((calls.last.arguments as Map)['art'], isEmpty, reason: '그림은 이미 넘겼다');
    await feed.putNow(server, _groups([_pane('%2', '스즈', 'waiting', kind: 'question')]));
    expect((state(calls.last)['waiting']! as List).single['ask'], '질문');
  });

  test('로그아웃은 비우고, 다음 상태를 처음부터 다시 넘긴다', () async {
    final one = _groups([_pane('%2', '스즈', 'working')]);
    await feed.putNow(server, one);
    await feed.clear();
    expect(calls.last.method, 'clear');
    await feed.putNow(server, one);
    expect((calls.last.arguments as Map)['art'], isNotEmpty);
  });
}
