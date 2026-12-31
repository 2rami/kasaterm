import 'dart:async';

import 'package:flutter/material.dart';

import '../device_wash.dart';
import '../apple_look.dart';
import '../glyphs.dart';
import '../look.dart';
import '../twins_loading.dart';

/// 아이패드 가로·세로 전체 화면은 Rex 처럼 왼쪽에 목록, 오른쪽에 연 칸이다. 폰과 좁은 분할 화면(Slide Over·
/// Split View 의 작은 쪽)은 지금처럼 목록 위로 칸을 밀어 연다.
///
/// 칸을 여는 곳(허브·칸 시트·알림 링크)은 [PadSplit.open] 을 먼저 부르고, 거짓이면 예전처럼 밀어 연다.
class PadSplit extends StatefulWidget {
  const PadSplit({super.key, required this.list});

  final Widget list;

  /// 오른쪽에 열 수 있으면 열고 참. 나뉜 화면이 아니면 거짓 — 부른 쪽이 밀어 연다. [title] 을 주면 빈 판의
  /// 「최근 연 칸」에 남는다.
  static bool open(Object key, WidgetBuilder page, {String? title, String? subtitle}) {
    final live = _PadSplitState._live;
    if (live == null || !live.mounted || !live._split) return false;
    if (title != null) _remember(_Recent(key, page, title, subtitle));
    live._show(key, page);
    return true;
  }

  /// 나뉜 화면이면 오른쪽에, 아니면 [nav] 에 밀어 연다. 알림·공유처럼 목록 밖에서 온 것도 이 길로 연다 — 그냥 밀면 태블릿에서 목록을 덮는다.
  static void openOrPush(NavigatorState nav, Object key, WidgetBuilder page, {String? title, String? subtitle}) {
    if (!open(key, page, title: title, subtitle: subtitle)) unawaited(nav.push(MaterialPageRoute<void>(builder: page)));
  }

  /// 지금 목록과 칸이 나란히 선 화면인가.
  static bool get isSplit => _PadSplitState._live?._split ?? false;

  /// 이번 실행에서 오른쪽에 연 칸 — 앞이 최근. 빈 판에서 다시 여는 길이다.
  static final _recent = <_Recent>[];
  static const _recentMax = 4;

  static void _remember(_Recent r) {
    _recent
      ..removeWhere((e) => e.key == r.key)
      ..insert(0, r);
    if (_recent.length > _recentMax) _recent.removeRange(_recentMax, _recent.length);
  }

  /// 나뉜 화면의 오른쪽 칸 안인가.
  static bool inDetail(BuildContext context) => context.dependOnInheritedWidgetOfExactType<_DetailScope>() != null;

  /// 오른쪽 칸 안이고 목록이 접혀 있나 — 방의 다른 칸이 안 보인다.
  static bool listFolded(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_DetailScope>()?.listShown == false;

  /// 오른쪽 칸 안에서 부르면 목록 접기·펴기, 그 밖이면 `null` — 칸 머리의 뒤로 자리에 이 단추를 둔다.
  static Widget? listToggle(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<_DetailScope>();
    if (scope == null) return null;
    return BarButton(
      tooltip: scope.listShown ? '목록 접기' : '목록 펴기',
      onPressed: scope.toggle,
      icon: Icon(Glyphs.view_sidebar_outlined),
    );
  }

  @override
  State<PadSplit> createState() => _PadSplitState();
}

class _PadSplitState extends State<PadSplit> {
  static _PadSplitState? _live;

  final _detail = GlobalKey<NavigatorState>();
  Object? _openKey;
  WidgetBuilder? _page;
  bool _listShown = true;
  bool _split = false;

  @override
  void initState() {
    super.initState();
    _live = this;
  }

  @override
  void dispose() {
    if (identical(_live, this)) _live = null;
    super.dispose();
  }

  void _show(Object key, WidgetBuilder page) {
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _openKey = key;
      _page = page;
    });
  }

  void _closed() {
    if (!mounted) return;
    setState(() {
      _openKey = null;
      _page = null;
      _listShown = true;
    });
  }

  /// 짧은 변 600 이상(아이패드)이면서 칸이 숨 쉴 폭(목록 340 + 칸 520)이 남을 때만 나눈다.
  static bool _wide(Size size) => size.shortestSide >= 600 && size.width >= Look.padListW + 520;

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    _split = _wide(media.size);
    if (!_split) {
      // 나뉜 화면에서 좁아지면(멀티태스킹) 열어 둔 칸은 위로 밀어 그대로 잇는다.
      final page = _page;
      if (page != null) {
        _openKey = null;
        _page = null;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) Navigator.of(context).push(MaterialPageRoute<void>(builder: page));
        });
      }
      return widget.list;
    }
    final page = _page;
    final listShown = _listShown || page == null;
    final base = Theme.of(context);
    final scheme = base.colorScheme;
    const corners = BorderRadius.vertical(top: Radius.circular(Look.padDetailRadius));
    final duration = Look.still(context) ? Duration.zero : const Duration(milliseconds: 320);
    // 바탕은 화면 전체에 한 장이다 — 목록이 제 폭에만 그리면 두 판의 바탕색이 어긋난다.
    return ValueListenableBuilder<Color?>(
      valueListenable: shownDeviceColor,
      builder: (context, tint, child) => DeviceWash(tint: tint, child: child!),
      child: TwinBackdrop(
      child: Row(
        children: [
          AnimatedContainer(
            duration: duration,
            curve: Curves.easeOutCubic,
            width: listShown ? Look.padListW : 0,
            child: ClipRect(
              child: OverflowBox(
                alignment: Alignment.centerRight,
                minWidth: Look.padListW,
                maxWidth: Look.padListW,
                child: MediaQuery(
                  data: media.copyWith(size: Size(Look.padListW, media.size.height)),
                  child: PlainBackdrop(clear: true, child: widget.list),
                ),
              ),
            ),
          ),
          Expanded(
            child: Padding(
              // 연 칸은 상태 막대 아래에서 화면 오른쪽·아래 끝까지 붙는다(Rex). 둘레를 6 씩 띄워 뜬 판으로 두었더니
              // 터미널이 액자 속 그림처럼 작아 보였다 — 둥근 건 위 두 모서리뿐이다.
              padding: EdgeInsets.only(top: media.padding.top),
              child: Container(
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(color: base.scaffoldBackgroundColor, borderRadius: corners),
                foregroundDecoration: BoxDecoration(
                  border: Border.all(color: scheme.outline),
                  borderRadius: corners,
                ),
                child: LayoutBuilder(
                  builder: (context, box) => MediaQuery(
                    // 칸 화면은 제 판 크기를 화면으로 안다 — 위 안전 영역은 판 바깥에서 이미 비켰다.
                    data: media.copyWith(
                      size: box.biggest,
                      padding: media.padding.copyWith(left: 0, right: 0, top: 0),
                      viewPadding: media.viewPadding.copyWith(left: 0, right: 0, top: 0),
                    ),
                    child: Theme(data: base, child: PlainBackdrop(
                      child: _DetailScope(
                        listShown: listShown,
                        toggle: () => setState(() => _listShown = !listShown),
                        child: HeroControllerScope.none(
                          child: Navigator(
                            key: _detail,
                            pages: [
                              MaterialPage<void>(
                                key: const ValueKey('pad-empty'),
                                // 연 칸은 제 화면이 제 기기 색으로 물든다. 빈 판은 펴 둔 기기의 색이다.
                                child: ValueListenableBuilder<Color?>(
                                  valueListenable: shownDeviceColor,
                                  builder: (context, tint, child) => DeviceWash(tint: tint, pane: true, child: child!),
                                  child: Builder(builder: (context) => ColoredBox(
                                    color: Theme.of(context).scaffoldBackgroundColor,
                                    child: _Empty(onOpen: (r) => _show(r.key, r.page)),
                                  )),
                                ),
                              ),
                              if (page != null)
                                MaterialPage<void>(
                                  key: ValueKey(_openKey),
                                  child: Builder(builder: page),
                                ),
                            ],
                            onDidRemovePage: (removed) {
                              if (removed.key == ValueKey(_openKey)) _closed();
                            },
                          ),
                        ),
                      ),
                    )),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
      ),
    );
  }
}

class _DetailScope extends InheritedWidget {
  const _DetailScope({required this.listShown, required this.toggle, required super.child});

  final bool listShown;
  final VoidCallback toggle;

  @override
  bool updateShouldNotify(_DetailScope old) => old.listShown != listShown;
}

class _Recent {
  const _Recent(this.key, this.page, this.title, this.subtitle);

  final Object key;
  final WidgetBuilder page;
  final String title;
  final String? subtitle;
}

/// 아무 칸도 안 열었을 때 오른쪽 판 — 이번에 열었던 칸이 있으면 그 칸들로 바로 돌아가는 알약을 세운다.
class _Empty extends StatelessWidget {
  const _Empty({required this.onOpen});

  final ValueChanged<_Recent> onOpen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final muted = scheme.onSurfaceVariant;
    final recent = PadSplit._recent;
    return Scaffold(
      backgroundColor: Colors.transparent,
      body: Center(
        child: recent.isEmpty
            ? Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(Glyphs.terminal_outlined, size: 32, color: muted.withValues(alpha: 0.6)),
                  const SizedBox(height: 12),
                  Text('왼쪽에서 칸을 고르면 여기 열려요', style: TextStyle(color: muted)),
                ],
              )
            : ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 260),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.only(left: 12, bottom: 8),
                      child: Text('최근 연 칸', style: theme.textTheme.labelMedium?.copyWith(color: muted)),
                    ),
                    for (final r in recent)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 8),
                        child: Material(
                          color: scheme.surfaceContainerHighest,
                          shape: const StadiumBorder(),
                          clipBehavior: Clip.antiAlias,
                          child: InkWell(
                            onTap: () => onOpen(r),
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(minHeight: Look.tap),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 6),
                                child: Row(
                                  children: [
                                    Icon(Glyphs.terminal_outlined, size: Look.iconSize, color: muted),
                                    const SizedBox(width: 10),
                                    Expanded(
                                      child: Column(
                                        crossAxisAlignment: CrossAxisAlignment.start,
                                        mainAxisSize: MainAxisSize.min,
                                        children: [
                                          if ((r.subtitle ?? '').isNotEmpty)
                                            Text(
                                              r.subtitle!,
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                              style: theme.textTheme.labelSmall?.copyWith(color: muted),
                                            ),
                                          Text(
                                            r.title,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: theme.textTheme.bodyMedium,
                                          ),
                                        ],
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
      ),
    );
  }
}
