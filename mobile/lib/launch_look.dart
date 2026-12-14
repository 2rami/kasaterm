import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import 'hub_snapshot_disk.dart';
import 'server.dart';

/// 켤 때 첫 화면이 입을 얼굴 — 지난번 마지막으로 입은 밝기 설정과 데스크톱 색.
/// 밝기 설정은 보안 저장소에서, 데스크톱 색은 연결 뒤에야 와서, 그 사이 대기 화면이 폰 기본 밝기로 떴다가 뒤집혔다.
class LaunchLook {
  LaunchLook({HubSnapshotDisk? disk}) : _disk = disk ?? openHubSnapshotDisk();

  final HubSnapshotDisk? _disk;
  static const _key = 'launch-look';
  ThemeMode? _mode;
  DesignTokens? _tokens;
  Timer? _save;

  /// 지난 얼굴을 [mode]·[tokens] 에 싣는다. 디스크가 느려도 첫 화면을 붙잡지 않게 짧게만 기다린다.
  Future<void> restore(ValueNotifier<ThemeMode> mode, ValueNotifier<DesignTokens?> tokens) async {
    final disk = _disk;
    if (disk == null) return;
    try {
      final raw = await disk.read(_key).timeout(const Duration(milliseconds: 250));
      if (raw == null) return;
      final json = jsonDecode(raw);
      if (json is! Map) return;
      final saved = ThemeMode.values.where((m) => m.name == json['mode']).firstOrNull;
      if (saved != null) mode.value = _mode = saved;
      final t = DesignTokens.fromJson(json['tokens']);
      if (t != null) tokens.value = _tokens = t;
    } catch (_) {
      // 깨졌거나 늦은 기록은 버린다 — 첫 화면은 폰 기본 얼굴로 선다.
    }
  }

  /// 바뀔 때마다 남긴다. 기계를 바꾸는 사이 색이 잠깐 비는 것은 남기지 않는다 — 다음 기계의 색이 곧 온다.
  void keep(ValueNotifier<ThemeMode> mode, ValueNotifier<DesignTokens?> tokens) {
    void changed() {
      final t = tokens.value;
      if (mode.value == _mode && (t == null || identical(t, _tokens))) return;
      _mode = mode.value;
      if (t != null) _tokens = t;
      _save?.cancel();
      _save = Timer(const Duration(milliseconds: 500), _write);
    }

    mode.addListener(changed);
    tokens.addListener(changed);
  }

  Future<void> _write() async {
    final disk = _disk;
    if (disk == null) return;
    try {
      await disk.write(_key, jsonEncode({'mode': _mode?.name, 'tokens': _tokens?.toJson()}));
    } catch (_) {
      // 못 남기면 다음 첫 화면만 폰 기본 얼굴이다.
    }
  }
}

final launchLook = LaunchLook();
