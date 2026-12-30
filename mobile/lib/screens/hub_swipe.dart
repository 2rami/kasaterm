import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../look.dart';
import 'hub_devices.dart';

/// 방 목록을 옆으로 밀면 옆 기기로 넘어간다. 그 기기의 것([HubSwipeMoves])만 손가락을 따라오고 기기 줄은 제자리에 선다 —
/// 같이 밀리면 어느 기기로 가는지 볼 자리가 사라진다. 들어오는 쪽 가장자리에는 갈 기기의 이름이 선다.
/// 탭이 여럿인 칸과 기기 줄은 제 옆 밀기가 먼저다.
class HubDeviceSwipe extends StatefulWidget {
  const HubDeviceSwipe({super.key, required this.devices, required this.shown, required this.onGo, required this.child});

  /// 목록에 선 차례 그대로 — 왼쪽으로 밀면 다음, 오른쪽으로 밀면 앞 기기다.
  final List<HubDevice> devices;
  final String shown;
  final void Function(String key) onGo;
  final Widget child;

  @override
  State<HubDeviceSwipe> createState() => _HubDeviceSwipeState();
}

class _HubDeviceSwipeState extends State<HubDeviceSwipe> with SingleTickerProviderStateMixin {
  /// 목록이 옆으로 밀려난 거리(px).
  late final AnimationController _shift;
  double _width = 1;
  double _pulled = 0;
  bool _armed = false;

  // 기기가 하나면 한 번도 안 쓰인다 — 미뤄 만들면 걷을 때 만들어지며 오류가 난다.
  @override
  void initState() {
    super.initState();
    _shift = AnimationController.unbounded(vsync: this, value: 0);
  }

  @override
  void dispose() {
    _shift.dispose();
    super.dispose();
  }

  HubDevice? _beside(double pulled) {
    if (pulled == 0) return null;
    final at = widget.devices.indexWhere((d) => d.key == widget.shown) + (pulled < 0 ? 1 : -1);
    return at < 0 || at >= widget.devices.length || !widget.devices.any((d) => d.key == widget.shown) ? null : widget.devices[at];
  }

  bool get _far => _pulled.abs() > _width * 0.28;

  void _follow(DragUpdateDetails d) {
    _pulled += d.primaryDelta ?? 0;
    final next = _beside(_pulled);
    // 더 갈 기기가 없는 쪽은 무겁게 끌려 끝임을 손으로 안다.
    _shift.value = next == null ? _pulled * 0.22 : _pulled;
    final armed = next != null && _far;
    if (armed && !_armed) HapticFeedback.selectionClick();
    if (armed != _armed) setState(() => _armed = armed);
  }

  Future<void> _release(double speed) async {
    final next = _beside(_pulled);
    // 짧아도 휙 밀었으면 넘긴다. 되돌아오는 쪽으로 튕긴 것은 그만둔 것이다.
    final flung = speed.abs() > 500 && speed.sign == _pulled.sign && _pulled.abs() > 24;
    final back = speed.abs() > 500 && speed.sign == -_pulled.sign;
    final go = next != null && !back && (_far || flung);
    final side = _pulled.sign;
    _pulled = 0;
    if (_armed) setState(() => _armed = false);
    if (!go) {
      await _to(0, 220);
      return;
    }
    if (Look.still(context)) {
      _shift.value = 0;
      widget.onGo(next.key);
      return;
    }
    await _to(side * _width, 140);
    if (!mounted) return;
    widget.onGo(next.key);
    _shift.value = -side * _width * 0.4;
    await _to(0, 240);
  }

  /// 새로 끌기 시작하면 멈춘다 — 그 자리는 새 손가락이 이어받는다.
  Future<void> _to(double x, int ms) =>
      _shift.animateTo(x, duration: Duration(milliseconds: ms), curve: Curves.easeOutCubic).orCancel.catchError((Object _) {});

  @override
  Widget build(BuildContext context) {
    if (widget.devices.length < 2) return widget.child;
    return LayoutBuilder(
      builder: (context, box) {
        _width = box.maxWidth;
        return GestureDetector(
          behavior: HitTestBehavior.translucent,
          onHorizontalDragStart: (_) {
            _shift.stop();
            _pulled = _shift.value;
          },
          onHorizontalDragUpdate: _follow,
          onHorizontalDragEnd: (d) => _release(d.primaryVelocity ?? 0),
          onHorizontalDragCancel: () => _release(0),
          child: ClipRect(
            child: AnimatedBuilder(
              animation: _shift,
              child: _Shift(shift: _shift, width: _width, child: widget.child),
              builder: (context, child) {
                final x = _shift.value;
                final next = _pulled == 0 ? null : _beside(_pulled);
                return Stack(
                  fit: StackFit.expand,
                  children: [
                    child!,
                    if (next != null)
                      Positioned(
                        top: box.maxHeight * 0.32,
                        left: x > 0 ? 12 : null,
                        right: x < 0 ? 12 : null,
                        child: IgnorePointer(child: _Next(device: next, armed: _armed, shown: (x.abs() / (_width * 0.28)).clamp(0.0, 1.0))),
                      ),
                  ],
                );
              },
            ),
          ),
        );
      },
    );
  }
}

class _Shift extends InheritedWidget {
  const _Shift({required this.shift, required this.width, required super.child});

  final Animation<double> shift;
  final double width;

  @override
  bool updateShouldNotify(_Shift old) => old.shift != shift || old.width != width;
}

/// 펴 둔 기기의 것 — 옆으로 밀면 손가락을 따라간다.
class HubSwipeMoves extends StatelessWidget {
  const HubSwipeMoves({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final by = context.dependOnInheritedWidgetOfExactType<_Shift>();
    if (by == null) return child;
    return AnimatedBuilder(
      animation: by.shift,
      child: child,
      builder: (context, child) {
        final x = by.shift.value;
        return Transform.translate(
          offset: Offset(x, 0),
          child: Opacity(opacity: 1 - (x.abs() / by.width * 0.6).clamp(0.0, 0.6), child: child),
        );
      },
    );
  }
}

/// 가장자리에 서는 갈 기기 — 놓으면 넘어갈 만큼 밀었을 때 기기색으로 찬다.
class _Next extends StatelessWidget {
  const _Next({required this.device, required this.armed, required this.shown});

  final HubDevice device;
  final bool armed;
  final double shown;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final ground = armed && device.online ? Color.lerp(device.color, scheme.surface, 0.2)! : scheme.surfaceContainerHighest;
    final ink = ThemeData.estimateBrightnessForColor(ground) == Brightness.dark ? Colors.white : Colors.black87;
    return Opacity(
      opacity: shown,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 120),
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
        decoration: BoxDecoration(color: ground, borderRadius: BorderRadius.circular(20)),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(device.icon, size: 18, color: ink),
            const SizedBox(width: 8),
            Text(device.name, style: Theme.of(context).textTheme.labelLarge?.copyWith(color: ink)),
          ],
        ),
      ),
    );
  }
}
