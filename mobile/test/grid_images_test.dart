import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/grid.dart';
import 'package:kasaterm_mobile/grid_canvas.dart';
import 'package:kasaterm_mobile/reflow.dart';
import 'package:kasaterm_mobile/server.dart';
import 'package:kasaterm_mobile/term_session.dart';

Map<String, Object?> placement({int row = 1, Object? clip, String id = '42'}) =>
    {'id': id, 'row': row, 'col': 2, 'cols': 4, 'rows': 3, 'clip': clip};

Map<String, Object?> frame(List<Object?> images) => {
  't': 'grid',
  'cols': 10,
  'rows': 5,
  'cursor': [0, 0],
  'cursorVisible': false,
  'images': images,
};

class _NativeHttp extends HttpOverrides {}

Future<void> until(bool Function() done) async {
  for (var attempt = 0; attempt < 100 && !done(); attempt++) {
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
  expect(done(), isTrue);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'placements are complete, signed rows survive, old frames clear them',
    () {
      final grid = Grid()
        ..apply(
          frame([
            placement(
              row: -1,
              clip: {'row': 0, 'col': 3, 'cols': 2, 'rows': 2},
            ),
            placement(id: '43'),
          ]),
        );
      expect(grid.images[0].rect.row, -1);
      expect(grid.images[0].clip.col, 3);
      expect(grid.images[0].upscale, isTrue);
      expect(grid.images[1].upscale, isFalse);
      grid.apply(frame([placement(id: '43', row: 2)]));
      expect(grid.images.single.id, '43');
      expect(grid.images.single.rect.row, 2);
      grid.apply({'t': 'grid', 'cols': 10, 'rows': 5});
      expect(grid.images, isEmpty);
    },
  );

  test(
    'only intact-width live images survive reflow, clipped history stays blank',
    () {
      final g = Grid()
        ..apply(frame([placement(row: -1), placement(id: '43', row: 2)]));
      final combined = CombinedGrid([
        [const Run('past', DefaultColor(), DefaultColor(), 0)],
      ], g);
      final reflow = Reflow();
      final view = reflow.apply(combined, 10);
      expect(view.images.first.rect.row, 0);
      expect(view.images.first.clip.row, 1);
      expect(view.images.first.clip.rows, 2);
      expect(view.images.last.rect.row, 3);
      expect(
        view.rows,
        6,
        reason: 'blank rows reserved for the image must not be trimmed',
      );
      expect(reflow.apply(combined, 8).images, isEmpty);
      expect(reflow.apply(combined, 12).images, isEmpty);
      g.apply(frame([]));
      expect(
        reflow.apply(CombinedGrid(combined.history, g), 10).images,
        isEmpty,
      );
    },
  );

  testWidgets('GridCanvas contains and clips an image in terminal cells', (
    tester,
  ) async {
    final grid = Grid()
      ..apply(
        frame([
          placement(clip: {'row': 1, 'col': 4, 'cols': 2, 'rows': 3}),
        ]),
      );
    final image = (await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      final canvas = Canvas(recorder);
      canvas.drawRect(
        const Rect.fromLTWH(0, 0, 40, 40),
        Paint()..color = Colors.red,
      );
      final picture = recorder.endRecording();
      final image = await picture.toImage(40, 40);
      picture.dispose();
      return image;
    }))!;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Center(
            child: SizedBox(
              width: 200,
              height: 100,
              child: GridCanvas(
                grid: grid,
                version: grid.version,
                palette: TerminalPalette.of(context),
                contain: true,
                images: {'42': image},
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final paintFinder = find
        .descendant(
          of: find.byType(GridCanvas),
          matching: find.byWidgetPredicate(
            (w) => w is CustomPaint && w.painter != null,
          ),
        )
        .first;
    final size = tester.getSize(paintFinder);
    final painter = tester.widget<CustomPaint>(paintFinder).painter!;
    final pixels = (await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      painter.paint(Canvas(recorder), size);
      final picture = recorder.endRecording();
      final painted = await picture.toImage(
        size.width.ceil(),
        size.height.ceil(),
      );
      final bytes = (await painted.toByteData(
        format: ui.ImageByteFormat.rawRgba,
      ))!;
      painted.dispose();
      picture.dispose();
      return bytes;
    }))!;
    bool redAt(double col, double row) {
      final x = (size.width * col / grid.cols).floor();
      final y = (size.height * row / grid.rows).floor();
      final offset = (y * size.width.ceil() + x) * 4;
      return pixels.getUint8(offset) > 230 && pixels.getUint8(offset + 1) < 80;
    }

    expect(redAt(4.5, 2.5), isTrue);
    expect(redAt(3.5, 2.5), isFalse, reason: 'outside kitty clip');
    expect(redAt(4.5, 0.5), isFalse, reason: 'outside placement');
    await tester.pumpWidget(const SizedBox());
    image.dispose();
  });

  test(
    'one PNG request per live id across grid updates, cleared on removal',
    () => HttpOverrides.runWithHttpOverrides(() async {
      final http = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      WebSocket? ws;
      var requests = 0;
      String? optIn;
      http.listen((request) async {
        if (WebSocketTransformer.isUpgradeRequest(request)) {
          optIn = request.uri.queryParameters['inline_images'];
          ws = await WebSocketTransformer.upgrade(request);
          ws!.add(
            jsonEncode({
              't': 'size',
              'cols': 10,
              'rows': 5,
              'capabilities': {'viewport_latest': 1},
            }),
          );
          ws!.listen((_) {});
        } else if (request.uri.path == '/term/grid-image') {
          requests++;
          expect(request.uri.queryParameters, {'pane': '%3', 'id': '42'});
          request.response.headers.contentType = ContentType('image', 'png');
          request.response.add(
            base64Decode(
              'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNomLAAAANEAbF61zYUAAAAAElFTkSuQmCC',
            ),
          );
          await request.response.close();
        } else {
          request.response.statusCode = 404;
          await request.response.close();
        }
      });
      final server = Server(Uri.parse('http://127.0.0.1:${http.port}/'));
      final session = TermSession(
        server,
        Pane(
          id: '%3',
          name: 'fixture',
          title: '',
          status: 'active',
          window: 0,
          cwd: '/tmp',
        ),
      )..connect();
      try {
        await until(() => ws != null);
        expect(optIn, '1');
        ws!.add(jsonEncode(frame([placement()])));
        await until(() => session.images.containsKey('42'));
        final image = session.images['42'];
        final version = session.grid.version;
        ws!.add(jsonEncode(frame([placement(row: 2), placement(row: 3)])));
        await until(() => session.grid.version > version);
        expect(requests, 1);
        expect(identical(session.images['42'], image), isTrue);
        ws!.add(jsonEncode(frame([])));
        await until(() => session.images.isEmpty);
      } finally {
        session.dispose();
        server.close();
        await http.close(force: true);
      }
    }, _NativeHttp()),
  );
}
