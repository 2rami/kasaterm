import 'package:flutter/material.dart';

import 'glyphs.dart';
import 'look.dart';
import 'pane_signal.dart';
import 'server.dart';
import 'student_art.dart';
import 'student_walk.dart';

/// 연 칸과 같은 방의 칸들을 아는 곳. 칸 화면은 허브 위에 쌓인 다른 길이라 위젯 나무로는 허브에 닿지 않는다.
abstract class RoomHost {
  static RoomHost? current;

  /// 방의 칸이나 그 상태가 바뀌면 운다.
  Listenable get roomChanges;

  /// 그 칸과 같은 방의 다른 칸들. 데스크톱 배치의 차례다.
  List<Pane> roomMates(String viewKey);

  /// 끝났는데 아직 안 본 칸들(`Pane.viewKey`).
  Set<String> get unseenMates;

  /// 목록 밖(알림·이어 열기)에서 [pane] 을 열었다 — 목록도 그 기기와 방을 편다.
  void arrived(Pane pane);

  /// 연 칸 자리에 다른 칸을 연다.
  void visitMate(Pane pane);
}

/// 칸 하나를 크게 보는 동안 그 방의 다른 칸들 — 얼굴과 상태만. 데스크톱의 크게 보기 띠(`zoom_strip.rs`)와 같은 자리다. 누르면 그 칸으로 간다.
class RoomFaces extends StatelessWidget {
  const RoomFaces({super.key, required this.server, required this.mates, required this.axis, required this.onVisit});

  final Server server;
  final List<Pane> mates;
  final Axis axis;
  final ValueChanged<Pane> onVisit;

  /// 줄의 높이이자 띠의 폭.
  static const extent = 46.0;

  @override
  Widget build(BuildContext context) => SizedBox(
    width: axis == Axis.vertical ? extent : null,
    height: axis == Axis.horizontal ? extent : null,
    child: ListView.separated(
      scrollDirection: axis,
      padding: axis == Axis.horizontal
          ? const EdgeInsets.fromLTRB(Look.pagePad, 2, Look.pagePad, 8)
          : const EdgeInsets.fromLTRB(5, 6, 5, 6),
      itemCount: mates.length,
      separatorBuilder: (_, _) => const SizedBox.square(dimension: 6),
      itemBuilder: (_, i) => _Seat(key: ValueKey(mates[i].viewKey), server: server, pane: mates[i], onTap: () => onVisit(mates[i])),
    ),
  );
}

class _Seat extends StatelessWidget {
  const _Seat({super.key, required this.server, required this.pane, required this.onTap});

  final Server server;
  final Pane pane;
  final VoidCallback onTap;

  static const _size = 36.0;
  static const _face = 28.0;
  static const _radius = 11.0;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final signal = paneSignalOf(pane, unseen: UnseenDone.of(context, pane));
    final still = ClipOval(
      child: ColoredBox(
        color: scheme.onSurface.withValues(alpha: 0.12),
        child: pane.isShell
            ? SizedBox.square(dimension: _face, child: Icon(Glyphs.terminal, size: 14, color: scheme.onSurfaceVariant))
            : StudentFace.of(pane, server: server, size: _face),
      ),
    );
    // 도는 칸은 걷는 그림이 말한다. 그림표는 사람을 부르거나 끝난 칸에만.
    final face = pane.isBusy && signal == null
        ? walkingFace(still, working: true, server: server, pane: pane, size: _size)
        : still;
    final mark = signal == null ? null : CellMark.of(pane, signal)?.iconOnly();
    final name = pane.mapTitle;
    return Tooltip(
      message: name,
      child: Semantics(
        button: true,
        label: mark == null ? name : '$name, ${mark.word}',
        excludeSemantics: true,
        child: Material(
          color: Colors.transparent,
          child: InkWell(
            borderRadius: BorderRadius.circular(_radius),
            onTap: onTap,
            child: SizedBox.square(
              dimension: _size,
              child: Stack(
                clipBehavior: Clip.none,
                fit: StackFit.expand,
                children: [
                  SignalFrame(signal: signal, plate: true, radius: _radius, percent: pane.compactPct, child: Center(child: face)),
                  if (mark != null) Positioned(top: -1, right: -1, child: mark),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// 자리만 바꾸는 길 — 칸에서 칸으로 넘어갈 때 화면이 밀려 들어오지 않는다. 뒤로 밀기는 그대로 먹는다.
class SwapRoute extends MaterialPageRoute<void> {
  SwapRoute({required super.builder});

  @override
  Duration get transitionDuration => Duration.zero;

  @override
  Duration get reverseTransitionDuration => super.transitionDuration;
}
