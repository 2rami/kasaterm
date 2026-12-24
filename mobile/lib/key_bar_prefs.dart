import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'account_prefs.dart';

/// 키 그림 — `assets/icons/keys/` 의 선 그림. 터미널 키는 [TermKey.asset], 화면 거울만 쓰는 그림(alt·shift·글 넣기·
/// 드래그·space)도 같은 곳에 둔다.
String keyGlyph(String name) => 'assets/icons/keys/$name.svg';

/// 키 줄의 뜻 묶음 — 키 줄에서 같은 묶음이 이어지면 알약 판 하나에 담는다.
enum KeyGroup { find, control, move, edit }

/// 터미널 키 줄의 키 하나. [id] 는 저장 이름이자 그림 파일 이름(`assets/icons/keys/<id>.svg`)이라 바꾸지 않는다 —
/// 바꾸면 고른 순서·숨김이 풀린다.
enum TermKey {
  palette('palette', '찾기 · ⌘', KeyGroup.find),
  esc('esc', 'Esc', KeyGroup.control),
  tab('tab', 'Tab', KeyGroup.control),
  ctrl('ctrl', 'Ctrl · 다음 글자와 함께', KeyGroup.control),
  interrupt('ctrl-c', '멈추기 · Ctrl-C', KeyGroup.control),
  background('ctrl-b', '백그라운드로 · Ctrl-B', KeyGroup.control),
  left('left', '왼쪽', KeyGroup.move),
  down('down', '아래', KeyGroup.move),
  up('up', '위', KeyGroup.move),
  right('right', '오른쪽', KeyGroup.move),
  backspace('backspace', '지우기', KeyGroup.edit),
  newline('newline', '줄바꿈 · Shift+Enter', KeyGroup.edit),
  enter('enter', '엔터', KeyGroup.edit),
  backTab('shift-tab', 'Shift+Tab · Claude 모드 바꾸기', KeyGroup.control),
  home('home', '줄 처음 · Home', KeyGroup.move),
  end('end', '줄 끝 · End', KeyGroup.move),
  pageUp('page-up', '앞 쪽 · PgUp', KeyGroup.move),
  pageDown('page-down', '뒤 쪽 · PgDn', KeyGroup.move),
  delete('delete', '뒤 글자 지우기 · Delete', KeyGroup.edit);

  const TermKey(this.id, this.title, this.group);

  final String id;

  /// 읽어 주는 이름이자 설정에서 칩을 꾹 누르면 뜨는 말.
  final String title;

  final KeyGroup group;

  String get asset => keyGlyph(id);

  static TermKey? byId(String id) => values.where((k) => k.id == id).firstOrNull;
}

/// 키 줄을 알약 판으로 나눈다 — 차례는 사람이 고른 그대로, 뜻 묶음이 바뀌는 자리에서만 끊는다.
List<List<TermKey>> keyPads(List<TermKey> keys) {
  final pads = <List<TermKey>>[];
  for (final key in keys) {
    if (pads.isEmpty || pads.last.last.group != key.group) {
      pads.add([key]);
    } else {
      pads.last.add(key);
    }
  }
  return pads;
}

/// 키 줄에 보이는 키와 그 차례. 나머지 키는 「더 넣을 키」다.
@immutable
class KeyBarLayout {
  KeyBarLayout._(Iterable<TermKey> shown) : shown = List.unmodifiable(shown.toSet());

  final List<TermKey> shown;

  /// 키 줄에 없는 키 — 기본 차례대로.
  List<TermKey> get hidden => [
    for (final k in TermKey.values)
      if (!shown.contains(k)) k,
  ];

  /// 처음부터 보일 만큼 자주 쓰는 키가 아니면 「더 넣을 키」에 둔다.
  static final standard = KeyBarLayout._(TermKey.values.where((k) => !_addedLater.contains(k)));
  static const _addedLater = {
    TermKey.backTab,
    TermKey.home,
    TermKey.end,
    TermKey.pageUp,
    TermKey.pageDown,
    TermKey.delete,
  };

  bool get isStandard => this == standard;

  KeyBarLayout removed(TermKey key) => KeyBarLayout._(shown.where((k) => k != key));

  /// 키 줄 끝에 붙인다.
  KeyBarLayout added(TermKey key) => KeyBarLayout._([...shown, key]);

  /// [key] 를 키 줄의 [index] 자리로 — [key] 를 뺀 줄 기준이다.
  KeyBarLayout moved(TermKey key, int index) {
    if (!shown.contains(key)) return this;
    final next = [...shown]..remove(key);
    next.insert(index.clamp(0, next.length), key);
    return KeyBarLayout._(next);
  }

  /// 저장할 때 키 줄에 없는 키도 적어 둔다 — 그래야 다음 버전에서 새로 생긴 키와 일부러 뺀 키를 가른다.
  String encode() => jsonEncode({
    'order': [
      for (final k in [...shown, ...hidden]) k.id,
    ],
    'hidden': [for (final k in hidden) k.id],
  });

  /// 저장본을 읽는다. 모르는 이름은 버리고, 저장 뒤에 생긴 키는 기본 차례에서 바로 앞 키 뒤에 기본 숨김대로 넣는다 —
  /// 새 버전이 키를 더해도 사람이 고른 차례가 흐트러지지 않는다.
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
    for (final (i, k) in TermKey.values.indexed) {
      if (order.contains(k)) continue;
      final before = TermKey.values.take(i).lastWhere(order.contains, orElse: () => k);
      order.insert(before == k ? 0 : order.indexOf(before) + 1, k);
      if (_addedLater.contains(k)) hidden.add(k);
    }
    return KeyBarLayout._(order.where((k) => !hidden.contains(k)));
  }

  @override
  bool operator ==(Object other) => other is KeyBarLayout && listEquals(shown, other.shown);

  @override
  int get hashCode => Object.hashAll(shown);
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
    unawaited(_save(next).then((_) => accountPrefs.changed('phone_keys')));
  }

  /// 계정에 올릴 값. 기본 그대로면 null.
  Future<Object?> shared() async {
    await ensureLoaded();
    return _edited || !value.isStandard ? jsonDecode(value.encode()) : null;
  }

  /// 다른 기기에서 고른 키 줄.
  Future<void> take(Object? layout) async {
    if (layout is! Map) return;
    await ensureLoaded();
    final next = KeyBarLayout.decode(jsonEncode(layout));
    if (next == value) return;
    value = next;
    await _save(next);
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
