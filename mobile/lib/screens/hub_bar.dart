import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../apple_look.dart';
import '../glass.dart';
import '../glyphs.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../hub_prefs.dart';
import '../look.dart';
import '../machine_look.dart';
import '../pane_signal.dart';
import '../status_style.dart';

/// 탭 막대의 높이.
const double hubBarHeight = 58;

/// 허브 목록 맨 아래 여백 — 탭 막대(또는 끌기·고르기 동작 판)를 넘어 마지막 줄까지 끌어올린다.
double hubListBottom({required bool actionDock}) => Look.groupGap + (actionDock ? 160 : hubBarHeight + Look.dockGap);

/// 거르기 목록에 놓을 기기. [key] 는 `HubView.machine` 값(기준 기기는 빈 문자열), [name] 은 사람이 부르는 이름,
/// [label] 은 명부의 제 이름, [id] 는 아는 경우의 기기 id.
typedef DeviceEntry = ({String key, String name, String label, String? id});

/// 거르기 목록 — 같은 기기(id 가 같거나, id 를 모르면 제 이름이 같다)는 앞의 것 하나만 둔다. 다른 기기인데
/// 보이는 이름이 같으면 뒤에 구분 글자(기준 기기 · 제 이름 · id 앞 네 자)를 붙인다 — 이름만으로는 어느 것을
/// 고르는지 모른다.
List<({String key, String label})> deviceChoices(List<DeviceEntry> entries) {
  final seen = <String>{};
  final kept = [
    for (final e in entries)
      if (seen.add(e.id ?? 'label:${normalizeDevice(e.label)}')) e,
  ];
  final named = <String, int>{};
  for (final e in kept) {
    named.update(normalizeDevice(e.name), (n) => n + 1, ifAbsent: () => 1);
  }
  String tell(DeviceEntry e) {
    if (e.key.isEmpty) return '기준 기기';
    if (normalizeDevice(e.label) != normalizeDevice(e.name)) return e.label;
    final id = e.id;
    return id == null ? e.key : id.substring(0, math.min(4, id.length));
  }

  return [
    for (final e in kept) (key: e.key, label: named[normalizeDevice(e.name)]! > 1 ? '${e.name} · ${tell(e)}' : e.name),
  ];
}

/// 허브의 네 화면. 방과 활동은 같은 목록 자리를 나눠 쓰고, 문서와 설정은 제 화면이다.
enum HubTab { rooms, activity, docs, settings }

/// 화면 맨 아래의 탭 막대(design.md 「허브 탭 막대」) — 방 · 활동 · 문서 · 설정. 그림 아래 이름을 단다. 이름 없는 그림 여섯 개를 세 판에
/// 나눠 두던 때는 무엇이 어디 있는지 외워야 했다(2026-12-23).
class HubBar extends StatelessWidget {
  const HubBar({super.key, required this.tab, required this.onTab, this.onAccount, this.waiting = false});

  final HubTab tab;
  final ValueChanged<HubTab> onTab;

  /// 끊긴 허브 — 지금 일도 데스크톱 설정도 모르니 활동을 빼고, 설정 자리에 계정·연결을 둔다.
  final VoidCallback? onAccount;

  /// 답을 기다리는 칸이 있다 — 활동에 주의색 점.
  final bool waiting;

  @override
  Widget build(BuildContext context) => Center(
    heightFactor: 1,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: Look.tabBarMax),
      child: Glass(
        key: const Key('hub-bar'),
        radius: BorderRadius.circular(hubBarHeight / 2),
        child: SizedBox(
          height: hubBarHeight,
          child: Material(
            type: MaterialType.transparency,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 6),
              child: Row(
                children: [
                  _tab(HubTab.rooms, '방', Glyphs.tab_rooms, Glyphs.tab_rooms_on),
                  if (onAccount == null)
                    _tab(HubTab.activity, '활동', Glyphs.tab_activity, Glyphs.tab_activity_on, dot: waiting),
                  _tab(HubTab.docs, '문서', Glyphs.tab_docs, Glyphs.tab_docs_on),
                  if (onAccount case final onAccount?)
                    _TabItem(
                      key: const Key('hub-account'),
                      label: '계정',
                      icon: Glyphs.manage_accounts_outlined,
                      onTap: onAccount,
                    )
                  else
                    _tab(HubTab.settings, '설정', Glyphs.tab_settings, Glyphs.tab_settings_on),
                ],
              ),
            ),
          ),
        ),
      ),
    ),
  );

  Widget _tab(HubTab to, String label, IconData icon, IconData on, {bool dot = false}) => _TabItem(
    key: Key('hub-${to.name}'),
    label: label,
    icon: tab == to ? on : icon,
    on: tab == to,
    dot: dot,
    onTap: () => onTab(to),
  );
}

class _TabItem extends StatelessWidget {
  const _TabItem({
    super.key,
    required this.label,
    required this.icon,
    required this.onTap,
    this.on = false,
    this.dot = false,
  });

  final String label;
  final IconData icon;
  final VoidCallback onTap;
  final bool on, dot;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final ink = on ? scheme.primary : scheme.onSurface;
    return Expanded(
      child: Semantics(
        button: true,
        selected: on,
        value: dot ? '답을 기다리는 칸 있음' : null,
        child: InkWell(
          onTap: onTap,
          customBorder: const StadiumBorder(),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Stack(
                clipBehavior: Clip.none,
                children: [
                  _Pop(on: on, child: Icon(icon, size: Look.iconSize + 1, color: ink)),
                  if (dot)
                    const Positioned(
                      top: -2,
                      right: -4,
                      child: SizedBox.square(
                        key: Key('hub-activity-dot'),
                        dimension: Look.dockDot,
                        child: DecoratedBox(
                          decoration: BoxDecoration(color: StatusStyle.attention, shape: BoxShape.circle),
                        ),
                      ),
                    ),
                ],
              ),
              const SizedBox(height: 3),
              // 막대 높이가 정해져 있어 큰 글자 설정에서도 한 줄을 넘기지 않는다.
              Text(
                label,
                maxLines: 1,
                textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3),
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11,
                  height: 1.2,
                  color: ink,
                  fontWeight: on ? FontWeight.w700 : FontWeight.w500,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// 고르는 순간 그림이 살짝 줄었다 튀어 오른다.
class _Pop extends StatelessWidget {
  const _Pop({required this.on, required this.child});

  final bool on;
  final Widget child;

  @override
  Widget build(BuildContext context) => on && !Look.still(context)
      ? TweenAnimationBuilder<double>(
          tween: Tween(begin: 0.7, end: 1),
          duration: const Duration(milliseconds: 420),
          curve: Curves.easeOutBack,
          builder: (_, scale, child) => Transform.scale(scale: scale, child: child),
          child: child,
        )
      : child;
}

/// 허브 맨 위의 이름 — 보고 있는 기기(여럿이면 「모든 기기」). 누르면 기기 고르기·목록과 배치도·순서가 그 아래로 펴진다.
class HubTitle extends StatelessWidget {
  const HubTitle({
    super.key,
    required this.model,
    required this.onShape,
    required this.onOrder,
    this.onNewRoom,
    this.onTools,
  });

  final HubModel model;

  /// 목록 ↔ 배치도.
  final ValueChanged<HubShape> onShape;
  final VoidCallback onOrder;

  /// 한 기기만 볼 때의 그 기기 동작 — 기기 머리가 따로 안 서서 여기 든다.
  final VoidCallback? onNewRoom, onTools;

  List<({String key, String label})> _devices() {
    final looks = machineLooks.value;
    final root = model.rootName ?? '이 기계';
    return deviceChoices([
      (key: '', name: machineName(root, local: true), label: root, id: looks.rootId),
      for (final s in model.orderedSections)
        if (s.machine case final label?)
          (key: label, name: machineName(label, route: s.route), label: label, id: looks.idOf(label, route: s.route)),
    ]);
  }

  List<PopupMenuEntry<VoidCallback>> _entries(List<({String key, String label})> devices) {
    final view = model.view;
    // 고르는 줄의 체크와 동작 줄의 그림이 한 줄에 선다.
    PopupMenuEntry<VoidCallback> act(IconData? icon, String label, VoidCallback run, {bool? checked}) =>
        PopupMenuItem<VoidCallback>(
          value: run,
          child: Semantics(
            checked: checked,
            child: Row(
              children: [
                SizedBox(
                  width: 30,
                  child: icon == null ? null : Align(alignment: Alignment.centerLeft, child: Icon(icon, size: 18)),
                ),
                Flexible(child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis)),
              ],
            ),
          ),
        );
    PopupMenuEntry<VoidCallback> pick(String label, bool checked, VoidCallback run) =>
        act(checked ? Glyphs.check : null, label, run, checked: checked);
    PopupMenuEntry<VoidCallback> head(String label) => PopupMenuItem(enabled: false, height: 32, child: Text(label));
    return [
      if (devices.length > 1) ...[
        head('기기'),
        pick('전체', view.machine == null, () => model.setView(view.copyWith(clearMachine: true))),
        for (final d in devices)
          pick(d.label, view.machine == d.key, () => model.setView(view.copyWith(machine: d.key))),
        const PopupMenuDivider(),
      ],
      head('보기'),
      pick('목록', view.shape == HubShape.list, () => onShape(HubShape.list)),
      pick('배치도', view.shape == HubShape.map, () => onShape(HubShape.map)),
      if (model.sections.length > 1 || model.sections.any((s) => s.rooms.length > 1))
        act(Glyphs.swap_vert, '목록 순서', onOrder),
      if (onNewRoom != null || onTools != null) const PopupMenuDivider(),
      if (onNewRoom case final run?) act(Glyphs.add, '새 방', run),
      if (onTools case final run?) act(Glyphs.computer_outlined, 'PC 기능', run),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final devices = _devices();
    final shown = model.visible;
    final one = shown.length == 1 ? shown.single : null;
    final label = one?.machine ?? model.rootName ?? '이 기계';
    final name = one == null ? '모든 기기' : machineName(label, route: one.route, local: one.machine == null);
    final machine = model.view.machine;
    final current = machine == null ? '전체' : devices.where((d) => d.key == machine).firstOrNull?.label ?? machine;
    return PopupMenuButton<VoidCallback>(
      key: const Key('hub-filter'),
      tooltip: '보기 · $current',
      position: PopupMenuPosition.under,
      borderRadius: Look.corners,
      onSelected: (run) => run(),
      itemBuilder: (_) => _entries(devices),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Look.tap),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              one == null ? Glyphs.devices_outlined : machineIcon(label),
              size: 22,
              color: one == null
                  ? scheme.onSurfaceVariant
                  : machineInk(
                      one.online ? machineColor(label, local: one.machine == null) : scheme.outline,
                      scheme.surface,
                    ),
            ),
            const SizedBox(width: 9),
            Flexible(
              child: Text(name, maxLines: 1, overflow: TextOverflow.ellipsis, style: tabTitleStyle(context)),
            ),
            const SizedBox(width: 4),
            Icon(Glyphs.keyboard_arrow_down, size: 16, color: scheme.onSurfaceVariant),
          ],
        ),
      ),
    );
  }
}

/// 이름 아래의 상태 알약 — 확인 · 오류 · 작업 · 완료가 몇 칸인지. 누르면 활동의 그 묶음으로 간다. 오른쪽 끝은 새 방.
class HubTally extends StatelessWidget {
  const HubTally({super.key, required this.groups, required this.onTap, this.offline, this.add});

  final List<ActivityGroup> groups;
  final ValueChanged<ActivityState> onTap;

  /// 한 기기만 보는데 끊겨 있으면 「끊김 · 15:32」.
  final String? offline;
  final Widget? add;

  @override
  Widget build(BuildContext context) {
    if (groups.isEmpty && offline == null && add == null) return const SizedBox.shrink();
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(top: 2, bottom: Look.cardGap),
      child: Row(
        children: [
          Expanded(
            // 넘치면 오른쪽 끝이 흐려져 더 있는 것이 보인다 — 아이패드 목록 폭(340)에서 넷째 알약이 걸친다.
            child: ShaderMask(
              blendMode: BlendMode.dstIn,
              shaderCallback: (box) => LinearGradient(
                colors: const [Colors.white, Colors.white, Colors.transparent],
                stops: [0, 1 - 18 / math.max(box.width, 19), 1],
              ).createShader(box),
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(
                  children: [
                    if (offline case final text?)
                      _Chip(
                        tone: scheme.error,
                        glyph: Icon(Glyphs.cloud_off_outlined, size: 14, color: scheme.error),
                        text: text,
                      ),
                    for (final g in groups)
                      _Chip(
                        key: Key('hub-tally-${g.state.name}'),
                        tone: _signal(g.state)?.tone(scheme) ?? scheme.onSurfaceVariant,
                        glyph: switch (_signal(g.state)) {
                          final signal? => SignalGlyph(signal, size: 14),
                          null => Icon(Glyphs.history, size: 14, color: scheme.onSurfaceVariant),
                        },
                        text: '${g.state.label} ${g.rows.length}',
                        onTap: () => onTap(g.state),
                      ),
                  ],
                ),
              ),
            ),
          ),
          if (add case final add?) SizedBox(width: 40, child: add),
        ],
      ),
    );
  }

  static PaneSignal? _signal(ActivityState state) => switch (state) {
    ActivityState.waiting => PaneSignal.yours,
    ActivityState.stalled => PaneSignal.trouble,
    ActivityState.unseen => PaneSignal.done,
    ActivityState.working => null,
  };
}

class _Chip extends StatelessWidget {
  const _Chip({super.key, required this.tone, required this.glyph, required this.text, this.onTap});

  final Color tone;
  final Widget glyph;
  final String text;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    // 보이는 알약은 32, 누르는 자리는 44.
    return Padding(
      padding: const EdgeInsets.only(right: 5),
      child: InkWell(
        onTap: onTap,
        customBorder: const StadiumBorder(),
        child: SizedBox(
          height: Look.tap,
          child: Center(
            child: Container(
              constraints: const BoxConstraints(minHeight: 32),
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
              decoration: ShapeDecoration(shape: const StadiumBorder(), color: tone.withValues(alpha: 0.18)),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  glyph,
                  const SizedBox(width: 5),
                  Text(
                    text,
                    style: theme.textTheme.labelMedium?.copyWith(
                      color: theme.colorScheme.onSurface,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
