import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart' show Icons;
import 'package:flutter/widgets.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

/// 터미널 키 줄의 키 하나. [id] 는 저장 이름이라 바꾸지 않는다 — 바꾸면 고른 순서·숨김이 풀린다.
enum TermKey {
  palette('palette', '찾기 · ⌘', icon: Icons.keyboard_command_key),
  esc('esc', 'Esc', label: 'esc'),
  tab('tab', 'Tab', label: 'tab'),
  ctrl('ctrl', 'Ctrl · 다음 글자와 함께', label: 'ctrl'),
  interrupt('ctrl-c', '멈추기 · Ctrl-C', label: '^C'),
  left('left', '왼쪽', icon: Icons.keyboard_arrow_left),
  down('down', '아래', icon: Icons.keyboard_arrow_down),
  up('up', '위', icon: Icons.keyboard_arrow_up),
  right('right', '오른쪽', icon: Icons.keyboard_arrow_right),
  backspace('backspace', '지우기', icon: Icons.backspace_outlined),
  newline('newline', '줄바꿈 · Shift+Enter', label: '⇧↵'),
  enter('enter', '엔터', icon: Icons.keyboard_return),
  backTab('shift-tab', 'Shift+Tab · Claude 모드 바꾸기', label: '⇧tab'),
  home('home', '줄 처음 · Home', label: 'home'),
  end('end', '줄 끝 · End', label: 'end'),
  pageUp('page-up', '앞 쪽 · PgUp', label: 'pgup'),
  pageDown('page-down', '뒤 쪽 · PgDn', label: 'pgdn'),
  delete('delete', '뒤 글자 지우기 · Delete', label: 'del');

  const TermKey(this.id, this.title, {this.label, this.icon});

  final String id;

  /// 설정 목록에 쓰는 이름.
  final String title;

  /// 키 줄에 그리는 글자나 아이콘 — 둘 중 하나.
  final String? label;
  final IconData? icon;

  static TermKey? byId(String id) => values.where((k) => k.id == id).firstOrNull;
}

/// 키 줄의 차례와 숨긴 키. [order] 에는 모든 키가 한 번씩 있다.
@immutable
class KeyBarLayout {
  KeyBarLayout._(List<TermKey> order, Set<TermKey> hidden)
    : order = List.unmodifiable(order),
      hidden = Set.unmodifiable(hidden);

  final List<TermKey> order;
  final Set<TermKey> hidden;

  /// 기본은 맨 앞 ⌘ 뒤에 편집이 생기기 전 키 줄 그대로다. 그 뒤에 더한 키는 숨긴 채로 끝에 둔다.
  static final standard = KeyBarLayout._(TermKey.values, _addedLater);
  static const _addedLater = {
    TermKey.backTab,
    TermKey.home,
    TermKey.end,
    TermKey.pageUp,
    TermKey.pageDown,
    TermKey.delete,
  };

  List<TermKey> get shown => [for (final k in order) if (!hidden.contains(k)) k];

  bool get isStandard =>
      listEquals(order, standard.order) && setEquals(hidden, standard.hidden);

  KeyBarLayout toggled(TermKey key) => KeyBarLayout._(
    order,
    hidden.contains(key) ? ({...hidden}..remove(key)) : {...hidden, key},
  );

  /// `ReorderableListView.onReorder` 의 두 번호 그대로 — [to] 는 빼기 전 자리 기준이다.
  KeyBarLayout moved(int from, int to) {
    if (from < 0 || from >= order.length) return this;
    final target = (from < to ? to - 1 : to).clamp(0, order.length - 1);
    if (target == from) return this;
    final next = [...order];
    next.insert(target, next.removeAt(from));
    return KeyBarLayout._(next, hidden);
  }

  String encode() => jsonEncode({
    'order': [for (final k in order) k.id],
    'hidden': [for (final k in order) if (hidden.contains(k)) k.id],
  });

  /// 저장본을 읽는다. 모르는 이름은 버리고, 저장 뒤에 생긴 키는 기본 차례에서 바로 앞 키 뒤에 기본 숨김대로 넣는다 —
  /// 새 판이 키를 더해도 사람이 고른 차례가 흐트러지지 않는다.
  static KeyBarLayout decode(String? raw) {
    if (raw == null || raw.isEmpty) return standard;
    final Object? data;
    try {
      data = jsonDecode(raw);
    } on FormatException {
      return standard;
    }
    if (data is! Map) return standard;
    List<TermKey> keys(Object? list) => [
      if (list is List)
        for (final id in list)
          if (id is String) ?TermKey.byId(id),
    ];
    final order = <TermKey>[];
    for (final k in keys(data['order'])) {
      if (!order.contains(k)) order.add(k);
    }
    final hidden = keys(data['hidden']).toSet();
    for (final (i, k) in standard.order.indexed) {
      if (order.contains(k)) continue;
      final before = standard.order.take(i).lastWhere(order.contains, orElse: () => k);
      order.insert(before == k ? 0 : order.indexOf(before) + 1, k);
      if (standard.hidden.contains(k)) hidden.add(k);
    }
    return KeyBarLayout._(order, hidden);
  }

  @override
  bool operator ==(Object other) =>
      other is KeyBarLayout && listEquals(order, other.order) && setEquals(hidden, other.hidden);

  @override
  int get hashCode => Object.hash(Object.hashAll(order), Object.hashAllUnordered(hidden));
}

/// 이 폰의 키 줄 — 계정·기기와 상관없이 폰 하나에 하나다. 열 때 한 번 읽고 바꿀 때마다 쓴다.
final keyBarLayout = KeyBarPrefs();

class KeyBarPrefs extends ValueNotifier<KeyBarLayout> {
  KeyBarPrefs() : super(KeyBarLayout.standard);

  static const _key = 'terminal.key-bar';
  static const _storage = FlutterSecureStorage();
  Future<void>? _loading;
  bool _edited = false;

  /// 처음 부를 때만 읽는다 — 터미널과 설정이 서로 먼저 열려도 같은 값을 본다.
  Future<void> ensureLoaded() => _loading ??= _load();

  Future<void> _load() async {
    try {
      final raw = await _storage.read(key: _key);
      if (!_edited) value = KeyBarLayout.decode(raw);
    } catch (_) {
      // 저장소가 막혀도 기본 키 줄로 쓴다.
    }
  }

  void set(KeyBarLayout next) {
    _edited = true;
    if (next == value) return;
    value = next;
    unawaited(_save(next));
  }

  Future<void> _save(KeyBarLayout layout) async {
    try {
      if (layout.isStandard) {
        await _storage.delete(key: _key);
      } else {
        await _storage.write(key: _key, value: layout.encode());
      }
    } catch (_) {
      // 저장이 막혀도 이번 실행은 고른 대로 보인다.
    }
  }
}
