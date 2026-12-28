import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/contrast.dart';
import 'package:kasaterm_mobile/device_wash.dart';
import 'package:kasaterm_mobile/look.dart';
import 'package:kasaterm_mobile/main.dart' show buildTheme;

const _tints = {
  '파랑': Color(0xff5b9dff),
  '보라': Color(0xffa78bff),
  '민트': Color(0xff34d0b6),
  '분홍': Color(0xffff7fb2),
  '살구': Color(0xffff9b78),
};

int _apart(Color a, Color b) {
  final (x, y) = (a.toARGB32(), b.toARGB32());
  return [16, 8, 0].fold(0, (sum, shift) => sum + (((x >> shift) & 0xff) - ((y >> shift) & 0xff)).abs());
}

void main() {
  test('어두운 바탕은 밝기를 지키고 색조만 기기마다 갈린다', () {
    for (final base in [const Color(0xff0f1b2d), const Color(0xff20262e)]) {
      final grounds = {for (final e in _tints.entries) e.key: washGround(base, e.value, Brightness.dark)};
      for (final a in grounds.entries) {
        expect(luminance(a.value), closeTo(luminance(base), 0.006), reason: '${a.key} ${a.value}');
        for (final b in grounds.entries.where((b) => b.key != a.key)) {
          expect(_apart(a.value, b.value), greaterThanOrEqualTo(12), reason: '${a.key} · ${b.key}');
        }
      }
    }
  });

  test('바탕과 칸만 물들고 글자와 신호 색은 그대로다', () {
    for (final brightness in Brightness.values) {
      final theme = buildTheme(brightness);
      final washed = washedTheme(theme, _tints['민트']);
      expect(washed.scaffoldBackgroundColor, isNot(theme.scaffoldBackgroundColor));
      expect(washed.extension<TwinTone>()!.card, isNot(theme.extension<TwinTone>()!.card));
      expect(washed.colorScheme.onSurface, theme.colorScheme.onSurface);
      expect(washed.colorScheme.error, theme.colorScheme.error);
      expect(contrastOf(luminance(washed.colorScheme.onSurface), luminance(washed.extension<TwinTone>()!.card)), greaterThan(4.5));
      expect(washedTheme(theme, null), same(theme), reason: '기기가 하나면 물들이지 않는다');
    }
  });
}
