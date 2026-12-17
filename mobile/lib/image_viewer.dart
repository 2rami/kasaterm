import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'inline_save.dart';
import 'glyphs.dart';

/// 대화 속 그림을 화면 가득 연다 — 두 손가락으로 키우고, 두 번 누르면 그 자리를 키우고, 키우지 않았을 때 위아래로 밀면
/// 닫힌다. 영상은 이미 플레이어로 열리는데 그림은 누를 데가 없었다(2026-12-12 「사진오면 터치하면 크게보는거도」).
class ImageViewerScreen extends StatefulWidget {
  const ImageViewerScreen({super.key, required this.bytes, this.label = '그림', this.saveKey, this.save});

  final Uint8List bytes;
  final String label;

  /// 결과 그림이면 카드와 같은 저장 — 닫기 왼쪽 단추가 카드와 같은 진행을 본다.
  final String? saveKey;
  final void Function(BuildContext, Rect)? save;

  static Route<void> route(
    Uint8List bytes, {
    String label = '그림',
    String? saveKey,
    void Function(BuildContext, Rect)? save,
  }) => PageRouteBuilder<void>(
    opaque: false,
    fullscreenDialog: true,
    transitionDuration: const Duration(milliseconds: 180),
    reverseTransitionDuration: const Duration(milliseconds: 150),
    pageBuilder: (_, _, _) => ImageViewerScreen(bytes: bytes, label: label, saveKey: saveKey, save: save),
    transitionsBuilder: (_, animation, _, child) => FadeTransition(opacity: animation, child: child),
  );

  @override
  State<ImageViewerScreen> createState() => _ImageViewerScreenState();
}

class _ImageViewerScreenState extends State<ImageViewerScreen> with SingleTickerProviderStateMixin {
  static const _doubleTapScale = 2.5;

  /// 이만큼 밀거나 이 빠르기로 털면 닫는다.
  static const _dismissDistance = 120.0;
  static const _dismissVelocity = 800.0;

  final _zoom = TransformationController();
  late final AnimationController _settle;
  Animation<Matrix4>? _to;
  Offset? _tapAt;
  bool _zoomed = false;
  double _drag = 0;

  @override
  void initState() {
    super.initState();
    // initState 에서 만든다 — 늦게 만들면 두 번 누르지 않고 닫을 때 dispose 안에서 처음 만들어져 떨어진 문맥의 틱을 찾는다.
    _settle = AnimationController(vsync: this, duration: const Duration(milliseconds: 200))
      ..addListener(() {
        final to = _to;
        if (to != null) _zoom.value = to.value;
      });
    _zoom.addListener(_onZoom);
  }

  @override
  void dispose() {
    _zoom.removeListener(_onZoom);
    _zoom.dispose();
    _settle.dispose();
    super.dispose();
  }

  void _onZoom() {
    final zoomed = _zoom.value.getMaxScaleOnAxis() > 1.01;
    if (zoomed != _zoomed) setState(() => _zoomed = zoomed);
  }

  void _toggleZoom() {
    final at = _tapAt ?? context.size!.center(Offset.zero);
    final end = _zoomed
        ? Matrix4.identity()
        : (Matrix4.identity()
            ..translateByDouble(-at.dx * (_doubleTapScale - 1), -at.dy * (_doubleTapScale - 1), 0, 1)
            ..scaleByDouble(_doubleTapScale, _doubleTapScale, 1, 1));
    _to = Matrix4Tween(begin: _zoom.value, end: end).animate(CurvedAnimation(parent: _settle, curve: Curves.easeOut));
    _settle.forward(from: 0);
  }

  void _dragEnd(DragEndDetails d) {
    if (_drag.abs() > _dismissDistance || (d.primaryVelocity ?? 0).abs() > _dismissVelocity) {
      Navigator.of(context).pop();
    } else {
      setState(() => _drag = 0);
    }
  }

  @override
  Widget build(BuildContext context) {
    final fade = (1 - _drag.abs() / 400).clamp(0.3, 1.0);
    return Scaffold(
      backgroundColor: Colors.black.withValues(alpha: fade),
      body: Stack(
        children: [
          Positioned.fill(
            child: GestureDetector(
              onDoubleTapDown: (d) => _tapAt = d.localPosition,
              onDoubleTap: _toggleZoom,
              // 키운 동안은 손가락이 그림을 옮긴다 — 닫기 밀기는 원래 크기일 때만.
              onVerticalDragUpdate: _zoomed ? null : (d) => setState(() => _drag += d.delta.dy),
              onVerticalDragEnd: _zoomed ? null : _dragEnd,
              child: Transform.translate(
                offset: Offset(0, _drag),
                child: InteractiveViewer(
                  transformationController: _zoom,
                  maxScale: 6,
                  panEnabled: _zoomed,
                  child: Center(
                    child: Image.memory(widget.bytes, fit: BoxFit.contain, semanticLabel: widget.label),
                  ),
                ),
              ),
            ),
          ),
          SafeArea(
            child: Align(
              alignment: Alignment.topRight,
              child: Padding(
                padding: const EdgeInsets.all(4),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if ((widget.saveKey, widget.save) case (final key?, final save?)) ...[
                      InlineSaveButton(saveKey: key, onSave: save, color: Colors.white, backdrop: Colors.black45),
                      const SizedBox(width: 8),
                    ],
                    IconButton(
                      tooltip: '닫기',
                      onPressed: () => Navigator.of(context).pop(),
                      style: IconButton.styleFrom(backgroundColor: Colors.black45),
                      icon: Icon(Glyphs.close, color: Colors.white),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
