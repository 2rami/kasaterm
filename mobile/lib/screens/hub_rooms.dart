import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../cell_tabs.dart';
import '../glyphs.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../look.dart';
import '../number_keys.dart';
import '../mark_motion.dart';
import '../pane_signal.dart';
import '../server.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../student_walk.dart';
import '../weather/card.dart';
import '../weather/model.dart';
import 'hub_drag.dart';

/// 방의 한 칸과 그 상태.
typedef RoomSeat = ({Pane pane, PaneSignal? signal});

int _rank(RoomSeat s) => switch (s.signal) {
  PaneSignal.yours => 0,
  PaneSignal.trouble => 1,
  PaneSignal.done => 2,
  _ when s.pane.isBusy => 3,
  null => 5,
  _ => 4,
};

/// 그 방에서 지금 할 말이 있는 칸 — 급한 것부터, 셸보다 에이전트가 먼저(데스크톱 `room_row::lead`). 다 쉬면 없다.
RoomSeat? leadSeat(List<RoomSeat> seats) {
  RoomSeat? best;
  int at(RoomSeat s) => _rank(s) * 2 + (s.pane.isShell ? 1 : 0);
  for (final s in seats) {
    if (_rank(s) < 5 && (best == null || at(s) < at(best))) best = s;
  }
  return best;
}

/// 배치도 높이 — 위아래로 쌓인 줄 수를 따른다. 칸이 하나면 한 줄 글이라 낮고, 탭이 여럿인 칸이 있으면 줄마다 탭 줄만큼 크다
/// (데스크톱 `SidebarMetrics::body_h`).
double roomMapHeight(List<PaneRect> rects) {
  final bar = rects.any((r) => r.tabs.length > 1) ? CellTabs.height : 0.0;
  if (rects.length < 2) return Look.cellH + bar;
  return (Look.cellStackH + bar) * {for (final r in rects) r.y.round()}.length;
}

/// 방 하나 — 작은 이름 줄과, 실제로 나뉜 모양 그대로의 칸들(design.md 「허브 방 목록」). 데스크톱 `room_row.rs` 와 같은 짜임이다.
class HubRoomBlock extends StatelessWidget {
  const HubRoomBlock({
    super.key,
    required this.server,
    required this.room,
    this.onHead,
    required this.onOpen,
    this.online = true,
    this.folds = false,
    this.open = true,
    this.list = false,
    this.current,
    this.number,
    this.wrapPane,
    this.onMenu,
    this.onSubagents,
  });

  final Server server;
  final HubRoom room;
  final bool online;

  /// 접고 펴는 방인가와 지금 펴져 있나.
  final bool folds, open;

  /// 나뉜 모양 대신 칸과 탭을 한 줄씩 세운다.
  final bool list;

  /// 보고 있거나 마지막으로 본 칸(`Pane.viewKey`).
  final String? current;

  /// 이 방으로 오는 ⌘숫자. 키보드가 붙어 있을 때만 적는다.
  final int? number;

  /// 이름 줄을 눌렀을 때. 없으면 이름만 선다.
  final VoidCallback? onHead;
  final VoidCallback? onMenu;
  final void Function(Pane) onOpen;
  final Widget Function(Pane, Widget)? wrapPane;
  final void Function(Pane)? onSubagents;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    // 보는 방의 이름만 밝다(데스크톱 `room_row::paint`).
    final watched = room.panes.any((p) => p.viewKey == current);
    final lead = folds && !open
        ? leadSeat([
            for (final p in room.panes)
              (pane: p, signal: online ? paneSignalOf(p, unseen: UnseenDone.of(context, p)) : null),
          ])
        : null;
    final head = Semantics(
      button: onHead != null,
      expanded: folds ? open : null,
      hint: folds || onHead == null ? null : '방 메뉴',
      child: InkWell(
        onTap: onHead,
        onLongPress: onMenu,
        borderRadius: Look.smallCorners,
        child: Container(
          constraints: const BoxConstraints(minHeight: Look.roomHeadH),
          padding: const EdgeInsets.fromLTRB(4, 8, 4, 5),
          alignment: Alignment.bottomLeft,
          child: Row(
            children: [
              if (folds) ...[
                AnimatedRotation(
                  turns: open ? 0 : -0.25,
                  duration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 160),
                  child: Icon(Glyphs.expand_more, size: 15, color: scheme.onSurfaceVariant),
                ),
                const SizedBox(width: 4),
              ],
              Expanded(
                child: Text(
                  roomName(room.title),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelMedium?.copyWith(
                    fontWeight: FontWeight.w700,
                    color: watched ? scheme.onSurface : scheme.onSurfaceVariant,
                  ),
                ),
              ),
              if (lead != null) ...[
                const SizedBox(width: 8),
                if (CellMark.of(lead.pane, lead.signal) case final mark?)
                  ConstrainedBox(constraints: const BoxConstraints(maxWidth: 150), child: mark),
              ],
              if (number case final number?)
                ValueListenableBuilder(
                  valueListenable: KeyboardAttached.instance,
                  builder: (context, attached, _) => attached
                      ? Padding(
                          padding: const EdgeInsets.only(left: 8),
                          child: Text(
                            '⌘$number',
                            style: theme.textTheme.labelSmall?.copyWith(color: scheme.onSurfaceVariant.withValues(alpha: 0.6)),
                          ),
                        )
                      : const SizedBox.shrink(),
                ),
            ],
          ),
        ),
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        head,
        _Unfold(child: open ? _cells(context) : null),
      ],
    );
  }

  Widget _cells(BuildContext context) {
    // 글자를 크게 쓰면 칸이 함께 자란다.
    final grow = (MediaQuery.textScalerOf(context).scale(10) / 10).clamp(1.0, 2.0);
    HubCell cell(Pane? pane, {List<Pane?> tabs = const [], int? active, IconData? badge}) => HubCell(
      server: server,
      pane: pane,
      tabs: tabs,
      tabActive: active,
      online: online,
      badge: badge,
      current: current,
      onOpen: onOpen,
      wrapPane: wrapPane,
    );
    Widget line(Pane p, {IconData? badge}) => Padding(
      padding: const EdgeInsets.only(top: Look.cellGap),
      child: SizedBox(height: Look.cellH * grow, child: cell(p, badge: badge)),
    );
    if (list) {
      final placed = [
        for (final r in room.rects) ...(r.tabs.length > 1 ? r.tabs : [r.surface]).map(room.paneOf).nonNulls,
      ];
      final rest = room.panes.where((p) => !placed.contains(p));
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final p in [...placed, ...rest]) ...[
            Padding(
              padding: const EdgeInsets.only(top: Look.cellGap),
              child: SizedBox(
                height: Look.cellRowH * grow,
                child: HubCell(
                  key: ValueKey('row-${p.viewKey}'),
                  server: server,
                  pane: p,
                  online: online,
                  row: true,
                  badge: p.undocked ? Glyphs.open_in_new : null,
                  current: current,
                  onOpen: onOpen,
                  wrapPane: wrapPane,
                ),
              ),
            ),
            if (p.hasRunningSubagents)
              _Subagents(key: ValueKey('subagents-${p.viewKey}'), pane: p, onTap: () => onSubagents?.call(p)),
          ],
        ],
      );
    }
    final loose = room.rects.isEmpty ? room.panes.where((p) => !p.undocked).toList() : room.unplaced;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (room.rects.isNotEmpty)
          SizedBox(
            height: roomMapHeight(room.rects) * grow,
            child: LayoutBuilder(
              builder: (context, box) => Stack(
                children: [
                  for (final r in room.rects)
                    Positioned(
                      left: r.x / 100 * box.maxWidth + (r.x > 0.5 ? Look.cellGap / 2 : 0.0),
                      top: r.y / 100 * box.maxHeight + (r.y > 0.5 ? Look.cellGap / 2 : 0),
                      width: _span(r.x, r.w, box.maxWidth),
                      height: _span(r.y, r.h, box.maxHeight),
                      child: cell(room.paneOf(r.surface), tabs: [for (final t in r.tabs) room.paneOf(t)], active: r.tabActive),
                    ),
                ],
              ),
            ),
          ),
        for (final p in loose) line(p),
        // 별도 OS 창으로 뗀 칸은 배치에 자리가 없다.
        for (final p in room.undocked) line(p, badge: Glyphs.open_in_new),
        for (final p in room.panes.where((p) => p.hasRunningSubagents))
          _Subagents(key: ValueKey('subagents-${p.viewKey}'), pane: p, onTap: () => onSubagents?.call(p)),
      ],
    );
  }

  static double _span(num at, num long, double room) => math.max(
    0.0,
    long / 100 * room - (at > 0.5 ? Look.cellGap / 2 : 0) - (at + long < 99.5 ? Look.cellGap / 2 : 0),
  );
}

/// 하위 작업이 도는 칸의 한 줄 — 누르면 그 목록이 열린다.
class _Subagents extends StatelessWidget {
  const _Subagents({super.key, required this.pane, required this.onTap});

  final Pane pane;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Semantics(
      button: true,
      child: InkWell(
        onTap: onTap,
        borderRadius: Look.smallCorners,
        child: Container(
          constraints: const BoxConstraints(minHeight: Look.roomHeadH),
          padding: const EdgeInsets.fromLTRB(10, 4, 4, 4),
          child: Row(
            children: [
              MovingMark(MarkMotion.layers, size: 13, color: scheme.onSurfaceVariant),
              const SizedBox(width: 7),
              Expanded(
                child: Text(
                  ['하위 작업 ${pane.subagents.length}', ...pane.subagents.take(2)].join(' · '),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelSmall?.copyWith(color: scheme.onSurfaceVariant),
                ),
              ),
              Icon(Glyphs.chevron_right_rounded, size: 15, color: scheme.onSurfaceVariant.withValues(alpha: 0.6)),
            ],
          ),
        ),
      ),
    );
  }
}

/// 칸 하나 — 얼굴, 하는 일, 상태 그림과 낱말이 한 번씩만 선다. 조용한 칸에는 판이 없다. 판은 보는 칸과 사람을 부르는 칸에만 서고
/// 부르는 판은 그 색으로 숨쉰다(데스크톱 `room_row::cell`).
///
/// 탭이 여럿인 칸은 좌우로 넘겨 본다 — 탭마다 작은 얼굴을 줄 세우면 손가락으로 못 집는다. 한 번에 한 학생, 밑의 점이 몇째인지 말한다.
class HubCell extends StatefulWidget {
  const HubCell({
    super.key,
    required this.server,
    required this.pane,
    required this.onOpen,
    this.tabs = const [],
    this.tabActive,
    this.online = true,
    this.badge,
    this.row = false,
    this.current,
    this.wrapPane,
  });

  final Server server;
  final Pane? pane;

  /// 이 자리의 탭들(순서대로). 빈 목록이면 탭이 하나다.
  final List<Pane?> tabs;
  final int? tabActive;
  final bool online;

  /// 목록 보기의 한 줄 — 이름 밑에 누가 무엇을 하는지까지 적는다.
  final bool row;

  /// 배치 밖에 있는 까닭을 말하는 작은 그림.
  final IconData? badge;
  final String? current;
  final void Function(Pane) onOpen;
  final Widget Function(Pane, Widget)? wrapPane;

  @override
  State<HubCell> createState() => _HubCellState();
}

class _HubCellState extends State<HubCell> {
  /// 손으로 넘긴 장. 없으면 [_first] 가 선다.
  int? _turned;

  int get _page => _turned ?? _first(widget);

  /// 넘기지 않았을 때 서는 장 — 앞 탭이 조용한데 뒤 탭이 부르면 그 탭이다. 앞 탭의 얼굴이 뒤 탭의 말을 대신하면 누가 부르는지 틀린다.
  static int _first(HubCell cell) {
    final a = cell.tabActive;
    final front = a != null && a >= 0 && a < cell.tabs.length ? a : 0;
    bool calls(Pane? p) => p != null && const {PaneSignal.yours, PaneSignal.trouble}.contains(paneSignalOf(p));
    if (cell.tabs.isEmpty || calls(cell.tabs[front])) return front;
    final caller = cell.tabs.indexWhere(calls);
    return caller < 0 ? front : caller;
  }

  @override
  void didUpdateWidget(HubCell old) {
    super.didUpdateWidget(old);
    // 데스크톱에서 앞 탭이 바뀌면 따라간다 — 손으로 넘겨 둔 자리는 그때만 밀린다.
    if (_first(old) != _first(widget) || old.tabs.length != widget.tabs.length) _turned = null;
  }

  void _flip(int dir) {
    final n = widget.tabs.length;
    if (n > 1) setState(() => _turned = (_page + dir + n) % n);
  }

  @override
  Widget build(BuildContext context) {
    final tabs = widget.tabs;
    final tabbed = tabs.length > 1;
    // 넘겨서 보고 있는 탭이 이 칸의 얼굴이다 — 자리 칸은 대개 첫 탭이라 그대로 두면 뒤에 숨은 학생이 안 나온다.
    final p = (tabbed && _page < tabs.length ? tabs[_page] : null) ?? widget.pane;
    final scheme = Theme.of(context).colorScheme;
    // 뒤에서 도는 중은 이 학생의 백그라운드 일이거나, 같은 칸 뒤 탭의 학생이 일하는 중이다(데스크톱 `bg_tab_busy`).
    final behindTab = p != null && tabs.any((t) => t != null && t.id != p.id && t.isBusy);
    final signal = p == null || !widget.online
        ? null
        : paneSignalOf(p, unseen: UnseenDone.of(context, p), behindTab: behindTab);
    // 점선은 못 본 끝남에 가려지지 않는다 — 말은 「완료」인데 뒤에서 아직 도는 칸이 쉬는 칸처럼 보인다.
    final alsoBehind = signal == PaneSignal.done && (p!.bgActive || behindTab);
    final corners = BorderRadius.circular(Look.cellRadius);
    final body = Material(
      color: Colors.transparent,
      child: InkWell(
        borderRadius: corners,
        onTap: p == null ? null : () => widget.onOpen(p),
        child: LayoutBuilder(
          builder: (context, box) {
            final bar = tabbed && CellTabs.fits(box.biggest);
            return Stack(
              children: [
                Positioned.fill(
                  top: bar ? CellTabs.height : 0,
                  // 넘길 때 새 학생이 아래에서 올라온다.
                  child: AnimatedSwitcher(
                    duration: const Duration(milliseconds: 260),
                    switchInCurve: Curves.easeOutCubic,
                    switchOutCurve: Curves.easeIn,
                    transitionBuilder: (child, anim) => FadeTransition(
                      opacity: anim,
                      child: SlideTransition(
                        position: Tween(begin: const Offset(0, 0.35), end: Offset.zero).animate(anim),
                        child: child,
                      ),
                    ),
                    layoutBuilder: (current, previous) => Stack(fit: StackFit.expand, children: [...previous, ?current]),
                    child: KeyedSubtree(key: ValueKey('face-${p?.id ?? 'shell'}'), child: _content(context, p, signal)),
                  ),
                ),
                if (bar)
                  Positioned(
                    left: 0,
                    right: 0,
                    top: 0,
                    height: CellTabs.height + 4,
                    child: CellTabs(
                      server: widget.server,
                      tabs: tabs,
                      at: _page,
                      dotOf: (tab) => _dotOf(tab, scheme),
                      onShow: (i) => setState(() => _turned = i),
                    ),
                  )
                else if (tabbed)
                  Positioned(left: 0, right: 0, bottom: 3, child: _dots(scheme, tabs)),
              ],
            );
          },
        ),
      ),
    );
    final here = p != null && widget.current == p.viewKey;
    // 뒤에서 도는 칸은 점선이 테두리다. 겹쳐 그으면 점선 틈이 메워진다.
    final dashed = signal == PaneSignal.behind || alsoBehind;
    Widget frame(PaneSignal? signal, Widget child) => SignalFrame(
      signal: signal,
      plate: true,
      radius: here ? Look.cellRadius - 3 : Look.cellRadius,
      inset: here ? const EdgeInsets.all(3) : EdgeInsets.zero,
      percent: p?.compactPct,
      child: child,
    );
    final cell = DecoratedBox(
      decoration: here ? BoxDecoration(color: _seatGround(Theme.of(context)), borderRadius: corners) : const BoxDecoration(),
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          borderRadius: corners,
          border: here
              ? Border.all(color: studentAccent(context, p, null), width: 2)
              : dashed
              ? null
              : Border.all(color: scheme.onSurface.withValues(alpha: Look.cellEdge)),
        ),
        child: frame(
          signal,
          p == null || !widget.online
              ? body
              : WorkWeather(
                  key: ValueKey(p.viewKey),
                  id: p.viewKey,
                  phase: signal == PaneSignal.behind ? IndicatorPhase.background : paneIndicatorPhase(p),
                  doneUntilMs: p.doneUntilMs,
                  machine: p.machine,
                  radius: corners,
                  child: alsoBehind ? frame(PaneSignal.behind, body) : body,
                ),
        ),
      ),
    );
    final wrapped = p == null ? cell : widget.wrapPane?.call(p, cell) ?? cell;
    if (!tabbed) return wrapped;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onHorizontalDragEnd: (d) {
        final v = d.primaryVelocity ?? 0;
        if (v.abs() >= 120) _flip(v < 0 ? 1 : -1);
      },
      child: wrapped,
    );
  }

  /// 보는 칸의 판 — 데스크톱 `theme::seat_ground(0.12)`. 밝은 테마는 흰 쪽으로 떠오른다.
  static Color _seatGround(ThemeData theme) {
    final base = theme.scaffoldBackgroundColor;
    return theme.brightness == Brightness.light ? Color.lerp(base, Colors.white, 0.9)! : Color.lerp(base, theme.colorScheme.onSurface, 0.12)!;
  }

  Widget _content(BuildContext context, Pane? p, PaneSignal? signal) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final still = ClipOval(
      child: SizedBox.square(
        dimension: Look.cellFace,
        child: p == null
            ? Icon(Glyphs.terminal, size: 15, color: scheme.onSurfaceVariant)
            : ColoredBox(
                color: scheme.onSurface.withValues(alpha: 0.08),
                child: StudentFace.of(p, server: widget.server, size: Look.cellFace),
              ),
      ),
    );
    if (p == null) return Center(child: still);
    // 전신 그림이라 얼굴 자리 그대로면 얼굴보다 작아 보인다. 넘치게 키우되 글의 자리는 밀지 않는다.
    final face = p.isBusy && signal == null
        ? SizedBox.square(
            dimension: Look.cellFace,
            child: OverflowBox(
              maxWidth: Look.cellFace + 10,
              maxHeight: Look.cellFace + 10,
              child: walkingFace(still, working: true, server: widget.server, pane: p, size: Look.cellFace + 10),
            ),
          )
        : still;
    final mark = CellMark.of(p, signal);
    final awake = p.isBusy || (signal != null && signal != PaneSignal.behind);
    Widget title(int lines) => Row(
      children: [
        Flexible(
          child: Text(
            p.mapTitle,
            maxLines: lines,
            overflow: TextOverflow.ellipsis,
            style: theme.textTheme.bodySmall?.copyWith(
              fontSize: Look.cellText,
              height: 1.2,
              color: awake ? scheme.onSurface : scheme.onSurfaceVariant,
            ),
          ),
        ),
        if ((p.mirrorOf ?? '').isNotEmpty) ...[const SizedBox(width: 6), MirrorTag(p.mirrorOf!)],
        if (widget.badge case final badge?) ...[
          const SizedBox(width: 5),
          Icon(badge, size: 11, color: scheme.onSurfaceVariant),
        ],
      ],
    );
    final ask = signal == PaneSignal.yours ? p.ask : null;
    Widget askLine() => Text(
      ask!,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: theme.textTheme.labelSmall?.copyWith(
        fontSize: Look.cellText - 1,
        color: scheme.onSurface.withValues(alpha: 0.86),
        fontWeight: FontWeight.w400,
      ),
    );
    if (widget.row) {
      final who = p.isShell ? p.subtitle : p.displayName;
      final under = [if (who != p.mapTitle) who, if (p.isBusy) ?p.busyDetail].where((s) => s.isNotEmpty).join(' · ');
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: 11),
        child: Row(
          children: [
            face,
            const SizedBox(width: 11),
            Expanded(
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  title(1),
                  if (ask != null) ...[const SizedBox(height: 2), askLine()]
                  else if (under.isNotEmpty) ...[
                    const SizedBox(height: 2),
                    Text(
                      under,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.labelSmall?.copyWith(color: scheme.onSurfaceVariant, fontWeight: FontWeight.w400),
                    ),
                  ],
                ],
              ),
            ),
            if (mark != null) ...[
              const SizedBox(width: 8),
              ConstrainedBox(constraints: const BoxConstraints(maxWidth: 130), child: mark),
            ],
          ],
        ),
      );
    }
    return LayoutBuilder(
      builder: (context, box) {
        final wide = box.maxWidth;
        // 「계정 …」처럼 잘린 글은 아무것도 못 가른다 — 좁은 칸은 얼굴과 그림만 둔다.
        if (wide < 92) {
          return Center(
            child: wide >= 54 && mark != null
                ? Row(mainAxisSize: MainAxisSize.min, children: [face, const SizedBox(width: 5), mark.iconOnly()])
                : FittedBox(fit: BoxFit.scaleDown, child: face),
          );
        }
        if (wide >= 236) {
          return Padding(
            padding: const EdgeInsets.symmetric(horizontal: 9),
            child: Row(
              children: [
                face,
                const SizedBox(width: 9),
                Expanded(
                  child: ask == null
                      ? title(1)
                      : Column(
                          mainAxisAlignment: MainAxisAlignment.center,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [title(1), const SizedBox(height: 1), askLine()],
                        ),
                ),
                if (mark != null) ...[
                  const SizedBox(width: 8),
                  ConstrainedBox(constraints: BoxConstraints(maxWidth: wide * 0.42), child: mark),
                ],
              ],
            ),
          );
        }
        return Padding(
          padding: const EdgeInsets.fromLTRB(9, 0, 6, 0),
          child: Row(
            children: [
              face,
              const SizedBox(width: 8),
              Expanded(
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    // 나란한 칸은 좁아 한 줄이면 몇 글자 만에 잘린다 — 자리가 있으면 두 줄로 편다.
                    title(ask == null && box.maxHeight >= Look.cellStackH - 2 * Look.cellGap ? 2 : 1),
                    if (ask != null && box.maxHeight >= Look.cellStackH - 2 * Look.cellGap) askLine(),
                    if (mark != null) ...[const SizedBox(height: 2.5), mark],
                  ],
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  /// 탭 줄이 못 서는 칸의 점 — 몇 장 가운데 몇째인지. 부르거나 끝난 탭의 점은 그 색이다.
  Widget _dots(ColorScheme scheme, List<Pane?> tabs) => FittedBox(
    fit: BoxFit.scaleDown,
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, tab) in tabs.indexed)
          Container(
            width: i == _page ? 8 : 4,
            height: 4,
            margin: const EdgeInsets.symmetric(horizontal: 1.75),
            decoration: BoxDecoration(
              color: _toneOf(tab, scheme) ?? scheme.onSurface.withValues(alpha: i == _page ? 0.88 : 0.4),
              borderRadius: BorderRadius.circular(2),
            ),
          ),
      ],
    ),
  );

  PaneSignal? _signalOf(Pane? tab) => tab == null || !widget.online ? null : paneSignalOf(tab, unseen: UnseenDone.of(context, tab));

  Color? _toneOf(Pane? tab, ColorScheme scheme) {
    final signal = _signalOf(tab);
    return const {PaneSignal.yours, PaneSignal.trouble, PaneSignal.done}.contains(signal) ? signal!.tone(scheme) : null;
  }

  /// 쉬는 탭은 점이 없다.
  TabDot? _dotOf(Pane? tab, ColorScheme scheme) {
    final signal = _signalOf(tab);
    if (signal != null) return (color: signal.tone(scheme), hollow: signal == PaneSignal.behind);
    return tab != null && widget.online && tab.isBusy ? (color: StatusStyle.successText(scheme), hollow: false) : null;
  }
}

/// 몸통이 생기면 펴지고 없어지면 접힌다. 접히는 동안은 마지막 몸통이 눌리지 않게 남는다.
class _Unfold extends StatefulWidget {
  const _Unfold({required this.child});

  final Widget? child;

  @override
  State<_Unfold> createState() => _UnfoldState();
}

class _UnfoldState extends State<_Unfold> with SingleTickerProviderStateMixin {
  late final AnimationController _open;
  late Widget? _last = widget.child;

  // 펴진 적 없는 방은 그리는 동안 이것을 안 쓴다 — 늦게 만들면 치울 때 처음 만들어진다.
  @override
  void initState() {
    super.initState();
    _open = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 220),
      value: widget.child == null ? 0 : 1,
    )..addStatusListener((status) {
      if (status == AnimationStatus.dismissed) setState(() => _last = null);
    });
  }

  @override
  void didUpdateWidget(_Unfold old) {
    super.didUpdateWidget(old);
    final child = widget.child;
    if (child != null) _last = child;
    if ((child == null) == (old.child == null)) return;
    if (Look.still(context)) {
      _open.value = child == null ? 0 : 1;
      _last = child;
    } else {
      child == null ? _open.reverse() : _open.forward();
    }
  }

  @override
  void dispose() {
    _open.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _last == null
      ? const SizedBox.shrink()
      : IgnorePointer(
          ignoring: widget.child == null,
          child: SizeTransition(
            sizeFactor: CurvedAnimation(parent: _open, curve: Curves.easeOutCubic),
            axisAlignment: -1,
            child: _last,
          ),
        );
}

/// 칸을 끌어 접힌 방 위에 머물면 그 방을 편다 — 펴진 칸 옆에 놓을 수 있게.
class HubRoomSpring extends StatefulWidget {
  const HubRoomSpring({super.key, required this.onSpring, required this.child});

  final VoidCallback onSpring;
  final Widget child;

  @override
  State<HubRoomSpring> createState() => _HubRoomSpringState();
}

class _HubRoomSpringState extends State<HubRoomSpring> {
  Timer? _rest;

  @override
  void dispose() {
    _rest?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => DragTarget<HubDragData>(
    onWillAcceptWithDetails: (_) {
      _rest ??= Timer(const Duration(milliseconds: 500), widget.onSpring);
      return false;
    },
    onLeave: (_) {
      _rest?.cancel();
      _rest = null;
    },
    builder: (_, _, _) => widget.child,
  );
}
