import 'hub_model.dart';
import 'server.dart';

/// 활동 보기의 묶음과 허브 위쪽 상태 알약 — 사람 손이 필요한 것부터다. 낱말은 지도 칸(`CellMark`)과 같은 명사 하나.
enum ActivityState {
  waiting('확인'),
  stalled('오류'),
  working('작업'),
  unseen('완료');

  const ActivityState(this.label);
  final String label;
}

class ActivityRow {
  const ActivityRow({
    required this.pane,
    required this.section,
    required this.room,
    required this.state,
    this.preview,
    this.secs,
    this.blocked = false,
  });

  final Pane pane;
  final HubSection section;

  /// 방 이름 — 서버가 주는 「이름 · 경로」의 이름만. 창 밖 셸이면 null.
  final String? room;
  final ActivityState state;

  /// 한 줄 미리보기 — 승인·질문이면 그 물음, 하는 중이면 사정, 안 본 답이면 그 보고의 첫 줄.
  final String? preview;

  /// 오른쪽 시간의 초 — 기다림·안 본 답은 그 쪽지가 온 뒤, 하는 중은 돌기 시작한 뒤. 모르면 null.
  final int? secs;

  /// 안 본 답이 끝냄이 아니라 막힘 보고다.
  final bool blocked;
}

class ActivityGroup {
  const ActivityGroup(this.state, this.rows);
  final ActivityState state;
  final List<ActivityRow> rows;
}

/// 「방 이름 · 경로」에서 방 이름.
String roomName(String title) {
  final cut = title.indexOf(' · ');
  return cut < 0 ? title : title.substring(0, cut);
}

String? _firstLine(String? text) {
  final line = (text ?? '').trim().split('\n').first.trim();
  return line.isEmpty ? null : line;
}

/// 활동 보기의 묶음들 — 빈 묶음은 뺀다. 끊긴 기기는 지금 일을 모르니(`Pane.frozen`) 넣지 않는다.
/// [approvalLine] 은 그 칸에서 열린 원격 승인 요청의 한 줄(`Approval.headline`) — 없으면 쪽지 본문으로 물러선다.
List<ActivityGroup> activityGroups(
  List<HubSection> sections, {
  required List<Note> notes,
  required Set<String> hidden,
  required DateTime now,
  String? Function(Pane pane)? approvalLine,
}) {
  int? age(Note? n) => n == null ? null : now.difference(n.when).inSeconds.clamp(0, 1 << 31);
  final rows = {for (final s in ActivityState.values) s: <ActivityRow>[]};
  for (final section in sections) {
    if (!section.online) continue;
    final places = <(Pane, String?)>[
      for (final room in section.rooms)
        for (final p in room.panes) (p, roomName(room.title)),
      for (final p in section.webShells) (p, null),
    ];
    for (final (pane, room) in places) {
      if (pane.closed || hidden.contains(pane.viewKey)) continue;
      // 최근 것이 앞에 오도록 서버가 준 차례를 믿지 않고 번호로 고른다 — 기계마다 따로 받아 합친 목록이다.
      Note? latest(bool Function(Note) want) {
        Note? best;
        for (final n in notes) {
          if (n.machine != section.route || !n.matchesPane(pane) || !want(n)) continue;
          if (best == null || n.when.isAfter(best.when) || (n.when == best.when && n.id > best.id)) best = n;
        }
        return best;
      }

      if (pane.needsYou) {
        final ask = latest((n) => n.kind == 'permission' || n.kind == 'question');
        rows[ActivityState.waiting]!.add(ActivityRow(
          pane: pane,
          section: section,
          room: room,
          state: ActivityState.waiting,
          preview: _firstLine(approvalLine?.call(pane)) ?? _firstLine(ask?.summary),
          secs: age(ask),
        ));
      } else if (pane.isBusy) {
        rows[ActivityState.working]!.add(ActivityRow(
          pane: pane,
          section: section,
          room: room,
          state: ActivityState.working,
          preview: _firstLine(pane.busyDetail),
          secs: pane.busySecs,
        ));
      } else if (pane.isStalled) {
        rows[ActivityState.stalled]!.add(ActivityRow(
          pane: pane,
          section: section,
          room: room,
          state: ActivityState.stalled,
          preview: _firstLine(pane.error),
        ));
      } else {
        final answer = latest((n) => !n.read && (n.kind == 'done' || n.kind == 'blocked'));
        if (answer == null) continue;
        rows[ActivityState.unseen]!.add(ActivityRow(
          pane: pane,
          section: section,
          room: room,
          state: ActivityState.unseen,
          preview: _firstLine(answer.summary),
          secs: age(answer),
          blocked: answer.kind == 'blocked',
        ));
      }
    }
  }
  // 기다림·하는 중은 오래된 것부터(오래 기다린 사람 차례가 위), 안 본 답은 새것부터(쪽지 목록과 같다).
  int oldFirst(ActivityRow a, ActivityRow b) => (b.secs ?? -1).compareTo(a.secs ?? -1);
  rows[ActivityState.waiting]!.sort(oldFirst);
  rows[ActivityState.working]!.sort(oldFirst);
  rows[ActivityState.unseen]!.sort((a, b) => (a.secs ?? 1 << 31).compareTo(b.secs ?? 1 << 31));
  return [
    for (final state in ActivityState.values)
      if (rows[state]!.isNotEmpty) ActivityGroup(state, rows[state]!),
  ];
}

/// 안 읽은 끝냄 보고가 있는 칸 — 지도 칸·학생 줄이 「끝남」으로 선다. 막힘 보고는 끝남이 아니다.
Set<String> unseenDone(List<HubSection> sections, List<Note> notes) {
  final fresh = [for (final n in notes) if (!n.read && n.kind == 'done') n];
  if (fresh.isEmpty) return const {};
  return {
    for (final s in sections)
      if (s.online)
        for (final p in [for (final r in s.rooms) ...r.panes, ...s.webShells])
          if (fresh.any((n) => n.machine == s.route && n.matchesPane(p))) p.viewKey,
  };
}

/// 활동 단추의 점 — 답을 기다리는 칸이 하나라도 있나.
bool anyoneWaiting(List<HubSection> sections, Set<String> hidden) => sections.any(
  (s) => s.online && [
    for (final r in s.rooms) ...r.panes,
    ...s.webShells,
  ].any((p) => p.needsYou && !hidden.contains(p.viewKey)),
);
