// 시뮬레이터에서 진짜 받기·대조·공유 시트로 — 카드의 저장 단추가 원본 전체를 조각으로 받아 등록 sha256 과 맞추고 iOS 공유
// 시트에 넘긴다. 가짜 등록소(tool/inline_media_fixture_server.dart)를 맥에서 띄우고 그 주소를 KASA_MEDIA_FIXTURE 로 준다.
// 끝에 moov 를 둔 긴 영상은 inline_media_test.dart 머리말의 ffmpeg 로 만들어 등록소에 주고 KASA_MEDIA_LONG=true 를 더한다.
//
//   dart run tool/inline_media_fixture_server.dart 8791 150 long.mp4 &
//   flutter drive -d <시뮬레이터> --driver test_driver/integration_test.dart \
//     --target integration_test/inline_media_save_test.dart \
//     --dart-define=KASA_MEDIA_FIXTURE=http://127.0.0.1:8791/ --dart-define=KASA_MEDIA_LONG=true
//
// 시트를 진짜로 띄워 사진 앱 저장까지 보려면 --dart-define=KASA_MEDIA_SAVE_SHEET=true 를 더한다. 출력의 「MEDIA … SHEET」 줄마다
// 맥에서 시트의 「비디오 저장」·「이미지 저장」을 누른다(`idb ui tap`). 먼저
// `xcrun simctl privacy <시뮬레이터> grant photos-add com.debimarlene.kasaterm` 로 사진 추가를 허락해 둔다.
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:integration_test/integration_test.dart';
import 'package:kasaterm_mobile/inline_card_visibility.dart';
import 'package:kasaterm_mobile/inline_media.dart';
import 'package:kasaterm_mobile/inline_result.dart';
import 'package:kasaterm_mobile/inline_save.dart';
import 'package:kasaterm_mobile/inline_save_files.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;
import 'package:kasaterm_mobile/screens/controls.dart';
import 'package:kasaterm_mobile/server.dart';

const _root = String.fromEnvironment('KASA_MEDIA_FIXTURE');
const _long = bool.fromEnvironment('KASA_MEDIA_LONG');
const _sheet = bool.fromEnvironment('KASA_MEDIA_SAVE_SHEET');
const _picture = '0123456789abcdef';

String _block(String id, int rows) =>
    '```text\n${List.generate(rows, (i) => '[[km:$id:${i.toString().padLeft(2, '0')}/${rows.toString().padLeft(2, '0')}]]').join('\n')}\n```\n';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  Future<void> until(
    WidgetTester tester,
    bool Function() ok,
    String what, {
    Duration limit = const Duration(seconds: 30),
  }) async {
    final end = DateTime.now().add(limit);
    while (!ok()) {
      if (DateTime.now().isAfter(end)) fail('기다리다 멈춤: $what');
      await tester.pump(const Duration(milliseconds: 50));
      await Future<void>.delayed(const Duration(milliseconds: 50));
    }
  }

  /// 단추를 화면 가운데로 굴리고 앞 알림을 걷은 뒤 누른다 — 맨 아래면 알림 띠가 누름을 가로챈다.
  Future<void> press(WidgetTester tester, Finder button) async {
    ScaffoldMessenger.of(tester.element(button)).removeCurrentSnackBar();
    await Scrollable.ensureVisible(tester.element(button), alignment: 0.5);
    await tester.pumpAndSettle();
    await tester.tap(button);
  }

  void log(String line) =>
      debugPrint('MEDIA ${DateTime.now().millisecondsSinceEpoch} $line');

  testWidgets('저장 — 원본 전체를 받아 sha256 을 맞추고 공유 시트로 넘긴다, 끊기면 까닭을 알린다', (tester) async {
    expect(_root, isNotEmpty, reason: 'KASA_MEDIA_FIXTURE 를 주세요');
    InlineCardVisibility.showAll = true;
    addTearDown(() => InlineCardVisibility.showAll = false);
    final server = Server(Uri.parse(_root));
    addTearDown(server.close);

    /// 시트에 넘어온 파일 — 이름 → (크기, sha256, 사본인가).
    final handed = <String, (int, String, bool)>{};
    InlineSaver.debugReset(
      InlineSaver(
        share: (path, {required owned, anchor}) async {
          final bytes = await File(path).readAsBytes();
          final name = path.split('/').last;
          handed[name] = (bytes.length, sha256.convert(bytes).toString(), owned);
          log('HANDED $name ${bytes.length} owned=$owned anchor=$anchor');
          if (_sheet) {
            log('SHEET $name');
            final r = await shareResultFile(path, owned: owned, anchor: anchor);
            log('SHEET DONE $r');
            // 시트가 끝나면 네이티브가 받은 사본의 폴더를 지운다.
            expect(Directory(File(path).parent.path).existsSync(), isFalse, reason: '$name 사본 정리');
            return r;
          }
          if (owned) await discardSaved(path);
          return {'completed': true, 'activity': 'com.apple.UIKit.activity.SaveToCameraRoll'};
        },
      ),
    );
    addTearDown(() => InlineSaver.debugReset(InlineSaver()));
    final seen = <String, Set<int>>{};
    void watch() {
      for (final MapEntry(:key, :value) in InlineSaver.instance.jobs.value.entries) {
        if (value != null) (seen[key] ??= {}).add((value * 100).floor());
      }
    }

    InlineSaver.instance.jobs.addListener(watch);

    final ids = {
      'demo clip.mp4': '1111111111111111',
      'tone.m4a': '2222222222222222',
      if (_long) 'long.mp4': '6666666666666666',
    };
    final theme = buildTheme(Brightness.light);
    await tester.pumpWidget(
      MaterialApp(
        theme: theme,
        debugShowCheckedModeBanner: false,
        home: Scaffold(
          body: SafeArea(
            child: ListView(
              padding: const EdgeInsets.all(Look.pagePad),
              children: [
                Align(
                  alignment: Alignment.centerLeft,
                  child: SpeechBubble(
                    mine: false,
                    maxWidth: 402 - Look.pagePad * 2 - Look.bubbleFar,
                    child: InlineResultBody(
                      server: server,
                      text: [
                        for (final MapEntry(:key, :value) in ids.entries)
                          '$key\n\n${_block(value, key.endsWith('.m4a') ? 4 : 12)}',
                        '그림\n\n```text\n${List.generate(6, (i) => '[[ki:$_picture:0$i/06]]').join('\n')}\n```\n',
                      ].join('\n'),
                      style: MarkdownStyleSheet.fromTheme(theme),
                      onLink: (_) {},
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await until(
      tester,
      () => find.byTooltip('저장').evaluate().length >= ids.length + 1,
      '카드 정보',
    );

    Finder saveOf(String title) => find.descendant(
      of: find.ancestor(of: find.text(title).last, matching: find.byType(Stack)).first,
      matching: find.byTooltip('저장'),
    );

    for (final MapEntry(key: title, value: id) in ids.entries) {
      final info = InlineMedia.fromJson(await server.inlineMediaInfo(id), id: id)!;
      await press(tester, saveOf(title));
      if (title == 'long.mp4') {
        // 반쯤 받았을 때를 찍는다 — 고리와 둘째 줄의 「저장하는 중 n%」.
        await until(
          tester,
          () => (InlineSaver.instance.jobs.value['km::$id'] ?? 0) >= 0.4,
          '진행 표시',
        );
        expect(find.textContaining('저장하는 중 '), findsOneWidget);
        await binding.takeScreenshot('save-progress');
      }
      await until(
        tester,
        () => handed.containsKey(title) && !InlineSaver.instance.busy('km::$id'),
        '$title 저장',
        limit: Duration(seconds: _sheet ? 180 : 90),
      );
      final (size, sha, owned) = handed[title]!;
      log('SAVED $title $size steps=${seen['km::$id']?.length}');
      expect(size, info.size, reason: '$title 전체');
      expect(sha, info.sha256, reason: '$title 내용');
      expect(owned, isTrue);
      if (title == 'long.mp4') {
        expect(seen['km::$id']!.length, greaterThan(3), reason: '받는 동안 진행이 오른다');
      }
      if (!_sheet) {
        await until(tester, () => find.text('사진 앱에 저장했어요').evaluate().isNotEmpty, '$title 알림');
      }
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
    }

    // 그림은 받아 둔 바이트를 그대로 넘긴다 — 원본 기기가 준 그림과 같아야 한다.
    final png = (await http.get(Uri.parse(_root).resolve('term/inline-result?id=$_picture'))).bodyBytes;
    final pictureSave = find.descendant(
      of: find.ancestor(of: find.bySemanticsLabel('결과 이미지'), matching: find.byType(Stack)).first,
      matching: find.byTooltip('저장'),
    );
    await until(tester, () => tester.getSize(find.bySemanticsLabel('결과 이미지')).height > 10, '그림 풀기');
    await press(tester, pictureSave);
    const pictureName = 'kasaterm-$_picture.png';
    await until(
      tester,
      () => handed.containsKey(pictureName) && !InlineSaver.instance.busy('ki::$_picture'),
      '그림 저장',
      limit: Duration(seconds: _sheet ? 180 : 30),
    );
    expect(handed[pictureName]!.$2, sha256.convert(png).toString());
    log('SAVED $pictureName ${handed[pictureName]!.$1}');
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();

    // 원본이 끊기면 몇 번 다시 묻고 까닭을 알린다. 받던 사본은 남기지 않는다.
    await http.get(Uri.parse(_root).resolve('/__origin?down=1'));
    try {
      final before = handed.length;
      await press(tester, saveOf('demo clip.mp4'));
      await until(
        tester,
        () => find.textContaining('저장하지 못했어요').evaluate().isNotEmpty,
        '끊김 알림',
      );
      // 알림이 올라오는 동안을 기다린다.
      for (var i = 0; i < 10; i++) {
        await tester.pump(const Duration(milliseconds: 60));
        await Future<void>.delayed(const Duration(milliseconds: 60));
      }
      await binding.takeScreenshot('save-failed');
      log('FAILED ${find.textContaining('저장하지 못했어요').evaluate().map((e) => (e.widget as Text).data).join()}');
      expect(handed.length, before);
    } finally {
      await http.get(Uri.parse(_root).resolve('/__origin?down=0'));
    }
    InlineSaver.instance.jobs.removeListener(watch);
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}
