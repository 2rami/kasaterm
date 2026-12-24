import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:flutter/services.dart';

/// 상태줄 로고 그림 — 번들에서 한 번 풀어 칸마다 같이 쓴다. 캐릭터 그림은 데스크톱이 입힌 테마를 따라야 해서
/// 번들에 두지 않고 `walkSheets` 로 받는다.
class IconCache extends ChangeNotifier {
  final _images = <String, ui.Image>{};
  final _loading = <String>{};
  final _missing = <String>{};

  /// `assets/icons/<name>.png`(흰 형상 + 알파) — 그릴 때 색을 입힌다.
  ui.Image? icon(String name) {
    final path = 'assets/icons/$name.png';
    final img = _images[path];
    if (img != null) return img;
    if (!_loading.contains(path) && !_missing.contains(path)) {
      _loading.add(path);
      _load(path);
    }
    return null;
  }

  Future<void> _load(String path) async {
    try {
      final bytes = await rootBundle.load(path);
      _images[path] = await decodeImageFromList(bytes.buffer.asUint8List());
    } catch (_) {
      _missing.add(path);
    } finally {
      _loading.remove(path);
    }
    notifyListeners();
  }
}

final iconCache = IconCache();
