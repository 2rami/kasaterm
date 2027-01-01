import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/photo_edit.dart';
import 'package:kasaterm_mobile/screens/photo_editor.dart';

/// 왼쪽 반 빨강, 오른쪽 반 파랑.
Future<ui.Image> _photo(int width, int height) {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  canvas.drawRect(Rect.fromLTWH(0, 0, width / 2, height.toDouble()), Paint()..color = const Color(0xffff0000));
  canvas.drawRect(Rect.fromLTWH(width / 2, 0, width / 2, height.toDouble()), Paint()..color = const Color(0xff0000ff));
  return recorder.endRecording().toImage(width, height);
}

Future<Uint8List> _png(int width, int height) async =>
    (await (await _photo(width, height)).toByteData(format: ui.ImageByteFormat.png))!.buffer.asUint8List();

Future<(Size, Color Function(int, int))> _read(Uint8List png) async {
  final image = (await (await ui.instantiateImageCodec(png)).getNextFrame()).image;
  final data = (await image.toByteData())!;
  return (
    Size(image.width.toDouble(), image.height.toDouble()),
    (int x, int y) {
      final at = (y * image.width + x) * 4;
      return Color.fromARGB(data.getUint8(at + 3), data.getUint8(at), data.getUint8(at + 1), data.getUint8(at + 2));
    },
  );
}

const _red = Color(0xffff0000), _blue = Color(0xff0000ff);

void main() {
  test('돌린 그림에서도 화면 자리와 그림 자리가 서로 맞는다', () {
    const area = Rect.fromLTWH(30, 10, 200, 100);
    for (var turns = 0; turns < 4; turns++) {
      final frame = PhotoFrame.fit(area, turns, const Size(300, 300));
      expect(frame.target.longestSide, 300);
      for (final p in [area.topLeft, area.bottomRight, const Offset(77, 42)]) {
        expect((frame.toImage(frame.toTarget(p)) - p).distance, lessThan(1e-6));
      }
      final all = frame.rectToTarget(area);
      expect((all.topLeft - Offset.zero).distance + (all.bottomRight - frame.target.bottomRight(Offset.zero)).distance, lessThan(1e-6));
    }
    expect(PhotoFrame.fit(area, 1, const Size(300, 300)).toTarget(area.topLeft).dx, 150, reason: '시계 방향이면 왼쪽 위가 오른쪽 위로');
  });

  testWidgets('자르고 돌리고 가린 것이 구운 그림에 남는다', (tester) async {
    await tester.runAsync(() async {
      final image = await _photo(80, 40);
      final edit = const PhotoEdit()
          .cropped(const Rect.fromLTRB(20, 0, 60, 30))
          .marked(const CoverMark(Rect.fromLTRB(20, 0, 30, 10)))
          .marked(const PenMark([Offset(50, 20), Offset(58, 20)], Color(0xff00ff00), 6))
          .turned();
      final (size, at) = await _read(await renderPhotoEdit(image, edit));
      expect(size, const Size(30, 40));
      expect(at(25, 5), CoverMark.color, reason: '왼쪽 위를 가렸으니 돌리면 오른쪽 위');
      expect(at(5, 5), _red);
      expect(at(5, 35), _blue);
      expect(at(10, 34), const Color(0xff00ff00));
    });
  });

  Future<List<Uint8List?>> open(WidgetTester tester, Uint8List bytes, {Size size = const Size(390, 844)}) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    addTearDown(tester.view.reset);
    final results = <Uint8List?>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => results.add(await editAttachmentImage(context, bytes)),
            child: const Text('열기'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('열기'));
    await tester.pumpAndSettle(const Duration(milliseconds: 100), EnginePhase.sendSemanticsUpdate, const Duration(seconds: 2)).catchError((_) => 0);
    for (var i = 0; i < 20 && find.byKey(const ValueKey('photo-canvas')).evaluate().isEmpty; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump();
    }
    expect(find.byKey(const ValueKey('photo-canvas')), findsOneWidget);
    return results;
  }

  Future<void> attach(WidgetTester tester, List<Uint8List?> results) async {
    await tester.tap(find.text('첨부'));
    for (var i = 0; i < 50 && results.isEmpty; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 20));
    }
    await tester.pumpAndSettle();
  }

  testWidgets('손대지 않으면 받은 바이트 그대로, 취소하면 아무것도 안 붙는다', (tester) async {
    final bytes = (await tester.runAsync(() => _png(80, 40)))!;
    var results = await open(tester, bytes);
    await attach(tester, results);
    expect(identical(results.single, bytes), isTrue);
    results = await open(tester, bytes);
    await tester.tap(find.text('취소'));
    await tester.pumpAndSettle();
    expect(results, [null]);
  });

  testWidgets('모서리를 끌면 잘리고, 되돌리기가 물린다', (tester) async {
    final bytes = (await tester.runAsync(() => _png(400, 200)))!;
    final results = await open(tester, bytes);
    final canvas = tester.getRect(find.byKey(const ValueKey('photo-canvas')));
    // 손잡이는 그림 바로 밖에서 잡아도 된다.
    await tester.dragFrom(canvas.topLeft - const Offset(4, 4), Offset(canvas.width / 2, 0));
    await tester.pump();
    await tester.tap(find.byTooltip('오른쪽으로 돌리기'));
    await tester.pump();
    await tester.tap(find.byTooltip('되돌리기'));
    await tester.pump();
    await attach(tester, results);
    await tester.runAsync(() async {
      final (size, at) = await _read(results.single!);
      expect(size.height, 200);
      expect(size.width, closeTo(200, 2));
      expect(at(5, 100), _blue);
    });
  });

  testWidgets('자른 뒤 그리고 가린 자리가 그림 위 제자리에 남는다', (tester) async {
    final bytes = (await tester.runAsync(() => _png(400, 200)))!;
    final results = await open(tester, bytes);
    final canvas = find.byKey(const ValueKey('photo-canvas'));
    await tester.tap(find.byTooltip('가리기'));
    await tester.pump();
    var r = tester.getRect(canvas);
    await tester.dragFrom(r.topLeft + const Offset(2, 2), Offset(r.width / 4, r.height / 2));
    await tester.pump();
    await tester.tap(find.byTooltip('그리기'));
    await tester.pump();
    await tester.tap(find.bySemanticsLabel('노랑'));
    await tester.pump();
    r = tester.getRect(canvas);
    await tester.dragFrom(r.center + Offset(r.width / 8, 0), Offset(r.width / 4, 0));
    await tester.pump();
    await attach(tester, results);
    await tester.runAsync(() async {
      final (size, at) = await _read(results.single!);
      expect(size, const Size(400, 200));
      expect(at(50, 50), CoverMark.color);
      expect(at(50, 150), _red);
      expect(at(300, 100), const Color(0xffffd60a));
      expect(at(300, 30), _blue);
    });
  });
}
