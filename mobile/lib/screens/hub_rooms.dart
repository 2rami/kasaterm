import 'dart:async';

import 'package:flutter/material.dart';

import '../contrast.dart';
import '../glyphs.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../hub_prefs.dart';
import '../look.dart';
import '../mark_motion.dart';
import '../pane_signal.dart';
import '../server.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../student_walk.dart';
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

bool _calls(RoomSeat s) => _rank(s) < 3;

/// 그 방에서 지금 할 말이 있는 칸 — 급한 것부터, 셸보다 에이전트가 먼저(데스크톱 `room_row::lead`).
RoomSeat? leadSeat(List<RoomSeat> seats) {
  RoomSeat? best;
  int at(RoomSeat s) => _rank(s) * 2 + (s.pane.isShell ? 1 : 0);
  for (final s in seats) {
    if (best == null || at(s) < at(best)) best = s;
  }
  return best;
}

/// 상태 낱말과 그 뒤의 글. 쉬거나 일하는 것은 얼굴이 말하므로 낱말이 없다.
(String?, String) seatWords(RoomSeat s) => switch (s.signal) {
  PaneSignal.yours || PaneSignal.trouble || PaneSignal.done => (s.signal!.word, s.pane.mapTitle),
  PaneSignal.compacting => ('압축', s.pane.mapTitle),
  PaneSignal.behind when s.pane.behindNames.isNotEmpty => (null, '${s.pane.behindNames.first} · ${s.pane.mapTitle}'),
  _ => (null, s.pane.mapTitle),
};

/// 고른 방 카드의 바탕과 그 위의 글자색. 바탕은 그 방이 사는 기기의 색이다.
({Color ground, Color ink, Color soft}) roomTone(ColorScheme scheme, Color device) {
  final ground = Color.lerp(scheme.surface, device, 0.5)!;
  final light = contrastOf(luminance(Colors.white), luminance(ground)) >= contrastOf(luminance(Colors.black), luminance(ground));
  final ink = light ? Colors.white : const Color(0xff16181d);
  return (ground: ground, ink: ink, soft: ink.withValues(alpha: 0.8));
}

/// 방 하나 — 얼굴 모둠 · 이름 · 지금 하는 일(design.md 「허브 방 목록」). 고른 방은 기기색 카드이고 그 안에 [body] 를 편다.
class HubRoomRow extends StatelessWidget {
  const HubRoomRow({
    super.key,
    required this.server,
    required this.title,
    required this.seats,
    required this.device,
    required this.onTap,
    this.onMenu,
    this.selected = false,
    this.body,
    this.wrapHead,
  });

  final Server server;

  /// 서버는 「이름 · 경로」 한 줄로 준다.
  final String title;
  final List<RoomSeat> seats;
  final Color device;
  final VoidCallback? onTap;
  final VoidCallback? onMenu;
  final bool selected;

  /// 펴진 방의 배치도나 목록.
  final Widget? body;

  /// 칸이 하나인 방은 줄이 곧 그 칸이라 끌고 놓는 자리가 된다.
  final Widget Function(Widget)? wrapHead;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final tone = roomTone(scheme, device);
    final ink = selected ? tone.ink : scheme.onSurface;
    final soft = selected ? tone.soft : scheme.onSurfaceVariant;
    final lead = leadSeat(seats);
    final calls = seats.where(_calls).length;
    final cut = title.indexOf(' · ');
    final path = cut < 0 ? '' : title.substring(cut + 3);
    final shells = seats.every((s) => s.pane.isShell);
    final (word, text) = lead == null || (shells && path.isNotEmpty) ? (null, path) : seatWords(lead);
    final time = calls > 0 || lead == null || !lead.pane.isBusy ? null : elapsedLabel(lead.pane.busySecs);
    final sub = theme.textTheme.bodySmall?.copyWith(fontSize: Look.sub, color: soft);
    final ground = selected ? tone.ground : scheme.surface;
    final head = Semantics(
      button: true,
      expanded: seats.length > 1 ? body != null : null,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(Look.roomRowRadius),
        // 글자를 크게 쓰면 줄이 함께 자란다.
        child: Container(
          constraints: const BoxConstraints(minHeight: Look.roomRowH),
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Row(
            children: [
              const SizedBox(width: Look.roomRowPad),
              RoomFaces(server: server, seats: seats, plate: selected ? Color.lerp(scheme.surface, device, 0.2)! : scheme.surfaceContainerHighest, ground: ground),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      roomName(title),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.titleMedium?.copyWith(fontWeight: FontWeight.w600, color: ink),
                    ),
                    const SizedBox(height: 3),
                    Row(
                      children: [
                        if (word != null) ...[
                          Text(word, style: sub?.copyWith(
                            fontWeight: FontWeight.w600,
                            color: selected ? ink : enforceContrast(lead!.signal!.tone(scheme), scheme.surface, 4.5),
                          )),
                          const SizedBox(width: 6),
                        ],
                        Expanded(child: Text(text, maxLines: 1, overflow: TextOverflow.ellipsis, style: sub)),
                        if (time != null) ...[
                          const SizedBox(width: 6),
                          Text(time, style: selected ? sub : elapsedStyle(lead!.pane.busySecs!, theme)),
                        ],
                      ],
                    ),
                  ],
                ),
              ),
              if (calls > 0) ...[
                const SizedBox(width: 8),
                _Count(calls, tone: lead!.signal!.tone(scheme)),
              ],
              if (onMenu != null)
                IconButton(
                  tooltip: '방 메뉴',
                  onPressed: onMenu,
                  icon: Icon(Glyphs.more_horiz, size: Look.iconSize, color: selected ? soft : scheme.onSurfaceVariant.withValues(alpha: 0.6)),
                )
              else
                const SizedBox(width: Look.roomRowPad),
            ],
          ),
        ),
      ),
    );
    return Material(
      color: selected ? tone.ground : Colors.transparent,
      borderRadius: BorderRadius.circular(Look.roomRowRadius),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          wrapHead?.call(head) ?? head,
          _Unfold(
            child: body == null
                ? null
                : Padding(
                    padding: const EdgeInsets.fromLTRB(8, 0, 8, 8),
                    // 줄과 칸은 제 판 위에 앉는다 — 고른 방의 색 위에서도 글자색이 그대로 읽힌다.
                    child: Material(
                      color: scheme.surface,
                      borderRadius: BorderRadius.circular(Look.roomRowRadius - 6),
                      clipBehavior: Clip.antiAlias,
                      child: body,
                    ),
                  ),
          ),
        ],
      ),
    );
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

/// 메신저의 모둠 사진 — 한 명은 크게, 여럿은 나눠 앉는다. 모서리 표식은 그 방에서 가장 급한 칸의 상태다.
class RoomFaces extends StatelessWidget {
  const RoomFaces({super.key, required this.server, required this.seats, required this.plate, required this.ground});

  final Server server;
  final List<RoomSeat> seats;
  final Color plate, ground;

  @override
  Widget build(BuildContext context) {
    const size = Look.roomFaces;
    const half = size / 2;
    final spots = switch (seats.length) {
      0 || 1 => const [(2.0, 2.0, size - 4)],
      2 => const [(2.0, 2.0, size * 0.58), (size * 0.42 - 2, size * 0.42 - 2, size * 0.58)],
      3 => const [(half / 2, 1.0, half), (1.0, half - 1, half), (half - 1, half - 1, half)],
      _ => const [(1.0, 1.0, half), (half - 1, 1.0, half), (1.0, half - 1, half), (half - 1, half - 1, half)],
    };
    final signal = leadSeat(seats)?.signal;
    return SizedBox.square(
      dimension: size,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          DecoratedBox(
            decoration: BoxDecoration(color: plate, borderRadius: BorderRadius.circular(size / 3)),
            child: const SizedBox.expand(),
          ),
          for (final (i, (x, y, s)) in spots.take(seats.length).indexed)
            Positioned(
              left: x,
              top: y,
              child: walkingFace(
                StudentFace.of(seats[i].pane, server: server, size: s),
                working: seats[i].pane.isBusy && seats.length < 3,
                server: server,
                pane: seats[i].pane,
                size: s,
              ),
            ),
          if (signal != null)
            Positioned(
              right: -3,
              bottom: -3,
              child: DecoratedBox(
                decoration: BoxDecoration(color: ground, shape: BoxShape.circle),
                child: Padding(padding: const EdgeInsets.all(2), child: _corner(context, signal)),
              ),
            ),
        ],
      ),
    );
  }

  /// 뒤에서 도는 것과 압축은 부르는 표식이 아니라 지도 칸과 같은 그림을 동그라미에 앉힌다.
  Widget _corner(BuildContext context, PaneSignal signal) {
    final motion = switch (signal) {
      PaneSignal.behind => MarkMotion.layers,
      PaneSignal.compacting => MarkMotion.squeeze,
      _ => null,
    };
    if (motion == null) return SignalGlyph(signal, size: 15);
    final scheme = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(color: signal.tone(scheme), shape: BoxShape.circle),
      child: Padding(padding: const EdgeInsets.all(2.5), child: MovingMark(motion, size: 10, color: scheme.onPrimary)),
    );
  }
}

class _Count extends StatelessWidget {
  const _Count(this.count, {required this.tone});

  final int count;
  final Color tone;

  @override
  Widget build(BuildContext context) => Container(
    height: 22,
    constraints: const BoxConstraints(minWidth: 22),
    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
    decoration: BoxDecoration(color: tone, borderRadius: BorderRadius.circular(11)),
    child: Text(
      '$count',
      textAlign: TextAlign.center,
      textScaler: TextScaler.noScaling,
      style: Theme.of(context).textTheme.labelSmall?.copyWith(
        height: 1.4,
        fontWeight: FontWeight.w700,
        color: contrastOf(luminance(Colors.white), luminance(tone)) >= 3 ? Colors.white : const Color(0xff16181d),
      ),
    ),
  );
}

/// 내 차례 — 모든 기기에서 사람을 부르는 칸. 방을 훑지 않아도 방 목록 위에 먼저 선다. 셋까지 세우고 나머지는 활동이 보여 준다.
class HubCalls extends StatelessWidget {
  const HubCalls({super.key, required this.server, required this.rows, required this.deviceName, required this.onOpen, required this.onMore});

  static const most = 3;

  final Server server;

  /// 급한 순서.
  final List<ActivityRow> rows;
  final String Function(HubSection) deviceName;
  final void Function(Pane) onOpen;
  final VoidCallback onMore;

  @override
  Widget build(BuildContext context) {
    if (rows.isEmpty) return const SizedBox.shrink();
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    Color tone(ActivityRow r) => switch (r.state) {
      ActivityState.waiting => StatusStyle.attention,
      ActivityState.stalled => scheme.error,
      _ when r.blocked => StatusStyle.attention,
      _ => scheme.primary,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        HubHead(
          '내 차례 ${rows.length}',
          color: enforceContrast(tone(rows.first), scheme.surface, 4.5),
          trailing: [
            if (rows.length > most)
              TextButton(
                key: const Key('hub-calls-more'),
                style: TextButton.styleFrom(padding: const EdgeInsets.symmetric(horizontal: 8), textStyle: theme.textTheme.bodySmall?.copyWith(fontSize: Look.sub, fontWeight: FontWeight.w600)),
                onPressed: onMore,
                child: const Text('모두 보기'),
              ),
          ],
        ),
        for (final r in rows.take(most))
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: Material(
              color: Color.alphaBlend(tone(r).withValues(alpha: 0.2), scheme.surface),
              borderRadius: BorderRadius.circular(Look.roomRowRadius),
              clipBehavior: Clip.antiAlias,
              child: InkWell(
                key: ValueKey('call-${r.pane.viewKey}'),
                onTap: () => onOpen(r.pane),
                child: Container(
                  constraints: const BoxConstraints(minHeight: Look.callRowH),
                  padding: const EdgeInsets.symmetric(vertical: 6),
                  child: Row(
                    children: [
                      const SizedBox(width: Look.roomRowPad),
                      StudentFace.of(r.pane, server: server, size: 38),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(r.pane.rowTitle, maxLines: 1, overflow: TextOverflow.ellipsis, style: theme.textTheme.titleSmall),
                            const SizedBox(height: 3),
                            Text.rich(
                              TextSpan(children: [
                                TextSpan(
                                  text: switch (r.state) {
                                    ActivityState.waiting => r.pane.statusWord,
                                    ActivityState.unseen when r.blocked => '막힘',
                                    _ => r.state.label,
                                  },
                                  style: TextStyle(fontWeight: FontWeight.w600, color: enforceContrast(tone(r), scheme.surface, 4.5)),
                                ),
                                TextSpan(text: '  ${[?r.room, deviceName(r.section)].where((s) => s.isNotEmpty).join(' · ')}'),
                              ]),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.bodySmall?.copyWith(fontSize: Look.sub, color: scheme.onSurfaceVariant),
                            ),
                          ],
                        ),
                      ),
                      if (elapsedLabel(r.secs) case final time?) Text(time, style: elapsedStyle(r.secs!, theme)),
                      const SizedBox(width: Look.cardPad),
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}

/// 묶음 제목 한 줄. 오른쪽에 그 묶음의 조작을 둔다.
class HubHead extends StatelessWidget {
  const HubHead(this.text, {super.key, this.color, this.trailing = const []});

  final String text;
  final Color? color;
  final List<Widget> trailing;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return ConstrainedBox(
      constraints: BoxConstraints(minHeight: trailing.isEmpty ? 34 : 40),
      child: Row(
        children: [
          const SizedBox(width: 4),
          Expanded(
            child: Text(
              text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                fontSize: Look.sub,
                fontWeight: FontWeight.w600,
                color: color ?? theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          ...trailing,
        ],
      ),
    );
  }
}

/// 「목록 | 배치도」 — 둘 중 하나를 고르는 스위치(데스크톱 기기 이름 줄과 같다).
class HubShapeSwitch extends StatelessWidget {
  const HubShapeSwitch({super.key, required this.shape, required this.onShape});

  final HubShape shape;
  final ValueChanged<HubShape> onShape;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Container(
      height: 32,
      decoration: BoxDecoration(color: scheme.onSurface.withValues(alpha: 0.08), borderRadius: BorderRadius.circular(16)),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final (value, icon, name) in [
            (HubShape.list, Glyphs.view_list_outlined, '목록'),
            (HubShape.map, Glyphs.grid_view_outlined, '배치도'),
          ])
            Semantics(
              button: true,
              selected: shape == value,
              label: name,
              excludeSemantics: true,
              child: Tooltip(
                message: name,
                child: GestureDetector(
                  key: Key('hub-shape-${value.name}'),
                  behavior: HitTestBehavior.opaque,
                  onTap: () => onShape(value),
                  child: AnimatedContainer(
                    duration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 160),
                    width: 38,
                    margin: const EdgeInsets.all(3),
                    decoration: BoxDecoration(
                      color: shape == value ? scheme.onSurface.withValues(alpha: 0.2) : Colors.transparent,
                      borderRadius: BorderRadius.circular(13),
                    ),
                    child: Icon(icon, size: 16, color: shape == value ? scheme.onSurface : scheme.onSurfaceVariant),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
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
