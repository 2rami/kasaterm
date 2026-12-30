import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'look.dart';
import 'screens/hub_rooms.dart';
import 'server.dart';
import 'student_art.dart';

/// 탭이 여럿인 칸의 오른쪽 아래에 숨은 다음 탭의 얼굴. 맥 독의 아이콘처럼 튄다 — 데스크톱 `tab_pages.rs` 와 같은 움직임이다. 넘기기
/// 전에도 뒤에 누가 있는지 안다. 보이는 얼굴을 누르면 넘어간다.
class TabPeek extends StatefulWidget {
  const TabPeek({super.key, required this.server, required this.pane, required this.cell, required this.onTurn});

  final Server server;
  final Pane pane;

  /// 튈 칸의 크기.
  final Size cell;
  final VoidCallback onTurn;

  /// 얼굴이 튈 자리로 글이 비우는 폭. 상태가 오른쪽 끝에 서는 칸만 비운다. 글이 쌓여 서는 칸은 오른쪽 아래가 비어 있다.
  static double nookOf(double width) => width >= HubCell.oneLine ? 31 : 0;

  /// 튀는 얼굴의 크기와 오른쪽 틈. 얼굴만 서는 아주 좁은 칸은 그 얼굴을 덜 가리게 작다.
  static (double, double) _hopper(double width) => switch (width) {
    < HubCell.faceOnly => (20, 4),
    < 150 => (27, 5),
    _ => (30, 7),
  };

  /// 튀는 높이들. 나올 듯 말 듯 낮게 한 번, 높이 두 번, 잔걸음 한 번.
  static const hops = [0.36, 1.0, 1.0, 0.3];

  /// 높이 1 을 튀었다 내려오는 때(초). 낮게 튀면 그만큼 짧아야 같은 무게로 보인다.
  static const _hopSecs = 0.64;
  static final double _secs = hops.fold(0, (sum, top) => sum + _hopSecs * math.sqrt(top));
  static final hopping = Duration(milliseconds: (_secs * 1000).round());
  static final resting = const Duration(seconds: 8) - hopping;

  /// 움직임을 줄였을 때 멈춰 서는 높이.
  static const _held = 0.5;

  static double _heightAt(double progress) {
    var t = progress * _secs;
    for (final top in hops) {
      final span = _hopSecs * math.sqrt(top);
      if (t < span) return top * 4 * (t / span) * (1 - t / span);
      t -= span;
    }
    return 0;
  }

  @override
  State<TabPeek> createState() => _TabPeekState();
}

class _TabPeekState extends State<TabPeek> with SingleTickerProviderStateMixin {
  late final _loop = AnimationController(vsync: this, duration: TabPeek.hopping)
    ..addStatusListener((status) {
      if (status == AnimationStatus.completed) _rest(TabPeek.resting);
    });
  Timer? _nap;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _nap?.cancel();
    if (Look.still(context)) {
      _loop.stop();
    } else if (!_loop.isAnimating) {
      // 칸마다 때를 어긋나게 — 여럿이 한꺼번에 튀면 눈이 어지럽다.
      _rest(Duration(milliseconds: 600 + widget.pane.viewKey.hashCode % 40 * 100));
    }
  }

  void _rest(Duration nap) {
    _nap?.cancel();
    _nap = Timer(nap, () {
      if (mounted) unawaited(_loop.forward(from: 0));
    });
  }

  @override
  void dispose() {
    _nap?.cancel();
    _loop.dispose();
    super.dispose();
  }

  /// 쉴 때 바닥 위로 남는 머리끝 — 다 숨으면 뒤에 탭이 있는 줄 모른다.
  static const _wisp = 10.0;

  /// 바닥에서 칸 테두리까지. 얼굴이 테두리를 덮지 않게.
  static const _floor = 2.0;

  @override
  Widget build(BuildContext context) {
    final still = Look.still(context);
    final (full, side) = TabPeek._hopper(widget.cell.width);
    final size = math.min(full, widget.cell.height - 10);
    return AnimatedBuilder(
      animation: _loop,
      child: RepaintBoundary(
        child: StudentFace.of(widget.pane, server: widget.server, size: size),
      ),
      builder: (_, face) {
        // 다 튀면 발이 바닥에서 조금 뜬다.
        final shown = _wisp + (size - _wisp + 4) * (still ? TabPeek._held : TabPeek._heightAt(_loop.value));
        return Semantics(
          button: true,
          label: '다음 탭, ${widget.pane.mapTitle}',
          excludeSemantics: true,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: widget.onTurn,
            child: SizedBox(
              // 쉴 때 머리끝만 겨누지 않아도 되게 조금 넉넉히.
              width: size + side + 6,
              height: math.max(shown, 20) + _floor,
              child: Stack(
                children: [
                  Positioned(
                    right: side,
                    bottom: _floor,
                    width: size,
                    height: shown,
                    child: ClipRect(
                      child: OverflowBox(alignment: Alignment.topCenter, maxHeight: size, minHeight: size, child: face),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}
