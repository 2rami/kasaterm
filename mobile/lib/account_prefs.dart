import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'app_icon.dart';
import 'hub_prefs.dart';
import 'key_bar_prefs.dart';
import 'relay_account.dart';
import 'theme_prefs.dart';
import 'weather/store.dart';

/// 이 기기만 따로 쓸 수 있는 묶음 — 데스크톱 「계정 · 기기끼리 맞추기」와 짝이다.
enum SharedGroup {
  look('모양', '앱 아이콘과 밝기'),
  work('작업 표시', '비와 프로세스바, 세기, 바람'),
  rooms('방 화면과 키 줄', '메뉴 차례, 방 접기, 터미널 키 줄');

  const SharedGroup(this.label, this.what);

  final String label;
  final String what;
}

/// 폰·태블릿끼리 맞추는 값 하나. 관문은 뜻을 모른 채 넘기니 [take] 가 모르는 모양을 기본값으로 읽어야 한다.
class SharedPref {
  const SharedPref(this.key, {required this.read, required this.take});

  final String key;

  /// 지금 값. 손대지 않았으면 null — 기본값으로 다른 기기의 고른 값을 덮지 않는다.
  final Future<Object?> Function() read;
  final Future<void> Function(Object? value) take;
}

final accountPrefs = AccountPrefs();

/// 계정의 설정을 앞에 떠 있는 동안 15초마다 받아 온다. 방 화면·키 줄은 여기서 맞추고, 밝기와 작업 표시는 받은 것을 넘겨준다.
class AccountPrefs extends ChangeNotifier {
  AccountPrefs({RelayAccountApi Function(AccountSession)? apiFactory, List<SharedPref>? prefs})
    : _factory = apiFactory ?? ((s) => RelayAccountApi(s.origin, session: s)),
      prefs = prefs ?? _shared;

  static final _shared = [
    SharedPref('phone_rooms', read: HubPrefs.readLook, take: HubPrefs.takeLook),
    SharedPref('phone_keys', read: () => keyBarLayout.shared(), take: (value) => keyBarLayout.take(value)),
  ];
  static const _storage = FlutterSecureStorage();
  static const _apartKey = 'sync.apart';
  static const _every = Duration(seconds: 15);

  final RelayAccountApi Function(AccountSession) _factory;
  final List<SharedPref> prefs;

  Set<SharedGroup> _apart = {};
  Future<void>? _loading;
  AccountSession? _account;
  RelayAccountApi? _api;
  int _generation = 0;
  Set<String> _pending = {};
  Map<String, Object?> _seen = {};
  bool _foreground = true;
  Timer? _poll;
  Future<void> _work = Future.value();

  /// 못 맞춘 까닭 — 다 맞았으면 null.
  final note = ValueNotifier<String?>(null);

  bool shared(SharedGroup group) => !_apart.contains(group);

  String get _stateKey => 'sync.prefs/${_account?.scope ?? ''}';

  Future<Object?> _read(String key) async {
    try {
      final raw = await _storage.read(key: key);
      return raw == null ? null : jsonDecode(raw);
    } catch (_) {
      return null;
    }
  }

  Future<void> _write(String key, Object? value) async {
    try {
      await _storage.write(key: key, value: jsonEncode(value));
    } catch (_) {
      // 저장소가 막혀도 이번 실행은 맞춘 대로 보인다.
    }
  }

  /// 따로 쓰는 묶음은 아이콘·밝기·날씨가 계정에 붙기 전에 알아야 한다.
  Future<void> load() => _loading ??= () async {
    final saved = await _read(_apartKey);
    _apart = {
      if (saved is List)
        for (final group in SharedGroup.values)
          if (saved.contains(group.name)) group,
    };
    _pass();
    notifyListeners();
  }();

  void _pass() {
    phoneAppIconSync.apart = !shared(SharedGroup.look);
    phoneThemeSync.apart = !shared(SharedGroup.look);
    weather.perDevice.value = !shared(SharedGroup.work);
  }

  Future<void> setShared(SharedGroup group, bool on) async {
    await load();
    _apart = on ? ({..._apart}..remove(group)) : {..._apart, group};
    _pass();
    notifyListeners();
    await _write(_apartKey, [for (final g in _apart) g.name]);
    if (!on) return;
    // 다시 맞추면 계정 값을 따른다 — 따로 쓰는 동안 고른 것으로 다른 기기를 덮지 않는다.
    if (group == SharedGroup.rooms) {
      _pending = {};
      _seen = {};
    }
    if (group == SharedGroup.look) unawaited(phoneAppIconSync.rejoin());
    await refresh();
  }

  Future<void> bind(AccountSession? next) async {
    if (_account == next && _api != null) return;
    final generation = ++_generation;
    _api?.close();
    _account = next;
    _api = next == null ? null : _factory(next);
    _schedule();
    await load();
    final saved = await _read(_stateKey);
    if (generation != _generation) return;
    _pending = {if (saved is Map && saved['pending'] is List) for (final k in saved['pending'] as List) if (k is String) k};
    _seen = {if (saved is Map && saved['seen'] is Map) ...(saved['seen'] as Map).cast<String, Object?>()};
    await refresh();
  }

  void unbind() {
    _generation++;
    _poll?.cancel();
    _api?.close();
    _api = null;
    _account = null;
  }

  void setForeground(bool on) {
    _foreground = on;
    _schedule();
    if (on) unawaited(refresh());
  }

  void _schedule() {
    _poll?.cancel();
    _poll = _foreground && _account != null ? Timer.periodic(_every, (_) => unawaited(refresh())) : null;
  }

  /// 사람이 이 기기에서 바꿨다.
  void changed(String key) {
    _pending = {..._pending, key};
    unawaited(refresh());
  }

  Future<void> refresh() {
    final generation = _generation;
    return _work = _work.catchError((Object _) {}).then((_) => _sync(generation));
  }

  Future<void> _sync(int generation) async {
    final api = _api;
    if (api == null || generation != _generation) return;
    final keys = [...prefs.map((p) => p.key), ...WeatherStore.keys];
    try {
      var snapshot = await api.readSyncWith(keys);
      if (generation != _generation) return;
      phoneThemeSync.take(snapshot);
      weather.take(snapshot);
      if (shared(SharedGroup.rooms)) {
        for (var attempt = 0; attempt < 4; attempt++) {
          final patch = await _patch(snapshot);
          if (generation != _generation) return;
          if (patch.isEmpty) break;
          try {
            snapshot = await api.patchSync(snapshot.revision, patch, keys: keys);
            _pending = _pending.difference(patch.keys.toSet());
            break;
          } on AccountSyncConflict catch (e) {
            snapshot = e.current;
          }
        }
        if (generation != _generation) return;
        for (final pref in prefs) {
          final value = snapshot.settings[pref.key];
          if (_pending.contains(pref.key) || value == null || _same(value, _seen[pref.key]) && _same(value, await pref.read())) continue;
          await pref.take(value);
          _seen = {..._seen, pref.key: value};
        }
        await _write(_stateKey, {'pending': [..._pending], 'seen': _seen});
      }
      note.value = null;
    } on AccountException catch (e) {
      if (generation != _generation) return;
      await _write(_stateKey, {'pending': [..._pending], 'seen': _seen});
      note.value = e.status == 400 ? '서버 업데이트를 기다리는 중이에요. 이 기기에는 적용했어요.' : e.message;
    }
  }

  /// 보낼 것 — 사람이 바꾼 값과, 계정에 아직 없는 값.
  Future<Map<String, Object?>> _patch(AccountSyncSnapshot snapshot) async {
    final out = <String, Object?>{};
    for (final pref in prefs) {
      final missing = !snapshot.settings.containsKey(pref.key);
      if (!_pending.contains(pref.key) && !missing) continue;
      final value = await pref.read();
      if (value == null && missing) {
        _pending = {..._pending}..remove(pref.key);
        continue;
      }
      out[pref.key] = value;
    }
    return out;
  }

  static bool _same(Object? a, Object? b) => jsonEncode(a) == jsonEncode(b);
}
