import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import 'conversation.dart';
import 'image_viewer.dart';
import 'look.dart';

/// 자리로만 아는 그림을 받아 둔다. 화면을 오르내릴 때마다 다시 받지 않되, 오래 켜 둔 대화가 그림을 끝없이 쥐지 않게
/// 넘치면 가장 오래 안 본 것부터 놓는다.
class ChatPictures {
  ChatPictures(this._fetch);

  final Future<Uint8List> Function(ChatPicture) _fetch;
  final _held = <(int, int), Future<Uint8List>>{};
  final _size = <(int, int), int>{};

  static const budget = 48 << 20;

  Future<Uint8List> of(ChatPicture p) {
    if (p.bytes case final bytes?) return Future.value(bytes);
    final key = (p.at, p.n);
    final known = _held.remove(key);
    if (known != null) return _held[key] = known;
    final got = _held[key] = _fetch(p);
    unawaited(got.then((bytes) {
      if (_held[key] != got) return;
      _size[key] = bytes.length;
      var total = _size.values.fold(0, (sum, n) => sum + n);
      for (final old in _held.keys.toList()) {
        if (total <= budget || old == key) break;
        total -= _size.remove(old) ?? 0;
        _held.remove(old);
      }
    }, onError: (Object _) {
      if (_held[key] == got) _held.remove(key);
    }));
    return got;
  }
}

/// 대화의 그림 한 장. 받는 동안 자리를 잡아 두고, 못 받으면 눌러서 다시 받는다. 받은 그림은 누르면 크게 열린다.
class ChatPictureView extends StatefulWidget {
  const ChatPictureView({
    super.key,
    required this.picture,
    required this.pictures,
    required this.label,
    required this.height,
    this.exact = false,
  });

  final ChatPicture picture;
  final ChatPictures pictures;
  final String label;
  final double height;

  /// 높이를 꼭 맞춘다 — 옆으로 늘어선 줄. 아니면 높이는 상한이다.
  final bool exact;

  @override
  State<ChatPictureView> createState() => _ChatPictureViewState();
}

class _ChatPictureViewState extends State<ChatPictureView> {
  late Future<Uint8List> _bytes = widget.pictures.of(widget.picture);

  @override
  void didUpdateWidget(ChatPictureView old) {
    super.didUpdateWidget(old);
    final a = old.picture, b = widget.picture;
    if (a.at != b.at || a.n != b.n || !identical(a.bytes, b.bytes) || old.pictures != widget.pictures) {
      _bytes = widget.pictures.of(b);
    }
  }

  Widget _place(BuildContext context, Widget child, {VoidCallback? onTap}) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.onSurface.withValues(alpha: 0.06),
      borderRadius: Look.corners,
      child: InkWell(
        borderRadius: Look.corners,
        onTap: onTap,
        child: SizedBox(width: widget.height * 0.9, height: widget.exact ? widget.height : widget.height * 0.6, child: Center(child: child)),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<Uint8List>(
    future: _bytes,
    initialData: widget.picture.bytes,
    builder: (context, snap) {
      final theme = Theme.of(context);
      if (snap.hasError) {
        return _place(
          context,
          Text('그림을 받지 못했어요\n눌러서 다시', textAlign: TextAlign.center,
            style: theme.textTheme.labelSmall?.copyWith(color: theme.colorScheme.onSurfaceVariant)),
          onTap: () => setState(() {
            _bytes = widget.pictures.of(widget.picture);
          }),
        );
      }
      final bytes = snap.data;
      if (bytes == null) {
        return _place(context, const SizedBox.square(dimension: 16, child: CircularProgressIndicator.adaptive(strokeWidth: 2)));
      }
      return Semantics(
        button: true,
        label: '${widget.label}, 눌러서 크게 보기',
        child: GestureDetector(
          onTap: () => Navigator.of(context).push(ImageViewerScreen.route(bytes, label: widget.label)),
          child: ClipRRect(
            borderRadius: Look.corners,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxHeight: widget.height),
              child: Image.memory(
                bytes,
                height: widget.exact ? widget.height : null,
                fit: BoxFit.contain,
                cacheHeight: (widget.height * MediaQuery.devicePixelRatioOf(context)).round(),
                gaplessPlayback: true,
                errorBuilder: (_, _, _) => const SizedBox.shrink(),
              ),
            ),
          ),
        ),
      );
    },
  );
}
