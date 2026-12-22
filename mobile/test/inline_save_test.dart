import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:kasaterm_mobile/image_viewer.dart';
import 'package:kasaterm_mobile/inline_card_visibility.dart';
import 'package:kasaterm_mobile/inline_media.dart';
import 'package:kasaterm_mobile/inline_result.dart';
import 'package:kasaterm_mobile/inline_save.dart';
import 'package:kasaterm_mobile/inline_save_files_io.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/media_player.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

import 'fake_video_player.dart';
import 'fixtures/inline_media_fixture.dart';
import 'inline_result_fonts.dart';
import 'memory_media_store.dart';

const _video = '1111111111111111';
const _audio = '2222222222222222';
const _image = '0123456789abcdef';

final _fixtures = loadMediaFixtures('test/fixtures/media');

InlineMedia _info(String id) =>
    InlineMedia.fromJson(_fixtures[id]!.info, id: id)!;

http.Response _reply(http.Request req, [Map<String, MediaFixture>? media]) {
  final r = inlineMediaReply(media ?? _fixtures, req.url);
  return http.Response.bytes(r.body, r.status, headers: {'content-type': r.type});
}

String _imageBlock(String id) =>
    '```text\n${List.generate(6, (i) => '[[ki:$id:${i.toString().padLeft(2, '0')}/06]]').join('\n')}\n```\n';

void main() {
  group('원본 받기', () {
    late Directory temp;
    late Directory root;
    setUp(() {
      temp = Directory.systemTemp.createTempSync('kasa-save-');
      root = Directory('${temp.path}/inline-save')..createSync();
    });
    tearDown(() => temp.deleteSync(recursive: true));

    Server server(Future<http.Response> Function(http.Request) handler) {
      final s = Server(
        Uri.parse('https://example.test/u/fixture/'),
        client: MockClient(handler),
      );
      addTearDown(s.close);
      return s;
    }

    Future<String> download(
      Server s,
      String id, {
      int chunk = 8 * 1024,
      List<int>? progress,
      Future<void>? stop,
    }) => downloadInlineMedia(
      server: s,
      id: id,
      machine: '~src',
      media: _info(id),
      chunk: chunk,
      progress: (got) => progress?.add(got),
      stop: stop ?? Completer<void>().future,
      root: root,
    );

    test('조각으로 끝까지 받아 원본과 같은 파일을 새 폴더에 쓰고, 받은 만큼을 차례로 알린다', () async {
      final offsets = <int>[];
      final s = server((req) async {
        if (req.url.path.endsWith('/file')) {
          offsets.add(int.parse(req.url.queryParameters['offset']!));
          expect(req.url.path, contains('/m/~src/'), reason: '그 카드를 낸 기기에 묻는다');
        }
        return _reply(req);
      });
      final progress = <int>[];
      final path = await download(s, _video, progress: progress);
      final bytes = _fixtures[_video]!.bytes;
      expect(File(path).readAsBytesSync(), bytes);
      expect(path, endsWith('/demo clip.mp4'));
      expect(File(path).parent.parent.path, root.path, reason: '저장마다 새 폴더');
      expect(offsets.toSet().length, (bytes.length / (8 * 1024)).ceil());
      expect(progress.last, bytes.length);
      for (var i = 1; i < progress.length; i++) {
        expect(progress[i], greaterThan(progress[i - 1]));
      }
    });

    test('받은 내용이 등록 sha256 과 다르면 파일을 남기지 않는다', () async {
      final bytes = Uint8List.fromList(_fixtures[_video]!.bytes);
      bytes[bytes.length ~/ 2] ^= 0xff;
      final tampered = {
        ..._fixtures,
        _video: MediaFixture(
          id: _video,
          kind: 'video',
          name: 'demo clip.mp4',
          mime: 'video/mp4',
          bytes: bytes,
        ),
      };
      final s = server((req) async => req.url.path.endsWith('/file')
          ? _reply(req, tampered)
          : _reply(req));
      await expectLater(
        download(s, _video),
        throwsA(
          isA<SaveFailure>().having((e) => e.message, 'message', contains('원본과 달라')),
        ),
      );
      expect(root.listSync(), isEmpty);
    });

    test('끊김·5xx 는 다시 묻고, 없는 것(404)은 바로 알린다', () async {
      var failed = false;
      final s = server((req) async {
        if (req.url.path.endsWith('/file') &&
            req.url.queryParameters['offset'] == '16384' &&
            !failed) {
          failed = true;
          return http.Response('busy', 503);
        }
        return _reply(req);
      });
      final path = await download(s, _video);
      expect(failed, isTrue);
      expect(File(path).readAsBytesSync(), _fixtures[_video]!.bytes);

      var asked = 0;
      final gone = server((req) async {
        if (req.url.path.endsWith('/file')) asked++;
        return req.url.path.endsWith('/file')
            ? http.Response('{}', 404)
            : _reply(req);
      });
      await expectLater(
        download(gone, _video),
        throwsA(isA<ServerException>().having((e) => e.status, 'status', 404)),
      );
      expect(asked, lessThanOrEqualTo(3), reason: '겹쳐 물은 조각만 — 다시 묻지 않는다');
      expect(root.listSync().single.path, File(path).parent.path, reason: '실패한 것은 폴더째 지운다');
    });

    test('멈추면 받던 요청을 끊고 받던 파일을 지운다', () async {
      final stop = Completer<void>();
      final first = Completer<void>();
      var asked = 0;
      final s = server((req) async {
        if (req.url.path.endsWith('/file')) {
          asked++;
          if (!first.isCompleted) first.complete();
          await Future<void>.delayed(const Duration(milliseconds: 30));
        }
        return _reply(req);
      });
      final job = download(s, _video, chunk: 4 * 1024, stop: stop.future);
      await first.future;
      stop.complete();
      await expectLater(job, throwsA(anything));
      final after = asked;
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(asked, after, reason: '멈춘 뒤에는 더 묻지 않는다');
      expect(asked, lessThan((_fixtures[_video]!.bytes.length / 4096).ceil()));
      expect(root.listSync(), isEmpty);
    });

    test('하루 넘게 남은 사본 폴더는 다음 저장 때 걷는다', () async {
      final old = Directory('${root.path}/sold')..createSync();
      File('${old.path}/x.mp4').writeAsBytesSync([1]);
      // 폴더 수정 시각은 dart:io 로 못 바꾼다.
      Process.runSync('touch', ['-t', '202001010000', old.path]);
      final fresh = Directory('${root.path}/sfresh')..createSync();
      final path = await writeSaveBytes('kasaterm-a.png', Uint8List.fromList([1, 2]), root: root);
      expect(old.existsSync(), isFalse);
      expect(fresh.existsSync(), isTrue);
      expect(File(path).readAsBytesSync(), [1, 2]);
      await discardSaved(path);
      expect(File(path).parent.existsSync(), isFalse);
    });
  });

  group('이름', () {
    test('소리·영상·PDF 는 확장자를 붙이고 경로 조각은 떼어 낸다', () {
      InlineMedia media(String name, String kind, String mime, {int? pages}) =>
          InlineMedia.fromJson({
            ..._fixtures[_video]!.info,
            'name': name,
            'kind': kind,
            'mime': mime,
            'pages': ?pages,
          }, id: _video)!;
      expect(saveName(media('demo clip.mp4', 'video', 'video/mp4')), 'demo clip.mp4');
      expect(saveName(media('render', 'video', 'video/quicktime')), 'render.mov');
      expect(saveName(media('out/voice', 'audio', 'audio/mpeg')), 'voice.mp3');
      expect(saveName(media('보고서', 'pdf', 'application/pdf', pages: 2)), '보고서.pdf');
      expect(saveName(media('a/b/data.bin', 'model', 'application/octet-stream')), 'data.bin');
    });

    test('그림은 받은 바이트의 머리로 형식을 본다', () {
      Uint8List b(List<int> head) => Uint8List.fromList([...head, 0, 0, 0, 0, 0, 0, 0, 0]);
      expect(inlineImageName(_image, b([0x89, 0x50, 0x4e, 0x47])), 'kasaterm-$_image.png');
      expect(inlineImageName(_image, b([0x47, 0x49, 0x46, 0x38])), 'kasaterm-$_image.gif');
      expect(
        inlineImageName(_image, b([0x52, 0x49, 0x46, 0x46, 1, 2, 3, 4, 0x57, 0x45, 0x42, 0x50])),
        'kasaterm-$_image.webp',
      );
      expect(inlineImageName(_image, b([0xff, 0xd8, 0xff])), 'kasaterm-$_image.jpg');
    });

    test('공유 시트 결과 — 사진 앱·파일 앱은 알리고, 그냥 닫으면 말하지 않는다', () {
      expect(
        shareOutcome({'completed': true, 'activity': 'com.apple.UIKit.activity.SaveToCameraRoll'}),
        '사진 앱에 저장했어요',
      );
      expect(
        shareOutcome({'completed': true, 'activity': 'com.apple.DocumentManagerUICore.SaveToFiles'}),
        '파일 앱에 저장했어요',
      );
      expect(shareOutcome({'completed': false, 'activity': null}), isNull);
      expect(shareOutcome({'completed': false, 'error': '사진 접근 거부'}), '저장하지 못했어요 · 사진 접근 거부');
    });
  });

  group('카드 단추', () {
    setUpAll(loadInlineResultFonts);
    late MemoryMediaStore store;
    late List<(String, String?, String, int)> downloads;
    late List<(String, bool, Rect?)> shared;
    late List<(String, Uint8List)> written;
    late List<String> discarded;
    Completer<void>? gate;
    void Function(int)? report;
    Future<void>? stopped;
    Object? failure;

    setUp(() {
      InlineCardVisibility.showAll = true;
      VideoPlayerPlatform.instance = FakeVideoPlayer();
      store = MemoryMediaStore();
      downloads = [];
      shared = [];
      written = [];
      discarded = [];
      gate = null;
      report = null;
      stopped = null;
      failure = null;
      InlineMediaHub.debugReset(
        InlineMediaHub(
          store: () async => store,
          bridge: ({required server, required id, required machine, required media, required chunk}) =>
              throw UnimplementedError(),
        ),
      );
      InlineSaver.debugReset(
        InlineSaver(
          savable: true,
          download: ({
            required server,
            required id,
            required machine,
            required media,
            required chunk,
            required progress,
            required stop,
          }) async {
            downloads.add((id, machine, media.sha256, chunk));
            report = progress;
            stopped = stop;
            final g = gate;
            if (g != null) await Future.any([g.future, stop]);
            if (failure case final e?) throw e;
            // 진짜 받기는 멈추면 던진다 — 이 가짜는 다 받은 순간에 멈춘 것처럼 경로를 돌려준다.
            progress(media.size);
            return '/cache/inline-save/s1/${media.title}';
          },
          write: (name, bytes) async {
            written.add((name, bytes));
            return '/cache/inline-save/s2/$name';
          },
          share: (path, {required owned, anchor}) async {
            shared.add((path, owned, anchor));
            return {'completed': true, 'activity': 'com.apple.UIKit.activity.SaveToCameraRoll'};
          },
          discard: (path) async => discarded.add(path),
        ),
      );
    });
    tearDown(() {
      InlineCardVisibility.showAll = false;
      InlineCardVisibility.flipped.value = const {};
      InlineSaver.debugReset(InlineSaver());
    });

    Future<void> pumpChat(WidgetTester tester, String text, {Future<http.Response> Function(http.Request)? handler}) async {
      tester.view.physicalSize = const Size(390 * 3, 844 * 3);
      tester.view.devicePixelRatio = 3;
      addTearDown(tester.view.reset);
      final server = Server(
        Uri.parse('https://example.test/u/fixture/'),
        client: MockClient(handler ?? (r) async => _reply(r)),
      );
      addTearDown(server.close);
      final theme = buildTheme(Brightness.light);
      await tester.pumpWidget(
        MaterialApp(
          theme: theme,
          home: Scaffold(
            body: SingleChildScrollView(
              padding: const EdgeInsets.all(Look.pagePad),
              child: InlineResultBody(
                server: server,
                machine: '~src',
                text: text,
                style: MarkdownStyleSheet.fromTheme(theme),
                onLink: (_) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    Finder saveIn(String title) => find.descendant(
      of: find.ancestor(of: find.text(title), matching: find.byType(Stack)).first,
      matching: find.byTooltip('저장'),
    );

    testWidgets('영상·음성 카드 오른쪽 끝에 44 저장 단추 — 누르면 원본을 받아 공유 시트로 넘기고 결과를 알린다', (tester) async {
      await pumpChat(tester, '${mediaBlock(_video, 12)}\n${mediaBlock(_audio, 4)}');
      expect(find.byTooltip('저장'), findsNWidgets(2));
      final video = saveIn('demo clip.mp4');
      final button = tester.getRect(video);
      expect(button.size, const Size(Look.tap, Look.tap));
      final card = tester.getRect(
        find.ancestor(of: find.text('demo clip.mp4'), matching: find.byType(InkWell)).first,
      );
      expect(card.right - button.right, lessThanOrEqualTo(Look.mediaPad), reason: '아래 줄 오른쪽 끝');
      expect(button.bottom, lessThanOrEqualTo(card.bottom));
      expect(
        tester.getRect(find.text('demo clip.mp4')).right,
        lessThanOrEqualTo(button.left),
        reason: '이름이 단추 밑으로 들어가지 않는다',
      );

      final audioSave = tester.getRect(saveIn('tone.m4a'));
      final eye = tester.getRect(
        find.descendant(of: find.byType(InlineMediaCard).last, matching: find.byIcon(Icons.visibility_outlined)),
      );
      expect(audioSave.overlaps(eye), isFalse, reason: '낮은 카드는 눈 왼쪽');
      expect(audioSave.right, lessThan(eye.left));

      gate = Completer<void>();
      await tester.tap(video);
      await tester.pump();
      expect(downloads.single, (_video, '~src', _info(_video).sha256, inlineSaveChunk));
      final size = _info(_video).size;
      report!(size ~/ 2);
      await tester.pump();
      expect(find.textContaining('저장하는 중 ${(size ~/ 2 * 100 / size).floor()}%'), findsOneWidget);
      expect(find.byTooltip('저장 멈추기'), findsOneWidget);
      final ring = tester.widget<CircularProgressIndicator>(
        find.descendant(of: find.byTooltip('저장 멈추기'), matching: find.byType(CircularProgressIndicator)),
      );
      expect(ring.value, closeTo(0.5, 0.01));

      gate!.complete();
      await tester.pump();
      await tester.pump();
      expect(shared.single.$1, '/cache/inline-save/s1/demo clip.mp4');
      expect(shared.single.$2, isTrue, reason: '받은 사본은 시트가 끝나면 지운다');
      expect(shared.single.$3, button, reason: '아이패드 시트가 단추 자리에서 뜬다');
      await tester.pump();
      expect(find.text('사진 앱에 저장했어요'), findsOneWidget);
      expect(find.byTooltip('저장'), findsNWidgets(2));
      expect(find.textContaining('저장하는 중'), findsNothing);
    });

    testWidgets('받는 중 누르면 멈추고, 실패하면 까닭을 알린다', (tester) async {
      await pumpChat(tester, mediaBlock(_video, 12));
      gate = Completer<void>();
      await tester.tap(find.byTooltip('저장'));
      await tester.pump();
      await tester.tap(find.byTooltip('저장 멈추기'));
      await tester.pump();
      expect(stopped, completes);
      await tester.pump();
      await tester.pump();
      expect(find.text('저장을 멈췄어요'), findsOneWidget);
      expect(shared, isEmpty);
      expect(discarded, ['/cache/inline-save/s1/demo clip.mp4']);
      expect(find.byTooltip('저장'), findsOneWidget);

      gate = null;
      failure = const ServerException('원본 기기에 닿지 못했어요');
      await tester.tap(find.byTooltip('저장'));
      await tester.pump();
      await tester.pump();
      expect(find.text('저장하지 못했어요 · 원본 기기에 닿지 못했어요'), findsOneWidget);
      expect(shared, isEmpty);
    });

    testWidgets('이전 버전이 받아 둔 완성본이 있으면 받지 않고 그 파일을 넘긴다(지우지 않는다)', (tester) async {
      store.done[_info(_video).sha256] = _fixtures[_video]!.bytes;
      await pumpChat(tester, mediaBlock(_video, 12));
      await tester.tap(find.byTooltip('저장'));
      await tester.pump();
      await tester.pump();
      expect(downloads, isEmpty);
      expect(shared.single.$1, '/cache/${_info(_video).sha256}.mp4');
      expect(shared.single.$2, isFalse);
    });

    testWidgets('플레이어 앱바의 저장 단추는 카드와 같은 진행을 본다', (tester) async {
      await pumpChat(tester, mediaBlock(_video, 12));
      await tester.tap(find.text('demo clip.mp4'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      final player = find.byType(MediaPlayerScreen);
      expect(player, findsOneWidget);
      final save = find.descendant(of: player, matching: find.byTooltip('저장'));
      expect(save, findsOneWidget);
      gate = Completer<void>();
      await tester.tap(save);
      await tester.pump();
      report!(_info(_video).size ~/ 4);
      await tester.pump();
      expect(find.descendant(of: player, matching: find.byTooltip('저장 멈추기')), findsOneWidget);
      gate!.complete();
      await tester.pump();
      await tester.pump();
      expect(shared, hasLength(1));
      await tester.pump(const Duration(seconds: 1));
      Navigator.of(tester.element(player)).pop();
      await tester.pumpAndSettle();
    });

    testWidgets('웹 카드에는 저장 단추가 없다', (tester) async {
      await pumpChat(
        tester,
        mediaBlock(_audio, 4),
        handler: (r) async => r.url.path.endsWith('/term/inline-media')
            ? http.Response.bytes(
                utf8json({
                  ..._fixtures[_audio]!.info,
                  'kind': 'web',
                  'name': '랜딩',
                  'poster': false,
                  'url': 'https://example.dev/',
                }),
                200,
                headers: {'content-type': 'application/json'},
              )
            : _reply(r),
      );
      expect(find.text('랜딩'), findsOneWidget);
      expect(find.byTooltip('저장'), findsNothing);
    });

    testWidgets('그림 카드는 오른쪽 아래, 크게 보기는 닫기 왼쪽 — 들고 있는 그림을 그대로 넘긴다', (tester) async {
      final png = File('test/fixtures/inline-result.png').readAsBytesSync();
      await pumpChat(
        tester,
        _imageBlock(_image),
        handler: (r) async => http.Response.bytes(png, 200, headers: {'content-type': 'image/png'}),
      );
      final shown = find.bySemanticsLabel('결과 이미지');
      for (var i = 0; i < 40 && (shown.evaluate().isEmpty || tester.getSize(shown).height < 10); i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 25)));
        await tester.pump();
      }
      final image = tester.getRect(shown);
      final save = tester.getRect(find.byTooltip('저장'));
      expect(save.size, const Size(Look.tap, Look.tap));
      expect(image.right - save.right, closeTo(4, 0.5));
      expect(image.bottom - save.bottom, closeTo(4, 0.5));
      await tester.tap(find.byTooltip('저장'));
      await tester.pump();
      await tester.pump();
      expect(written.single.$1, 'kasaterm-$_image.png');
      expect(sha256.convert(written.single.$2), sha256.convert(png));
      expect(shared.single.$1, '/cache/inline-save/s2/kasaterm-$_image.png');
      expect(shared.single.$2, isTrue);

      await tester.pump(const Duration(seconds: 5));
      await tester.tap(shown);
      await tester.pumpAndSettle();
      final viewer = find.byType(ImageViewerScreen);
      final viewerSave = find.descendant(of: viewer, matching: find.byTooltip('저장'));
      expect(viewerSave, findsOneWidget);
      expect(
        tester.getRect(viewerSave).right,
        lessThan(tester.getRect(find.descendant(of: viewer, matching: find.byTooltip('닫기'))).left),
      );
      await tester.tap(viewerSave);
      await tester.pump();
      await tester.pump();
      expect(shared, hasLength(2));
      await tester.tap(find.descendant(of: viewer, matching: find.byTooltip('닫기')));
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });

    testWidgets('네이티브 창구가 없으면 사본을 지우고 알린다', (tester) async {
      InlineSaver.debugReset(
        InlineSaver(
          savable: true,
          write: (name, bytes) async => '/cache/inline-save/s3/$name',
          share: (path, {required owned, anchor}) =>
              throw MissingPluginException(),
          discard: (path) async => discarded.add(path),
        ),
      );
      final png = File('test/fixtures/inline-result.png').readAsBytesSync();
      await pumpChat(
        tester,
        _imageBlock(_image),
        handler: (r) async => http.Response.bytes(png, 200, headers: {'content-type': 'image/png'}),
      );
      final shown = find.bySemanticsLabel('결과 이미지');
      for (var i = 0; i < 40 && (shown.evaluate().isEmpty || tester.getSize(shown).height < 10); i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 25)));
        await tester.pump();
      }
      await tester.tap(find.byTooltip('저장'));
      await tester.pump();
      await tester.pump();
      expect(find.text('이 기기는 저장을 지원하지 않아요'), findsOneWidget);
      expect(discarded, ['/cache/inline-save/s3/kasaterm-$_image.png']);
      await tester.pumpAndSettle(const Duration(seconds: 5));
    });
  });
}

List<int> utf8json(Object value) => utf8.encode(jsonEncode(value));
