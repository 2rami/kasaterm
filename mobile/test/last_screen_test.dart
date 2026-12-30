import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/conversation.dart';
import 'package:kasaterm_mobile/last_screen.dart';
import 'package:kasaterm_mobile/last_screen_disk_io.dart';
import 'package:kasaterm_mobile/old_saves.dart';
import 'package:kasaterm_mobile/old_saves_io.dart' show IoOldSaves;
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/screens/last_screens.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';
import 'package:kasaterm_mobile/shell_blocks.dart';

import 'conversation_fixtures.dart';

const pane = Pane(id: '%1', name: 'Assistant', title: 'conversation', status: 'idle', window: 0,
    cwd: '/work/app', surfaceKey: 'key', harness: 'claude');

Pane _other(String id, {String? key}) =>
    Pane(id: id, name: '', title: '', status: 'idle', window: 0, cwd: '/', surfaceKey: key, harness: key == null ? null : 'claude');

/// 대화 꼬리만 주는 원본. 무엇을 물었는지 남긴다.
class Source extends Server {
  Source() : super(Uri.parse('https://source.invalid/'), client: MockClient((_) async => http.Response('{}', 404)));
  String raw = message('assistant', 'fresh answer');
  final asked = <(String, int, String)>[];
  Completer<void>? gate;
  bool online = true;

  @override
  Future<List<Pane>> panes({String? machine}) async => [pane, _other('%2')];

  @override
  Future<({String raw, int offset, bool reset, String source})?> transcriptRaw(String pane, int offset,
      {String? machine, int? waitMs, String source = ''}) async {
    asked.add((pane, offset, source));
    if (waitMs != null) await Completer<void>().future;
    await gate?.future;
    if (!online) throw const ServerException('닿지 못했다');
    return (raw: offset == 0 ? raw : '', offset: 900, reset: offset == 0, source: 'one.jsonl');
  }
}

Conversation _talk(String text) => Conversation()..apply(message('assistant', text), reset: true, next: 500, source: 'one.jsonl');

Future<TermSession> _show(WidgetTester tester, Server server) async {
  final session = TermSession(server, pane);
  await tester.pumpWidget(MaterialApp(home: Scaffold(body: ConversationView(
    server: server, pane: pane, session: session, accent: Colors.blue, onTerminal: () {},
  ))));
  for (var i = 0; i < 10; i++) { await tester.pump(const Duration(milliseconds: 10)); }
  return session;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  Finder text(String s) => find.textContaining(s, findRichText: true);

  test('the kept tail never cuts a line and keeps how each piece must be read', () {
    final talk = Conversation()
      ..hydrateArchive('${message('user', 'a' * 200)}${message('user', 'old')}', next: 300, source: 'one.jsonl')
      ..apply(message('assistant', 'new'), reset: false, next: 400, source: 'one.jsonl');
    final tail = talk.tail(message('user', 'old').length + message('assistant', 'new').length + 20);
    expect(tail, [(message('user', 'old'), true), (message('assistant', 'new'), false)]);
    expect((Conversation()..restore(tail, next: 400, source: 'one.jsonl')).items, hasLength(2));
    expect(talk.tail(10), isEmpty, reason: '한 줄도 안 들어가면 비운다');
  });

  testWidgets('the last screen shows at once, then the fresh one replaces it without asking for what piled up between', (tester) async {
    final disk = MemoryLastScreenDisk();
    final server = Source()..gate = Completer<void>();
    LastScreens.bind(server, LastScreens(server, disk: disk));
    await LastScreens.of(server).keep(pane, _talk('yesterday answer'));
    final session = await _show(tester, server);
    expect(text('yesterday answer'), findsOneWidget);
    expect(text('마지막으로 본 화면 · '), findsOneWidget);
    expect(server.asked, [('%1', 0, '')]);
    server.gate!.complete();
    for (var i = 0; i < 10; i++) { await tester.pump(const Duration(milliseconds: 10)); }
    expect(text('yesterday answer'), findsNothing);
    expect(text('fresh answer'), findsOneWidget);
    expect(text('마지막으로 본 화면 · '), findsNothing);
    await tester.pumpWidget(const SizedBox());
    session.dispose();
    server.close();
    final kept = await LastScreens(server, disk: disk).open(pane);
    expect(kept?.pieces.single.$1, server.raw, reason: '본 것이 다음의 마지막 화면이 된다');
  });

  testWidgets('with no source the last screen stays and is not overwritten', (tester) async {
    final disk = MemoryLastScreenDisk();
    final server = Source()..online = false;
    LastScreens.bind(server, LastScreens(server, disk: disk));
    await LastScreens.of(server).keep(pane, _talk('yesterday answer'));
    final before = Map.of(disk.files);
    final session = await _show(tester, server);
    await tester.pump(const Duration(seconds: 5));
    expect(text('yesterday answer'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    session.dispose();
    server.close();
    expect(disk.files, before);
  });

  test('a kept screen is named the way the hub names it, without the spinning mark', () async {
    final server = Source();
    final screens = LastScreens(server, disk: MemoryLastScreenDisk());
    Pane at(String title, {String? session}) => Pane(id: '%1', name: '츠유', title: title, status: 'working', window: 0,
        cwd: '/work/app', surfaceKey: 'key', harness: 'claude', session: session);
    for (final (pane, want) in [
      (at('◐ 카드 고치기', session: '주간 회의'), '주간 회의'),
      (at('◐ 카드 고치기'), '카드 고치기'),
      (at(''), 'Claude'),
    ]) {
      await screens.keep(pane, _talk('x'));
      expect((await screens.list()).single.displayTitle, want);
    }
    server.close();
  });

  test('a push fetches one first screen for that conversation only', () async {
    final server = Source();
    final screens = LastScreens(server, disk: MemoryLastScreenDisk());
    expect(await Future.wait([screens.fetch('%1'), screens.fetch('%1')]), [true, false]);
    expect(server.asked, [('%1', 0, '')]);
    expect((await screens.open(pane))?.pieces.single.$1, server.raw);
    expect(await screens.fetch('%2'), isFalse, reason: '셸');
    expect(await screens.fetch('%9'), isFalse, reason: '없어진 칸');
    server.online = false;
    expect(await screens.fetch('%1'), isFalse);
    expect(await screens.open(pane), isNotNull, reason: '못 받아도 지난 것은 남는다');
    server.close();
  });

  group('파일', () {
    late Directory dir;
    setUp(() async => dir = await Directory.systemTemp.createTemp('last-screens-'));
    tearDown(() => dir.delete(recursive: true));

    test('screens survive a restart, list newest first by their heads, and stay inside one account', () async {
      final server = Server.account(fixtureAccount(), connectDirect: false);
      final other = Server.account(fixtureAccount('bob'), connectDirect: false);
      var now = DateTime.utc(2026, 12, 30, 9);
      final screens = LastScreens(server, disk: IoLastScreenDisk(root: dir), clock: () => now);
      await screens.keep(_other('%1', key: 'first'), _talk('one'));
      await Future<void>.delayed(const Duration(milliseconds: 1100));
      now = now.add(const Duration(minutes: 1));
      await screens.keep(_other('%2', key: 'second'), _talk('두 번째'));
      await screens.keep(_other('%3'), _talk('shell'));
      final again = LastScreens(server, disk: IoLastScreenDisk(root: dir));
      final list = await again.list();
      expect(list.map((s) => s.surfaceKey), ['second', 'first']);
      expect(list.first.pieces, isEmpty);
      expect((await again.read('second'))?.pieces.single.$1, message('assistant', '두 번째'));
      expect(await LastScreens(other, disk: IoLastScreenDisk(root: dir)).list(), isEmpty);
      await for (final f in dir.list(recursive: true)) {
        if (f is File) await f.writeAsString('{broken');
      }
      expect(await again.read('second'), isNull);
      expect(await again.list(), isEmpty);
      server.close();
      other.close();
    });

    test('the oldest screens go when the space is full', () async {
      String at(int seen) => '{"seen_at":$seen}\n${'x' * 90}';
      final disk = IoLastScreenDisk(root: dir, maxBytes: 250);
      await disk.write('s', 'recent', at(30));
      await disk.write('s', 'older', at(20));
      await disk.write('s', 'oldest', at(10));
      expect(await disk.read('s', 'recent'), isNotNull, reason: '예전 저장본에서 뒤늦게 옮긴 옛 화면이 최근 본 화면을 밀어내면 안 된다');
      expect(await disk.read('s', 'older'), isNotNull);
      expect(await disk.read('s', 'oldest'), isNull);
    });

    test('screens moved in later are still listed by when they were seen', () async {
      final server = Source();
      final screens = LastScreens(server, disk: IoLastScreenDisk(root: dir));
      for (final day in [30, 11, 20]) {
        await screens.put(LastScreen(surfaceKey: 'day $day', name: '', title: '', harness: 'claude', cwd: '', source: '', offset: 0,
            seenAt: DateTime.utc(2026, 12, day), pieces: const [('x', false)]));
      }
      expect((await screens.list()).map((s) => s.surfaceKey), ['day 30', 'day 20', 'day 11']);
      server.close();
    });

    Future<void> oldSave(String scope, String id, {required String source, String machine = 'mini', String cwd = '/work/app', String key = 'key'}) async {
      final raw = message('assistant', 'whole conversation of $source');
      final folder = await Directory('${dir.path}/${sha256.convert(utf8.encode(scope))}').create(recursive: true);
      await File('${folder.path}/$id-hash.jsonl').writeAsString(raw);
      await File('${folder.path}/$id.json').writeAsString(jsonEncode({
        'version': 1, 'sha256': 'hash', 'saved_at': 1,
        'entry': {'id': id, 'machine_id': machine, 'machine_name': machine, 'source': source, 'surface_key': key, 'title': 'talk $id',
          'name': '', 'harness': source.startsWith('rollout-') ? 'codex' : 'claude', 'cwd': cwd, 'cursor': 9, 'bytes': raw.length, 'updated_at': 100},
      }));
    }

    test('old full copies are counted against the originals on each machine', () async {
      const scope = 'scope';
      await oldSave(scope, 'a', source: 'here.jsonl');
      await oldSave(scope, 'b', source: 'moved.jsonl', cwd: '/elsewhere');
      await oldSave(scope, 'c', source: 'deleted.jsonl');
      await oldSave(scope, 'd', source: 'rollout-2026-12-30T10-00-00-x.jsonl');
      await oldSave(scope, 'e', source: 'off.jsonl', machine: 'asleep');
      final saves = await IoOldSaves(scope, root: dir).list();
      expect(saves, hasLength(5));
      final found = await findGone(_Folders(), saves);
      expect(found.gone.map((s) => s.source), ['deleted.jsonl']);
      expect(found.unknown, 1);
    });

    testWidgets('old copies are cleared only after the person agrees, leaving each last screen', (tester) async {
      final server = _Folders();
      final disk = MemoryLastScreenDisk();
      LastScreens.bind(server, LastScreens(server, disk: disk));
      late IoOldSaves old;
      await tester.runAsync(() async {
        await oldSave('s', 'c', source: 'deleted.jsonl', key: 'gone-key');
        old = IoOldSaves('s', root: dir);
      });
      Future<void> settle() async {
        for (var i = 0; i < 8; i++) {
          await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
          await tester.pump(const Duration(milliseconds: 100));
        }
      }

      await tester.pumpWidget(MaterialApp(home: LastScreensScreen(server: server, live: server, oldSaves: old)));
      await settle();
      expect(find.textContaining('통째로 저장해 둔 대화 1개'), findsOneWidget);
      expect(find.textContaining('원본을 못 찾은 대화 1개'), findsOneWidget);
      await tester.tap(find.byKey(const Key('old-saves')));
      await settle();
      expect(find.textContaining('talk c'), findsOneWidget, reason: '무엇을 잃는지 이름으로 보인다');
      await tester.tap(find.text('그대로 두기'));
      await settle();
      expect(await tester.runAsync(old.list), hasLength(1));
      await tester.tap(find.byKey(const Key('old-saves')));
      await settle();
      await tester.tap(find.text('비우기'));
      await settle();
      expect(await tester.runAsync(old.list), isEmpty);
      expect(find.byKey(const Key('old-saves')), findsNothing);
      expect(find.text('talk c'), findsOneWidget, reason: '마지막 화면은 목록에 남는다');
      expect((await LastScreens.of(server).read('gone-key'))?.pieces.single.$1, contains('whole conversation of deleted.jsonl'));
      server.close();
    });
  });
}

/// 기록 폴더만 아는 기기 둘 — `mini` 는 켜져 있고 `asleep` 은 꺼져 있다.
class _Folders extends Server {
  _Folders() : super(Uri.parse('https://folders.invalid/'));
  static const _tree = {
    '/home/.claude/projects': ['-work-app', '-moved'],
    '/home/.claude/projects/-work-app': ['here.jsonl'],
    '/home/.claude/projects/-moved': ['moved.jsonl'],
    '/home/.codex/sessions/2026/12/30': ['rollout-2026-12-30T10-00-00-x.jsonl'],
  };

  @override
  Future<String> homeDir({String? machine}) async =>
      machine == '~mini' ? '/home' : throw const ServerException('닿지 못했다');

  @override
  Future<List<TreeEntry>> shellTree(String path, {String? machine, bool git = true}) async =>
      TreeEntry.parseAll([for (final n in _tree[path] ?? (throw const ServerException('폴더를 못 읽어요'))) {'name': n, 'is_dir': !n.endsWith('.jsonl')}]);
}
