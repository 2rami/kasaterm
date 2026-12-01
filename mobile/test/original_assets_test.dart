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
      unorderedEquals(originalCharacterAssets.values.toSet()),
    );
  });

  test('original art decodes with transparent corners', () async {
    for (final path in originalCharacterAssets.values.toSet()) {
      final data = await rootBundle.load(path);
      final codec = await ui.instantiateImageCodec(data.buffer.asUint8List());
      final image = (await codec.getNextFrame()).image;
      expect(image.width, 1024);
      expect(image.height, 1024);
      final pixels = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
      for (final offset in [3, (image.width - 1) * 4 + 3,
        (image.width * (image.height - 1)) * 4 + 3, pixels.lengthInBytes - 1]) {
        expect(pixels.getUint8(offset), 0, reason: path);
      }
      image.dispose();
      codec.dispose();
    }
  });

  test('unknown legacy sprites keep terminal text instead of requesting removed files', () {
    final cache = SpriteCache();
    expect(cache.available('shiroko', 'idle'), isFalse);
    expect(cache.frame('shiroko', 'idle', 0), isNull);
    expect(cache.available(tsuyuSlug, 'idle'), isTrue);
    expect(cache.available(ameSlug, 'idle'), isTrue);
    expect(originalCharacterAssets['kasa_sky'], originalCharacterAssets[tsuyuSlug]);
    expect(originalCharacterAssets['kasa_amber'], originalCharacterAssets[ameSlug]);
    cache.dispose();
  });

  testWidgets('loading and refresh art draw the current pair', (tester) async {
    await tester.pumpWidget(const MaterialApp(
      home: Column(children: [TwinsStage(t: 0), TwinsMark()]),
    ));
    await tester.pumpAndSettle();
    for (final slug in [tsuyuSlug, ameSlug]) {
      final image = originalCharacterAssets[slug];
      expect(find.byWidgetPredicate((widget) {
        return widget is Image && widget.image is ResizeImage &&
            (widget.image as ResizeImage).imageProvider is AssetImage &&
            ((widget.image as ResizeImage).imageProvider as AssetImage).assetName == image;
      }), findsNWidgets(2));
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('unknown portraits show a neutral fallback', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: StudentFace(slug: 'shiroko')));
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.person_outline), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
