import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_snapshot_disk.dart';
import 'package:kasaterm_mobile/launch_look.dart';
import 'package:kasaterm_mobile/server.dart';

class MemoryDisk implements HubSnapshotDisk {
  final files = <String, String>{};
  @override
  Future<String?> read(String key) async => files[key];
  @override
  Future<void> write(String key, String text) async => files[key] = text;
  @override
  Future<void> delete(String key) async => files.remove(key);
}

const tokens = DesignTokens(
  dark: true,
  bg: 0xff1e1e2e,
  fg: 0xffcdd6f4,
  accent: 0xff89b4fa,
  ansi: [
    0xff45475a, 0xfff38ba8, 0xffa6e3a1, 0xfff9e2af, 0xff89b4fa, 0xfff5c2e7, 0xff94e2d5, 0xffbac2de,
    0xff585b70, 0xfff38ba8, 0xffa6e3a1, 0xfff9e2af, 0xff89b4fa, 0xfff5c2e7, 0xff94e2d5, 0xffa6adc8,
  ],
  surface: 0xff313244,
  surfaceHover: 0xff45475a,
  border: 0xff585b70,
  text: 0xffcdd6f4,
  textDim: 0xffa6adc8,
  onAccent: 0xff11111b,
  danger: 0xfff38ba8,
  characterAccents: {'kiri': 0xff9aa7b8},
  minContrast: 3,
);

void main() {
  test('the desktop colors read back as they were', () {
    final back = DesignTokens.fromJson(tokens.toJson())!;
    expect(back.dark, isTrue);
    expect([back.bg, back.fg, back.accent, back.surface, back.surfaceHover, back.border, back.text, back.textDim, back.onAccent, back.danger],
        [tokens.bg, tokens.fg, tokens.accent, tokens.surface, tokens.surfaceHover, tokens.border, tokens.text, tokens.textDim, tokens.onAccent, tokens.danger]);
    expect(back.ansi, tokens.ansi);
    expect(back.characterAccents, tokens.characterAccents);
    expect(back.minContrast, 3);
  });

  test('the next launch starts in the look the app last wore', () async {
    final disk = MemoryDisk();
    final mode = ValueNotifier(ThemeMode.system);
    final colors = ValueNotifier<DesignTokens?>(null);
    LaunchLook(disk: disk).keep(mode, colors);
    mode.value = ThemeMode.dark;
    colors.value = tokens;
    // 기계를 바꾸는 사이 비는 색은 남기지 않는다.
    colors.value = null;
    await Future<void>.delayed(const Duration(milliseconds: 700));
    expect(disk.files, contains('launch-look'));

    final nextMode = ValueNotifier(ThemeMode.system);
    final nextColors = ValueNotifier<DesignTokens?>(null);
    await LaunchLook(disk: disk).restore(nextMode, nextColors);
    expect(nextMode.value, ThemeMode.dark);
    expect(nextColors.value?.bg, tokens.bg);
  });

  test('a broken record leaves the phone look', () async {
    final disk = MemoryDisk()..files['launch-look'] = '{not json';
    final mode = ValueNotifier(ThemeMode.light);
    final colors = ValueNotifier<DesignTokens?>(null);
    await LaunchLook(disk: disk).restore(mode, colors);
    expect(mode.value, ThemeMode.light);
    expect(colors.value, isNull);
  });
}
