import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../hub_model.dart';
import '../hub_prefs.dart';
import '../look.dart';
import '../machine_look.dart';
import '../status_style.dart';
import 'hub_order.dart';
import '../glass.dart';
import '../glyphs.dart';

/// 아래 줄 판 하나의 높이 — 누름 44 단추 + 안 여백.
const double hubBarHeight = Look.dockButton + Look.dockPad * 2;

/// 허브 목록 맨 아래 여백 — 아래 줄(또는 끌기·고르기 동작 판)을 넘어 마지막 줄까지 끌어올린다.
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

/// 거르기 판의 왼쪽 위 — 오른쪽 끝을 [anchor](알약) 오른쪽에, 바닥을 그 위 틈에 둔다. 화면을 넘으면 안전 영역
/// 안쪽 여백까지 민다. 판 높이는 [hubMenuMaxHeight] 로 막아 줄을 덮지 않는다.
Offset hubMenuOrigin({required Size screen, required EdgeInsets safe, required Rect anchor, required Size menu}) {
  final minX = safe.left + Look.pagePad;
  final maxX = screen.width - safe.right - Look.pagePad - menu.width;
  return Offset(
    (anchor.right - menu.width).clamp(minX, math.max(minX, maxX)),
    math.max(safe.top + Look.dockGap, anchor.top - Look.dockGap - menu.height),
  );
}

/// 거르기 판이 쓸 수 있는 높이 — 화면 위 안전 영역에서 줄 위 틈까지. 넘치면 판 안에서 굴린다(가로 화면).
double hubMenuMaxHeight({required EdgeInsets safe, required Rect anchor}) =>
    math.max(0, anchor.top - Look.dockGap - (safe.top + Look.dockGap));

/// 허브 아래 줄(design.md 「허브 아래 줄」) — 화면 맨 아래에 왼쪽 설정 동그라미, 가운데 찾기·거르기·목록/배치도
/// 알약, 오른쪽 문서·활동 알약(Rex). 탭 띠는 없다 — 문서는 이 줄에서 연다.
class HubBar extends StatelessWidget {
  const HubBar({
    super.key,
    required this.model,
    required this.lead,
    required this.onSearch,
    required this.onShape,
    this.onDocs,
    this.onActivity,
    this.activity = false,
    this.waiting = false,
  });

  final HubModel model;

  /// 왼쪽 동그라미 — 산 허브는 설정, 끊긴 허브는 계정·연결(설정 자리가 그 시트다).
  final ({Key key, IconData icon, String tip, VoidCallback onPressed}) lead;
  final VoidCallback onSearch;

  /// 목록 ↔ 배치도. 단추 그림은 지금 모양이 아니라 누르면 갈 모양이다.
  final VoidCallback onShape;
  final VoidCallback? onDocs;

  /// 없으면(끊긴 허브는 지금 일을 모른다) 활동 동그라미를 뺀다.
  final VoidCallback? onActivity;
  final bool activity;

  /// 답을 기다리는 칸이 있다 — 활동 단추에 주의색 점.
  final bool waiting;

  @override
  Widget build(BuildContext context) {
    // 판 셋이 뒤 화면 한 장을 같이 흐린다 — 판마다 따로 뜨면 그만큼 다시 그린다.
    return BackdropGroup(
      child: Row(
        key: const Key('hub-bar'),
        children: [
          _Plate(
            children: [_BarButton(key: lead.key, tip: lead.tip, icon: lead.icon, onPressed: lead.onPressed)],
          ),
          const Spacer(),
          Builder(
            builder: (pill) => _Plate(
              children: [
                _BarButton(key: const Key('hub-search'), tip: '찾기', icon: Glyphs.search, onPressed: onSearch),
                _FilterButton(model: model, plate: pill),
                _BarButton(
                  key: const Key('hub-shape'),
                  tip: model.view.shape == HubShape.map ? '목록으로 보기' : '배치도로 보기',
                  icon: model.view.shape == HubShape.map ? Glyphs.view_list_outlined : Glyphs.grid_view_outlined,
                  onPressed: onShape,
                ),
              ],
            ),
          ),
          const Spacer(),
          if (onDocs != null || onActivity != null)
            _Plate(
              children: [
                if (onDocs case final onDocs?)
                  _BarButton(
                    key: const Key('hub-docs'),
                    tip: '문서',
                    icon: Glyphs.folder_copy_outlined,
                    onPressed: onDocs,
                  ),
                if (onActivity case final onActivity?)
                  _BarButton(
                    key: const Key('hub-activity'),
                    tip: activity ? '활동 닫기' : (waiting ? '활동 보기 · 답을 기다리는 칸 있음' : '활동 보기'),
                    icon: Glyphs.pending_actions_outlined,
                    onPressed: onActivity,
                    on: activity,
                    dot: waiting ? (key: const Key('hub-activity-dot'), color: StatusStyle.attention) : null,
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

/// 쌍둥이 결 판 색·그림자의 알약 — 단추 하나면 동그라미.
class _Plate extends StatelessWidget {
  const _Plate({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Glass(
    radius: BorderRadius.circular(hubBarHeight),
    child: Padding(
      padding: const EdgeInsets.all(Look.dockPad),
      child: Row(mainAxisSize: MainAxisSize.min, children: children),
    ),
  );
}

class _BarButton extends StatelessWidget {
  const _BarButton({
    super.key,
    required this.tip,
    required this.icon,
    required this.onPressed,
    this.on = false,
    this.dot,
  });

  final String tip;
  final IconData icon;
  final VoidCallback onPressed;
  final bool on;

  /// 그림 오른쪽 위 점 — 판 색 테를 둘러 판에서 떨어져 보이게.
  final ({Key key, Color color})? dot;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final dot = this.dot;
    return SizedBox.square(
      dimension: Look.dockButton,
      child: IconButton(
        tooltip: tip,
        isSelected: on,
        onPressed: onPressed,
        style: IconButton.styleFrom(
          backgroundColor: on ? scheme.primary : Colors.transparent,
          foregroundColor: on ? scheme.onPrimary : scheme.onSurface,
        ),
        icon: Stack(
          clipBehavior: Clip.none,
          children: [
            Icon(icon, size: Look.iconSize),
            if (dot != null)
              Positioned(
                top: -Look.dockDot / 2,
                right: -Look.dockDot / 2,
                child: Container(
                  key: dot.key,
                  width: Look.dockDot + 4,
                  height: Look.dockDot + 4,
                  decoration: BoxDecoration(
                    color: dot.color,
                    shape: BoxShape.circle,
                    border: Border.all(color: on ? scheme.primary : TwinTone.of(context).card, width: 2),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// 기기·모양 거르기 — 누르면 기기·모양·목록 순서 판을 줄 위로 편다. 기기를 골라 두었으면 강조색 점.
class _FilterButton extends StatelessWidget {
  const _FilterButton({required this.model, required this.plate});

  final HubModel model;

  /// 판을 이 알약 위에 오른쪽 끝을 맞춰 편다.
  final BuildContext plate;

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

  List<PopupMenuEntry<VoidCallback>> _entries(BuildContext context, List<({String key, String label})> devices) {
    final view = model.view;
    PopupMenuEntry<VoidCallback> pick(String label, bool checked, HubView next) =>
        CheckedPopupMenuItem<VoidCallback>(value: () => model.setView(next), checked: checked, child: Text(label));
    return [
      const PopupMenuItem(enabled: false, height: 32, child: Text('기기')),
      pick('전체', view.machine == null, view.copyWith(clearMachine: true)),
      for (final d in devices) pick(d.label, view.machine == d.key, view.copyWith(machine: d.key)),
      if (model.sections.length > 1 || model.sections.any((s) => s.rooms.length > 1)) ...[
        const PopupMenuDivider(),
        PopupMenuItem<VoidCallback>(value: () => HubOrderSheet.show(context, model), child: const Text('목록 순서')),
      ],
    ];
  }

  Future<void> _open(BuildContext context, List<({String key, String label})> devices) async {
    final navigator = Navigator.of(context);
    final overlay = navigator.overlay?.context.findRenderObject();
    final box = plate.findRenderObject();
    if (overlay is! RenderBox || box is! RenderBox) return;
    final anchor = box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
    final picked = await navigator.push(
      _AboveBarMenu(
        anchor: anchor,
        entries: _entries(context, devices),
        still: Look.still(context),
        barrierLabel: MaterialLocalizations.of(context).modalBarrierDismissLabel,
      ),
    );
    picked?.call();
  }

  @override
  Widget build(BuildContext context) {
    final devices = _devices();
    final machine = model.view.machine;
    final current = machine == null ? '전체' : devices.where((d) => d.key == machine).firstOrNull?.label ?? machine;
    return _BarButton(
      key: const Key('hub-filter'),
      tip: '보기 · $current',
      icon: Glyphs.tune,
      onPressed: () => _open(context, devices),
      dot: machine == null ? null : (key: const Key('hub-filter-dot'), color: Theme.of(context).colorScheme.primary),
    );
  }
}

/// 아래 줄 위로 펴는 메뉴 — 앱 메뉴(`showMenu`)는 화면 아래에서 줄·탭 띠를 덮으며 위로 밀려 올라서, 판 자리를
/// 직접 잡는다([hubMenuOrigin]). 항목은 앱 메뉴 항목 그대로라 고르면 그 값으로 닫힌다.
class _AboveBarMenu extends PopupRoute<VoidCallback> {
  _AboveBarMenu({required this.anchor, required this.entries, required this.still, required this.barrierLabel});

  final Rect anchor;
  final List<PopupMenuEntry<VoidCallback>> entries;
  final bool still;

  @override
  final String barrierLabel;

  @override
  Color? get barrierColor => null;

  @override
  bool get barrierDismissible => true;

  @override
  Duration get transitionDuration => still ? Duration.zero : const Duration(milliseconds: 160);

  @override
  Widget buildPage(BuildContext context, Animation<double> animation, Animation<double> secondaryAnimation) {
    final theme = Theme.of(context);
    final menu = theme.popupMenuTheme;
    final media = MediaQuery.of(context);
    final safe = media.padding;
    return CustomSingleChildLayout(
      delegate: _AboveBarLayout(anchor: anchor, safe: safe),
      child: FadeTransition(
        opacity: CurvedAnimation(parent: animation, curve: Curves.easeOut),
        child: ScaleTransition(
          alignment: Alignment.bottomRight,
          scale: Tween(begin: 0.96, end: 1.0).animate(CurvedAnimation(parent: animation, curve: Curves.easeOutCubic)),
          child: Material(
            key: const Key('hub-filter-menu'),
            color: menu.color,
            shape: menu.shape,
            elevation: menu.elevation ?? 3,
            clipBehavior: Clip.antiAlias,
            // 항목(ListTile)이 노치 여백을 제 안쪽에 또 넣지 않게 — 자리는 이미 안전 영역 안에 잡았다.
            child: MediaQuery.removePadding(
              context: context,
              removeLeft: true,
              removeTop: true,
              removeRight: true,
              removeBottom: true,
              child: SingleChildScrollView(
                padding: const EdgeInsets.symmetric(vertical: Look.dockGap),
                child: IntrinsicWidth(
                  stepWidth: 56,
                  child: Semantics(
                    role: SemanticsRole.menu,
                    scopesRoute: true,
                    namesRoute: true,
                    explicitChildNodes: true,
                    label: '보기',
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(minWidth: 112, maxWidth: 280),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: entries,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _AboveBarLayout extends SingleChildLayoutDelegate {
  const _AboveBarLayout({required this.anchor, required this.safe});

  final Rect anchor;
  final EdgeInsets safe;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) => BoxConstraints.loose(
    Size(
      math.max(0, constraints.maxWidth - safe.horizontal - Look.pagePad * 2),
      hubMenuMaxHeight(safe: safe, anchor: anchor),
    ),
  );

  @override
  Offset getPositionForChild(Size size, Size childSize) =>
      hubMenuOrigin(screen: size, safe: safe, anchor: anchor, menu: childSize);

  @override
  bool shouldRelayout(_AboveBarLayout old) => anchor != old.anchor || safe != old.safe;
}
