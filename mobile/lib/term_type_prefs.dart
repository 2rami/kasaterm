import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

/// 터미널 글자 모양 — 크기와 줄 간격. 폰 하나에 하나다(키 줄처럼 계정·기기와 상관없다).
@immutable
class TermType {
  const TermType({this.size, this.spacing = 0});

  /// 고를 수 있는 글자 크기(pt). 아래 끝은 폰에서 읽히는 바닥, 위 끝은 아이패드 13 에서 80열이 남는 크기다.
  static const minSize = 10.0;
  static const maxSize = 24.0;

  /// 줄 간격은 기본에 더하고 빼는 몫(%)이다 — 위아래 끝은 글자가 겹치지 않고 화면이 반 넘게 비지 않는 데까지.
  static const minSpacing = -10;
  static const maxSpacing = 60;
  static const spacingStep = 5;

  static const standard = TermType();

  /// 글자 크기. null 이면 자동 — 데스크톱 보통 칸(42열)이 화면 폭을 채우게 13~17 사이에서 고른다.
  final double? size;

  /// 기본 줄 높이(글자 크기의 1.2배)에 더하는 몫(%).
  final int spacing;

  double get lineHeight => 1.2 * (1 + spacing / 100);

  bool get isStandard => this == standard;

  TermType withSize(double? next) =>
      TermType(size: next?.clamp(minSize, maxSize).roundToDouble(), spacing: spacing);

  TermType withSpacing(int next) => TermType(size: size, spacing: next.clamp(minSpacing, maxSpacing));

  String encode() => jsonEncode({'size': size, 'spacing': spacing});

  /// 모르는 값은 기본으로 — 저장본이 깨져도 터미널은 읽힌다.
  static TermType decode(String? raw) {
    if (raw == null || raw.isEmpty) return standard;
    try {
      final data = jsonDecode(raw);
      if (data is! Map) return standard;
      final size = data['size'];
      final spacing = data['spacing'];
      return standard
          .withSize(size is num ? size.toDouble() : null)
          .withSpacing(spacing is int ? spacing : 0);
    } on FormatException {
      return standard;
    }
  }

  @override
  bool operator ==(Object other) => other is TermType && other.size == size && other.spacing == spacing;

  @override
  int get hashCode => Object.hash(size, spacing);
}

final termType = TermTypePrefs();

class TermTypePrefs extends ValueNotifier<TermType> {
  TermTypePrefs() : super(TermType.standard);

  static const _key = 'terminal.type';
  static const _storage = FlutterSecureStorage();
  Future<void>? _loading;
  bool _edited = false;

  /// 처음 부를 때만 읽는다 — 터미널과 설정이 서로 먼저 열려도 같은 값을 본다.
  Future<void> ensureLoaded() => _loading ??= _load();

  Future<void> _load() async {
    try {
      final raw = await _storage.read(key: _key);
      if (!_edited) value = TermType.decode(raw);
    } catch (_) {
      // 저장소가 막혀도 기본 글자로 쓴다.
    }
  }

  void set(TermType next) {
    _edited = true;
    if (next == value) return;
    value = next;
    unawaited(_save(next));
  }

  Future<void> _save(TermType type) async {
    try {
      if (type.isStandard) {
        await _storage.delete(key: _key);
      } else {
        await _storage.write(key: _key, value: type.encode());
      }
    } catch (_) {
      // 저장이 막혀도 이번 실행은 고른 대로 보인다.
    }
  }
}
