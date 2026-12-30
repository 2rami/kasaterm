import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/contrast.dart';
import 'package:kasaterm_mobile/device_tint.dart';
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
  test('어느 기기든 밝기는 같고 색조만 갈린다 — 본디 어두운 바탕도 검정에 묻히지 않는다', () {
    for (final base in [const Color(0xff0f1b2d), const Color(0xff20262e), const Color(0xff2a323c)]) {
      final grounds = {for (final e in _tints.entries) e.key: washGround(base, e.value, Brightness.dark)};
      for (final a in grounds.entries) {
        expect(luminance(a.value), closeTo(luminance(grounds['민트']!), 0.012), reason: '${a.key} 만 밝거나 어둡다: ${a.value}');
        expect([a.value.r, a.value.g, a.value.b].every((v) => v > 0), isTrue, reason: '${a.key} 의 색이 잘렸다');
        for (final b in grounds.entries.where((b) => b.key != a.key)) {
          expect(_apart(a.value, b.value), greaterThanOrEqualTo(12), reason: '${a.key} · ${b.key}');
        }
      }
    }
  });

  test('데스크톱과 같은 색이 나온다', () {
    // `theme.rs` 의 시험이 같은 바탕과 민트로 같은 값을 본다.
    int channel(double v) => (v * 255).round();
    final rooms = washGround(const Color(0xff2a323c), const Color(0xff34d0b6), Brightness.dark);
    expect([channel(rooms.r), channel(rooms.g), channel(rooms.b)], [3, 45, 47]);
    final pane = washGround(const Color(0xff252c35), const Color(0xff34d0b6), Brightness.dark, of: WashOf.pane);
    expect([channel(pane.r), channel(pane.g), channel(pane.b)], [11, 33, 35]);
  });

  test('입히는 정도를 따른다', () {
    final theme = buildTheme(Brightness.dark);
    final tint = _tints['보라'];
    expect(washedTheme(theme, tint, how: const DeviceTint(reach: TintReach.off)), same(theme));
    expect(washedTheme(theme, tint, how: const DeviceTint(reach: TintReach.sidebar), pane: true), same(theme), reason: '사이드바만이면 연 칸은 제 색이다');
    expect(washedTheme(theme, tint, how: const DeviceTint(depth: 0)).scaffoldBackgroundColor.toARGB32(), theme.scaffoldBackgroundColor.toARGB32());
    expect(DeviceTint.parse({'device_tint': 'sidebar', 'device_tint_depth': 80}), const DeviceTint(reach: TintReach.sidebar, depth: 80));
    expect(DeviceTint.parse({'device_tint': 'moon', 'device_tint_pane': 900}), const DeviceTint(pane: 100));
    expect(DeviceTint.parse(null), const DeviceTint());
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
