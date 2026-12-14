import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/original_assets.dart';
import 'package:kasaterm_mobile/sprite_cache.dart';
import 'package:kasaterm_mobile/student_art.dart';
import 'package:kasaterm_mobile/twins_loading.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('application manifest ships original art without historical student folders', () async {
    final manifest = await AssetManifest.loadFromAssetBundle(rootBundle);
    final assets = manifest.listAssets();
    expect(assets.where((path) => path.startsWith('assets/students/')), isEmpty);
    expect(
      assets.where((path) => path.startsWith('assets/original/')),
      unorderedEquals({umbrellaPairAsset, ...originalCharacterAssets.values}),
    );
  });

  test('original art decodes with a transparent background', () async {
    for (final path in {umbrellaPairAsset, ...originalCharacterAssets.values}) {
      final data = await rootBundle.load(path);
      final codec = await ui.instantiateImageCodec(data.buffer.asUint8List());
      final image = (await codec.getNextFrame()).image;
      expect(image.width, path == umbrellaPairAsset ? 880 : 1024);
      expect(image.height, path == umbrellaPairAsset ? 971 : 1024);
      final pixels = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
      final corners = [3, (image.width - 1) * 4 + 3,
        (image.width * (image.height - 1)) * 4 + 3, pixels.lengthInBytes - 1];
      expect(corners.map(pixels.getUint8), contains(0), reason: path);
      image.dispose();
      codec.dispose();
    }
  });

  test('unknown legacy sprites keep terminal text instead of requesting removed files', () {
    final cache = SpriteCache();
    expect(cache.available('kasa_shio', 'idle'), isFalse);
    expect(cache.frame('kasa_shio', 'idle', 0), isNull);
    expect(cache.available(tsuyuSlug, 'idle'), isTrue);
    expect(cache.available(ameSlug, 'idle'), isTrue);
    expect(originalCharacterAssets['kasa_sky'], originalCharacterAssets[tsuyuSlug]);
    expect(originalCharacterAssets['kasa_amber'], originalCharacterAssets[ameSlug]);
    cache.dispose();
  });

  testWidgets('loading uses the umbrella scene and refresh uses the icon artwork', (tester) async {
    await tester.pumpWidget(const MaterialApp(
      home: Column(children: [TwinsStage(t: 0), TwinsMark()]),
    ));
    await tester.pumpAndSettle();
    for (final image in [umbrellaPairAsset, originalCharacterAssets[tsuyuSlug], originalCharacterAssets[ameSlug]]) {
      expect(find.byWidgetPredicate((widget) {
        return widget is Image && widget.image is ResizeImage &&
            (widget.image as ResizeImage).imageProvider is AssetImage &&
            ((widget.image as ResizeImage).imageProvider as AssetImage).assetName == image;
      }), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('unknown portraits show a neutral fallback', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: StudentFace(slug: 'kasa_shio')));
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.person_outline), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
