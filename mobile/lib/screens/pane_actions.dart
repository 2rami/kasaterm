import 'package:flutter/material.dart';

import '../contrast.dart';
import '../hub_actions.dart';
import '../hub_model.dart';
import '../look.dart';
import '../machine_look.dart';
import '../server.dart';
import '../student_art.dart';
import '../status_style.dart';
import '../weather/sheet.dart';
import 'controls.dart';
import 'desktop_controls.dart';
import 'terminal.dart';

/// 허브에서 pane·방을 다루는 판들 — 닫기·옆에 추가·자리 바꾸기·방 만들기/이름/닫기.
/// 데스크톱 없이 폰에서 배치를 만질 수 있게(2026-09-07 지시). 명령은 전부 서버의
/// `cmd` 창구로 가고, 끝나면 `onChanged` 로 목록을 다시 받는다 — 푸시가 없어서다.
enum _PaneAct {
  open,
  split,
  swap,
  move,
  ratio,
  focus,
  launch,
  close,
  hide,
  select,
  subagents,
}

enum _RoomAct { add, rename, close, hide }

Future<void> showPaneSheet(
  BuildContext context, {
  required Server server,
  required HubRoom room,
  List<HubRoom>? rooms,
  required Pane pane,
  required String? machine,
  required void Function(Pane) onOpen,
  required Future<void> Function() onChanged,
  VoidCallback? onHide,
  VoidCallback? onSelect,
  VoidCallback? onSubagents,
}) async {
  final act = await showModalBottomSheet<_PaneAct>(
    context: context,
    showDragHandle: true,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(ctx).height * .8,
        ),
        child: ListView(
          shrinkWrap: true,
          children: [
            ListTile(
              leading: StudentFace(
                server: server,
                slug: pane.slug,
                url: pane.slug == null
                    ? null
                    : server.avatar(pane.slug!, machine: pane.machine),
                shell: pane.isShell,
              ),
              title: Text(pane.displayName),
              subtitle: pane.subtitle.isEmpty
                  ? null
                  : Text(
                      pane.subtitle,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
            ),
            const Divider(height: 1),
            if (onSelect != null)
              SettingsRow(
                icon: Icons.check_circle_outline,
                title: '선택하기',
                onTap: () => Navigator.pop(ctx, _PaneAct.select),
              ),
            if (onHide != null)
              SettingsRow(
                icon: Icons.visibility_off_outlined,
                title: '이 폰에서 숨기기',
                onTap: () => Navigator.pop(ctx, _PaneAct.hide),
              ),
            if (pane.hasRunningSubagents)
              SettingsRow(
                icon: Icons.account_tree_outlined,
                title: '실행 중인 서브에이전트 ${pane.subagents.length}개',
                onTap: () => Navigator.pop(ctx, _PaneAct.subagents),
              ),
            SettingsRow(
              icon: Icons.open_in_new,
              title: '화면 보기',
              onTap: () => Navigator.pop(ctx, _PaneAct.open),
            ),
            SettingsRow(
              icon: Icons.add_box_outlined,
              title: '옆에 pane 추가',
              subtitle: '방향을 골라 새 셸을 만들어요',
              onTap: () => Navigator.pop(ctx, _PaneAct.split),
            ),
            if (room.panes.length > 1)
              SettingsRow(
                icon: Icons.swap_horiz,
                title: '자리 바꾸기',
                subtitle: '같은 방의 다른 pane 과 자리를 맞바꾼다',
                onTap: () => Navigator.pop(ctx, _PaneAct.swap),
              ),
            SettingsRow(
              icon: Icons.drive_file_move_outline,
              title: '다른 자리로 이동',
              subtitle: '같은 기기의 다른 방으로도 옮겨요',
              onTap: () => Navigator.pop(ctx, _PaneAct.move),
            ),
            if (room.panes.length > 1)
              SettingsRow(
                icon: Icons.aspect_ratio,
                title: '분할 크기 조절',
                onTap: () => Navigator.pop(ctx, _PaneAct.ratio),
              ),
            SettingsRow(
              icon: Icons.desktop_windows_outlined,
              title: 'PC에서 이 칸 보기',
              onTap: () => Navigator.pop(ctx, _PaneAct.focus),
            ),
            if (pane.isShell && !pane.isWebShell)
              SettingsRow(
                icon: Icons.play_arrow_outlined,
                title: '에이전트 시작',
                subtitle: '이 셸에서 Claude 또는 Codex를 시작해요',
                onTap: () => Navigator.pop(ctx, _PaneAct.launch),
              ),
            SettingsRow(
              danger: true,
              icon: Icons.close,
              title: paneCloseScope(pane, rooms ?? [room]).label,
              subtitle: '닫은 뒤 잠깐 되돌릴 수 있어요',
              onTap: () => Navigator.pop(ctx, _PaneAct.close),
            ),
            const CardWeatherRow(),
            const SizedBox(height: 8),
          ],
        ),
      ),
    ),
  );
  if (act == null || !context.mounted) return;
  switch (act) {
    case _PaneAct.hide:
      onHide?.call();
    case _PaneAct.select:
      onSelect?.call();
    case _PaneAct.subagents:
      if (onSubagents != null) {
        onSubagents();
      } else {
        await showRunningSubagents(context, pane);
      }
    case _PaneAct.open:
      onOpen(pane);
    case _PaneAct.split:
      final direction = await desktopChoice(context, '새 칸을 만들 방향', _directions);
      if (direction == null || !context.mounted) return;
      await _run(context, onChanged, () async {
        await server.cmd('surface.split', {
          'from': pane.id,
          'direction': direction,
        }, machine: machine);
      });
    case _PaneAct.swap:
      final other = await _pickPane(context, server, room, pane);
      if (other == null || !context.mounted) return;
      await _run(
        context,
        onChanged,
        () => server.swapPanes(pane.id, other.id, machine: machine),
      );
    case _PaneAct.move:
      final targets = <(Pane, String)>[
        for (final r in rooms ?? [room])
          for (final p in r.panes)
            if (p.id != pane.id && !p.closed && !p.isWebShell)
              (p, '${r.title} · ${p.rowTitle}'),
      ];
      if (targets.isEmpty) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('옮길 다른 칸이 없어요. 먼저 방이나 칸을 추가해 주세요.')),
        );
        return;
      }
      final target = await desktopChoice(context, '어느 칸 옆으로 옮길까요?', targets);
      if (target == null || !context.mounted) return;
      final direction = await desktopChoice(context, '옮길 방향', _directions);
      if (direction == null || !context.mounted) return;
      await _run(context, onChanged, () async {
        await server.cmd('surface.move', {
          'surface_id': pane.id,
          'target': target.id,
          'direction': direction,
        }, machine: machine);
      });
    case _PaneAct.ratio:
      final ratio = await desktopChoice(context, '분할선 비율', const [
        (0.25, '1 : 3'),
        (1 / 3, '1 : 2'),
        (0.5, '1 : 1'),
        (2 / 3, '2 : 1'),
        (0.75, '3 : 1'),
      ]);
      if (ratio == null || !context.mounted) return;
      await _run(context, onChanged, () async {
        await server.cmd('surface.set_ratio', {
          'surface_id': pane.id,
          'ratio': ratio,
        }, machine: machine);
      });
    case _PaneAct.focus:
      await _run(context, onChanged, () async {
        await server.cmd('surface.focus', {
          'surface_id': pane.id,
        }, machine: machine);
      });
    case _PaneAct.launch:
      final provider = await desktopChoice(context, '시작할 에이전트', const [
        ('claude', 'Claude'),
        ('codex', 'Codex'),
      ]);
      if (provider == null || !context.mounted) return;
      await _run(context, onChanged, () async {
        await server.cmd('surface.launch', {
          'surface_id': pane.id,
          'command': provider,
        }, machine: machine);
      });
    case _PaneAct.close:
      await closePaneFlow(
        context,
        server: server,
        pane: pane,
        rooms: rooms ?? [room],
        onOpen: onOpen,
        onChanged: onChanged,
      );
  }
}

const _directions = [
  ('left', '왼쪽'),
  ('right', '오른쪽'),
  ('up', '위'),
  ('down', '아래'),
];

Future<void> showRoomSheet(
  BuildContext context, {
  required Server server,
  required HubRoom room,
  required String? machine,
  required Future<void> Function() onChanged,
  VoidCallback? onHide,
}) async {
  final first = room.panes.isEmpty ? null : room.panes.first;
  final act = await showModalBottomSheet<_RoomAct>(
    context: context,
    showDragHandle: true,
    isScrollControlled: true,
    builder: (ctx) => SafeArea(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(ctx).height * .8,
        ),
        child: ListView(
          shrinkWrap: true,
          children: [
            ListTile(
              leading: const Icon(Icons.meeting_room_outlined),
              title: Text(room.title),
              subtitle: Text('pane ${room.panes.length}개'),
            ),
            const Divider(height: 1),
            if (onHide != null)
              SettingsRow(
                icon: Icons.visibility_off_outlined,
                title: '이 폰에서 방 숨기기',
                subtitle: '현재 방의 칸을 숨겨요. 작업은 계속 실행돼요.',
                onTap: () => Navigator.pop(ctx, _RoomAct.hide),
              ),
            if (first != null)
              SettingsRow(
                icon: Icons.add_box_outlined,
                title: 'pane 추가',
                subtitle: '이 방에 셸 하나를 쪼갠다',
                onTap: () => Navigator.pop(ctx, _RoomAct.add),
              ),
            if (first != null)
              SettingsRow(
                icon: Icons.drive_file_rename_outline,
                title: '방 이름 바꾸기',
                onTap: () => Navigator.pop(ctx, _RoomAct.rename),
              ),
            if (first != null)
              SettingsRow(
                danger: true,
                icon: Icons.close,
                title: '방 닫기',
                subtitle: '이 방의 칸을 모두 닫아요',
                onTap: () => Navigator.pop(ctx, _RoomAct.close),
              ),
            const CardWeatherRow(),
            const SizedBox(height: 8),
          ],
        ),
      ),
    ),
  );
  if (act == null || first == null || !context.mounted) return;
  switch (act) {
    case _RoomAct.hide:
      onHide?.call();
    case _RoomAct.add:
      await _run(
        context,
        onChanged,
        () => server.splitPane(first.id, machine: machine),
      );
    case _RoomAct.rename:
      final name = await _askText(context, '방 이름', room.title);
      if (name == null || name.isEmpty || !context.mounted) return;
      await _run(
        context,
        onChanged,
        () => server.renameWindow(first.id, name, machine: machine),
      );
    case _RoomAct.close:
      await closePaneFlow(
        context,
        server: server,
        room: room,
        onChanged: onChanged,
      );
  }
}

/// 칸·탭·방 닫기 한 길 — 허브 판·방 판·터미널 화면이 같이 쓴다. 데스크톱 닫기 확인과 같은 규칙이다
/// (docs/design.md 「창 닫기 확인」): 작업 없는 일반 셸뿐이면 묻지 않고 닫고, 실행 중인 명령·학생이 있으면
/// 멈추는 탭을 줄로 보이며 묻는다. 줄을 누르면 닫지 않고 그 칸으로 간다([onOpen], 없으면 터미널 화면).
/// 닫으면 「닫았어요 · 되돌리기」 — 원본의 닫힘 기록으로 되살린다.
///
/// [pane] 을 주면 그 칸이고 단추 이름은 [rooms](숨기기 전 그 기기의 방 전부)로 가린다. 없으면 [room] 전부를 닫는다.
/// 닫았으면 true — 터미널 화면은 이걸 보고 허브로 돌아간다.
Future<bool> closePaneFlow(
  BuildContext context, {
  required Server server,
  Pane? pane,
  HubRoom? room,
  List<HubRoom> rooms = const [],
  void Function(Pane)? onOpen,
  Future<void> Function()? onChanged,
}) async {
  final targets = pane != null
      ? [pane]
      : [
          for (final p in room?.panes ?? const <Pane>[])
            if (!p.closed) p,
        ];
  if (targets.isEmpty) return false;
  final scope = pane == null ? CloseScope.room : paneCloseScope(pane, rooms);
  final messenger = ScaffoldMessenger.maybeOf(context);
  final navigator = Navigator.of(context);
  Future<bool> ask(List<CloseReason> reasons) async {
    if (!context.mounted) return false;
    final answer = await _askClose(context, server, scope, reasons, targets);
    if (answer is Pane) {
      onOpen != null ? onOpen(answer) : _openPane(navigator, server, answer);
    }
    return answer == true;
  }

  try {
    if (!targets.every(_checkable)) {
      // 웹 셸·거울·구판 원본은 일 없는 셸인지 원본에 물을 길도, 되살릴 닫힘 열쇠도 없다 — 늘 묻고 예전 명령으로 닫는다.
      if (!await ask(paneCloseReasons(targets))) return false;
      if (pane != null) {
        await server.closePane(pane.id, machine: pane.machine);
      } else {
        await server.closeWindow(
          targets.first.window,
          machine: targets.first.machine,
        );
      }
      await onChanged?.call();
      _closedNotice(messenger, server, const [], onChanged);
      return true;
    }
    final actions = HubActions(server);
    final prepared = await actions.prepare(targets);
    final kind = pane == null ? 'room' : 'tab';
    final window = pane == null ? targets.first.window : null;
    var result = await actions.close(
      prepared,
      idleOnly: true,
      kind: kind,
      window: window,
    );
    if (result.needsConfirmation) {
      final reasons = result.reasons.isNotEmpty
          ? result.reasons
          : paneCloseReasons(targets);
      if (!await ask(reasons)) return false;
      result = await actions.close(
        prepared,
        idleOnly: false,
        kind: kind,
        window: window,
      );
    }
    await onChanged?.call();
    _closedNotice(messenger, server, result.restores, onChanged);
    return true;
  } on HubCloseException catch (e) {
    await onChanged?.call();
    _closedNotice(messenger, server, e.restores, onChanged, text: e.message);
    return false;
  } on ServerException catch (e) {
    if (messenger?.mounted ?? false) {
      messenger!.showSnackBar(SnackBar(content: Text(e.message)));
    }
    return false;
  }
}

bool _checkable(Pane p) =>
    !p.isWebShell &&
    (p.mirrorOf ?? '').isEmpty &&
    (p.surfaceKey ?? '').isNotEmpty;

void _openPane(NavigatorState navigator, Server server, Pane pane) {
  if (!navigator.mounted) return;
  navigator.push(
    MaterialPageRoute<void>(
      builder: (_) => TerminalScreen(server: server, pane: pane),
    ),
  );
}

/// 닫으면 멈추는 것을 사람 차례부터 보이고 묻는다. true = 닫기, [Pane] = 닫지 않고 그 칸으로, null = 취소.
Future<Object?> _askClose(
  BuildContext context,
  Server server,
  CloseScope scope,
  List<CloseReason> reasons,
  List<Pane> panes,
) {
  final (rows, more) = visibleCloseReasons(reasons);
  return showDialog<Object>(
    context: context,
    builder: (ctx) {
      final theme = Theme.of(ctx);
      final scheme = theme.colorScheme;
      return ModalLook(
        child: AlertDialog(
          title: Text(scope.question),
          content: rows.isEmpty
              ? null
              : Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final reason in rows)
                      _CloseRow(
                        server: server,
                        reason: reason,
                        pane: panes
                            .where((p) => p.id == reason.surface)
                            .firstOrNull,
                        onTap: (pane) => Navigator.pop(ctx, pane),
                      ),
                    if (more > 0)
                      Padding(
                        padding: const EdgeInsets.only(
                          left: Look.face + Look.fieldGap,
                        ),
                        child: SizedBox(
                          height: Look.subLine,
                          child: Text(
                            '외 $more개',
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('취소'),
            ),
            FilledButton(
              style: FilledButton.styleFrom(
                backgroundColor: scheme.error,
                foregroundColor: scheme.onError,
              ),
              onPressed: () => Navigator.pop(ctx, true),
              child: Text(scope.label),
            ),
          ],
        ),
      );
    },
  );
}

/// 멈추는 탭 한 줄 — 얼굴 · 이름 · 상태 · ›. 누르면 닫지 않고 그 칸으로 간다.
class _CloseRow extends StatelessWidget {
  const _CloseRow({
    required this.server,
    required this.reason,
    required this.pane,
    required this.onTap,
  });

  final Server server;
  final CloseReason reason;
  final Pane? pane;
  final void Function(Pane) onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dim = theme.colorScheme.onSurfaceVariant;
    final pane = this.pane;
    final slug = pane?.slug;
    return InkWell(
      borderRadius: Look.corners,
      onTap: pane == null ? null : () => onTap(pane),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Look.row1),
        child: Row(
          children: [
            StudentFace(
              server: server,
              slug: slug,
              url: slug == null
                  ? null
                  : server.avatar(slug, machine: pane?.machine),
              size: Look.face,
              shell: pane?.isShell ?? slug == null,
            ),
            const SizedBox(width: Look.fieldGap),
            Expanded(
              child: Row(
                children: [
                  Flexible(
                    child: Text(
                      reason.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.titleSmall,
                    ),
                  ),
                  const SizedBox(width: Look.groupTitleGap),
                  Flexible(
                    child: Text(
                      reason.words,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(color: dim),
                    ),
                  ),
                ],
              ),
            ),
            if (pane != null)
              Icon(
                Icons.chevron_right_rounded,
                size: Look.iconSize,
                color: dim,
              ),
          ],
        ),
      ),
    );
  }
}

/// 조작 뒤 잠깐 서는 알림 — 되살릴 기록이 있으면 「되돌리기」를 단다. 단추가 있어도 [Look.actionToast] 뒤 걷힌다.
void _closedNotice(
  ScaffoldMessengerState? messenger,
  Server server,
  List<HubRestore> restores,
  Future<void> Function()? onChanged, {
  String text = '닫았어요',
}) {
  if (messenger == null || !messenger.mounted) return;
  messenger
    ..clearSnackBars()
    ..showSnackBar(
      SnackBar(
        content: Text(text),
        duration: Look.actionToast,
        persist: false,
        action: restores.isEmpty
            ? null
            : SnackBarAction(
                label: '되돌리기',
                textColor: _toastActionInk(messenger),
                onPressed: () async {
                  try {
                    await HubActions(server).restore(restores);
                  } on ServerException catch (e) {
                    if (messenger.mounted) {
                      messenger.showSnackBar(
                        SnackBar(content: Text(e.message)),
                      );
                    }
                  }
                  await onChanged?.call();
                },
              ),
      ),
    );
}

/// 띠 위 단추 글자 — 테마 기본(`inversePrimary`)은 밝은 띠 위에서 거의 안 보였다. 띠 바탕과 4.5:1 을 맞춘다.
Color _toastActionInk(ScaffoldMessengerState messenger) {
  final theme = Theme.of(messenger.context);
  final scheme = theme.colorScheme;
  return enforceContrast(
    scheme.primary,
    theme.snackBarTheme.backgroundColor ?? scheme.inverseSurface,
    4.5,
  );
}

/// 새 방을 만드는 중인 기기(route, 기준 기기는 '') — 같은 기기에 두 번 눌러도 방은 하나다. 머리글 「+」가 이걸 보고
/// 돌거나 쉴 수 있다.
final newRoomBusy = ValueNotifier<Set<String>>(const {});

/// 기기 머리 「+」 — 그 기기에 새 방을 만든다. 누르면 바로 「만드는 중」을 띄우고, 데스크톱이 만든 방을 돌려주지 않아
/// 앞뒤 칸 목록을 견줘 새 칸을 찾은 뒤 「<기기>에 새 방 · 열기」로 알린다. [deviceName] 이 없으면 계정의 기기 이름을 쓴다.
Future<void> newRoom(
  BuildContext context, {
  required Server server,
  required String? machine,
  required Future<void> Function() onChanged,
  String? deviceName,
  void Function(Pane)? onOpen,
}) async {
  final key = machine ?? '';
  if (newRoomBusy.value.contains(key)) return;
  newRoomBusy.value = {...newRoomBusy.value, key};
  final messenger = ScaffoldMessenger.maybeOf(context);
  final navigator = Navigator.of(context);
  final name = deviceName ?? _deviceName(machine);
  final where = name == null ? '새 방' : '$name에 새 방';
  void say(SnackBar bar) {
    if (messenger == null || !messenger.mounted) return;
    messenger
      ..hideCurrentSnackBar()
      ..showSnackBar(bar);
  }

  say(
    SnackBar(
      persist: true,
      content: Row(
        children: [
          const SizedBox.square(
            dimension: Look.iconSize,
            child: CircularProgressIndicator(strokeWidth: 2),
          ),
          const SizedBox(width: Look.fieldGap),
          Expanded(child: Text('$where을 만드는 중')),
        ],
      ),
    ),
  );
  try {
    final before = await server.panes(machine: machine);
    await server.newWindow(machine: machine);
    final made = await _newRoomPane(server, machine, before);
    await onChanged();
    say(
      SnackBar(
        content: Text(made == null ? '$where을 만들었어요' : where),
        duration: Look.actionToast,
        persist: false,
        action: made == null
            ? null
            : SnackBarAction(
                label: '열기',
                textColor: messenger == null
                    ? null
                    : _toastActionInk(messenger),
                onPressed: () => onOpen != null
                    ? onOpen(made)
                    : _openPane(navigator, server, made),
              ),
      ),
    );
  } on ServerException catch (e) {
    say(SnackBar(content: Text(e.message)));
  } finally {
    newRoomBusy.value = {...newRoomBusy.value}..remove(key);
  }
}

String? _deviceName(String? machine) {
  final looks = machineLooks.value;
  final id = looks.idOf('', route: machine, local: machine == null);
  return id == null ? null : looks.names[id];
}

/// 새 방의 첫 칸 — 창 만들기는 GUI 스레드로 던지고 바로 돌아오므로 잠깐 기다리며 목록을 다시 본다.
Future<Pane?> _newRoomPane(
  Server server,
  String? machine,
  List<Pane> before,
) async {
  final ids = {for (final p in before) p.id};
  final windows = {for (final p in before) p.window};
  for (var i = 0; i < 8; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    final List<Pane> now;
    try {
      now = await server.panes(machine: machine);
    } on ServerException {
      continue;
    }
    final fresh = [
      for (final p in now)
        if (!ids.contains(p.id) && !p.closed && !p.isWebShell) p,
    ];
    if (fresh.isEmpty) continue;
    return fresh.where((p) => !windows.contains(p.window)).firstOrNull ??
        fresh.first;
  }
  return null;
}

Future<Pane?> _pickPane(
  BuildContext context,
  Server server,
  HubRoom room,
  Pane me,
) => showModalBottomSheet<Pane>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  builder: (ctx) => SafeArea(
    child: ConstrainedBox(
      constraints: BoxConstraints(
        maxHeight: MediaQuery.sizeOf(ctx).height * .8,
      ),
      child: ListView(
        shrinkWrap: true,
        children: [
          ListTile(title: Text('${me.displayName} 과(와) 자리를 바꿀 pane')),
          const Divider(height: 1),
          for (final p in room.panes)
            if (p.id != me.id)
              ListTile(
                leading: StudentFace(
                  server: server,
                  slug: p.slug,
                  url: p.slug == null
                      ? null
                      : server.avatar(p.slug!, machine: p.machine),
                  shell: p.isShell,
                ),
                title: Text(p.displayName),
                subtitle: p.subtitle.isEmpty
                    ? null
                    : Text(
                        p.subtitle,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                onTap: () => Navigator.pop(ctx, p),
              ),
          const SizedBox(height: 8),
        ],
      ),
    ),
  ),
);

Future<String?> _askText(BuildContext context, String label, String initial) =>
    desktopText(context, label, initial, submit: '바꾸기');

Future<void> showRunningSubagents(BuildContext context, Pane pane) =>
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (context) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(context).height * .65,
          ),
          child: ListView(
            shrinkWrap: true,
            children: [
              ListTile(
                title: Text('실행 중인 서브에이전트 ${pane.subagents.length}개'),
                subtitle: Text(pane.rowTitle),
              ),
              for (final task in pane.subagents)
                ListTile(
                  leading: Icon(
                    Icons.account_tree_outlined,
                    color: StatusStyle.successText(
                      Theme.of(context).colorScheme,
                    ),
                  ),
                  title: Text(task),
                ),
            ],
          ),
        ),
      ),
    );

/// 명령 하나를 돌리고 목록을 다시 받는다. 실패는 스낵바 한 줄 — 주소(slug)가 새지
/// 않게 서버 쪽 문구만 쓴다.
Future<void> _run(
  BuildContext context,
  Future<void> Function() onChanged,
  Future<void> Function() job,
) async {
  final messenger = ScaffoldMessenger.maybeOf(context);
  try {
    await job();
  } on ServerException catch (e) {
    messenger?.showSnackBar(SnackBar(content: Text(e.message)));
    return;
  }
  await onChanged();
}
