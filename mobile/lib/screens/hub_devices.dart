import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../contrast.dart';
import '../look.dart';
import '../pane_signal.dart';

/// 기기 탭 하나.
typedef HubDevice = ({String key, String name, IconData icon, Color color, bool online, PaneSignal? call});

/// 끄는 기기 탭. 칸 끌기([HubDragData])의 놓을 곳이 받지 않도록 타입을 나눈다.
class HubDeviceDrag {
  const HubDeviceDrag(this.key);
  final String key;
}

/// [moving] 을 [slot] 틈(0 = 맨 앞, 길이 = 맨 뒤)에 놓은 새 순서. 제자리면 null.
List<String>? hubDeviceReorder(List<String> keys, String moving, int slot) {
  final from = keys.indexOf(moving);
  if (from < 0 || slot == from || slot == from + 1) return null;
  final next = [...keys]..removeAt(from);
  next.insert(slot > from ? slot - 1 : slot, moving);
  return next;
}

/// 방 화면의 기기 탭(design.md 「기기 탭」) — 고른 기기의 방만 아래에 편다. 기기마다 묶음을 쌓아 두던 때는 어디서 다른 기기가
/// 시작하는지 굴려 가며 찾아야 했다. 다른 기기가 부르는 것은 그 탭의 표식이 말한다. 꾹 눌러 끌면 순서가 바뀐다.
class HubDeviceTabs extends StatefulWidget {
  const HubDeviceTabs({super.key, required this.devices, required this.shown, required this.onPick, required this.onOrder});

  final List<HubDevice> devices;
  final String shown;
  final ValueChanged<String> onPick;
  final ValueChanged<List<String>> onOrder;

  @override
  State<HubDeviceTabs> createState() => _HubDeviceTabsState();
}

class _HubDeviceTabsState extends State<HubDeviceTabs> {
  final _spots = <String, GlobalKey>{};

  /// 끄는 탭이 끼어들 틈.
  int? _slot;

  @override
  void didUpdateWidget(HubDeviceTabs old) {
    super.didUpdateWidget(old);
    if (old.shown != widget.shown) _reveal();
  }

  @override
  void initState() {
    super.initState();
    _reveal();
  }

  /// 기기가 많아 옆으로 굴러가는 줄이면 고른 탭을 화면 안으로.
  void _reveal() => WidgetsBinding.instance.addPostFrameCallback((_) {
    final spot = _spots[widget.shown]?.currentContext;
    if (spot == null || !spot.mounted) return;
    Scrollable.ensureVisible(
      spot,
      alignment: 0.5,
      duration: Look.still(spot) ? Duration.zero : const Duration(milliseconds: 240),
      curve: Curves.easeOutCubic,
    );
  });

  void _aim(int index, Offset at) {
    final box = _spots[widget.devices[index].key]?.currentContext?.findRenderObject();
    if (box is! RenderBox) return;
    // 손가락이 아니라 떠 있는 탭의 왼쪽 위가 온다.
    final x = box.globalToLocal(at).dx + box.size.width / 2;
    final slot = index + (x > box.size.width / 2 ? 1 : 0);
    if (slot != _slot) setState(() => _slot = slot);
  }

  void _drop(String moving) {
    final slot = _slot;
    setState(() => _slot = null);
    if (slot == null) return;
    final next = hubDeviceReorder([for (final d in widget.devices) d.key], moving, slot);
    if (next == null) return;
    HapticFeedback.lightImpact();
    widget.onOrder(next);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final devices = widget.devices;
    return Padding(
      padding: const EdgeInsets.only(bottom: Look.cardGap),
      child: DecoratedBox(
        decoration: BoxDecoration(color: scheme.surface, borderRadius: BorderRadius.circular(Look.deviceTabsRadius)),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(Look.deviceTabsRadius),
          child: LayoutBuilder(
            builder: (context, box) {
              final room = box.maxWidth - Look.deviceTabsPad * 2;
              final width = (room / devices.length).clamp(Look.deviceTabMin, room);
              return SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                physics: width * devices.length <= room + 0.5 ? const NeverScrollableScrollPhysics() : null,
                padding: const EdgeInsets.all(Look.deviceTabsPad),
                child: Row(
                  children: [
                    for (final (i, d) in devices.indexed)
                      DragTarget<HubDeviceDrag>(
                        key: _spots.putIfAbsent(d.key, GlobalKey.new),
                        onWillAcceptWithDetails: (_) => true,
                        onMove: (drag) => _aim(i, drag.offset),
                        onLeave: (_) => setState(() => _slot = null),
                        onAcceptWithDetails: (drag) => _drop(drag.data.key),
                        builder: (context, _, _) => LongPressDraggable<HubDeviceDrag>(
                          data: HubDeviceDrag(d.key),
                          axis: Axis.horizontal,
                          onDragStarted: HapticFeedback.mediumImpact,
                          onDraggableCanceled: (_, _) => setState(() => _slot = null),
                          feedback: Material(
                            type: MaterialType.transparency,
                            child: Opacity(opacity: 0.85, child: _DeviceTab(d, width: width, on: true)),
                          ),
                          childWhenDragging: Opacity(opacity: 0.35, child: _DeviceTab(d, width: width, on: d.key == widget.shown)),
                          child: _DeviceTab(
                            d,
                            width: width,
                            on: d.key == widget.shown,
                            before: _slot == i,
                            after: i == devices.length - 1 && _slot == devices.length,
                            onTap: () => widget.onPick(d.key),
                          ),
                        ),
                      ),
                  ],
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}

class _DeviceTab extends StatelessWidget {
  const _DeviceTab(this.device, {required this.width, required this.on, this.onTap, this.before = false, this.after = false});

  final HubDevice device;
  final double width;
  final bool on;
  final VoidCallback? onTap;

  /// 끄는 탭이 이 탭의 앞·뒤에 놓인다.
  final bool before, after;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final fill = device.online ? Color.lerp(device.color, scheme.surface, 0.25)! : scheme.surfaceContainerHighest;
    final light = contrastOf(luminance(Colors.white), luminance(fill)) >= contrastOf(luminance(Colors.black), luminance(fill));
    final onFill = !device.online ? scheme.onSurfaceVariant : (light ? Colors.white : const Color(0xff16181d));
    final quiet = device.online ? scheme.onSurface : scheme.onSurfaceVariant.withValues(alpha: 0.7);
    final mark = device.online ? enforceContrast(device.color, scheme.surface, 3) : quiet;
    final call = device.call;
    return Semantics(
      button: true,
      selected: on,
      label: [device.name, if (!device.online) '끊김', ?call?.word].join(', '),
      excludeSemantics: true,
      child: SizedBox(
        width: width,
        height: Look.deviceTabH,
        child: Stack(
          children: [
            Positioned.fill(
              child: Material(
                color: on ? fill : Colors.transparent,
                borderRadius: BorderRadius.circular(Look.deviceTabsRadius - Look.deviceTabsPad),
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                  onTap: onTap,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    child: Column(
                      mainAxisAlignment: MainAxisAlignment.center,
                      children: [
                        Stack(
                          clipBehavior: Clip.none,
                          children: [
                            Icon(device.icon, size: Look.iconSize, color: on ? onFill : mark),
                            if (call != null)
                              Positioned(
                                top: -5,
                                right: -11,
                                child: DecoratedBox(
                                  decoration: BoxDecoration(color: on ? fill : scheme.surface, shape: BoxShape.circle),
                                  child: Padding(padding: const EdgeInsets.all(1.5), child: SignalGlyph(call)),
                                ),
                              ),
                          ],
                        ),
                        const SizedBox(height: 4),
                        Text(
                          device.name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.3),
                          style: theme.textTheme.labelMedium?.copyWith(
                            fontSize: Look.chip,
                            color: on ? onFill : quiet,
                            fontWeight: on ? FontWeight.w700 : FontWeight.w500,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
            for (final (shown, side) in [(before, Alignment.centerLeft), (after, Alignment.centerRight)])
              if (shown)
                Align(
                  alignment: side,
                  child: Container(
                    width: 3,
                    height: Look.deviceTabH - 14,
                    decoration: BoxDecoration(color: scheme.primary, borderRadius: BorderRadius.circular(2)),
                  ),
                ),
          ],
        ),
      ),
    );
  }
}
