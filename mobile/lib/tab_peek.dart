import 'dart:async';

import 'package:flutter/material.dart';

import 'look.dart';
import 'server.dart';
import 'student_art.dart';

/// 탭이 여럿인 칸의 오른쪽 끝에서 다음 탭의 얼굴이 나올 듯 말 듯 내다본다 — 데스크톱 `tab_pages.rs` 와 같은 움직임이다. 넘기기 전에도
/// 뒤에 누가 있는지 안다. 누르면 넘어간다.
class TabPeek extends StatefulWidget {
  const TabPeek({super.key, required this.server, required this.pane, required this.nook, required this.onTurn});

  final Server server;
  final Pane pane;

  /// 얼굴이 내다볼 폭. 글이 늘 비워 둔다.
  final double nook;
  final VoidCallback onTurn;

  static double nookOf(double width) => width < 150 ? 13 : 22;

  /// 나왔다 숨는 데 걸리는 때와, 숨어서 쉬는 때.
  static const moving = Duration(milliseconds: 3460);
  static const resting = Duration(milliseconds: 4540);

  /// 숨어도 머리끝은 남는다 — 다 숨으면 쉬는 동안 뒤에 탭이 있는 줄 모른다.
  static const hidden = 0.3;

  /// (때, 나온 정도). 살짝 내밀었다 도로 들어가 망설이고, 쑥 나와 보다가 숨는다.
  static const _keys = [
    (0.0, hidden),
    (0.34, 0.66),
    (0.8, 0.6),
    (1.02, 0.22),
    (1.42, 0.26),
    (1.74, 1.08),
    (1.92, 1.0),
    (3.2, 0.96),
    (3.46, hidden),
  ];

  static final _out = TweenSequence([
    for (var i = 1; i < _keys.length; i++)
      TweenSequenceItem(
        tween: Tween(begin: _keys[i - 1].$2, end: _keys[i].$2).chain(CurveTween(curve: Curves.easeInOut)),
        weight: _keys[i].$1 - _keys[i - 1].$1,
      ),
  ]);

  @override
  State<TabPeek> createState() => _TabPeekState();
}

class _TabPeekState extends State<TabPeek> with SingleTickerProviderStateMixin {
  late final _loop = AnimationController(vsync: this, duration: TabPeek.moving)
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
      // 칸마다 때를 어긋나게 — 여럿이 한꺼번에 내다보면 눈이 어지럽다.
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

  static const _size = 30.0;

  @override
  Widget build(BuildContext context) {
    final still = Look.still(context);
    final room = widget.nook + 4;
    return Semantics(
      button: true,
      label: '다음 탭, ${widget.pane.mapTitle}',
      excludeSemantics: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTurn,
        child: SizedBox(
          width: room,
          // 얼굴이 칸 테두리를 덮지 않게.
          child: Padding(
            padding: const EdgeInsets.only(right: 2),
            child: ClipRect(
              child: AnimatedBuilder(
                animation: _loop,
                child: RepaintBoundary(
                  child: StudentFace.of(widget.pane, server: widget.server, size: _size),
                ),
                builder: (_, face) {
                  final out = still ? 1.0 : TabPeek._out.evaluate(_loop);
                  return OverflowBox(
                    alignment: Alignment.centerLeft,
                    maxWidth: _size,
                    child: Transform.translate(
                      offset: Offset(room - 2 - (widget.nook + 2) * out, 2 * (1 - out.clamp(0.0, 1.0))),
                      child: face,
                    ),
                  );
                },
              ),
            ),
          ),
        ),
      ),
    );
  }
}
