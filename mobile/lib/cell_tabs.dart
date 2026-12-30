import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'glyphs.dart';
import 'look.dart';
import 'server.dart';
import 'student_art.dart';

/// 탭 하나의 상태 점. 빈 고리는 뒤에서 도는 중이다.
typedef TabDot = ({Color color, bool hollow});

/// 배치도 칸 위에 서는 작은 탭 줄 — 데스크톱 `tab_pages.rs` 와 같다. 넘기기 전에도 뒤에 누가 있고 무엇을 하는지 안다. 다른 탭을 누르면
/// 그 탭이 보이고, 보고 있는 탭은 칸을 누른 것으로 친다.
class CellTabs extends StatelessWidget {
  const CellTabs({super.key, required this.server, required this.tabs, required this.at, required this.dotOf, required this.onShow});

  final Server server;
  final List<Pane?> tabs;
  final int at;
  final TabDot? Function(Pane?) dotOf;
  final ValueChanged<int> onShow;

  /// 탭이 여럿인 칸이 있는 방은 이만큼 키가 커서 아래 글이 줄지 않는다.
  static const height = 20.0;

  static const _least = 24.0;
  static const _most = 64.0;
  static const _gap = 2.0;
  static const _side = 8.0;
  static const _face = 15.0;
  static const _dot = 5.5;

  static int _fits(double width) => ((width - 2 * _side + _gap) / (_least + _gap)).floor();

  /// 칸이 낮거나 좁아 둘도 못 서면 탭 줄 대신 점이 선다.
  static bool fits(Size cell) => _fits(cell.width) >= 2 && cell.height >= height + 32;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, box) {
        final shown = math.min(tabs.length, _fits(box.maxWidth));
        final each = math.min(_most, (box.maxWidth - 2 * _side + _gap) / shown - _gap);
        final first = math.max(0, at + 1 - shown);
        double left(int i) => _side + (i - first) * (each + _gap);
        return Stack(
          children: [
            AnimatedPositioned(
              duration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 220),
              curve: Curves.easeOutCubic,
              left: left(at),
              top: 4,
              width: each,
              height: height - 2,
              child: DecoratedBox(
                decoration: BoxDecoration(color: scheme.onSurface.withValues(alpha: 0.16), borderRadius: BorderRadius.circular(6)),
              ),
            ),
            for (var i = first; i < first + shown; i++)
              Positioned(
                left: left(i) - 1,
                top: 0,
                width: each + 2,
                height: height + 4,
                child: Semantics(
                  button: true,
                  selected: i == at,
                  label: '탭, ${tabs[i]?.mapTitle ?? '터미널'}',
                  excludeSemantics: true,
                  child: i == at
                      ? _chip(scheme, tabs[i], each)
                      : GestureDetector(behavior: HitTestBehavior.opaque, onTap: () => onShow(i), child: _chip(scheme, tabs[i], each)),
                ),
              ),
          ],
        );
      },
    );
  }

  /// 좁으면 점이 얼굴 어깨에 앉는다.
  Widget _chip(ColorScheme scheme, Pane? tab, double width) {
    final dot = dotOf(tab);
    final beside = width >= 32;
    final face = ClipOval(
      child: SizedBox.square(
        dimension: _face,
        child: tab == null || tab.isShell
            ? Icon(Glyphs.terminal, size: 11, color: scheme.onSurfaceVariant)
            : ColoredBox(
                color: scheme.onSurface.withValues(alpha: 0.12),
                child: StudentFace.of(tab, server: server, size: _face),
              ),
      ),
    );
    final mark = dot == null
        ? null
        : Container(
            width: _dot,
            height: _dot,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: dot.hollow ? null : dot.color,
              border: dot.hollow ? Border.all(color: dot.color, width: 1.3) : null,
            ),
          );
    return Padding(
      padding: const EdgeInsets.only(top: 2),
      child: Center(
        child: beside
            ? Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  face,
                  if (mark != null) ...[const SizedBox(width: 4), mark],
                ],
              )
            : Stack(
                clipBehavior: Clip.none,
                children: [
                  face,
                  if (mark != null) Positioned(right: -2, top: -1, child: mark),
                ],
              ),
      ),
    );
  }
}
