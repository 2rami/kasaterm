import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;

import 'app_link.dart';
import 'relay_account.dart';
import 'server.dart';

/// 푸시 다리 — 네이티브(AppDelegate)가 애플에서 받은 기기 토큰을 카사텀 서버에
/// 맡기고, 알림을 누르면 그 학생 화면으로 보낸다. 서버가 바뀌면 새 서버에도 맡긴다.
class PushBridge {
  PushBridge._({Server Function(Server)? cleanupFactory})
    : _cleanupFactory =
          cleanupFactory ??
          ((server) => server.account == null ? Server(server.root) : Server.account(server.account!)) {
    _ch.setMethodCallHandler(_fromNative);
  }

  @visibleForTesting
  PushBridge.forTesting({Server Function(Server)? cleanupFactory})
    : this._(cleanupFactory: cleanupFactory ?? ((server) => server));

  static final PushBridge instance = PushBridge._();

  static const _ch = MethodChannel('kasaterm/push');
  final Server Function(Server) _cleanupFactory;
  bool cleanupPending = false;

  Server? _server;
  String? _token;
  String _env = 'prod';
  Future<void> Function(AppLink)? _onTap;
  bool _requested = false;
  Server? _registeredServer;
  String? _registeredToken;
  Future<void> _registration = Future.value();

  static Future<void> withdraw(String? machine, List<int> ids) async {
    if (ids.isEmpty) return;
    try {
      await _ch.invokeMethod<void>('withdraw', {'machine': machine, 'read_ids': ids});
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
  }

  /// 이 폰의 알림 허용 — iOS 가 아니면(채널 없음) null.
  static Future<PushPermission?> permission() async {
    try {
      final m = await _ch.invokeMapMethod<String, Object?>('permission');
      if (m == null) return null;
      return PushPermission(
        switch (m['state']) {
          'on' => PushState.on,
          'off' => PushState.off,
          _ => PushState.unasked,
        },
        sound: m['sound'] == true,
        badge: m['badge'] == true,
      );
    } on MissingPluginException {
      return null;
    } on PlatformException {
      return null;
    }
  }

  /// iOS 설정의 이 앱 알림 화면.
  static Future<void> openSettings() async {
    try {
      await _ch.invokeMethod<void>('openSettings');
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
  }

  static Future<void> reconcile(Server server) async {
    try {
      final machines = await _ch.invokeListMethod<String>('deliveredMachines') ?? const [];
      await Future.wait([
        for (final machine in machines)
          () async {
            final route = machine.isEmpty ? null : machine;
            try {
              await withdraw(route, await server.readNotificationIds(route));
            } on ServerException {
              // The origin may be offline when the phone returns to the foreground.
            }
          }(),
      ]);
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
  }

  /// 학생 알림이 폰에 닿은 순간(앱이 앞이든 뒤든) — 그 칸 대화를 받아 둔다. 받았으면 참.
  Future<bool> Function(String pane, String? machine)? onPush;

  /// 연결된 서버가 정해질 때마다 부른다 — 토큰이 이미 있으면 바로 맡긴다.
  Future<void> bind(Server server, Future<void> Function(AppLink) onTap) async {
    if (server.account case final account?) {
      // 데스크톱 알림 구독은 계정 기기 임대가 아직 없다. 원격 승인 알림만 관문이 직접 보낸다.
      await unbind();
      await bindAccount(account, onTap);
      return;
    }
    _server = server;
    _onTap = onTap;
    _registration = _registration.then((_) async {
      if (_registeredServer != null && _registeredServer != server) {
        await _removePrevious();
      }
    });
    await _registration;
    if (_server != server || server.isClosed || cleanupPending) return;
    if (!_requested) {
      _requested = true;
      try {
        await _ch.invokeMethod<void>('request');
        // 네이티브 등록이 Dart 연결보다 먼저 끝나거나 엔진이 다시 붙은 경우.
        final saved = await _ch.invokeMapMethod<String, Object?>('token');
        if (saved != null) {
          _token = saved['token'] as String?;
          _env = (saved['env'] as String?) ?? 'prod';
        }
        final pending = await _ch.invokeMapMethod<String, Object?>('pending');
        if (pending != null && pending.isNotEmpty) _tap(pending);
      } on MissingPluginException {
        // 웹·데스크톱 개발 실행 — 푸시 없음.
        return;
      } on PlatformException {
        _requested = false;
        return;
      }
    }
    await _register();
  }

  /// 계정 폰 — 토큰을 관문에 맡겨 원격 승인 알림을 받는다(docs/remote-approval.md). 연결할 데스크톱을
  /// 기다리는 동안에도 건다 — 승인은 관문이 직접 알린다.
  Future<void> bindAccount(AccountSession account, Future<void> Function(AppLink) onTap) async {
    if (identical(_account, account) && _onTap == onTap) return;
    _account = account;
    _onTap = onTap;
    try {
      await _ch.invokeMethod<void>('request');
      final saved = await _ch.invokeMapMethod<String, Object?>('token');
      if (saved != null) {
        _token = saved['token'] as String?;
        _env = (saved['env'] as String?) ?? 'prod';
      }
      final pending = await _ch.invokeMapMethod<String, Object?>('pending');
      if (pending != null && pending.isNotEmpty) _tap(pending);
    } on MissingPluginException {
      return;
    } on PlatformException {
      return;
    }
    await _registerAccount();
  }

  Future<void> _registerAccount() async {
    final account = _account;
    final token = _token;
    if (account == null || token == null) return;
    final key = '${account.origin}|${account.deviceId}|$token|$_env';
    if (_accountRegistered == key) return;
    final api = accountApi(account);
    try {
      await api.registerApprovalPush(token, _env);
      if (_account == account) _accountRegistered = key;
    } on AccountException {
      // 다음 토큰·다음 연결 때 다시.
    } finally {
      api.close();
    }
  }

  @visibleForTesting
  RelayAccountApi Function(AccountSession) accountApi = (s) => RelayAccountApi(s.origin, session: s);

  AccountSession? _account;
  String? _accountRegistered;

  Future<bool> unbind() {
    final oldServer = _server;
    final oldToken = _token;
    _server = null;
    _onTap = null;
    _account = null;
    _accountRegistered = null;
    _requested = false;
    unawaited(_suspendNative());
    _registration = _registration.then((_) async {
      // 앞선 등록 요청이 아직 진행 중일 수 있어 큐 안에서 정본을 읽는다.
      final registeredServer = _registeredServer ?? oldServer;
      final registeredToken = _registeredToken ?? oldToken;
      if (registeredServer == null || registeredToken == null) return;
      // 실패하면 다음 bind가 먼저 재시도할 수 있도록 이전 발신자를 기억한다.
      _registeredServer = registeredServer;
      _registeredToken = registeredToken;
      await _removePrevious();
    });
    return _registration.then((_) => !cleanupPending);
  }

  Future<void> _suspendNative() async {
    try {
      await _ch.invokeMethod<void>('suspend');
    } on MissingPluginException {
      // Non-iOS test/development runs have no native registration.
    } on PlatformException {
      cleanupPending = true;
    }
  }

  Future<void> _removePrevious() async {
    final previous = _registeredServer;
    final token = _registeredToken;
    if (previous == null || token == null) return;
    final cleanup = _cleanupFactory(previous);
    try {
      await cleanup.unregisterPushToken(token).timeout(const Duration(seconds: 3));
      _registeredServer = null;
      _registeredToken = null;
      cleanupPending = false;
    } catch (_) {
      cleanupPending = true;
    } finally {
      if (!identical(cleanup, previous)) cleanup.close();
    }
  }

  Future<void> retryCleanup() {
    _registration = _registration.then((_) async {
      if (cleanupPending) await _removePrevious();
    });
    return _registration;
  }

  Future<void> _register() {
    _registration = _registration.then((_) => _registerCurrent());
    return _registration;
  }

  Future<void> _registerCurrent() async {
    final s = _server;
    final t = _token;
    if (s == null || s.isClosed || s.account != null || t == null) return;
    try {
      final previousServer = _registeredServer;
      final previousToken = _registeredToken;
      // 한 서버만 폰에 발신한다. 옛 서버가 살아 있는데 등록 해제가 실패하면
      // 다음 재연결까지 이전 등록을 유지해 두 발신자를 동시에 만들지 않는다.
      if (previousServer != null && previousToken != null && (previousServer != s || previousToken != t)) {
        await _removePrevious();
        if (cleanupPending || _server != s || s.isClosed) return;
      }
      await s.registerPushToken(t, _env);
      // ready=false여도 서버에는 토큰이 저장된다. 키가 나중에 연결되면
      // 발신할 수 있으므로 준비 상태와 무관하게 등록 소유자를 추적한다.
      _registeredServer = s;
      _registeredToken = t;
    } on ServerException {
      // 다음 연결·다음 토큰 때 다시.
    }
  }

  Future<Object?> _fromNative(MethodCall call) async {
    switch (call.method) {
      case 'onToken':
        final m = (call.arguments as Map?)?.cast<String, Object?>();
        _token = m?['token'] as String?;
        _env = (m?['env'] as String?) ?? 'prod';
        if (_account != null) {
          await _registerAccount();
        } else {
          await _register();
        }
      case 'onTap':
        final m = (call.arguments as Map?)?.cast<String, Object?>();
        if (m != null) _tap(m);
      case 'onPush':
        // 네이티브가 이 답을 기다려 iOS 에 「받을 게 있었다」를 알린다.
        final m = (call.arguments as Map?)?.cast<String, Object?>();
        final pane = m?['pane'] as String?;
        final fetch = onPush;
        if (pane == null || pane.isEmpty || m?['kind'] == 'approval' || fetch == null) return false;
        final machine = m?['machine'] as String?;
        return fetch(pane, (machine == null || machine.isEmpty) ? null : machine);
      case 'onTokenError':
        break;
    }
    return null;
  }

  void _tap(Map<String, Object?> m) {
    if (m['kind'] == 'agent_chain') {
      _onTap?.call(const AppLink(agentAccounts: true));
      return;
    }
    final approval = m['approval'] as String?;
    if (m['kind'] == 'approval' && approval != null && approval.isNotEmpty) {
      _onTap?.call(AppLink(approval: approval));
      return;
    }
    final url = m['url'] as String?;
    if (url != null && url.isNotEmpty) {
      _onTap?.call(AppLink(url: url));
      return;
    }
    final pane = m['pane'] as String?;
    if (pane == null || pane.isEmpty) return;
    final machine = m['machine'] as String?;
    _onTap?.call(
      AppLink(
        machine: (machine == null || machine.isEmpty) ? null : machine,
        pane: pane,
        notificationId: m['note_id'] as int?,
      ),
    );
  }
}

enum PushState { on, off, unasked }

/// iOS 알림 허용과 그 안의 소리·배지.
class PushPermission {
  const PushPermission(this.state, {this.sound = false, this.badge = false});

  final PushState state;
  final bool sound;
  final bool badge;

  /// 설정 첫 화면 「알림」 줄과 페이지 첫 줄의 요약.
  String get summary => switch (state) {
    PushState.on => ['켜짐', if (sound) '소리', if (badge) '배지'].join(' · '),
    PushState.off => '꺼짐 · iOS 설정에서 켜요',
    PushState.unasked => '아직 허용을 묻지 않았어요',
  };
}
