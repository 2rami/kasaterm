import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'relay_account.dart';

enum AppIcon {
  original('기본'),
  dark('어두운'),
  night('밤'),
  rain('비'),
  rainNight('비 오는 밤'),
  snow('눈'),
  sakura('벚꽃'),
  sunset('노을'),
  raincoat('우비'),
  winter('겨울옷'),
  summer('여름'),
  hoodie('후드티'),
  pajama('잠옷'),
  monochrome('단색'),
  accent('강조색 (폰은 파란색)');

  const AppIcon(this.label);
  final String label;
  String get key => this == rainNight ? 'rain_night' : name;
  String get asset => 'assets/app_icons/$key.png';

  static AppIcon? parse(Object? key) =>
      values.where((i) => i.key == key).firstOrNull;
}

bool get appIconsSupported =>
    !kIsWeb &&
    (defaultTargetPlatform == TargetPlatform.iOS ||
        defaultTargetPlatform == TargetPlatform.android);

final phoneAppIconSync = PhoneAppIconSync();

class PhoneAppIconSync {
  PhoneAppIconSync({
    RelayAccountApi Function(AccountSession)? apiFactory,
    Future<void> Function(AppIcon)? applyIcon,
  }) : _factory = apiFactory ?? ((s) => RelayAccountApi(s.origin, session: s)),
       _applyIcon = applyIcon ?? _applyNative;

  static const _storage = FlutterSecureStorage();
  static const _channel = MethodChannel('kasaterm/app_icon');
  static const _keys = ['app_icon'];
  final RelayAccountApi Function(AccountSession) _factory;
  final Future<void> Function(AppIcon) _applyIcon;
  final selected = ValueNotifier(AppIcon.original);
  final syncNote = ValueNotifier<String?>(null);
  AccountSession? account;
  RelayAccountApi? _api;
  int _generation = 0;
  int? _queuedRefresh;
  bool _bound = false;
  bool _foreground = true;
  bool _pending = false;
  Timer? _poll;
  Future<void> _work = Future.value();
  void Function()? onUnauthorized;

  /// 이 기기만 따로 쓴다 — 고른 그림을 올리지도, 계정 것을 따르지도 않는다.
  bool apart = false;

  static Future<void> _applyNative(AppIcon icon) async {
    if (appIconsSupported) await _channel.invokeMethod<void>('set', icon.key);
  }

  String get _storageKey => 'app.icon/${account?.scope ?? ''}';

  Future<void> _enqueue(Future<void> Function() action) {
    _work = _work.catchError((Object _) {}).then((_) => action());
    return _work;
  }

  Future<void> bind(AccountSession? next) {
    if (_bound && account == next) return Future.value();
    _bound = true;
    final generation = ++_generation;
    _api?.close();
    account = next;
    _api = next == null ? null : _factory(next);
    final key = _storageKey;
    _schedulePoll();
    return _enqueue(() async {
      if (generation != _generation) return;
      var icon = AppIcon.original;
      _pending = false;
      syncNote.value = null;
      try {
        final raw = await _storage.read(key: key);
        if (generation != _generation) return;
        final saved = raw == null ? null : jsonDecode(raw);
        if (saved is Map) {
          icon = AppIcon.parse(saved['icon']) ?? AppIcon.original;
          _pending = next != null && saved['pending'] == true;
        }
      } catch (_) {
        if (generation != _generation) return;
      }
      selected.value = icon;
      await _sync(generation);
    });
  }

  void setForeground(bool foreground) {
    _foreground = foreground;
    _schedulePoll();
    if (foreground) unawaited(refresh());
  }

  void _schedulePoll() {
    _poll?.cancel();
    _poll = _foreground && account != null
        ? Timer.periodic(
            const Duration(seconds: 15),
            (_) => unawaited(refresh()),
          )
        : null;
  }

  Future<void> refresh() {
    final generation = _generation;
    if (!_bound || !_foreground || _queuedRefresh == generation) {
      return Future.value();
    }
    _queuedRefresh = generation;
    return _enqueue(() async {
      try {
        if (generation == _generation) await _sync(generation);
      } finally {
        if (_queuedRefresh == generation) _queuedRefresh = null;
      }
    });
  }

  Future<void> choose(AppIcon icon) {
    final generation = _generation;
    return _enqueue(() async {
      if (generation != _generation) return;
      selected.value = icon;
      _pending = account != null;
      await _save();
      if (generation == _generation) await _sync(generation);
    });
  }

  Future<void> _save() async {
    try {
      await _storage.write(
        key: _storageKey,
        value: jsonEncode({'icon': selected.value.key, 'pending': _pending}),
      );
    } catch (_) {
      // The current choice remains active if the secure store is unavailable.
    }
  }

  /// 다시 맞춘다. 따로 쓰는 동안 고른 것은 이 기기 것이라 올리지 않고 계정 것을 따른다.
  Future<void> rejoin() => _enqueue(() async {
    _pending = false;
    await _save();
    await _sync(_generation);
  });

  Future<void> _sync(int generation) async {
    final api = apart ? null : _api;
    String? note;
    if (api != null) {
      try {
        var snapshot = await api.readSyncWith(_keys);
        if (generation != _generation) return;
        if (_pending) {
          for (var attempt = 0; attempt < 4; attempt++) {
            try {
              snapshot = await api.patchSync(snapshot.revision, {
                'app_icon': selected.value.key,
              }, keys: _keys);
              if (generation != _generation) return;
              if (snapshot.settings['app_icon'] != selected.value.key) {
                throw const AccountException('계정 서버에서 앱 아이콘을 적용하지 못했어요.');
              }
              _pending = false;
              break;
            } on AccountSyncConflict catch (e) {
              if (generation != _generation) return;
              snapshot = e.current;
            }
          }
          if (_pending) throw const AccountException('다른 기기에서 설정을 바꾸는 중이에요.');
        }
        final remoteIcon = AppIcon.parse(snapshot.settings['app_icon']);
        if (remoteIcon != null) selected.value = remoteIcon;
        await _save();
      } on AccountException catch (e) {
        if (generation != _generation) return;
        note = e.status == 400 && _pending
            ? '서버 업데이트를 기다리는 중 · 이 폰에는 적용해요'
            : '계정 동기화를 기다리는 중 · ${e.message}';
        if (e.status == 401) onUnauthorized?.call();
      }
    }
    if (generation != _generation || !_foreground) return;
    try {
      await _applyIcon(selected.value);
    } on PlatformException catch (e) {
      note = '아이콘을 적용하지 못했어요. ${e.message ?? ''}';
    } on MissingPluginException {
      note = '이 환경에서는 앱 아이콘을 바꿀 수 없어요.';
    }
    if (generation == _generation) syncNote.value = note;
  }

  void unbind() {
    _generation++;
    _bound = false;
    _poll?.cancel();
    _api?.close();
    _api = null;
    account = null;
    onUnauthorized = null;
  }
}
