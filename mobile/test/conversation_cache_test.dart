import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:kasaterm_mobile/background_grace.dart';
import 'package:kasaterm_mobile/conversation_cache.dart';
import 'package:kasaterm_mobile/screens/conversation_view.dart';
import 'package:kasaterm_mobile/term_session.dart';
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/archive_model.dart';
import 'package:kasaterm_mobile/archive_repository.dart';
import 'package:kasaterm_mobile/server.dart';

import 'archive_fixtures.dart';

class Source extends Server {
  Source() : super(Uri.parse('https://source.invalid/'), client: MockClient((_) async => throw StateError('unexpected network')));
  String raw = message('user', 'first'), source = 'one.jsonl';
  final offsets = <int>[];
  bool online = true;
  int asked = 0;
  @override
  Future<Map<String, dynamic>> conversationArchive(Pane pane, int offset, String held) async {
    asked++;
    if (!online) throw const ServerException('offline');
    offsets.add(offset);
    final changed = held.isNotEmpty && held != source;
    final bytes = utf8.encode(raw);
    return {'ok':true,'archive_version':1,'address':{'machine_id':'machine-a','surface_key':'key','surface_id':'%1'},
      'source':source,'reset':changed || offset > bytes.length,
      'offset':bytes.length,'raw':utf8.decode(bytes.sublist(changed || offset > bytes.length ? 0 : offset)),
      'machine_name':'fixture'};
  }
}
/// 조각마다 4MB 가까이 주며 끝나지 않는 대화.
class HugeSource extends Source {
  bool huge = true;
  static final piece = message('assistant', repeated('x', 4000000));
  @override
  Future<Map<String, dynamic>> conversationArchive(Pane pane, int offset, String held) async {
    if (!huge) return super.conversationArchive(pane, offset, held);
    offsets.add(offset);
    return {'ok':true,'archive_version':1,'address':{'machine_id':'machine-a','surface_key':'key','surface_id':'%1'},
      'source':source,'reset':false,'offset':offset+50000000,'raw':piece,'machine_name':'fixture'};
  }
}
class PushedSource extends Source {
  List<Pane> list = [pane];
  @override
  Future<List<Pane>> panes({String? machine}) async => list;
}
const pane = Pane(id:'%1', name:'Assistant', title:'conversation', status:'working', window:0,
    cwd:'/fixture', surfaceKey:'key', harness:'claude');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  testWidgets('cached messages appear before a slow source and a changed source replaces them', (tester) async {
    final live=Completer<http.Response>();
    final server=Server(Uri.parse('https://source.invalid/'),client:MockClient((req) async {
      if (req.url.path.endsWith('transcript-raw')) return live.future;
      return http.Response('{}',404);
    }));
    final store=MemoryArchiveStore();
    final raw=message('assistant','cached answer');
    await store.save(server.resumeScope,SavedConversation(entry:entryFor(raw,key:'key'),raw:raw,savedAt:DateTime.utc(2026)),current:()=>true);
    final cache=ConversationCache(server,repository:ArchiveRepository(server,store:store));
    ConversationCache.bind(server,cache);
    final session=TermSession(server,pane);
    await tester.pumpWidget(MaterialApp(home:Scaffold(body:ConversationView(
      server:server,pane:pane,session:session,accent:Colors.blue,onTerminal:(){},
    ))));
    for (var i=0;i<10;i++) { await tester.pump(const Duration(milliseconds:10)); }
    expect(find.textContaining('cached answer',findRichText:true),findsOneWidget);
    expect(find.text('저장된 대화 · 연결 확인 중'),findsOneWidget);
    expect(find.text('오프라인 저장'),findsNothing);
    live.complete(http.Response(jsonEncode({'ok':true,'raw':message('assistant','fresh different session'),
      'offset':5000,'source':'new.jsonl','reset':true}),200,headers:{'content-type':'application/json'}));
    for (var i=0;i<10;i++) { await tester.pump(const Duration(milliseconds:10)); }
    expect(find.textContaining('cached answer',findRichText:true),findsNothing);
    expect(find.textContaining('fresh different session',findRichText:true),findsOneWidget);
    expect(find.text('저장된 대화 · 연결 확인 중'),findsNothing);
    await tester.pumpWidget(const SizedBox());
    session.dispose();cache.dispose();server.close();
  });

  testWidgets('a source read hung across the background is dropped on return so the cached conversation updates', (tester) async {
    final hung=Completer<http.Response>();
    var reads=0;
    http.Response ok(String raw,{int offset=9000,bool reset=true})=>http.Response(jsonEncode({'ok':true,'raw':raw,
      'offset':offset,'source':'one.jsonl','reset':reset}),200,headers:{'content-type':'application/json'});
    final server=Server(Uri.parse('https://source.invalid/'),client:MockClient((req) async {
      if (!req.url.path.endsWith('transcript-raw')) return http.Response('{}',404);
      if (++reads==1) return hung.future;
      return req.url.queryParameters['offset']=='9000' ? ok('',reset:false) : ok(message('assistant','answer after return'));
    }));
    final store=MemoryArchiveStore();
    final raw=message('assistant','cached answer');
    await store.save(server.resumeScope,SavedConversation(entry:entryFor(raw,key:'key'),raw:raw,savedAt:DateTime.utc(2026)),current:()=>true);
    final cache=ConversationCache(server,repository:ArchiveRepository(server,store:store));
    ConversationCache.bind(server,cache);
    final session=TermSession(server,pane);
    await tester.pumpWidget(MaterialApp(home:Scaffold(body:ConversationView(
      server:server,pane:pane,session:session,accent:Colors.blue,onTerminal:(){},
    ))));
    for (var i=0;i<10;i++) { await tester.pump(const Duration(milliseconds:10)); }
    await tester.pump(const Duration(seconds:3));
    expect(reads,1,reason:'the hung read holds every later tick');
    expect(find.text('저장된 대화 · 연결 확인 중'),findsOneWidget);
    BackgroundGrace.instance.didChangeAppLifecycleState(AppLifecycleState.paused);
    await tester.pump();
    BackgroundGrace.instance.didChangeAppLifecycleState(AppLifecycleState.resumed);
    for (var i=0;i<10;i++) { await tester.pump(const Duration(milliseconds:10)); }
    expect(reads,greaterThanOrEqualTo(2));
    expect(find.textContaining('answer after return',findRichText:true),findsOneWidget);
    expect(find.text('저장된 대화 · 연결 확인 중'),findsNothing);
    hung.complete(ok(message('assistant','stale late answer'),offset:100));
    for (var i=0;i<10;i++) { await tester.pump(const Duration(milliseconds:10)); }
    expect(find.textContaining('stale late answer',findRichText:true),findsNothing,reason:'a dropped read never lands');
    expect(find.textContaining('answer after return',findRichText:true),findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    session.dispose();cache.dispose();server.close();
    BackgroundGrace.instance.resetForTest();
  });

  test('a pushed pane is saved while the app is away, one fetch per pane at a time', () async {
    BackgroundGrace.instance.didChangeAppLifecycleState(AppLifecycleState.detached);
    addTearDown(BackgroundGrace.instance.resetForTest);
    expect(BackgroundGrace.instance.live,isFalse);
    final server=PushedSource();
    final cache=ConversationCache(server,repository:ArchiveRepository(server,store:MemoryArchiveStore()));
    expect(await Future.wait([cache.prefetch('%1'),cache.prefetch('%1')]),[true,false]);
    expect((await cache.repository.openPane(pane))?.raw,server.raw);
    server.raw+=message('assistant','arrived with the push');
    expect(await cache.prefetch('%1'),isTrue);
    expect((await cache.repository.openPane(pane))?.raw,server.raw);
    expect(await cache.prefetch('%9'),isFalse,reason:'a pane the hub no longer has');
    server.list=[const Pane(id:'%2',name:'',title:'',status:'idle',window:0,cwd:'/fixture',surfaceKey:'shell')];
    expect(await cache.prefetch('%2'),isFalse,reason:'shells have no conversation');
    cache.dispose();server.close();
  });

  test('background suspension cancels incomplete bytes without pausing future automatic saves', () async {
    final server=Server.account(archiveSession('background'),connectDirect:false);
    final raw=message('assistant','resume automatic download');
    final api=FakeArchiveApi(entryFor(raw),raw)..readGate=Completer<void>();
    final repo=ArchiveRepository(server,store:MemoryArchiveStore(),api:api);
    final pending=repo.save(api.entry);
    await api.started.future;
    repo.cancel(pause:false);
    api.readGate!.complete();
    await expectLater(pending,throwsA(isA<ArchiveException>()));
    expect(await repo.autoAllowed(api.entry.id),isTrue);
    api.readGate=null;
    await repo.refreshRecent();
    expect((await repo.open(api.entry.id))?.raw,raw);
    repo.dispose();server.close();
  });

  test('new account records download without an explicit save and do not redownload unchanged data', () async {
    final server = Server.account(archiveSession(), connectDirect:false);
    final raw = message('assistant','automatic');
    final api = FakeArchiveApi(entryFor(raw),raw);
    final store = MemoryArchiveStore();
    final repo = ArchiveRepository(server,store:store,api:api);
    await repo.refreshRecent();
    expect((await repo.open(api.entry.id))?.raw,raw);
    expect(api.requested,[0]);
    await repo.refreshRecent();
    expect(api.requested,[0]);
    await repo.remove(api.entry.id);
    await repo.refreshRecent();
    expect(await repo.open(api.entry.id),isNull);
    repo.dispose(); server.close();
  });

  test('automatic source cache resumes by original cursor and opens offline after repository recreation', () async {
    final server=Source();
    final store=MemoryArchiveStore();
    var repo=ArchiveRepository(server,store:store);
    final first=await repo.savePane(pane,direct:true);
    final offset=utf8.encode(server.raw).length;
    expect(server.offsets,[0,offset]);
    server.offsets.clear();
    server.raw+=message('assistant','second');
    final all=await repo.savePane(pane,direct:true);
    expect(server.offsets.first,offset);
    expect(all.raw,server.raw);
    expect(all.raw.startsWith(first.raw),isTrue);
    repo.dispose();
    server.online=false;
    repo=ArchiveRepository(server,store:store);
    expect((await repo.openPane(pane))?.raw,server.raw);
    final reused=Pane(id:'%1',name:'other',title:'other',status:'working',window:0,cwd:'/fixture',surfaceKey:'other');
    expect(await repo.openPane(reused),isNull);
    repo.dispose();server.close();
  });

  test('a conversation over the limit is given up once, across restarts, until the pane moves to another transcript', () async {
    final server=HugeSource();
    final store=MemoryArchiveStore();
    var now=DateTime.utc(2026,12,30,9);
    ConversationCache open()=>ConversationCache(server,repository:ArchiveRepository(server,store:store),clock:()=>now)
      ..warm([pane]);
    var cache=open();
    await pumpEventQueue(times:200);
    expect(server.offsets.length,greaterThan(8),reason:'the first try reads up to the limit');
    server.offsets.clear();
    for (var i=0;i<20;i++) { now=now.add(const Duration(seconds:31)); await cache.refresh(); }
    expect(server.offsets,isEmpty,reason:'ten minutes in front must not fetch it again');
    now=now.add(const Duration(minutes:31));
    await cache.refresh();
    expect(server.offsets,[0],reason:'one piece tells it is still the same transcript');
    cache.dispose();
    server.offsets.clear();
    cache=open();
    await pumpEventQueue(times:50);
    expect(server.offsets,[0],reason:'a restart remembers');
    server.offsets.clear();
    server..huge=false..source='two.jsonl'..raw=message('user','fresh');
    now=now.add(const Duration(minutes:31));
    await cache.refresh();
    expect((await cache.repository.openPane(pane))?.raw,server.raw);
    cache.dispose();server.close();
  });

  test('a pane whose saved conversation outgrew the limit still saves the next conversation it opens', () async {
    final server=Source();
    final store=MemoryArchiveStore();
    var now=DateTime.utc(2026,12,30,9);
    final cache=ConversationCache(server,repository:ArchiveRepository(server,store:store),clock:()=>now)..warm([pane]);
    await pumpEventQueue(times:50);
    final old=(await cache.repository.openPane(pane))!;
    await store.exclude(server.resumeScope,old.entry.id);
    server.raw+=message('assistant','more');
    now=now.add(const Duration(seconds:31));
    await cache.refresh();
    expect((await cache.repository.openPane(pane))?.raw,old.raw,reason:'left as it was');
    server..source='two.jsonl'..raw=message('user','next conversation');
    now=now.add(const Duration(minutes:31));
    await cache.refresh();
    expect((await store.list(server.resumeScope)).map((e)=>e.source),containsAll(['one.jsonl','two.jsonl']));
    cache.dispose();server.close();
  });

  test('a source that keeps failing is asked less and less, and at once after the app returns', () async {
    final server=Source()..online=false;
    var now=DateTime.utc(2026,12,30,9);
    final cache=ConversationCache(server,repository:ArchiveRepository(server,store:MemoryArchiveStore()),clock:()=>now)..warm([pane]);
    await pumpEventQueue(times:20);
    for (var i=0;i<60;i++) { now=now.add(const Duration(seconds:31)); await cache.refresh(); }
    expect(server.asked,inInclusiveRange(4,8),reason:'half an hour of failures');
    server.online=true;
    BackgroundGrace.instance.resetForTest();
    cache.start();
    await pumpEventQueue(times:20);
    BackgroundGrace.instance.didChangeAppLifecycleState(AppLifecycleState.paused);
    BackgroundGrace.instance.didChangeAppLifecycleState(AppLifecycleState.resumed);
    await pumpEventQueue(times:50);
    expect((await cache.repository.openPane(pane))?.raw,server.raw);
    cache.dispose();server.close();
    BackgroundGrace.instance.resetForTest();
  });

  test('a new transcript resets the cache and a deleted record is not automatically resurrected', () async {
    final server=Source();
    final repo=ArchiveRepository(server,store:MemoryArchiveStore());
    await repo.savePane(pane,direct:true);
    server.source='two.jsonl';server.raw=message('assistant','different session');
    final next=await repo.savePane(pane,direct:true);
    expect(next.raw,server.raw);
    expect(next.entry.source,'two.jsonl');
    await repo.remove(next.entry.id);
    await expectLater(repo.savePane(pane,source:'two.jsonl',direct:true),throwsA(isA<ArchiveException>()));
    expect(await repo.open(next.entry.id),isNull);
    repo.dispose();server.close();
  });
}
