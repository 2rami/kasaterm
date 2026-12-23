import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/hub_activity.dart';
import 'package:kasaterm_mobile/hub_model.dart';
import 'package:kasaterm_mobile/server.dart';

Pane pane(String id, {String status = 'idle', String? kind, int? busySecs, String? doing, String? session, String? error}) => Pane(
  id: id,
  name: '시오',
  title: '',
  status: status,
  window: 0,
  cwd: '/',
  kind: kind,
  busySecs: busySecs,
  doing: doing,
  session: session,
  error: error,
);

Note note(int id, String paneId, String kind, DateTime when, {bool read = false, String summary = ''}) => Note(
  id: id,
  pane: paneId,
  character: '시오',
  kind: kind,
  summary: summary,
  when: when,
  read: read,
);

HubSection section(List<Pane> panes, {bool online = true}) => HubSection(
  machine: null,
  online: online,
  rooms: [HubRoom(title: '카사텀 · ~/kasaterm', panes: panes)],
);

void main() {
  final now = DateTime(2026, 12, 17, 15);

  test('묶음은 손이 필요한 차례 — 확인 → 오류 → 작업 → 완료, 빈 묶음은 없다', () {
    final groups = activityGroups(
      [
        section([
          pane('%1', status: 'working', busySecs: 300),
          pane('%2', status: 'waiting', kind: 'permission'),
          pane('%3'),
          pane('%4', error: 'API Error\n자세한 말'),
        ]),
      ],
      notes: const [],
      hidden: const {},
      now: now,
    );
    expect(groups.map((g) => g.state), [ActivityState.waiting, ActivityState.stalled, ActivityState.working]);
    expect(groups.map((g) => g.state.label), ['확인', '오류', '작업']);
    expect(groups[1].rows.single.preview, 'API Error');
    expect(groups.first.rows.single.room, '카사텀');
  });

  test('기다림 미리보기는 원격 승인 한 줄이 먼저, 없으면 그 칸의 최근 물음 쪽지 첫 줄', () {
    final s = section([
      pane('%1', status: 'waiting', kind: 'permission'),
      pane('%2', status: 'waiting', kind: 'question'),
    ]);
    final notes = [
      note(1, '%2', 'question', now.subtract(const Duration(minutes: 9)), summary: '옛 물음'),
      note(2, '%2', 'question', now.subtract(const Duration(minutes: 3)), summary: '어느 쪽으로 할까요?\n자세한 말'),
      note(3, '%1', 'permission', now.subtract(const Duration(minutes: 12)), summary: '쪽지 글'),
    ];
    final rows = activityGroups(
      [s],
      notes: notes,
      hidden: const {},
      now: now,
      approvalLine: (p) => p.id == '%1' ? 'rm -rf build' : null,
    ).single.rows;
    // 오래 기다린 것이 위.
    expect(rows.map((r) => r.pane.id), ['%1', '%2']);
    expect(rows[0].preview, 'rm -rf build');
    expect(rows[0].secs, 12 * 60);
    expect(rows[1].preview, '어느 쪽으로 할까요?');
    expect(rows[1].secs, 3 * 60);
  });

  test('하는 중은 사정과 도는 시간, 안 본 답은 안 읽은 끝냄·막힘 보고만', () {
    final s = section([
      pane('%1', status: 'working', busySecs: 90, doing: 'Edit hub.dart'),
      pane('%2'),
      pane('%3'),
      pane('%4'),
    ]);
    final notes = [
      note(1, '%2', 'done', now.subtract(const Duration(minutes: 2)), summary: '다 했어요'),
      note(2, '%3', 'done', now.subtract(const Duration(minutes: 1)), read: true),
      note(3, '%4', 'blocked', now.subtract(const Duration(minutes: 5)), summary: '막혔어요'),
    ];
    final groups = activityGroups([s], notes: notes, hidden: const {}, now: now);
    expect(groups.map((g) => g.state), [ActivityState.working, ActivityState.unseen]);
    final working = groups[0].rows.single;
    expect((working.preview, working.secs), ('Edit hub.dart', 90));
    // 안 본 답은 새것부터.
    expect(groups[1].rows.map((r) => (r.pane.id, r.blocked)), [('%2', false), ('%4', true)]);
  });

  test('끊긴 기기·숨긴 칸·닫힌 칸은 넣지 않는다', () {
    final hiddenPane = pane('%2', status: 'waiting', kind: 'question');
    final groups = activityGroups(
      [
        section([pane('%1', status: 'waiting', kind: 'permission')], online: false),
        section([hiddenPane]),
      ],
      notes: const [],
      hidden: {hiddenPane.viewKey},
      now: now,
    );
    expect(groups, isEmpty);
    expect(anyoneWaiting([section([hiddenPane])], {hiddenPane.viewKey}), isFalse);
    expect(anyoneWaiting([section([hiddenPane])], const {}), isTrue);
  });

  test('다른 기기 쪽지는 같은 %N 이어도 그 칸에 붙지 않는다', () {
    final groups = activityGroups(
      [section([pane('%1')])],
      notes: [
        Note(id: 1, pane: '%1', character: '', kind: 'done', summary: '', when: now, read: false, machine: '~other'),
      ],
      hidden: const {},
      now: now,
    );
    expect(groups, isEmpty);
  });
}
