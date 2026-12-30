import 'dart:async';

import 'package:flutter/foundation.dart';

import 'connection_store.dart';
import 'device_roster.dart';
import 'kasanet.dart';
import 'kasanet_native.dart';
import 'relay_account.dart';
import 'server.dart';

enum ConnectionPhase { restoring, signedOut, checking, waiting, ready }

typedef RelayFactory =
    RelayAccountApi Function(Uri origin, AccountSession? session);

class ConnectionController extends ChangeNotifier {
  ConnectionController({
    ConnectionStore? store,
    RelayFactory? relayFactory,
    Server Function(AccountSession)? serverFactory,
    KasanetNative? Function()? node,
  }) : _node = node ?? startKasanet,
       _store = store ?? const ConnectionStore(),
       _relay =
           relayFactory ??
           ((origin, session) => RelayAccountApi(origin, session: session)),
       _serverFactory = serverFactory ?? Server.account;

  final ConnectionStore _store;
  final RelayFactory _relay;
  final Server Function(AccountSession) _serverFactory;
  final KasanetNative? Function() _node;
  ConnectionPhase phase = ConnectionPhase.restoring;
  AccountSession? account;
  Server? server;
  /// 데스크톱에 닿지 않는 동안 지난 허브와 마지막 화면을 읽는 계정 연결. 아무것도 받지 않는다.
  Server? offlineServer;
  String? message;

  /// 쓰던 기기의 허락을 기다리는 동안 물어본 기기들. 기다리는 중이 아니면 null.
  List<(String, bool)>? asked;
  Future<bool> Function()? beforeDisconnect;
  AccountSession? _deletingAccount;
  String? _deletionReceipt;
  List<Map<String, dynamic>> devices = [];
  int _generation = 0;
  bool _disposed = false;

  /// 데스크톱을 확인하지 못해 기다리는 동안 스스로 다시 묻는다. 관문이 다시 켜지는 몇 초·데스크톱 업링크가 다시 붙는
  /// 2초 사이에 앱을 켜면 단추를 누를 때까지 「기다림」에 머물렀다. 못 닿을수록 두 배씩 [waitRetryMax] 까지 쉰다.
  static const waitRetryFirst = Duration(seconds: 2);
  static const waitRetryMax = Duration(seconds: 30);
  Timer? _waitRetry;
  int _waitFails = 0;
  Future<void> _storageQueue = Future.value();

  bool _current(int generation) => !_disposed && generation == _generation;
  void _notify() {
    if (!_disposed) notifyListeners();
  }

  Future<void> _save(SavedConnection value, int generation) {
    final write = _storageQueue.catchError((Object _) {}).then((_) async {
      if (_current(generation)) await _store.save(value);
    });
    _storageQueue = write;
    return write;
  }

  int _reset() {
    _generation++;
    _waitRetry?.cancel();
    _waitRetry = null;
    _waitFails = 0;
    server?.close();
    offlineServer?.close();
    server = null;
    offlineServer = null;
    account = null;
    devices = [];
    message = null;
    asked = null;
    return _generation;
  }

  /// `preferBaked` 는 실기 설치(`tool/phone.sh`)가 구운 주소로 옛 주소 연결을 갈아 끼울 때만 켠다 — 저장된
  /// 옛 주소는 앱을 다시 깔아도 키체인에 남아서, 그 기기가 관문에서 사라지면 구운 새 주소가 영영 안 쓰였다.
  /// 계정 로그인은 건드리지 않는다.
  Future<void> restore({String bakedRoot = '', bool preferBaked = false}) async {
    final generation = _reset();
    phase = ConnectionPhase.restoring;
    _notify();
    try {
      final saved = await _store.load();
      if (!_current(generation)) return;
      account = saved?.account;
      if (account != null) {
        _prepareOffline(account!, generation);
        await _check(generation);
        return;
      }
      final baked = Server.parse(bakedRoot);
      final replace = preferBaked && baked != null && saved?.legacyRoot != baked;
      final root = saved == null || replace ? baked : saved.legacyRoot;
      if (replace) await _save(SavedConnection(legacyRoot: baked), generation);
      if (root != null && Server.parse(root.toString()) != null) {
        server = Server(root);
        phase = ConnectionPhase.ready;
      } else {
        phase = ConnectionPhase.signedOut;
      }
    } catch (_) {
      if (!_current(generation)) return;
      phase = ConnectionPhase.signedOut;
      message = '저장된 로그인을 읽지 못했어요. 다시 로그인해 주세요.';
    }
    _notify();
  }

  Future<void> login(Uri origin, String name, String password) async {
    final api = _relay(origin, null);
    try {
      await _signIn(() => api.login(name, password));
    } finally {
      api.close();
    }
  }

  /// Google·GitHub 로그인이 받아 온 세션으로 들어간다(`screens/oauth_sheet.dart`).
  Future<void> adopt(AccountSession session) => _signIn(() async => session);

  /// 이 설치의 고정 id(`ConnectionStore.installId`).
  Future<String> installId() => _store.installId();

  RelayAccountApi relay(Uri origin, AccountSession? session) => _relay(origin, session);

  Future<void> _signIn(Future<AccountSession> Function() obtain) async {
    final generation = _reset();
    phase = ConnectionPhase.checking;
    _notify();
    try {
      final session = await obtain();
      if (!_current(generation)) return;
      await _save(SavedConnection(account: session), generation);
      if (!_current(generation)) return;
      account = session;
      _prepareOffline(session, generation);
      await _check(generation);
    } on AccountException catch (e) {
      if (!_current(generation)) return;
      phase = ConnectionPhase.signedOut;
      message = e.message;
      _notify();
      rethrow;
    } catch (_) {
      if (!_current(generation)) return;
      phase = ConnectionPhase.signedOut;
      message = '로그인을 안전하게 저장하지 못했어요. 다시 시도해 주세요.';
      _notify();
      throw AccountException(message!);
    }
  }

  Future<void> retry() async {
    if (account == null || phase == ConnectionPhase.checking) return;
    _waitRetry?.cancel();
    _waitRetry = null;
    await _check(_generation);
  }

  void _prepareOffline(AccountSession session, int generation) {
    offlineServer?.close();
    offlineServer = Server.account(session, connectDirect: false)
      ..onUnauthorized = () { if (_current(generation)) unawaited(_expired(generation)); };
  }

  void _retryLater(int generation) {
    if (phase != ConnectionPhase.waiting) {
      _waitFails = 0;
      return;
    }
    // 허락을 기다리는 동안은 사람이 옆 기기에서 누르고 이 화면을 보고 있다 — 늘 자주 묻는다.
    final wait = asked != null ? waitRetryFirst * 2 : waitRetryFirst * (1 << _waitFails.clamp(0, 4));
    _waitFails++;
    _waitRetry?.cancel();
    _waitRetry = Timer(wait > waitRetryMax ? waitRetryMax : wait, () {
      _waitRetry = null;
      if (_current(generation)) unawaited(retry());
    });
  }

  Future<void> _check(int generation) async {
    final session = account!;
    phase = ConnectionPhase.checking;
    message = null;
    _notify();
    final api = _relay(session.origin, session);
    Server? candidate;
    try {
      // 관문 왕복 셋(계정 확인·기기 목록·데스크톱 확인)을 함께 띄운다. 차례로 기다리면 관문이 홍콩·도쿄를
      // 돌아 셋에 0.6초, 폰 망에서는 1초 가까이 든다(2026-10-02 실측). 판정은 예전 순서 그대로 — 계정이
      // 틀렸다는 답이 데스크톱 답보다 먼저다. 뒤의 것의 실패가 기다리지 않게 된 뒤 새지 않게 `ignore`.
      final verified = api.verify(session);
      final listed = api.devices()..ignore();
      candidate = _serverFactory(session);
      final reached = candidate.me().timeout(const Duration(seconds: 15))..ignore();
      final waits = await verified;
      if (!_current(generation)) return;
      if (waits) {
        final roster = await _knock(api, session);
        if (!_current(generation)) return;
        if (roster != null) {
          asked = roster.asked;
          phase = ConnectionPhase.waiting;
          message = '원래 쓰던 기기에서 「허락」을 눌러 주세요.';
          _retryLater(generation);
          _notify();
          return;
        }
        // 전에 허락받은 폰이라 방금 들어왔다 — 위에서 함께 띄운 요청들은 그 전에 거절됐다.
        return await _check(generation);
      }
      asked = null;
      devices = await listed;
      if (!_current(generation)) return;
      await reached;
      if (!_current(generation)) return;
      server?.close();
      server = candidate;
      candidate = null;
      server!.onUnauthorized = () {
        unawaited(_expired(generation));
      };
      phase = ConnectionPhase.ready;
      unawaited(_introduce(session));
    } on AccountException catch (e) {
      if (!_current(generation)) return;
      if (e.status == 401) {
        await _expired(generation);
        return;
      }
      phase = ConnectionPhase.waiting;
      message = e.message;
    } on ServerException catch (e) {
      if (!_current(generation)) return;
      if (e.status == 401) {
        await _expired(generation);
        return;
      }
      phase = ConnectionPhase.waiting;
      message = e.status == 503
          ? accountError(503)
          : e.status == 404
          ? '로그인했어요. 데스크톱과 서버를 최신 버전으로 업데이트해 주세요.'
          : '로그인했어요. 데스크톱에 연결하지 못했어요. 켜져 있는지 확인해 주세요.';
    } catch (_) {
      if (!_current(generation)) return;
      phase = ConnectionPhase.waiting;
      message = '연결 확인이 지연되고 있어요. 잠시 뒤 다시 시도해 주세요.';
    } finally {
      candidate?.close();
      api.close();
    }
    if (_current(generation)) {
      _retryLater(generation);
      _notify();
    }
  }

  /// 허락을 기다리는 폰 — 열쇠를 증명해 보고, 그래도 기다려야 하면 누구에게 물었는지 받는다. 들어왔으면 null.
  Future<DeviceRoster?> _knock(RelayAccountApi api, AccountSession session) async {
    try {
      if (await introduce(api, session, _node()) == false) return null;
    } on AccountException catch (e) {
      if (e.status == 401) rethrow;
    }
    final roster = await api.roster();
    return roster?.waiting == true ? roster : null;
  }

  /// 들어와 있는 폰의 열쇠를 관문에 남긴다 — 다시 로그인할 때 또 묻지 않게. 못 해도 쓰는 데는 지장이 없다.
  Future<void> _introduce(AccountSession session) async {
    final api = _relay(session.origin, session);
    try {
      await introduce(api, session, _node());
    } catch (_) {
    } finally {
      api.close();
    }
  }

  Future<void> _expired(int generation) async {
    if (!_current(generation)) return;
    await logout(revoke: false);
    if (!_current(generation + 1)) return;
    message = '로그인이 만료되었어요. 다시 로그인해 주세요.';
    _notify();
  }

  Future<void> connectLegacy(Server candidate) async {
    final generation = _reset();
    phase = ConnectionPhase.checking;
    _notify();
    try {
      await _save(SavedConnection(legacyRoot: candidate.root), generation);
      if (!_current(generation)) {
        candidate.close();
        return;
      }
      server = candidate;
      phase = ConnectionPhase.ready;
      _notify();
    } catch (_) {
      candidate.close();
      if (!_current(generation)) return;
      phase = ConnectionPhase.signedOut;
      _notify();
      throw const ServerException('연결을 안전하게 저장하지 못했어요.');
    }
  }

  Future<AccountDeletionStatus> requestAccountDeletion(
    AccountSession session,
    String receipt,
    String? password,
  ) async {
    if (account?.token != session.token || _deletingAccount != null) {
      throw const AccountException('계정 연결을 확인하고 다시 시도해 주세요.');
    }
    final api = _relay(session.origin, session);
    _deletingAccount = session;
    try {
      final result = await api.deleteAccount(receipt, password: password);
      _deletionReceipt = receipt;
      return result;
    } catch (_) {
      _deletingAccount = null;
      rethrow;
    } finally {
      api.close();
    }
  }

  Future<void> accountDeleted(AccountSession session, AccountDeletionStatus status) async {
    final receipt = _deletionReceipt;
    _deletingAccount = null;
    _deletionReceipt = null;
    if (account?.token != session.token) return;
    final expected = _generation + 1;
    await logout(
      revoke: false,
      confirmation: status == AccountDeletionStatus.complete
          ? 'KASA 계정을 삭제했어요.'
          : '계정 삭제를 접수했어요. 서버가 남은 데이터를 정리하고 있어요.',
    );
    if (status == AccountDeletionStatus.pending && receipt != null) {
      unawaited(_checkDeletion(session.origin, receipt, expected));
    }
  }

  Future<void> _checkDeletion(Uri origin, String receipt, int generation) async {
    final api = _relay(origin, null);
    try {
      for (var attempt = 0; attempt < 12 && _current(generation); attempt++) {
        await Future<void>.delayed(const Duration(seconds: 5));
        if (!_current(generation)) return;
        try {
          final status = await api.deletionStatus(receipt);
          if (_current(generation) && status == AccountDeletionStatus.complete) {
            message = 'KASA 계정을 삭제했어요.';
            _notify();
            return;
          }
        } on AccountException {
          // The request is already registered with the server.
        }
      }
    } finally {
      api.close();
    }
  }

  Future<void> logout({bool revoke = true, String? confirmation}) async {
    if (!revoke && confirmation == null && _deletingAccount?.token == account?.token
        && _deletingAccount != null) {
      return;
    }
    final previous = account;
    final cleanup = beforeDisconnect?.call() ?? Future.value(true);
    final generation = _reset();
    phase = ConnectionPhase.signedOut;
    message = confirmation;
    _notify();
    unawaited(() async {
      final cleaned = await cleanup.timeout(
        const Duration(seconds: 3),
        onTimeout: () => false,
      );
      if (!cleaned && confirmation == null && _current(generation)) {
        message = '이 폰의 연결은 종료했어요. 이전 기기의 알림 해제는 연결이 돌아오면 다시 확인해야 해요.';
        _notify();
      }
      if (revoke && previous != null) {
        final api = _relay(previous.origin, previous);
        try {
          await api.logout().timeout(const Duration(seconds: 3));
        } catch (_) {
          if (_current(generation)) {
            message = '이 폰의 로그인은 지웠어요. 서버 연결이 없어 원격 로그인 해제는 확인하지 못했어요.';
            _notify();
          }
        } finally {
          api.close();
        }
      }
    }());
    try {
      await _save(const SavedConnection(), generation);
    } catch (_) {
      if (_current(generation)) {
        message = '이 기기의 로그아웃 저장에 실패했어요. 다시 눌러 주세요.';
        _notify();
      }
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _reset();
    super.dispose();
  }
}
