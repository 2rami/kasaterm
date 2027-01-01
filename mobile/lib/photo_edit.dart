import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'server.dart';

/// 붙이기 전 사진에 한 편집. 자리는 모두 돌리기 전 원본 그림의 픽셀이라, 자르거나 돌려도 그린 것이 그림에 붙어 있다.
@immutable
class PhotoEdit {
  const PhotoEdit({this.turns = 0, this.crop, this.marks = const []});

  /// 시계 방향 90도 횟수(0~3).
  final int turns;

  /// 남길 자리. 없으면 그림 전체.
  final Rect? crop;
  final List<PhotoMark> marks;

  bool get untouched => turns == 0 && crop == null && marks.isEmpty;

  PhotoEdit turned() => PhotoEdit(turns: (turns + 1) % 4, crop: crop, marks: marks);
  PhotoEdit cropped(Rect? to) => PhotoEdit(turns: turns, crop: to, marks: marks);
  PhotoEdit marked(PhotoMark mark) => PhotoEdit(turns: turns, crop: crop, marks: [...marks, mark]);
}

sealed class PhotoMark {
  const PhotoMark();
  void paint(Canvas canvas);
}

class PenMark extends PhotoMark {
  const PenMark(this.points, this.color, this.width);

  final List<Offset> points;
  final Color color;
  final double width;

  @override
  void paint(Canvas canvas) {
    if (points.length == 1) {
      canvas.drawCircle(points.single, width / 2, Paint()..color = color);
      return;
    }
    final path = Path()..moveTo(points.first.dx, points.first.dy);
    for (var i = 1; i < points.length - 1; i++) {
      final mid = Offset.lerp(points[i], points[i + 1], 0.5)!;
      path.quadraticBezierTo(points[i].dx, points[i].dy, mid.dx, mid.dy);
    }
    path.lineTo(points.last.dx, points.last.dy);
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke
        ..strokeWidth = width
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }
}

/// 가린 자리. 모자이크는 글자를 되살릴 수 있어 불투명하게 칠한다.
class CoverMark extends PhotoMark {
  const CoverMark(this.area);

  final Rect area;

  static const color = Color(0xff1c1c1e);

  @override
  void paint(Canvas canvas) => canvas.drawRect(
    area,
    Paint()
      ..color = color
      ..isAntiAlias = false,
  );
}

Size turnedSize(Size size, int turns) => turns.isOdd ? size.flipped : size;

/// 원본 그림의 [area] 를 [turns] 번 돌려 [target] 크기에 꽉 채우는 자리 바꿈.
class PhotoFrame {
  PhotoFrame(this.area, this.turns, this.target) : scale = target.width / turnedSize(area.size, turns).width;

  /// [area] 를 [room] 안에 비율대로 가장 크게.
  factory PhotoFrame.fit(Rect area, int turns, Size room) {
    final size = turnedSize(area.size, turns);
    return PhotoFrame(area, turns, size * math.min(room.width / size.width, room.height / size.height));
  }

  final Rect area;
  final int turns;
  final Size target;
  final double scale;

  double get _cos => const [1.0, 0.0, -1.0, 0.0][turns];
  double get _sin => const [0.0, 1.0, 0.0, -1.0][turns];

  Offset toTarget(Offset p) {
    final d = (p - area.center) * scale;
    return Offset(d.dx * _cos - d.dy * _sin, d.dx * _sin + d.dy * _cos) + target.center(Offset.zero);
  }

  Offset toImage(Offset p) {
    final d = p - target.center(Offset.zero);
    return Offset(d.dx * _cos + d.dy * _sin, d.dy * _cos - d.dx * _sin) / scale + area.center;
  }

  Rect rectToTarget(Rect r) => Rect.fromPoints(toTarget(r.topLeft), toTarget(r.bottomRight));
  Rect rectToImage(Rect r) => Rect.fromPoints(toImage(r.topLeft), toImage(r.bottomRight));

  void paint(Canvas canvas, ui.Image image, Iterable<PhotoMark> marks) {
    final origin = toTarget(Offset.zero);
    final c = _cos * scale, s = _sin * scale;
    canvas.save();
    canvas.clipRect(Offset.zero & target);
    canvas.transform(Float64List.fromList([c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, origin.dx, origin.dy, 0, 1]));
    canvas.drawImage(image, Offset.zero, Paint()..filterQuality = FilterQuality.medium);
    for (final mark in marks) {
      mark.paint(canvas);
    }
    canvas.restore();
  }
}

Rect photoBounds(ui.Image image) => Rect.fromLTWH(0, 0, image.width.toDouble(), image.height.toDouble());

/// 편집을 구운 PNG. 가린 자리의 원래 그림과 잘라낸 곳은 남지 않는다.
Future<Uint8List> renderPhotoEdit(ui.Image image, PhotoEdit edit) async {
  final full = photoBounds(image);
  final crop = (edit.crop ?? full).intersect(full);
  final left = crop.left.floorToDouble(), top = crop.top.floorToDouble();
  final area = Rect.fromLTRB(left, top, math.max(left + 1, crop.right.ceilToDouble()), math.max(top + 1, crop.bottom.ceilToDouble()));
  final size = turnedSize(area.size, edit.turns);
  final recorder = ui.PictureRecorder();
  PhotoFrame(area, edit.turns, size).paint(Canvas(recorder), image, edit.marks);
  final picture = recorder.endRecording();
  try {
    final baked = await picture.toImage(size.width.round(), size.height.round());
    try {
      final data = await baked.toByteData(format: ui.ImageByteFormat.png);
      if (data == null || data.lengthInBytes > Server.maxImageBytes) {
        throw const ServerException('편집한 사진이 너무 커요. 더 작게 잘라 주세요.');
      }
      return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    } finally {
      baked.dispose();
    }
  } finally {
    picture.dispose();
  }
}
