import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../glyphs.dart';
import '../look.dart';
import '../photo_edit.dart';
import '../server.dart';

enum _Tool { crop, pen, cover }

/// 고른 사진을 붙이기 전에 보여 주고 자르기·돌리기·그리기·가리기를 받는다. 취소하면 null, 손대지 않았으면 받은 바이트 그대로다.
Future<Uint8List?> editAttachmentImage(BuildContext context, Uint8List bytes) => Navigator.of(
  context,
  rootNavigator: true,
).push(MaterialPageRoute<Uint8List>(fullscreenDialog: true, builder: (_) => PhotoEditorScreen(bytes: bytes)));

class PhotoEditorScreen extends StatefulWidget {
  const PhotoEditorScreen({super.key, required this.bytes});

  final Uint8List bytes;

  @override
  State<PhotoEditorScreen> createState() => _PhotoEditorScreenState();
}

class _PhotoEditorScreenState extends State<PhotoEditorScreen> {
  static const _inks = [
    ('빨강', Color(0xffff453a)),
    ('노랑', Color(0xffffd60a)),
    ('파랑', Color(0xff0a84ff)),
    ('하양', Color(0xffffffff)),
    ('검정', Color(0xff000000)),
  ];

  ui.Image? _image;
  final List<PhotoEdit> _past = [];
  PhotoEdit _edit = const PhotoEdit();
  _Tool _tool = _Tool.crop;
  Color _ink = _inks.first.$2;
  bool _busy = false;
  String? _error;

  /// 지금 끌고 있는 손가락 하나 — 둘째 손가락은 보지 않는다.
  int? _pointer;
  Offset _from = Offset.zero;
  List<Offset> _stroke = const [];
  Rect? _cover;
  Rect? _box;
  Rect _boxFrom = Rect.zero;
  (int, int) _grip = (0, 0);

  @override
  void initState() {
    super.initState();
    _decode();
  }

  Future<void> _decode() async {
    try {
      final codec = await ui.instantiateImageCodec(widget.bytes);
      try {
        final image = (await codec.getNextFrame()).image;
        if (!mounted) return image.dispose();
        setState(() => _image = image);
      } finally {
        codec.dispose();
      }
    } catch (_) {
      if (mounted) setState(() => _error = '이 사진을 읽지 못했어요. 다른 사진을 골라 주세요.');
    }
  }

  @override
  void dispose() {
    _image?.dispose();
    super.dispose();
  }

  void _apply(PhotoEdit next) => setState(() {
    _past.add(_edit);
    _edit = next;
  });

  void _undo() => setState(() => _edit = _past.removeLast());

  PhotoFrame _frame(ui.Image image, Size room) {
    final full = photoBounds(image);
    return PhotoFrame.fit(_tool == _Tool.crop ? full : _edit.crop ?? full, _edit.turns, room);
  }

  void _down(int pointer, Offset at, ui.Image image, PhotoFrame frame) {
    if (_pointer != null || _busy) return;
    switch (_tool) {
      case _Tool.crop:
        final box = frame.rectToTarget(_edit.crop ?? photoBounds(image));
        final grip = _gripAt(box, at);
        if (grip == null) return;
        _grip = grip;
        _boxFrom = box;
        _box = box;
      case _Tool.pen:
        if (!(Offset.zero & frame.target).contains(at)) return;
        _stroke = [frame.toImage(at)];
      case _Tool.cover:
        _cover = Rect.fromPoints(at, at);
    }
    setState(() {
      _pointer = pointer;
      _from = at;
    });
  }

  static Offset _inside(Offset at, PhotoFrame frame) =>
      Offset(at.dx.clamp(0, frame.target.width), at.dy.clamp(0, frame.target.height));

  void _move(int pointer, Offset at, PhotoFrame frame) {
    if (pointer != _pointer) return;
    setState(() {
      switch (_tool) {
        case _Tool.crop:
          _box = _drag(_boxFrom, at - _from, Offset.zero & frame.target);
        case _Tool.pen:
          _stroke = [..._stroke, frame.toImage(at)];
        case _Tool.cover:
          _cover = Rect.fromPoints(_inside(_from, frame), _inside(at, frame));
      }
    });
  }

  void _up(int pointer, ui.Image image, PhotoFrame frame, {bool keep = true}) {
    if (pointer != _pointer) return;
    final (box, stroke, cover) = (_box, _stroke, _cover);
    setState(() {
      _pointer = null;
      _box = null;
      _stroke = const [];
      _cover = null;
    });
    if (!keep) return;
    if (box != null && box != _boxFrom) {
      final full = photoBounds(image);
      final whole = box.width > frame.target.width - 1 && box.height > frame.target.height - 1;
      _apply(_edit.cropped(whole ? null : frame.rectToImage(box).intersect(full)));
    } else if (stroke.isNotEmpty) {
      _apply(_edit.marked(PenMark(stroke, _ink, Look.photoPen / frame.scale)));
    } else if (cover != null && cover.width > Look.photoCoverMin && cover.height > Look.photoCoverMin) {
      _apply(_edit.marked(CoverMark(frame.rectToImage(cover))));
    }
  }

  /// 잡은 곳 — 가로·세로 각각 앞 변 -1, 뒤 변 1, 안쪽 0. 상자 밖이면 null.
  static (int, int)? _gripAt(Rect box, Offset at) {
    if (!box.inflate(Look.photoGrab).contains(at)) return null;
    int side(double at, double low, double high) {
      final (toLow, toHigh) = ((at - low).abs(), (at - high).abs());
      if (math.min(toLow, toHigh) > Look.photoGrab) return 0;
      return toLow < toHigh ? -1 : 1;
    }

    return (side(at.dx, box.left, box.right), side(at.dy, box.top, box.bottom));
  }

  Rect _drag(Rect box, Offset by, Rect room) {
    final (gx, gy) = _grip;
    if (gx == 0 && gy == 0) {
      return box.shift(
        Offset(
          by.dx.clamp(room.left - box.left, math.max(room.left - box.left, room.right - box.right)),
          by.dy.clamp(room.top - box.top, math.max(room.top - box.top, room.bottom - box.bottom)),
        ),
      );
    }
    (double, double) axis(int grip, double low, double high, double by, double min, double max) {
      final least = math.min(Look.tap, max - min);
      return switch (grip) {
        -1 => ((low + by).clamp(min, math.max(min, high - least)), high),
        1 => (low, (high + by).clamp(math.min(max, low + least), max)),
        _ => (low, high),
      };
    }

    final (left, right) = axis(gx, box.left, box.right, by.dx, room.left, room.right);
    final (top, bottom) = axis(gy, box.top, box.bottom, by.dy, room.top, room.bottom);
    return Rect.fromLTRB(left, top, right, bottom);
  }

  Future<void> _done() async {
    final image = _image;
    if (image == null || _busy) return;
    if (_edit.untouched) return Navigator.of(context).pop(widget.bytes);
    setState(() => _busy = true);
    try {
      final baked = await renderPhotoEdit(image, _edit);
      if (mounted) Navigator.of(context).pop(baked);
    } on ServerException catch (e) {
      _fail(e.message);
    } catch (_) {
      _fail('편집한 사진을 만들지 못했어요. 다시 눌러 주세요.');
    }
  }

  void _fail(String message) {
    if (!mounted) return;
    setState(() => _busy = false);
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(message)));
  }

  Widget _surface(ui.Image image) => LayoutBuilder(
    builder: (context, box) {
      final frame = _frame(image, const EdgeInsets.all(Look.pagePad).deflateSize(box.biggest));
      final origin = box.biggest.center(Offset.zero) - frame.target.center(Offset.zero);
      // 모서리 손잡이는 그림 밖 여백에서도 잡혀야 해서 그림이 아니라 칸 전체가 손가락을 받는다.
      return Listener(
        behavior: HitTestBehavior.opaque,
        onPointerDown: (e) => _down(e.pointer, e.localPosition - origin, image, frame),
        onPointerMove: (e) => _move(e.pointer, e.localPosition - origin, frame),
        onPointerUp: (e) => _up(e.pointer, image, frame),
        onPointerCancel: (e) => _up(e.pointer, image, frame, keep: false),
        child: Center(
          child: CustomPaint(
            key: const ValueKey('photo-canvas'),
            size: frame.target,
            painter: _PhotoPainter(
              image: image,
              edit: _edit,
              frame: frame,
              stroke: _stroke.isEmpty ? null : PenMark(_stroke, _ink, Look.photoPen / frame.scale),
              cover: _cover,
              box: _tool == _Tool.crop ? _box ?? frame.rectToTarget(_edit.crop ?? photoBounds(image)) : null,
            ),
          ),
        ),
      );
    },
  );

  Widget _options() => switch (_tool) {
    _Tool.pen => Row(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        for (final (name, color) in _inks)
          Semantics(
            button: true,
            selected: color == _ink,
            label: name,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: () => setState(() => _ink = color),
              child: SizedBox.square(
                dimension: Look.tap,
                child: Center(
                  child: Container(
                    width: Look.photoInk,
                    height: Look.photoInk,
                    decoration: BoxDecoration(
                      color: color,
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: color == _ink ? Colors.white : Colors.white30,
                        width: color == _ink ? 3 : 1,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
      ],
    ),
    _ => Center(
      child: Text(
        _tool == _Tool.crop ? '모서리를 끌어 남길 곳을 골라요' : '끌어서 가릴 곳을 골라요',
        style: const TextStyle(color: Colors.white70, fontSize: Look.sub),
      ),
    ),
  };

  Widget _toolButton(String label, IconData icon, {bool on = false, VoidCallback? onPressed}) => IconButton(
    tooltip: label,
    isSelected: on,
    onPressed: _busy ? null : onPressed,
    style: IconButton.styleFrom(
      fixedSize: const Size.square(Look.tap),
      foregroundColor: on ? Colors.black : Colors.white,
      disabledForegroundColor: Colors.white30,
      backgroundColor: on ? Colors.white : Colors.transparent,
    ),
    icon: Icon(icon, size: Look.iconSize),
  );

  @override
  Widget build(BuildContext context) {
    final image = _image;
    void pick(_Tool tool) => setState(() => _tool = tool);
    return Scaffold(
      backgroundColor: Colors.black,
      body: SafeArea(
        child: Column(
          children: [
            SizedBox(
              height: Look.appBarH,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: Look.groupTitleGap),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    TextButton(
                      onPressed: _busy ? null : () => Navigator.of(context).pop(),
                      style: TextButton.styleFrom(foregroundColor: Colors.white),
                      child: const Text('취소'),
                    ),
                    FilledButton(
                      onPressed: image == null || _busy || _pointer != null ? null : _done,
                      style: FilledButton.styleFrom(
                        disabledBackgroundColor: Colors.white12,
                        disabledForegroundColor: Colors.white54,
                      ),
                      child: Text(_busy ? '만드는 중' : '첨부'),
                    ),
                  ],
                ),
              ),
            ),
            Expanded(
              child: switch ((image, _error)) {
                (final image?, _) => _surface(image),
                (_, final error?) => Center(
                  child: Text(error, style: const TextStyle(color: Colors.white70)),
                ),
                _ => const Center(child: CircularProgressIndicator.adaptive()),
              },
            ),
            if (image != null) ...[
              const SizedBox(height: Look.groupTitleGap),
              SizedBox(height: Look.tap, child: _options()),
              Padding(
                padding: const EdgeInsets.symmetric(vertical: Look.groupTitleGap),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.center,
                  spacing: Look.groupTitleGap,
                  children: [
                    _toolButton('자르기', Glyphs.crop, on: _tool == _Tool.crop, onPressed: () => pick(_Tool.crop)),
                    _toolButton('그리기', Glyphs.edit_outlined, on: _tool == _Tool.pen, onPressed: () => pick(_Tool.pen)),
                    _toolButton(
                      '가리기',
                      Glyphs.visibility_off_outlined,
                      on: _tool == _Tool.cover,
                      onPressed: () => pick(_Tool.cover),
                    ),
                    _toolButton('오른쪽으로 돌리기', Glyphs.rotate_right, onPressed: () => _apply(_edit.turned())),
                    _toolButton('되돌리기', Glyphs.undo, onPressed: _past.isEmpty ? null : _undo),
                  ],
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _PhotoPainter extends CustomPainter {
  _PhotoPainter({required this.image, required this.edit, required this.frame, this.stroke, this.cover, this.box});

  final ui.Image image;
  final PhotoEdit edit;
  final PhotoFrame frame;
  final PenMark? stroke;
  final Rect? cover;
  final Rect? box;

  @override
  void paint(Canvas canvas, Size size) {
    frame.paint(canvas, image, [...edit.marks, ?stroke]);
    if (cover case final cover?) canvas.drawRect(cover, Paint()..color = CoverMark.color);
    final box = this.box;
    if (box == null) return;
    canvas.drawPath(
      Path()
        ..fillType = PathFillType.evenOdd
        ..addRect(Offset.zero & size)
        ..addRect(box),
      Paint()..color = Colors.black54,
    );
    final line = Paint()
      ..color = Colors.white
      ..style = PaintingStyle.stroke
      ..strokeWidth = Look.border;
    canvas.drawRect(box, line);
    final grip = Paint()
      ..color = Colors.white
      ..style = PaintingStyle.stroke
      ..strokeWidth = Look.photoGrip
      ..strokeCap = StrokeCap.square;
    final arm = math.min(Look.photoGripArm, box.shortestSide / 3);
    for (final (corner, dx, dy) in [
      (box.topLeft, 1, 1),
      (box.topRight, -1, 1),
      (box.bottomLeft, 1, -1),
      (box.bottomRight, -1, -1),
    ]) {
      canvas.drawPath(
        Path()
          ..moveTo(corner.dx + arm * dx, corner.dy)
          ..lineTo(corner.dx, corner.dy)
          ..lineTo(corner.dx, corner.dy + arm * dy),
        grip,
      );
    }
  }

  @override
  bool shouldRepaint(_PhotoPainter old) =>
      old.image != image ||
      old.edit != edit ||
      old.frame.target != frame.target ||
      old.frame.area != frame.area ||
      old.stroke != stroke ||
      old.cover != cover ||
      old.box != box;
}
