import 'hub_model.dart';
import 'server.dart';

class HubTarget {
  const HubTarget(this.pane, this.address);
  final Pane pane;
  final Map<String, dynamic> address;
}

class HubRestore {
  const HubRestore(this.machine, this.receipt);
  final String? machine;
  final Map<String, dynamic> receipt;
}

class HubCloseResult {
  const HubCloseResult({
    this.needsConfirmation = false,
    this.restores = const [],
    this.reasons = const [],
  });
  final bool needsConfirmation;
  final List<HubRestore> restores;

  /// 원본이 본 「닫으면 멈추는 것」 — 사람 차례부터. 이전 버전 원본은 싣지 않는다.
  final List<CloseReason> reasons;
}

/// 데스크톱 닫기 확인(`close_reason.rs`)과 같은 상태·차례 — 사람 손을 기다리는 것이 맨 위.
enum CloseState { waiting, working, unseen, running }

const closeStatusWords = {
  CloseState.waiting: '답을 기다리는 중',
  CloseState.working: '아직 일하는 중',
  CloseState.unseen: '아직 안 본 답이 있어요',
  CloseState.running: '실행 중',
};

class CloseReason {
  const CloseReason(this.surface, this.name, this.state, [String? status])
    : status = status ?? '';
  final String surface;
  final String name;
  final CloseState state;
  final String status;

  String get words => status.isNotEmpty ? status : closeStatusWords[state]!;

  static CloseReason? fromJson(Object? row) {
    if (row is! Map) return null;
    final surface = row['surface_id'];
    final name = row['name'];
    final state = CloseState.values.asNameMap()[row['state']];
    if (surface is! String || name is! String || state == null) return null;
    final status = row['status'];
    return CloseReason(surface, name, state, status is String ? status : null);
  }
}

/// 원본이 줄을 주지 않을 때 폰이 아는 만큼 세운다 — 안 본 답과 셸 안에서 도는 프로그램은 원본만 안다.
List<CloseReason> paneCloseReasons(Iterable<Pane> panes) {
  final rows = [
    for (final pane in panes)
      if (pane.needsYou)
        CloseReason(pane.id, pane.displayName, CloseState.waiting)
      else if (pane.isBusy)
        CloseReason(pane.id, pane.displayName, CloseState.working)
      else if (!pane.isShell)
        CloseReason(pane.id, pane.displayName, CloseState.running),
  ];
  rows.sort((a, b) => a.state.index.compareTo(b.state.index));
  return rows;
}

/// 줄로 놓을 것과 접힌 수 — 넷까지, 넘치면 셋째 줄 뒤를 「외 N개」로 접는다(데스크톱 `close_reason::visible`).
(List<CloseReason>, int) visibleCloseReasons(List<CloseReason> reasons) =>
    reasons.length <= 4
    ? (reasons, 0)
    : (reasons.sublist(0, 3), reasons.length - 3);

enum CloseScope {
  tab('이 탭을 닫을까요?', '탭 닫기'),
  pane('이 칸을 닫을까요?', '칸 닫기'),
  room('이 방을 닫을까요?', '방 닫기');

  const CloseScope(this.question, this.label);
  final String question;
  final String label;
}

/// 칸 하나를 닫을 때 실제로 닫히는 범위 — 원본의 `kind: tab` 규칙 그대로다. 탭이 둘 이상인 자리면
/// 그 탭만, 방의 마지막 칸이면 다른 방이 있을 때 방째, 아니면 칸. [rooms] 는 숨기기 전 그 기기의 방 전부.
CloseScope paneCloseScope(Pane pane, List<HubRoom> rooms) {
  final room = rooms
      .where((r) => r.panes.any((p) => p.id == pane.id))
      .firstOrNull;
  if (room == null) return CloseScope.pane;
  if (room.rects.any((r) => r.tabs.length > 1 && r.tabs.contains(pane.id))) {
    return CloseScope.tab;
  }
  final alone =
      room.rects.length <= 1 && room.panes.where((p) => !p.closed).length <= 1;
  return alone && rooms.length > 1 ? CloseScope.room : CloseScope.pane;
}

class HubCloseException extends ServerException {
  const HubCloseException(super.message, this.restores);
  final List<HubRestore> restores;
}

class HubActions {
  const HubActions(this.server);
  final Server server;

  Future<List<HubTarget>> prepare(Iterable<Pane> panes) async {
    final grouped = <String?, List<Pane>>{};
    for (final pane in panes) {
      if (pane.surfaceKey == null ||
          pane.surfaceKey!.isEmpty ||
          pane.isWebShell) {
        throw const ServerException(
          '칸의 신원을 확인하지 못했어요. PC를 업데이트하고 목록을 새로 받아 주세요.',
        );
      }
      grouped.putIfAbsent(pane.machine, () => []).add(pane);
    }
    final targets = <HubTarget>[];
    for (final group in grouped.entries) {
      final board = await server.desktopValues(
        'collab/board',
        machine: group.key,
        query: const {'scope': 'local'},
      );
      final rows = board['panes'];
      if (rows is! List) throw const ServerException('PC에서 칸 목록을 받지 못했어요.');
      for (final pane in group.value) {
        final matches = rows
            .whereType<Map>()
            .map((row) => row['address'])
            .whereType<Map>()
            .where(
              (address) =>
                  address['surface_id'] == pane.id &&
                  address['surface_key'] == pane.surfaceKey,
            );
        if (matches.length != 1) {
          throw const ServerException('칸이 바뀌었어요. 새 목록에서 다시 골라 주세요.');
        }
        final address = Map<String, dynamic>.from(matches.single);
        if (['machine_id', 'surface_id', 'surface_key', 'instance_id'].any(
              (key) =>
                  address[key] is! String || (address[key] as String).isEmpty,
            ) ||
            (pane.machine?.startsWith('~') == true &&
                pane.machine != '~${address['machine_id']}')) {
          throw const ServerException('기기나 세션이 바뀌었어요. 다시 골라 주세요.');
        }
        targets.add(HubTarget(pane, address));
      }
    }
    return targets;
  }

  /// [kind] 는 원본의 닫기 범위 — `tabs`(고른 탭들)·`tab`(탭 하나, 마지막이면 칸·방째)·`room`([window] 방 전부).
  Future<HubCloseResult> close(
    List<HubTarget> targets, {
    required bool idleOnly,
    String kind = 'tabs',
    int? window,
  }) async {
    if (targets.isEmpty) return const HubCloseResult();
    final machine = targets.first.pane.machine;
    if (targets.any((target) => target.pane.machine != machine)) {
      throw const ServerException('한 번에 같은 기기의 칸을 골라 주세요.');
    }
    final Map<String, dynamic> reply;
    try {
      reply = await server.cmd(
        idleOnly ? 'surface.close_idle_checked' : 'surface.close_checked',
        {
          'kind': kind,
          'window': ?window,
          'addresses': [for (final target in targets) target.address],
        },
        machine: machine,
      );
    } on ServerException catch (e) {
      // 일 없는 셸인지 묻는 길이 없는 원본은 묻고 닫는다 — 데스크톱 거울 닫기와 같은 물러섬.
      if (idleOnly && idleCheckMissing(e.message)) {
        return const HubCloseResult(needsConfirmation: true);
      }
      rethrow;
    }
    final result = reply['result'];
    if (result is Map && result['requires_confirmation'] == true) {
      return HubCloseResult(
        needsConfirmation: true,
        reasons: [
          for (final row in (result['reasons'] as List?) ?? const [])
            ?CloseReason.fromJson(row),
        ],
      );
    }
    final restores = <HubRestore>[
      for (final record
          in (result is Map ? result['records'] as List? : null) ?? const [])
        if (record is Map)
          HubRestore(machine, Map<String, dynamic>.from(record)),
    ];
    if (result is! Map || result['closed'] != true || result['error'] != null) {
      throw HubCloseException(
        result is Map && result['error'] is String
            ? result['error'] as String
            : '일부 칸을 닫지 못했어요. 새 목록을 확인해 주세요.',
        restores,
      );
    }
    return HubCloseResult(restores: restores);
  }

  static bool idleCheckMissing(String error) =>
      error.contains('surface.close_idle_checked') &&
      (error.contains('unknown method') ||
          error.contains('unsupported') ||
          error.contains('이 창구로 못 부른다'));

  Future<void> restore(List<HubRestore> records) async {
    var failed = 0;
    for (final record in records) {
      try {
        await server.cmd(
          'surface.reopen_checked',
          record.receipt,
          machine: record.machine,
        );
      } catch (_) {
        failed++;
      }
    }
    if (failed > 0) {
      throw ServerException('$failed개 칸은 되살리지 못했어요. PC의 닫힌 칸 목록을 확인해 주세요.');
    }
  }

  Future<void> move(List<Pane> panes, Pane target, String direction) async {
    if (panes.any(
      (pane) =>
          pane.machine != target.machine || pane.viewKey == target.viewKey,
    )) {
      throw const ServerException('같은 기기의 다른 칸 옆으로 옮겨 주세요.');
    }
    await prepare([...panes, target]);
    for (final pane in panes) {
      await server.cmd('surface.move', {
        'surface_id': pane.id,
        'target': target.id,
        'direction': direction,
      }, machine: target.machine);
    }
  }
}
