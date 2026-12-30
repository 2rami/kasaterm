import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../contrast.dart';
import '../glyphs.dart';
import '../hub_activity.dart';
import '../hub_menu.dart';
import '../hub_model.dart';
import '../look.dart';
import '../plate.dart';
import '../machine_look.dart';
import '../pane_signal.dart';
import '../status_style.dart';
import 'hub_devices.dart';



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

/// 기기 탭에 놓을 기기 — 같은 기기는 하나로 합치고, 이름이 겹치면 구분 글자를 단다([deviceChoices]).
List<({String key, String label})> hubDevices(HubModel model) {
  final looks = machineLooks.value;
  return deviceChoices([
    for (final s in model.orderedSections)
      if (s.machine case final label?)
        (key: label, name: machineName(label, route: s.route), label: label, id: looks.idOf(label, route: s.route))
      else
        (key: '', name: machineName(model.rootName ?? '이 기계', local: true), label: model.rootName ?? '이 기계', id: looks.rootId),
  ]);
}

/// 기기 줄과 이름 뒤 목록이 그릴 것 — 색·그림·방 수와, 그 기기에서 부르는 가장 급한 상태.
List<HubDevice> hubDeviceTabs(HubModel model, {bool offline = false}) {
  final unseen = unseenDone(model.sections, model.notes);
  PaneSignal? call(HubSection s) => !s.online || offline
      ? null
      : mostUrgent([
          for (final p in [...s.rooms.expand((r) => r.panes), ...s.webShells])
            if (!model.view.hidden.contains(p.viewKey)) paneSignalOf(p, unseen: unseen.contains(p.viewKey)),
        ]);
  return [
    for (final d in hubDevices(model))
      if (model.orderedSections.where((s) => (s.machine ?? '') == d.key).firstOrNull case final s?)
        (
          key: d.key,
          name: d.label,
          icon: machineIcon(s.machine ?? model.rootName ?? ''),
          color: machineColor(s.machine ?? model.rootName ?? '', local: s.machine == null),
          online: s.online && !offline,
          rooms: s.rooms.length,
          call: call(s),
        ),
  ];
}

/// 목록 아래 끝의 여백 — 칸을 고르거나 끄는 동안은 아래에 뜨는 동작 판만큼.
double hubListBottom({required bool actionDock}) => Look.groupGap + (actionDock ? 160 : 0);

/// 이름 줄 메뉴 하나. 끊긴 허브의 설정 자리에는 계정이 선다([account]). 칸 보기 단추는 누르면 바뀔 모양을 보인다([list] 는 지금 목록인가).
typedef HubMenuAction = ({HubMenuItem item, VoidCallback? run, int count, bool dot, bool account, bool list});

/// 방 화면 맨 위의 한 줄 — 왼쪽에 펴 둔 기기의 이름, 오른쪽에 메뉴(design.md 「허브 이름 줄」). 데스크톱 사이드바의 이름 줄과 같은 차례다.
class HubTopBar extends StatelessWidget implements PreferredSizeWidget {
  const HubTopBar({super.key, required this.name, required this.menu, this.devices = const [], this.shown = '', this.onDevices, this.trailing});

  final String name;

  /// 기기가 둘 이상일 때만 고를 것이 있다.
  final List<HubDevice> devices;
  final String shown;
  final List<HubMenuAction> menu;

  /// 이름을 눌러 기기 목록을 연다. 기기 줄이 따로 서 있으면 없다.
  final void Function(Rect anchor)? onDevices;

  /// 이름 줄 끝의 표시(링크로 연 허브의 「보기만」).
  final Widget? trailing;

  @override
  Size get preferredSize => const Size.fromHeight(Look.hubBarH);

  @override
  Widget build(BuildContext context) => SafeArea(
    bottom: false,
    child: SizedBox(
      height: Look.hubBarH,
      child: LayoutBuilder(
        builder: (context, box) {
          // 모자라면 뒤의 메뉴부터 뺀다 — 앞에 둔 것이 더 자주 쓰는 것이다.
          final room = math.max(0, (box.maxWidth - Look.pagePad - 8 - Look.hubNameMin) ~/ Look.hubMenuW);
          return Padding(
            padding: const EdgeInsets.only(left: Look.pagePad - 4, right: 8),
            child: Row(
              children: [
                Expanded(child: Align(alignment: Alignment.centerLeft, child: _title(context))),
                for (final m in menu.take(room)) _MenuButton(m),
                ?trailing,
              ],
            ),
          );
        },
      ),
    ),
  );

  Widget _title(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final open = onDevices != null && devices.length > 1 ? onDevices : null;
    final calls = open == null ? const <PaneSignal>[] : [for (final d in devices) if (d.key != shown) ?d.call];
    final tone = mostUrgent(calls)?.tone(scheme);
    return Semantics(
      button: open != null,
      header: true,
      child: InkWell(
        key: const Key('hub-device-name'),
        borderRadius: Look.corners,
        onTap: open == null ? null : () {
          final box = context.findRenderObject()! as RenderBox;
          open(box.localToGlobal(Offset.zero) & box.size);
        },
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 8),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: Text(
                  deviceShortName(name),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3),
                  style: theme.textTheme.titleLarge?.copyWith(fontSize: 23, fontWeight: FontWeight.w600, height: 1.2),
                ),
              ),
              if (open != null) ...[
                const SizedBox(width: 3),
                Icon(Glyphs.expand_more, size: 17, color: scheme.onSurfaceVariant),
              ],
              if (tone != null) ...[
                const SizedBox(width: 5),
                Container(
                  key: const Key('hub-device-calls'),
                  padding: const EdgeInsets.symmetric(horizontal: 6.5, vertical: 1.5),
                  decoration: BoxDecoration(color: tone, borderRadius: BorderRadius.circular(9)),
                  child: Text(
                    '${calls.length}',
                    textScaler: TextScaler.noScaling,
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontSize: 11.5,
                      color: contrastOf(luminance(Colors.white), luminance(tone)) >= 4.5 ? Colors.white : const Color(0xff241300),
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _MenuButton extends StatelessWidget {
  const _MenuButton(this.menu);

  final HubMenuAction menu;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final busy = menu.item == HubMenuItem.newRoom && menu.run == null;
    final (glyph, label) = switch (menu.item) {
      _ when menu.account => (Glyphs.manage_accounts_outlined, '계정'),
      HubMenuItem.shape => menu.list ? (Glyphs.grid_view_outlined, '배치도로 보기') : (Glyphs.view_list_outlined, '목록으로 보기'),
      final item => (item.icon, item.label),
    };
    final icon = Icon(glyph, size: 21.5);
    return SizedBox(
      width: Look.hubMenuW,
      height: Look.tap,
      child: IconButton(
        key: Key(menu.account ? 'hub-account' : 'hub-menu-${menu.item.name}'),
        tooltip: busy
            ? '새 방을 만드는 중'
            : menu.count > 0
            ? '$label · 새 쪽지 ${menu.count}'
            : label,
        padding: EdgeInsets.zero,
        color: scheme.onSurface,
        onPressed: menu.run,
        icon: busy && !Look.still(context)
            ? const SizedBox.square(dimension: Look.iconSize, child: CircularProgressIndicator.adaptive(strokeWidth: 2))
            : menu.count > 0
            ? Badge.count(count: menu.count, backgroundColor: StatusStyle.attention, textColor: Colors.white, child: icon)
            : menu.dot
            ? Badge(smallSize: 7, backgroundColor: StatusStyle.attention, child: icon)
            : icon,
      ),
    );
  }
}

/// 이름을 누르면 그 아래로 열리는 기기 목록. 고른 기기의 열쇠를 돌려주고, 아래 동작을 누르면 그것을 하고 닫는다.
Future<String?> showHubDevices(
  BuildContext context, {
  required Rect anchor,
  required List<HubDevice> devices,
  required String shown,
  required List<({IconData icon, String label, VoidCallback run})> more,
}) => showGeneralDialog<String>(
  context: context,
  barrierDismissible: true,
  barrierLabel: '기기 목록 닫기',
  barrierColor: Colors.black.withValues(alpha: 0.42),
  transitionDuration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 180),
  transitionBuilder: (context, anim, _, child) => FadeTransition(
    opacity: anim,
    child: ScaleTransition(
      scale: Tween(begin: 0.94, end: 1.0).animate(CurvedAnimation(parent: anim, curve: Curves.easeOutCubic)),
      alignment: Alignment.topLeft,
      child: child,
    ),
  ),
  pageBuilder: (context, _, _) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final media = MediaQuery.of(context);
    final plate = Color.alphaBlend(scheme.onSurface.withValues(alpha: 0.04), TwinTone.of(context).card);
    Widget row({Key? key, required Widget lead, required String title, String? sub, Widget? tail, bool on = false, bool dim = false, required VoidCallback onTap}) =>
        Semantics(
          button: true,
          selected: on,
          child: InkWell(
            key: key,
            onTap: onTap,
            borderRadius: Look.corners,
            child: Container(
              constraints: const BoxConstraints(minHeight: 50),
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
              decoration: BoxDecoration(color: on ? scheme.onSurface.withValues(alpha: 0.08) : null, borderRadius: Look.corners),
              child: Row(
                children: [
                  SizedBox(width: 22, child: lead),
                  const SizedBox(width: 11),
                  Expanded(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(title, maxLines: 1, overflow: TextOverflow.ellipsis, style: theme.textTheme.bodyMedium?.copyWith(
                          height: 1.25,
                          fontWeight: on ? FontWeight.w600 : null,
                          color: dim ? scheme.onSurfaceVariant : scheme.onSurface,
                        )),
                        if (sub != null) Text(sub, style: theme.textTheme.labelSmall?.copyWith(
                          color: scheme.onSurfaceVariant, fontWeight: FontWeight.w400)),
                      ],
                    ),
                  ),
                  ?tail,
                ],
              ),
            ),
          ),
        );
    return Stack(
      children: [
        Positioned(
          left: anchor.left + 12,
          top: anchor.bottom + 2,
          width: math.min(272, media.size.width - anchor.left - 24),
          child: Material(
            key: const Key('hub-device-list'),
            color: plate,
            elevation: 14,
            shadowColor: Colors.black,
            shape: PlateShape(borderRadius: Look.cardCorners, dark: theme.brightness == Brightness.dark),
            clipBehavior: Clip.antiAlias,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: math.max(160, media.size.height - anchor.bottom - media.padding.bottom - 24)),
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(6),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final d in devices)
                      row(
                        key: ValueKey('hub-device-${d.key}'),
                        lead: Icon(d.icon, size: 20, color: d.online ? enforceContrast(d.color, plate, 3) : scheme.onSurfaceVariant),
                        title: deviceShortName(d.name),
                        sub: d.online ? '방 ${d.rooms}' : '꺼짐',
                        on: d.key == shown,
                        dim: !d.online,
                        tail: d.key == shown
                            ? Icon(Glyphs.check, size: 18, color: scheme.primary)
                            : d.call == null
                            ? null
                            : Semantics(label: d.call!.word, child: SignalGlyph(d.call!, size: 17)),
                        onTap: () => Navigator.of(context).pop(d.key),
                      ),
                    if (more.isNotEmpty) Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 5),
                      child: Divider(height: 1, color: scheme.onSurface.withValues(alpha: 0.1)),
                    ),
                    for (final m in more)
                      row(
                        lead: Icon(m.icon, size: 18, color: scheme.onSurfaceVariant),
                        title: m.label,
                        onTap: () {
                          Navigator.of(context).pop();
                          m.run();
                        },
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ],
    );
  },
);
