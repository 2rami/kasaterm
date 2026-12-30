import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import 'archive_model.dart';
import 'archive_repository.dart';
import 'background_grace.dart';
import 'network_watch.dart';
import 'server.dart';

/// The account owns the worker so leaving a conversation does not cancel its save.
class ConversationCache {
  ConversationCache(this.server, {ArchiveRepository? repository, DateTime Function() clock = DateTime.now})
      : repository = repository ?? ArchiveRepository(server),
        _clock = clock;
  static final _instances = Expando<ConversationCache>();
  static ConversationCache of(Server server) =>
      _instances[server] ??= ConversationCache(server);

  static void bind(Server server, ConversationCache cache) {
    if (server.resumeScope != cache.server.resumeScope || server.account?.token != cache.server.account?.token) {
      throw StateError('conversation cache account mismatch');
    }
    final old = _instances[server];
    if (old != null && !identical(old, cache)) old.dispose();
    _instances[server] = cache;
  }

  final Server server;
  final ArchiveRepository repository;
  final DateTime Function() _clock;
  final _panes = <String, Pane>{};
  final _last = <String, DateTime>{};
  final _fails = <String, int>{};

  /// 다시 받아도 같은 답인 칸을 다시 볼 때. 앱이 돌아와도 지우지 않는다 — 그 칸이 새 기록으로 옮겨 갔는지만 가끔 본다.
  final _heldUntil = <String, DateTime>{};
  static const _hold = Duration(minutes: 30);
  final _prefetching = <String>{};
  Timer? _timer;
  bool _running = false, _disposed = false, _started = false;
  DateTime? _catalogAt;
  String? _priority;

  void start() {
    if (_started || _disposed || server.isClosed) return;
    _started = true;
    server.addCloseListener(dispose);
    BackgroundGrace.instance.addListener(_reconnect);
    NetworkWatch.instance.addListener(_reconnect);
    _timer = Timer.periodic(const Duration(seconds: 15), (_) => unawaited(refresh()));
    unawaited(refresh());
  }

  void warm(Iterable<Pane> panes, {bool priority = false}) {
    if (_disposed) return;
    for (final pane in panes) {
      _remember(pane, priority: priority);
    }
    // A foreground conversation takes the next slot; in-flight downloads remain atomic.
    if (priority) _catalogAt = DateTime.now();
    unawaited(refresh());
  }

  bool _remember(Pane pane, {bool priority = false}) {
    if (pane.closed || pane.isShell || pane.surfaceKey == null) return false;
    _panes.remove(pane.viewKey);
    _panes[pane.viewKey] = pane;
    if (priority) _priority = pane.viewKey;
    while (_panes.length > 20) { _panes.remove(_panes.keys.firstWhere((key) => key != _priority)); }
    return true;
  }

  /// 알림이 온 칸의 대화를 지금 받아 저장본에 잇는다 — 눌러 들어가면 새 대화가 바로 보이게. 앱이 뒤에 있어
  /// [refresh] 가 쉬는 동안에도 돈다(iOS 가 알림으로 깨워 준 30초 안에 끝나게 [deadline]). 같은 칸이 겹치면 하나만.
  Future<bool> prefetch(String paneId, {String? machine, Duration deadline = const Duration(seconds: 20)}) async {
    if (_disposed || server.isClosed) return false;
    final key = jsonEncode([machine ?? '', paneId]);
    if (!_prefetching.add(key)) return false;
    final until = DateTime.now().add(deadline);
    try {
      if (!BackgroundGrace.instance.live) {
        // 오래 뒤에 있었으면 묶어 둔 연결이 죽어 있다.
        server.freshConnections();
        repository.freshConnections();
      }
      final panes = await server.panes(machine: machine).timeout(until.difference(DateTime.now()));
      final pane = panes.where((p) => p.id == paneId).firstOrNull;
      if (pane == null || _disposed || !_remember(pane)) return false;
      if (_heldUntil[pane.viewKey] case final until? when _clock().isBefore(until)) return false;
      while (!_disposed && !server.isClosed && DateTime.now().isBefore(until)) {
        if (repository.downloading == null) {
          try {
            await repository.savePane(pane, direct: true).timeout(until.difference(DateTime.now()));
            _last[pane.viewKey] = _clock();
            return true;
          } on ArchiveException catch (e) {
            // 다른 받기가 먼저 잡았으면 끝나길 기다린다. 그 밖의 거절은 다시 해도 같다.
            if (repository.downloading == null) {
              _failed(pane.viewKey, e, _clock());
              return false;
            }
          }
        }
        await Future<void>.delayed(const Duration(milliseconds: 250));
      }
      return false;
    } catch (_) {
      // 끊김·시간 초과 — 눌러 들어가면 대화 화면이 원본에서 바로 받는다.
      return false;
    } finally {
      _prefetching.remove(key);
    }
  }

  /// 받기가 끊기면 받던 것을 버리고 처음부터라, 실패가 이어지면 두 배씩 벌려 30분까지 쉰다.
  Duration _pace(String key) {
    final wait = const Duration(seconds: 30) * (1 << (_fails[key] ?? 0).clamp(0, 6));
    return wait < _hold ? wait : _hold;
  }

  void _failed(String key, ArchiveException e, DateTime now) {
    if (e.code == archiveGivenUp) {
      _heldUntil[key] = now.add(_hold);
    } else {
      _fails[key] = (_fails[key] ?? 0) + 1;
    }
  }

  void _reconnect() {
    if (!BackgroundGrace.instance.live) { repository.cancel(pause: false); return; }
    server.freshConnections();
    repository.freshConnections();
    _last.clear();
    _fails.clear();
    _catalogAt = null;
    unawaited(refresh());
  }

  @visibleForTesting
  Future<void> refresh() async {
    if (_running || _disposed || server.isClosed || !BackgroundGrace.instance.live) return;
    _running = true;
    try {
      final keys = [if (_panes.containsKey(_priority)) _priority!,
        ..._panes.keys.toList().reversed.where((key) => key != _priority)];
      for (final key in keys) {
        if (_disposed || server.isClosed || !BackgroundGrace.instance.live) break;
        final pane = _panes[key];
        if (pane == null) continue;
        final now = _clock();
        if (_heldUntil[key] case final until? when now.isBefore(until)) continue;
        if (_last[key] case final at? when now.difference(at) < _pace(key)) continue;
        _last[key] = now;
        try {
          if (repository.downloading != null) continue;
          await repository.savePane(pane, direct: true);
          _fails.remove(key);
          _heldUntil.remove(key);
        } on ArchiveException catch (e) {
          // A missing or disconnected source must not hide its previous snapshot.
          _failed(key, e, now);
        } catch (_) {
          // Platform storage can be unavailable; live conversation polling still works.
        }
      }
      if (!_disposed && !server.isClosed && BackgroundGrace.instance.live &&
          (_catalogAt == null || DateTime.now().difference(_catalogAt!) >= const Duration(minutes: 1))) {
        _catalogAt = DateTime.now();
        await repository.refreshRecent();
      }
    } catch (_) {
      // The next foreground tick retries without an unhandled background future.
    } finally { _running = false; }
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _timer?.cancel();
    server.removeCloseListener(dispose);
    BackgroundGrace.instance.removeListener(_reconnect);
    NetworkWatch.instance.removeListener(_reconnect);
    repository.dispose();
    _panes.clear();
    _last.clear();
    _fails.clear();
    _heldUntil.clear();
  }
}
