import 'dart:async';

import 'package:flutter/material.dart';

import 'app_icon.dart';
import 'contrast.dart';
import 'glass.dart';
import 'glyphs.dart';
import 'look.dart';
import 'status_style.dart';

/// 앱 아이콘 모서리의 동그라미가 말하는 것 — 데스크톱 `update_card::Badge` 와 같은 뜻·같은 색이다.
enum ReleaseBadge { fresh, latest, attention }

/// 지금 고른 앱 아이콘과 오른쪽 아래 동그라미. 동그라미는 아이콘의 절반이고, 아이콘을 오려 낸 듯 틈을 두른다.
class ReleaseIcon extends StatelessWidget {
  const ReleaseIcon({super.key, required this.size, this.badge});

  final double size;
  final ReleaseBadge? badge;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final mark = size * 0.5;
    return SizedBox.square(
      dimension: size,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          ValueListenableBuilder<AppIcon>(
            valueListenable: phoneAppIconSync.selected,
            // 흰 바탕 아이콘이 밝은 판에 녹지 않게 옅은 테를 두른다.
            builder: (context, icon, _) => Container(
              foregroundDecoration: BoxDecoration(
                borderRadius: BorderRadius.circular(size * 0.225),
                border: Border.all(color: scheme.onSurface.withValues(alpha: 0.12)),
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(size * 0.225),
                child: Image.asset(icon.asset, width: size, height: size),
              ),
            ),
          ),
          if (badge case final badge?)
            Positioned(
              right: -mark * 0.25,
              bottom: -mark * 0.25,
              child: Container(
                width: mark + 3,
                height: mark + 3,
                padding: const EdgeInsets.all(1.5),
                decoration: BoxDecoration(color: TwinTone.of(context).card, shape: BoxShape.circle),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: switch (badge) {
                      ReleaseBadge.fresh => ReleaseButton.vivid(scheme.primary),
                      ReleaseBadge.latest => StatusStyle.success,
                      ReleaseBadge.attention => StatusStyle.attention,
                    },
                  ),
                  child: Icon(
                    switch (badge) {
                      ReleaseBadge.fresh => Icons.arrow_downward_rounded,
                      ReleaseBadge.latest => Icons.check_rounded,
                      ReleaseBadge.attention => Icons.priority_high_rounded,
                    },
                    size: mark * 0.72,
                    color: Colors.white,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// 새 버전의 주 단추 — 강조색을 또렷하게 끌어올린 알약에 흰 글자. 다크의 강조색은 옅은 하늘색이라 그대로 채우면 흐리멍덩했다.
/// 보이는 알약은 낮고 누르는 자리는 44 이상이다.
class ReleaseButton extends StatelessWidget {
  const ReleaseButton({super.key, required this.label, required this.onPressed});

  final String label;
  final VoidCallback onPressed;

  /// 강조색과 같은 색상에서 흰 글자가 4.5:1 로 읽히는 가장 밝은 자리. 무채색 테마는 무채색으로 남는다.
  static Color vivid(Color accent) {
    final hsl = HSLColor.fromColor(accent);
    var out = hsl.withSaturation(hsl.saturation < 0.15 ? hsl.saturation : hsl.saturation.clamp(0.84, 1.0)).withLightness(0.60);
    while (out.lightness > 0.1 && contrastOf(luminance(out.toColor()), 1) < 4.5) {
      out = out.withLightness(out.lightness - 0.01);
    }
    return out.toColor();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final base = vivid(theme.colorScheme.primary);
    final hsl = HSLColor.fromColor(base);
    Color at(double by) => hsl.withLightness((hsl.lightness + by).clamp(0.0, 1.0)).toColor();
    return FilledButton(
      style: ButtonStyle(
        backgroundColor: const WidgetStatePropertyAll(Colors.transparent),
        foregroundColor: const WidgetStatePropertyAll(Colors.white),
        overlayColor: WidgetStatePropertyAll(Colors.white.withValues(alpha: 0.14)),
        elevation: const WidgetStatePropertyAll(0),
        shape: const WidgetStatePropertyAll(StadiumBorder()),
        minimumSize: const WidgetStatePropertyAll(Size(0, 34)),
        padding: const WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: 18)),
        tapTargetSize: MaterialTapTargetSize.padded,
        textStyle: WidgetStatePropertyAll(theme.textTheme.labelLarge?.copyWith(fontWeight: FontWeight.w700)),
        backgroundBuilder: (context, states, child) => DecoratedBox(
          decoration: ShapeDecoration(
            shape: StadiumBorder(side: BorderSide(color: Colors.white.withValues(alpha: 0.24))),
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: states.contains(WidgetState.pressed) ? [at(-0.05), at(-0.09)] : [at(0.06), at(-0.05)],
            ),
            shadows: [BoxShadow(color: base.withValues(alpha: 0.42), blurRadius: 10, offset: const Offset(0, 3))],
          ),
          child: child,
        ),
      ),
      onPressed: onPressed,
      child: Text(label),
    );
  }
}

/// 화면 위쪽 가운데의 새 버전 알림 — 데스크톱 창 위쪽 알림(`macos_ui/notice.rs`)의 짝이다. 앱 아이콘 · 제목 · 설명 · 단추 · ×
/// 한 줄이 위에서 내려오고, × 나 위로 밀기나 [show] 의 시간이 걷는다. 어느 화면에 있든 선다.
class ReleaseNotice {
  ReleaseNotice._(this._entry, this._panel);

  final OverlayEntry _entry;
  final GlobalKey<_PanelState> _panel;
  final _closed = Completer<bool>();
  static ReleaseNotice? _now;

  /// 걷히면 끝난다. 단추를 눌러 걷혔으면 true.
  Future<bool> get closed => _closed.future;

  static ReleaseNotice show(
    OverlayState overlay, {
    required String title,
    required String body,
    required String action,
    required ReleaseBadge badge,
    required Duration duration,
  }) {
    _now?._finish(false);
    final panel = GlobalKey<_PanelState>();
    late final ReleaseNotice notice;
    notice = ReleaseNotice._(
      OverlayEntry(
        builder: (_) => Positioned(
          top: 0,
          left: 0,
          right: 0,
          child: _Panel(
            key: panel,
            title: title,
            body: body,
            action: action,
            badge: badge,
            duration: duration,
            onLeave: (pressed) => notice._answer(pressed),
            onGone: () => notice._finish(false),
          ),
        ),
      ),
      panel,
    );
    _now = notice;
    overlay.insert(notice._entry);
    return notice;
  }

  void close() => _panel.currentState?._leave(false);

  void _answer(bool pressed) {
    if (!_closed.isCompleted) _closed.complete(pressed);
  }

  void _finish(bool pressed) {
    _answer(pressed);
    if (identical(_now, this)) _now = null;
    if (_entry.mounted) _entry.remove();
  }
}

class _Panel extends StatefulWidget {
  const _Panel({
    super.key,
    required this.title,
    required this.body,
    required this.action,
    required this.badge,
    required this.duration,
    required this.onLeave,
    required this.onGone,
  });

  final String title, body, action;
  final ReleaseBadge badge;
  final Duration duration;

  /// 걷히기 시작했다 — 움직임이 끝나길 기다리지 않고 답한다.
  final ValueChanged<bool> onLeave;
  final VoidCallback onGone;

  @override
  State<_Panel> createState() => _PanelState();
}

class _PanelState extends State<_Panel> with SingleTickerProviderStateMixin {
  /// 데스크톱 `motion` 토큰 — 내려올 때 0.37초, 걷힐 때 0.55초.
  late final AnimationController _shown = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 370),
    reverseDuration: const Duration(milliseconds: 550),
  );
  late final CurvedAnimation _curve = CurvedAnimation(
    parent: _shown,
    curve: Curves.easeOutCubic,
    reverseCurve: Curves.easeInCubic,
  );
  late final Timer _timer = Timer(widget.duration, () => _leave(false));
  bool _leaving = false;

  /// 손가락이 밀어 올린 만큼(0 이하).
  double _pushed = 0;

  /// 이만큼 밀면 걷는다.
  static const _swipe = 24.0;
  static const _maxWidth = 540.0;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _timer;
    if (_leaving || _shown.isAnimating || _shown.isCompleted) return;
    if (Look.still(context)) {
      _shown.value = 1;
    } else {
      _shown.forward();
    }
  }

  @override
  void dispose() {
    _timer.cancel();
    _curve.dispose();
    _shown.dispose();
    super.dispose();
  }

  void _leave(bool pressed) {
    if (_leaving) return;
    setState(() => _leaving = true);
    _timer.cancel();
    widget.onLeave(pressed);
    if (Look.still(context)) {
      widget.onGone();
    } else {
      _shown.reverse().whenComplete(widget.onGone);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SafeArea(
      bottom: false,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(Look.pagePad, 8, Look.pagePad, 0),
        child: AnimatedBuilder(
          animation: _curve,
          builder: (context, child) => Opacity(
            opacity: _curve.value,
            child: Transform.translate(offset: Offset(0, _pushed - 24 * (1 - _curve.value)), child: child),
          ),
          child: IgnorePointer(
            ignoring: _leaving,
            child: Align(
              alignment: Alignment.topCenter,
              heightFactor: 1,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: _maxWidth),
                child: GestureDetector(
                  onVerticalDragUpdate: (d) => setState(() => _pushed = (_pushed + d.delta.dy).clamp(-120.0, 0.0)),
                  onVerticalDragEnd: (d) {
                    if (_pushed <= -_swipe || (d.primaryVelocity ?? 0) < -300) {
                      _leave(false);
                    } else {
                      setState(() => _pushed = 0);
                    }
                  },
                  child: Semantics(
                    container: true,
                    liveRegion: true,
                    child: Glass(
                      radius: Look.cardCorners,
                      child: Material(type: MaterialType.transparency, child: _row(theme)),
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

  Widget _row(ThemeData theme) => Padding(
    padding: const EdgeInsets.fromLTRB(Look.cardPad, 8, 4, 8),
    child: Row(
      children: [
        ReleaseIcon(size: Look.tile, badge: widget.badge),
        const SizedBox(width: Look.cardPad),
        Expanded(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(widget.title, maxLines: 2, overflow: TextOverflow.ellipsis, style: theme.textTheme.titleSmall),
              const SizedBox(height: Look.rowGap),
              Text(
                widget.body,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
              ),
            ],
          ),
        ),
        const SizedBox(width: 8),
        ReleaseButton(key: const Key('release-notice-action'), label: widget.action, onPressed: () => _leave(true)),
        IconButton(
          key: const Key('release-notice-close'),
          tooltip: '닫기',
          icon: Icon(Glyphs.close_rounded, size: Look.iconSize),
          onPressed: () => _leave(false),
        ),
      ],
    ),
  );
}
