import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'claude_style.dart';
import 'contrast.dart';
import 'desktop_palette.dart';
import 'fill_viewer.dart';
import 'grid.dart';
import 'grid_select.dart';
import 'icon_cache.dart';
import 'links.dart';
import 'reflow.dart';
import 'server.dart';
import 'student_walk.dart';
import 'term_type_prefs.dart';

/// 테마의 기본 fg/bg 와 256 팔레트 버전을 한데 묶는다.
class TerminalPalette {
  const TerminalPalette({
    required this.dark,
    required this.fg,
    required this.bg,
    required this.cursor,
    required this.ansi,
    this.minContrast = DesignTokens.defaultMinContrast,
    this.sourceFg,
    this.sourceBg,
  });

  final bool dark;
  final Color fg;
  final Color bg;
  final Color cursor;
  final List<int> ansi;
  final double minContrast;
  final Color? sourceFg;
  final Color? sourceBg;

  /// Explicit phone brightness applies to the terminal too, not just its chrome.
  /// Keep source tokens for student accents and exact default-RGB translation;
  /// arbitrary syntax/diff RGB colors must not be recolored as theme colors.
  static TerminalPalette forViewer(
    BuildContext context, {
    required ThemeMode mode,
    DesignTokens? source,
    Color? cursorOverride,
  }) {
    if (source != null) {
      final t = mode == ThemeMode.system ? source : source.inBrightness(dark: mode == ThemeMode.dark);
      final theme = Theme.of(context);
      return TerminalPalette(
        dark: t.dark,
        fg: Color(t.fg),
        // 상단 바·키 줄과 한 바탕이라야 이음매가 없다. 칸이 사는 기기의 테마가 달라도 화면 바탕을 따르고, 밝기가 반대라
        // 글자가 안 읽힐 때만 그 기기 색으로 간다.
        bg: (theme.brightness == Brightness.dark) == t.looksDark ? theme.scaffoldBackgroundColor : groundOf(t),
        cursor: cursorOverride ?? Color(t.accent),
        ansi: t.ansi,
        minContrast: source.minContrast,
        sourceFg: Color(source.fg),
        sourceBg: Color(source.bg),
      );
    }
    return of(context);
  }

  /// 서버 색을 아직 못 받았을 때의 앱 기본색.
  static TerminalPalette of(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dark = scheme.brightness == Brightness.dark;
    return TerminalPalette(
      dark: dark,
      fg: dark ? const Color(0xffc0caf5) : const Color(0xff15294a),
      bg: theme.scaffoldBackgroundColor,
      cursor: scheme.primary,
      ansi: dark ? base16Dark : base16Light,
    );
  }

  Color resolve(CellColor c, {required bool foreground}) => switch (c) {
    DefaultColor() => foreground ? fg : bg,
    IndexColor(:final index) => Color(palette256(index, base16: ansi)),
    RgbColor(:final r, :final g, :final b) => _resolveRgb(
      Color.fromARGB(255, r, g, b),
      foreground: foreground,
    ),
  };

  Color _resolveRgb(Color color, {required bool foreground}) {
    if (foreground && color == sourceFg) return fg;
    if (!foreground && color == sourceBg) return bg;
    return color;
  }

  @override
  bool operator ==(Object other) =>
      other is TerminalPalette &&
      other.dark == dark &&
      other.fg == fg &&
      other.bg == bg &&
      other.cursor == cursor &&
      other.minContrast == minContrast &&
      other.sourceFg == sourceFg &&
      other.sourceBg == sourceBg &&
      listEquals(other.ansi, ansi);

  @override
  int get hashCode => Object.hash(
    dark,
    fg,
    bg,
    cursor,
    minContrast,
    sourceFg,
    sourceBg,
    Object.hashAll(ansi),
  );
}

const _fontFamily = 'TermMono';
// 한글은 JetBrains 에 없어 D2Coding 으로 — 데스크톱 렌더러의 폴백 순서와 같다.
// ⏺·⎿ 는 STIX Two Math(데스크톱과 같은 출처), 그래도 없는 점자·기호는 iOS 의 Menlo·
// Apple Symbols 로 — 이모지 글꼴보다 먼저 잡혀야 동그라미가 이모지풍으로 안 커진다.
const _fontFallback = ['TermHangul', 'TermSymbol', 'Menlo', 'Apple Symbols'];

/// 좁은 pane(42열)은 기본 글꼴이면 폰 폭의 2/3 만 쓰고 글자도 작다 — pane 열 수가 폰
/// 열 수보다 적으면 글꼴을 키워 그 열 수가 폭을 채우게 한다(상한은 `_maxFont`). 넓은 pane 은
/// 기본 글꼴로 접는다.
/// 키우는 상한. 22 이던 때는 30열짜리 pane(맥미니 창을 다섯으로 쪼갠 것)이 폰 폭을
/// 꽉 채우는 광고판 글씨가 됐다 — 「데스크톱 화면 그대로」가 읽히지 않는 화면이 됐다.
/// 17 이면 42열 pane 은 전과 같고, 그보다 좁은 pane 만 왼쪽에 보통 크기로 선다.
const _maxFont = 17.0;

/// 넓은 pane(폰 열 수 이상)을 접을 때 기준으로 삼는 열 수 — 데스크톱의 보통 학생
/// pane(42열)과 같다. 전에는 넓은 pane 을 **기본 글꼴**로 접어, 늘 넓은 pane 에서 도는
/// 코덱스가 폰에서 42열 클로드보다 글자가 한 치수 작았다(2026-09-07 지시 「코덱스도
/// 모바일에서 비율 조정」). 같은 폰에서 pane 폭에 따라 글자 크기가 달라질 이유가 없다 —
/// 42열을 맞출 때와 같은 글꼴로 접어 두 화면의 비율을 맞춘다.
const _refCols = 42;

/// 이보다 넓은 화면(아이패드의 연 칸)은 키우지 않는다.
const _tabletWidth = 600.0;

/// 자동 글꼴 — `_refCols` 열이 폰 폭을 채우는 크기(상한 `_maxFont`). 아이패드에서 키우면 13 인치 화면에 17pt 가 되어
/// 폰 화면을 확대해 놓은 것처럼 보였다 — 넓은 화면은 기본 크기로 열을 더 담는다(Rex 도 기본 12pt 로 화면을 채운다).
double _autoFont(double maxWidth, _CellMetrics base) {
  if (maxWidth >= _tabletWidth) return base.fontSize;
  final ratio = base.width / base.fontSize;
  return (maxWidth / (_refCols * ratio)).clamp(base.fontSize, _maxFont);
}

/// 넓은 pane 의 접기 글꼴 — 사람이 고른 크기가 있으면 그것.
double _wideFont(double maxWidth, _CellMetrics base) => termType.value.size ?? _autoFont(maxWidth, base);

/// 터미널 격자와 같은 글꼴·줄 높이 — 설정 미리보기가 실제 화면과 같은 결로 보이게.
TextStyle termTextStyle(double fontSize, {Color? color}) => TextStyle(
  fontFamily: _fontFamily,
  fontFamilyFallback: _fontFallback,
  fontSize: fontSize,
  height: termType.value.lineHeight,
  color: color,
);

/// 설정에서 자동을 끌 때 출발할 크기 — 이 폭의 터미널이 지금 자동으로 쓰는 크기.
double autoTermFont(double width) => _autoFont(width, _CellMetrics(13));

_CellMetrics? _phoneBase;
_CellMetrics? _phoneCell;

/// 폰 화면이 접지 않고 담을 열·줄 — 원본이 이 크기면 넓은 pane 접기 글꼴로 꼭 맞는다. 터미널 보기와 명령 묶음의
/// 전체 화면 보기가 같은 크기를 쥐도록 여기서만 잰다.
(int, int) phoneViewport(double width, double height, {double fontSize = 13}) {
  final base = _phoneBase != null && _phoneBase!.fits(fontSize) ? _phoneBase! : (_phoneBase = _CellMetrics(fontSize));
  final size = _wideFont(width, base);
  final cell = _phoneCell != null && _phoneCell!.fits(size) ? _phoneCell! : (_phoneCell = _CellMetrics(size));
  return (math.max(2, (width / cell.width).floor()), math.max(1, (height / cell.height).floor()));
}

class _CellMetrics {
  factory _CellMetrics(double fontSize) {
    final lineHeight = termType.value.lineHeight;
    final cell = _measure('M', fontSize, lineHeight);
    final width = cell.width;
    final cjkScale = 2 * width / fontSize;
    final cjk = _measure('가', fontSize * cjkScale, lineHeight);
    return _CellMetrics._(
      fontSize,
      lineHeight,
      width,
      cell.height,
      cjkScale,
      cell.computeDistanceToActualBaseline(TextBaseline.alphabetic) -
          cjk.computeDistanceToActualBaseline(TextBaseline.alphabetic),
    );
  }

  _CellMetrics._(
    this.fontSize,
    this.lineHeight,
    this.width,
    this.height,
    this.cjkScale,
    this.cjkDy,
  );

  final double fontSize;

  /// 글자 크기에 곱하는 줄 높이 — 설정의 줄 간격이 바뀌면 같은 크기도 새로 잰다.
  final double lineHeight;
  final double width;
  final double height;

  bool fits(double size) => (fontSize - size).abs() < 0.01 && lineHeight == termType.value.lineHeight;

  /// 한글·한자·가나를 그릴 글자 크기 배율 — 그 글꼴의 1em(글자 한 벌의 폭)이 두 칸이 되게.
  final double cjkScale;

  /// 키운 글자의 바탕선을 칸 글꼴 바탕선에 맞추는 세로 이동.
  final double cjkDy;

  static TextPainter _measure(String text, double fontSize, double lineHeight) => TextPainter(
    text: TextSpan(
      text: text,
      style: TextStyle(
        fontFamily: _fontFamily,
        fontFamilyFallback: _fontFallback,
        fontSize: fontSize,
        height: lineHeight,
      ),
    ),
    textDirection: TextDirection.ltr,
  )..layout();
}

/// 두 칸을 한 벌로 채우는 글자 — 한글·한자·가나·전각. 데스크톱은 D2Coding 이 바탕
/// 글꼴이라 1em 이 곧 두 칸인데, 폰은 칸이 JetBrains(0.6em)라 같은 크기의 한글이 두 칸
/// 상자의 72% 만 차고 「유 우 카」로 벌어졌다(2026-10-05 실기). 게다가 번들 D2Coding 은
/// Nerd Font **Mono** 버전이라 진행 폭이 반(0.5em)이어서 진행 폭으로 가운데 맞추면 글자가
/// 오른쪽으로 밀린다. 그래서 1em 을 두 칸에 맞춰 키우고 칸 왼쪽에서 그린다. 이모지·기호는
/// 제 글꼴의 폭이 맞으니 그대로 둔다.
bool _fillsTwoCells(int r) =>
    (r >= 0x1100 && r <= 0x115f) ||
    (r >= 0x2e80 && r <= 0x303e) ||
    (r >= 0x3041 && r <= 0x33ff) ||
    (r >= 0x3400 && r <= 0x4dbf) ||
    (r >= 0x4e00 && r <= 0x9fff) ||
    (r >= 0xa000 && r <= 0xa4cf) ||
    (r >= 0xa960 && r <= 0xa97f) ||
    (r >= 0xac00 && r <= 0xd7a3) ||
    (r >= 0xf900 && r <= 0xfaff) ||
    (r >= 0xfe30 && r <= 0xfe4f) ||
    (r >= 0xff00 && r <= 0xff60) ||
    (r >= 0xffe0 && r <= 0xffe6) ||
    (r >= 0x20000 && r <= 0x3fffd);

class _Piece {
  _Piece({
    required this.x,
    required this.width,
    required this.painter,
    required this.underline,
    required this.color,
    this.bg,
    this.dx,
    this.dy = 0,
  });

  final double x;
  final double width;
  final TextPainter? painter;
  final bool underline;
  final Color color;
  final Color? bg;

  /// 상자 안 글자 자리. null 이면 진행 폭으로 가운데에 둔다.
  final double? dx;
  final double dy;
}

class _RowLayout {
  _RowLayout(this.pieces, this.generation);
  final List<_Piece> pieces;
  final int generation;

  void paint(Canvas canvas, double y, _CellMetrics m, {bool backgrounds = true, bool text = true}) {
    if (backgrounds) {
      for (final p in pieces) {
        final bg = p.bg;
        if (bg != null) {
          canvas.drawRect(
            Rect.fromLTWH(p.x, y, p.width, m.height),
            Paint()..color = bg,
          );
        }
      }
    }
    if (text) {
      for (final p in pieces) {
        final tp = p.painter;
        if (tp == null) continue;
        // wide 글자는 두 칸 상자 가운데에 — 폴백 글꼴은 정확히 두 배 폭이 아니다.
        final dx =
            p.dx ?? (tp.width < p.width ? (p.width - tp.width) / 2 : 0.0);
        tp.paint(canvas, Offset(p.x + dx, y + p.dy));
        if (p.underline) {
          final uy = y + m.height - 1.5;
          canvas.drawRect(
            Rect.fromLTWH(p.x, uy, p.width, 1),
            Paint()..color = p.color,
          );
        }
      }
    }
  }
}

/// 행 레이아웃을 **행 객체에** 매달아 둔다(Expando) — 서버가 바뀐 행만 새 List 로
/// 보내므로 객체가 같으면 내용도 같다. 행 번호로 들면 지난 줄이 한 줄 늘 때마다 전부
/// 밀려 수천 줄을 다시 잰다. 팔레트·글꼴이 바뀌면 세대를 올려 통째로 버린다.
class _RowCache {
  final _rows = Expando<_RowLayout>();
  TerminalPalette? _palette;
  _CellMetrics? _metrics;
  int _generation = 0;

  _RowLayout layout(List<Run> runs, TerminalPalette palette, _CellMetrics m) {
    if (_palette != palette || _metrics != m) {
      _generation++;
      _palette = palette;
      _metrics = m;
    }
    final cached = _rows[runs];
    if (cached != null && cached.generation == _generation) return cached;
    final built = _build(runs, palette, m, _generation);
    _rows[runs] = built;
    return built;
  }

  static _RowLayout _build(
    List<Run> runs,
    TerminalPalette palette,
    _CellMetrics m,
    int generation,
  ) {
    final pieces = <_Piece>[];
    var col = 0;
    for (final run in runs) {
      final inverse = run.flags & flagInverse != 0;
      var fg = palette.resolve(inverse ? run.bg : run.fg, foreground: !inverse);
      final bgColor = palette.resolve(
        inverse ? run.fg : run.bg,
        foreground: inverse,
      );
      final bgIsDefault = !inverse && run.bg is DefaultColor;
      // 데스크톱(cells.rs)과 같은 순서 — 흐림(SGR 2)은 바탕 쪽으로 55% 섞고 끝(물러나라는
      // 뜻이라 대비 바닥으로 되살리지 않는다). 그 밖에 셀이 스스로 고른 색(256색·트루컬러)만
      // 바탕과의 대비를 바닥까지 끌어올린다 — 기본색·ANSI 16색은 테마가 이미 읽히게 골랐다.
      if (run.flags & flagDim != 0) {
        fg = mixToward(fg, bgColor, 0.55);
      } else if (namesOwnColor(inverse ? run.bg : run.fg)) {
        fg = enforceContrast(fg, bgColor, palette.minContrast);
      }
      final style = TextStyle(
        fontFamily: _fontFamily,
        fontFamilyFallback: _fontFallback,
        fontSize: m.fontSize,
        height: m.lineHeight,
        color: fg,
        fontWeight: run.flags & flagBold != 0
            ? FontWeight.w700
            : FontWeight.w400,
        fontStyle: run.flags & flagItalic != 0
            ? FontStyle.italic
            : FontStyle.normal,
      );
      final cjkStyle = style.copyWith(fontSize: m.fontSize * m.cjkScale);
      final underline = run.flags & flagUnderline != 0;
      final startCol = col;
      final buffer = StringBuffer();
      var bufferCol = col;
      void flush() {
        if (buffer.isEmpty) return;
        pieces.add(
          _Piece(
            x: bufferCol * m.width,
            width: (col - bufferCol) * m.width,
            painter: _painter(buffer.toString(), style),
            underline: underline,
            color: fg,
          ),
        );
        buffer.clear();
      }

      for (final rune in run.text.runes) {
        final w = cellWidth(rune);
        if (w == 2) {
          flush();
          final cjk = _fillsTwoCells(rune);
          pieces.add(
            _Piece(
              x: col * m.width,
              width: 2 * m.width,
              painter: _painter(
                String.fromCharCode(rune),
                cjk ? cjkStyle : style,
              ),
              underline: underline,
              color: fg,
              dx: cjk ? 0 : null,
              dy: cjk ? m.cjkDy : 0,
            ),
          );
          col += 2;
          bufferCol = col;
          continue;
        }
        if (buffer.isEmpty) bufferCol = col;
        buffer.writeCharCode(rune);
        col += w;
      }
      flush();
      if (!bgIsDefault && col > startCol) {
        pieces.insert(
          0,
          _Piece(
            x: startCol * m.width,
            width: (col - startCol) * m.width,
            painter: null,
            underline: false,
            color: fg,
            bg: bgColor,
          ),
        );
      }
    }
    return _RowLayout(pieces, generation);
  }

  static TextPainter _painter(String text, TextStyle style) => TextPainter(
    text: TextSpan(text: text, style: style),
    textDirection: TextDirection.ltr,
  )..layout();
}

class _GridPainter extends CustomPainter {
  _GridPainter({
    required this.grid,
    required this.version,
    required this.palette,
    required this.metrics,
    required this.cache,
    this.icons,
    this.walk,
    this.idle,
    this.walkFrame = 0,
    this.idleFrame = 0,
    this.composing,
    this.images = const {},
  });

  final Map<String, ui.Image> images;
  final GridLines grid;
  final int version;
  final TerminalPalette palette;
  final _CellMetrics metrics;
  final _RowCache cache;
  final IconCache? icons;
  final WalkSheet? walk;
  final WalkSheet? idle;
  final int walkFrame;
  final int idleFrame;

  /// 조합 중인 한글 — 커서 자리에 겹쳐 그린다(아직 pane 에 안 보낸 글).
  final String? composing;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Offset.zero & size, Paint()..color = palette.bg);
    // 스크롤 안에서는 보이는 줄만 — 지난 줄 수천 개를 프레임마다 다 그리면 폰이 버벅인다.
    final clip = canvas.getLocalClipBounds();
    final first = clip.top.isFinite
        ? math.max(0, (clip.top / metrics.height).floor())
        : 0;
    final last = clip.bottom.isFinite
        ? math.min(grid.lines.length, (clip.bottom / metrics.height).ceil() + 1)
        : grid.lines.length;
    final below = grid.images.any((image) => image.z < 0 && images.containsKey(image.id));
    if (below) {
      for (var row = first; row < last; row++) {
        final runs = grid.lines[row];
        if (runs.isEmpty) continue;
        cache.layout(runs, palette, metrics)
            .paint(canvas, row * metrics.height, metrics, text: false);
      }
      _paintImages(canvas, size, below: true);
    }
    for (var row = first; row < last; row++) {
      final runs = grid.lines[row];
      if (runs.isEmpty) continue;
      cache
          .layout(runs, palette, metrics)
          .paint(canvas, row * metrics.height, metrics, backgrounds: !below);
    }
    _paintLinks(canvas, first, last);
    if (grid.cursorVisible && grid.rows > 0) {
      final ime = composing ?? '';
      var cursorCol = grid.cursorCol;
      if (ime.isNotEmpty) {
        cursorCol += _paintComposing(canvas, ime, grid.cursorRow, cursorCol);
      }
      canvas.drawRect(
        Rect.fromLTWH(
          cursorCol * metrics.width,
          grid.cursorRow * metrics.height,
          metrics.width,
          metrics.height,
        ),
        Paint()..color = palette.cursor.withValues(alpha: 0.55),
      );
    }
    _paintImages(canvas, size, below: false);
    _paintSprites(canvas);
  }

  void _paintImages(Canvas canvas, Size size, {required bool below}) {
    Rect cells(ImageCells r) => Rect.fromLTWH(r.col * metrics.width,
        r.row * metrics.height, r.cols * metrics.width, r.rows * metrics.height);
    final bounds = Rect.fromLTWH(0, 0,
        math.min(size.width, grid.cols * metrics.width),
        math.min(size.height, grid.rows * metrics.height));
    final paint = Paint()..filterQuality = FilterQuality.medium;
    for (final slot in grid.images) {
      if ((slot.z < 0) != below) continue;
      final image = images[slot.id];
      if (image == null) continue;
      final box = cells(slot.rect);
      final clip = cells(slot.clip).intersect(bounds);
      if (clip.isEmpty) continue;
      final w = image.width.toDouble(), h = image.height.toDouble();
      var scale = math.min(box.width / w, box.height / h);
      if (!slot.upscale) scale = math.min(scale, 1);
      final dest = Rect.fromCenter(center: box.center, width: w * scale, height: h * scale);
      canvas.save();
      canvas.clipRect(clip);
      canvas.drawImageRect(image, Rect.fromLTWH(0, 0, w, h), dest, paint);
      canvas.restore();
    }
  }

  /// 보이는 줄의 주소에 밑줄 — 데스크톱과 같이 누를 수 있다는 표시. 보이는 줄만 훑는다.
  void _paintLinks(Canvas canvas, int first, int last) {
    if (last <= first) return;
    final paint = Paint()..color = palette.fg.withValues(alpha: 0.45);
    for (final hit in detectLinks(grid.lines, grid.cols, from: first, to: last)) {
      for (final (row, start, end) in hit.segments) {
        canvas.drawRect(
          Rect.fromLTWH(
            start * metrics.width,
            (row + 1) * metrics.height - 1.5,
            (end - start) * metrics.width,
            1,
          ),
          paint,
        );
      }
    }
  }

  /// 조합 중인 글을 커서 자리에 밑줄 친 채 얹는다 — 데스크톱의 IME 조합 표시와 같은
  /// 자리. 차지한 칸 수를 돌려준다(커서는 그 뒤로 간다).
  int _paintComposing(Canvas canvas, String text, int row, int col) {
    var cells = 0;
    for (final r in text.runes) {
      cells += cellWidth(r);
    }
    final x = col * metrics.width;
    final y = row * metrics.height;
    canvas.drawRect(
      Rect.fromLTWH(x, y, cells * metrics.width, metrics.height),
      Paint()..color = palette.fg.withValues(alpha: 0.18),
    );
    // 격자 글자와 같은 칸 배치로 — 한 줄로 이어 그리면 반 폭 한글이 서로 포갠다.
    final layout = _RowCache._build(
      [Run(text, const DefaultColor(), const DefaultColor(), flagUnderline)],
      palette,
      metrics,
      0,
    );
    canvas.save();
    canvas.translate(x, 0);
    layout.paint(canvas, y, metrics);
    canvas.restore();
    return cells;
  }

  /// 데스크톱 `paint_student_overlays` 와 같이 셀 **위**에 얹는다.
  void _paintSprites(Canvas canvas) {
    final icons = this.icons;
    if (icons == null || grid.slots.isEmpty) return;
    final paint = Paint()..filterQuality = FilterQuality.medium;
    for (final s in grid.slots) {
      final box = Rect.fromLTWH(
        s.col * metrics.width,
        s.row * metrics.height,
        s.cols * metrics.width,
        s.rows * metrics.height,
      );
      if (s.motion.startsWith('icon:')) {
        final img = icons.icon(s.motion.substring(5));
        if (img == null) continue;
        // 데스크톱 paint_status_model_icons — 칸 안 가운데, 높이의 72%·폭의 78% 중 작은 쪽.
        final size = math.min(box.height * 0.72, box.width * 0.78);
        canvas.drawImageRect(
          img,
          Rect.fromLTWH(0, 0, img.width.toDouble(), img.height.toDouble()),
          Rect.fromLTWH(
            box.left + (box.width - size) / 2,
            box.top + (box.height - size) / 2,
            size,
            size,
          ),
          Paint()
            ..filterQuality = FilterQuality.medium
            ..colorFilter = ColorFilter.mode(
              harnessLogoColor(s.motion.substring(5), palette.fg),
              BlendMode.srcIn,
            ),
        );
        continue;
      }
      final walking = s.motion == 'walk';
      final frames = (walking ? walk : idle)?.frames;
      if (frames == null || frames.isEmpty) continue;
      final img = frames[(walking ? walkFrame : idleFrame) % frames.length];
      // 그림 비율은 지킨다 — 자리 상자 안에 맞춰 바닥에 세우고 가로는 가운데.
      final iw = img.width.toDouble(), ih = img.height.toDouble();
      final k = math.min(box.width / iw, box.height / ih);
      final dw = iw * k, dh = ih * k;
      canvas.drawImageRect(
        img,
        Rect.fromLTWH(0, 0, iw, ih),
        Rect.fromLTWH(box.left + (box.width - dw) / 2, box.bottom - dh, dw, dh),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_GridPainter old) =>
      old.version != version ||
      old.palette != palette ||
      old.metrics != metrics ||
      old.grid != grid ||
      old.walkFrame != walkFrame ||
      old.idleFrame != idleFrame ||
      old.composing != composing;
}

/// 격자를 그린다. 채우기·핀치는 FillViewer 가 맡는다(그림 모드와 같은 규칙).
class GridCanvas extends StatefulWidget {
  const GridCanvas({
    super.key,
    required this.grid,
    required this.version,
    required this.palette,
    this.fontSize = 13,
    this.contain = false,
    this.onOpenLink,
    this.images = const {},
  });

  final Grid grid;
  final Map<String, ui.Image> images;
  final int version;
  final TerminalPalette palette;
  final double fontSize;

  /// 격자 전체가 칸에 들어가게 줄여 그린다([FillViewer.contain]).
  final bool contain;
  final ValueChanged<String>? onOpenLink;

  @override
  State<GridCanvas> createState() => _GridCanvasState();
}

/// 손가락 세로 이동을 휠 줄로 — 보이는 한 줄 높이만큼 끌 때마다 한 줄. 아래로 끌면 지난 내용이
/// 내려와야 하니 위로 굴린다(양수).
class _WheelDrag {
  double _acc = 0;

  void reset() => _acc = 0;

  void add(double dy, double lineH, void Function(int lines) wheel) {
    _acc += dy;
    final lines = (_acc / lineH).truncate();
    if (lines == 0) return;
    _acc -= lines * lineH;
    wheel(lines);
  }
}

class _GridCanvasState extends State<GridCanvas> {
  final _cache = _RowCache();
  late _CellMetrics _metrics = _CellMetrics(widget.fontSize);

  @override
  void initState() {
    super.initState();
    termType.addListener(_retype);
  }

  @override
  void dispose() {
    termType.removeListener(_retype);
    super.dispose();
  }

  void _retype() => setState(() => _metrics = _CellMetrics(widget.fontSize));

  @override
  void didUpdateWidget(GridCanvas old) {
    super.didUpdateWidget(old);
    if (old.fontSize != widget.fontSize) {
      _metrics = _CellMetrics(widget.fontSize);
    }
  }

  @override
  Widget build(BuildContext context) {
    final grid = widget.grid;
    final cols = math.max(grid.cols, 1);
    final rows = math.max(grid.rows, 1);
    return FillViewer(
      content: Size(cols * _metrics.width, rows * _metrics.height),
      background: widget.palette.bg,
      contain: widget.contain,
      child: _LinkTaps(
        onOpenLink: widget.onOpenLink,
        lines: grid.lines,
        cols: grid.cols,
        metrics: _metrics,
        copyLines: true,
        child: CustomPaint(
          painter: _GridPainter(
            grid: grid,
            version: widget.version,
            palette: widget.palette,
            metrics: _metrics,
            cache: _cache,
            images: widget.images,
          ),
        ),
      ),
    );
  }
}

/// 폰 폭으로 접은 화면. 받은 행을 이 폭의 열 수로 접는다. 세로로만 넘기고, 바닥(입력창)에
/// 붙어 새 줄을 따라간다. 원본 크기를 가져갈지는 [onViewport] 를 받은 쪽(터미널 화면)이 정한다.
class WrappedCanvas extends StatefulWidget {
  const WrappedCanvas({
    super.key,
    required this.grid,
    required this.version,
    required this.palette,
    this.history = const [],
    this.historyVersion = 0,
    this.student,
    this.artServer,
    this.artMachine,
    this.bottomTick = 0,
    this.initialScroll,
    this.fontSize = 13,
    this.composing,
    this.onViewport,
    this.onWheel,
    this.fullScreen = false,
    this.onOpenLink,
    this.images = const {},
  });

  /// 대체 화면(Claude 전체 화면·vim)이다. 지난 줄이 없어 화면보다 짧으면 바닥 대신 위에 붙인다 —
  /// 데스크톱이 크기를 되찾아 칸이 작으면(24×15) 그 줄 수뿐이고, 바닥에 앉히면 위쪽이 통째로 빈다.
  /// 터미널이 대체 화면을 그리는 자리(맨 위)와도 같다.
  final bool fullScreen;
  final ValueChanged<String>? onOpenLink;

  /// 앱이 스스로 굴리는 화면(Claude 전체 화면 — 스크롤백 0)이면 세로 끌기를 지난 줄 넘김 대신
  /// 휠 줄로 넘긴다(양수 = 위, 지난 내용).
  final void Function(int lines)? onWheel;

  /// 조합 중인 한글 — 커서 자리에 겹쳐 보인다(바로 치기).
  final String? composing;

  /// 이 화면이 접지 않고 담을 열·줄 — 원본이 이 크기면 폰 폭 글꼴로 꼭 맞는다. 바뀔 때만 부른다.
  final void Function(int cols, int rows)? onViewport;

  /// 살아 있는 화면. 지난 줄은 `history` 로 따로 받아 꾸밈(스피너·입력상자 판독)은
  /// 살아 있는 화면에만 건다 — 데스크톱도 화면에 보이는 격자만 판독한다.
  final GridLines grid;
  final Map<String, ui.Image> images;
  final List<List<Run>> history;

  /// 지난 줄이 바뀔 때마다 오른다 — 지난 줄 꾸밈은 이 값이 바뀔 때만 다시 한다(수천 줄).
  final int historyVersion;
  final int version;
  final TerminalPalette palette;

  /// 학생 꾸밈(도트·학생색). 셸 화면처럼 학생이 없으면 null.
  final StudentStyle? student;

  /// 캐릭터 그림을 받을 데스크톱과 그 칸이 사는 기기. 없으면 그림 없이 색만 입는다.
  final Server? artServer;
  final String? artMachine;

  /// 값이 바뀌면 맨 아래로 내려간다 — 답장·키를 보낸 순간(터미널이 입력에 바닥으로
  /// 내려가는 것과 같다).
  final int bottomTick;

  /// 검증용 — 내용이 차면 한 번 이만큼(px) 위로 넘긴 상태로 시작한다.
  final double? initialScroll;
  final double fontSize;

  @override
  State<WrappedCanvas> createState() => _WrappedCanvasState();
}

class _WrappedCanvasState extends State<WrappedCanvas> {
  final _cache = _RowCache();
  final _reflow = Reflow();
  final _t0 = DateTime.now();
  Timer? _anim;
  final _scroll = ScrollController();

  /// 바닥에서 떠 있는가 — 떠 있으면 입력상자를 바닥에 붙잡아 둔다.
  bool _away = false;

  /// 아직 안 쓴 초기 넘김 — 넘길 만큼 내용이 차는 첫 프레임에 한 번 쓴다.
  late double? _pendingScroll = widget.initialScroll;

  /// 꾸민 지난 줄 — (historyVersion, 학생) 이 같으면 재사용.
  List<List<Run>>? _histLines;
  List<SpriteSlot> _histSlots = const [];
  int _histVersion = -1;
  String? _histKey;

  @override
  void initState() {
    super.initState();
    iconCache.addListener(_repaint);
    _loadArt();
    termType.addListener(_retype);
    _scroll.addListener(_onScroll);
  }

  @override
  void dispose() {
    _anim?.cancel();
    iconCache.removeListener(_repaint);
    termType.removeListener(_retype);
    _scroll.dispose();
    super.dispose();
  }

  WalkSheet? _walk;
  WalkSheet? _idle;

  /// 걷기와 서 있기를 데스크톱에서 받는다 — 테마·바꾼 그림이 PC 와 같아야 한다. 못 받으면 스피너 글자가 그대로 선다.
  void _loadArt() {
    final (server, slug, machine) = (widget.artServer, widget.student?.slug, widget.artMachine);
    _walk = _idle = null;
    if (server == null || slug == null) return;
    for (final motion in const ['walk', 'idle']) {
      void put(WalkSheet? s) => motion == 'walk' ? _walk = s : _idle = s;
      put(walkSheets.ready(server, slug, machine, motion: motion));
      walkSheets.load(server, slug, machine, motion: motion).then((s) {
        if (!mounted || s == null) return;
        if (server != widget.artServer || slug != widget.student?.slug || machine != widget.artMachine) return;
        setState(() => put(s));
      });
    }
  }

  void _retype() => setState(() {
    _base = _CellMetrics(widget.fontSize);
    _scaled = null;
    _wide = null;
  });

  void _onScroll() {
    final away = _scroll.hasClients && _scroll.offset > 4;
    if (away != _away) setState(() => _away = away);
  }

  void _repaint() {
    if (mounted) setState(() {});
  }

  double get _seconds => DateTime.now().difference(_t0).inMilliseconds / 1000.0;

  /// 스피너 glow 와 도트 걸음은 시간이 움직여야 보인다 — 꾸밈이 살아 있는 동안만 돈다.
  void _setAnimating(bool on) {
    if (on && _anim == null) {
      _anim = Timer.periodic(
        const Duration(milliseconds: 70),
        (_) => _repaint(),
      );
    } else if (!on && _anim != null) {
      _anim!.cancel();
      _anim = null;
    }
  }

  late _CellMetrics _base = _CellMetrics(widget.fontSize);
  _CellMetrics? _scaled;
  _CellMetrics? _wide;
  (int, int)? _reported;
  final _wheel = _WheelDrag();

  @override
  void didUpdateWidget(WrappedCanvas old) {
    super.didUpdateWidget(old);
    if (old.fontSize != widget.fontSize) {
      _base = _CellMetrics(widget.fontSize);
      _scaled = null;
      _wide = null;
    }
    if (old.onViewport != widget.onViewport) _reported = null;
    if (old.artServer != widget.artServer || old.artMachine != widget.artMachine || old.student?.slug != widget.student?.slug) {
      _loadArt();
    }
    if (old.bottomTick != widget.bottomTick && _scroll.hasClients) {
      final tick = widget.bottomTick;
      // Scroll notifications also rebuild AppBar, outside this subtree's build.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && widget.bottomTick == tick && _scroll.hasClients) {
          _scroll.jumpTo(0);
        }
      });
    }
  }

  /// pane 에 맞춰 키울 글꼴 크기. 상한을 넘겨야 채워지는 좁은 pane(맥미니 창을 다섯으로
  /// 쪼갠 30열)은 null — 그때는 기본 글꼴로 폰 폭에 되잇고 늘여 그린다(reflow).
  double? _fitSize(double maxWidth) {
    final paneCols = widget.grid.cols;
    // 사람이 고른 글자 크기는 좁은 칸에서도 그대로다 — 키우면 고른 크기가 칸마다 달라 보인다.
    if (termType.value.size != null || paneCols <= 0 || paneCols >= (maxWidth / _base.width).floor()) {
      return null;
    }
    final ratio = _base.width / _base.fontSize;
    final size = maxWidth / (paneCols * ratio);
    return size > _maxFont ? null : math.max(widget.fontSize, size);
  }

  /// 좁은 pane 에 맞춰 키운 글꼴인가 — 그때는 열 수를 pane 열 수와 **정확히** 맞춘다.
  bool _fitsPane(double maxWidth) => _fitSize(maxWidth) != null;

  _CellMetrics _wideMetrics(double maxWidth) {
    final size = _wideFont(maxWidth, _base);
    final cached = _wide;
    if (cached != null && cached.fits(size)) return cached;
    return _wide = _CellMetrics(size);
  }

  _CellMetrics _metricsFor(double maxWidth) {
    final paneCols = widget.grid.cols;
    final fit = _fitSize(maxWidth);
    if (fit == null) return _wideMetrics(maxWidth);
    var size = fit;
    final cached = _scaled;
    if (cached != null && cached.fits(size)) return cached;
    var m = _CellMetrics(size);
    // 잰 칸 폭은 계산값보다 살짝 넓을 수 있다 — 그러면 pane 열 수가 폭을 넘쳐 한 열이
    // 다음 줄로 밀린다(상태줄이 두 줄, 테두리 밑에 「─」 하나). 넘치지 않을 때까지 줄인다.
    for (
      var i = 0;
      i < 6 && paneCols * m.width > maxWidth && size > widget.fontSize;
      i++
    ) {
      size = math.max(widget.fontSize, size - 0.15);
      m = _CellMetrics(size);
    }
    return _scaled = m;
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final metrics = _metricsFor(constraints.maxWidth);
      // pane 에 맞춘 글꼴이면 열 수도 pane 그대로 — 44칸 줄이 43열에 접히지 않는다.
      final cols = _fitsPane(constraints.maxWidth)
          ? widget.grid.cols
          : math.max(20, (constraints.maxWidth / metrics.width).floor());
      final st = widget.student;
      final slug = st?.slug;
      final animate = TickerMode.valuesOf(context).enabled && !MediaQuery.disableAnimationsOf(context);
      final t = animate ? _seconds : 0.0;
      final live = st == null
          ? widget.grid
          : restyleClaude(
              widget.grid,
              StudentStyle(
                slug: slug,
                name: st.name,
                userName: st.userName,
                accent: st.accent,
                line: st.line,
                bg: st.bg,
                hasWalk: _walk != null,
                hasIdle: _idle != null,
                codex: st.codex,
                session: st.session,
                branch: st.branch,
                project: st.project,
                cwd: st.cwd,
              ),
              t,
              wrapCols: cols,
            );
      final animated = live is StyledGrid && live.animated;
      // 원본이 이 크기가 되면 [_fitSize] 가 같은 글꼴을 고른다.
      final viewport = constraints.hasBoundedHeight
          ? phoneViewport(constraints.maxWidth, constraints.maxHeight, fontSize: widget.fontSize)
          : null;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        if (widget.onWheel != null && _scroll.hasClients && _scroll.offset != 0) {
          _scroll.jumpTo(0);
        }
        final report = widget.onViewport;
        if (report != null && viewport != null && viewport != _reported) {
          _reported = viewport;
          report(viewport.$1, viewport.$2);
        }
        _setAnimating(animated && animate);
        final want = _pendingScroll;
        if (want != null && _scroll.hasClients) {
          final max = _scroll.position.maxScrollExtent;
          if (max >= want) {
            _pendingScroll = null;
            _scroll.jumpTo(want);
          }
        }
      });
      var history = widget.history;
      var historySlots = const <SpriteSlot>[];
      if (st != null && history.isNotEmpty) {
        final key = '${st.slug}/${st.name}/${st.accent.toARGB32()}';
        if (_histLines == null ||
            _histVersion != widget.historyVersion ||
            _histKey != key) {
          final (lines, slots) = restyleHistory(history, st);
          _histLines = lines;
          _histSlots = slots;
          _histVersion = widget.historyVersion;
          _histKey = key;
        }
        history = _histLines!;
        historySlots = _histSlots;
      }
      final view = _reflow.apply(
        CombinedGrid(history, live, historySlots: historySlots),
        cols,
      );
      final walkFrame = _walk?.frameAt(t) ?? 0;
      final idleFrame = _idle?.frameAt(t) ?? 0;
      _GridPainter painter(GridLines g) => _GridPainter(
        grid: g,
        version: widget.version,
        palette: widget.palette,
        metrics: metrics,
        cache: _cache,
        icons: iconCache,
        walk: _walk,
        idle: _idle,
        walkFrame: walkFrame,
        idleFrame: idleFrame,
        composing: widget.composing,
        images: widget.images,
      );
      // 스크롤을 올린 동안은 입력상자부터 화면 끝까지를 바닥에 붙잡아 둔다 — 데스크톱과
      // 같이 지나간 대화를 읽는 중에도 타이핑하는 자리가 제자리에 있다.
      ReflowedGrid? tail;
      if (_away) {
        final top = pinnedInputTop(live.lines);
        if (top != null) {
          tail = _reflow.apply(_TailGrid(live, top), cols);
        }
      }
      final wheel = widget.onWheel;
      final selection =
          DefaultSelectionStyle.of(context).selectionColor ??
          widget.palette.fg.withValues(alpha: 0.3);
      final contentH = math.max(view.rows, 1) * metrics.height;
      final boxH = widget.fullScreen && constraints.hasBoundedHeight
          ? math.max(contentH, constraints.maxHeight)
          : contentH;
      // 스크롤 상자는 내용만큼만 줄어들려 한다 — 느슨한 높이(Row 안 등)에서는 두 줄짜리
      // 상자가 세로 가운데에 떠서 바닥 정렬이 깨진다. 주어진 자리를 통째로 차지시킨다.
      final body = SizedBox.expand(
        child: ColoredBox(
          color: widget.palette.bg,
          child: Stack(
            children: [
              // reverse 라 짧은 내용은 바닥에 앉고, 길면 스크롤 0 이 곧 맨 아래다 — 새 줄이
              // 와도 보던 바닥이 그대로 바닥이다.
              Positioned.fill(
                child: SingleChildScrollView(
                  controller: _scroll,
                  reverse: true,
                  physics: wheel == null
                      ? null
                      : const NeverScrollableScrollPhysics(),
                  // 위로 넘기며 읽을 땐 키보드를 내린다 — 키보드가 화면 반을 먹어
                  // 열 줄밖에 안 보인다. 다시 치려면 아래 칸을 누르면 된다.
                  keyboardDismissBehavior:
                      ScrollViewKeyboardDismissBehavior.onDrag,
                  child: SizedBox(
                    width: constraints.maxWidth,
                    height: boxH,
                    child: _LinkTaps(
                      onOpenLink: widget.onOpenLink,
                      lines: view.lines,
                      cols: cols,
                      metrics: metrics,
                      child: GridSelectable(
                        text: GridText(view.lines, folds: view.folds),
                        cell: Size(metrics.width, metrics.height),
                        color: selection,
                        child: CustomPaint(painter: painter(view)),
                      ),
                    ),
                  ),
                ),
              ),
              if (tail != null)
                Positioned(
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: math.max(tail.rows, 1) * metrics.height,
                  // 붙잡아 둔 입력상자는 스크롤 속 같은 줄의 사본이다 — 고르기는 스크롤 쪽에서만.
                  child: SelectionContainer.disabled(
                    child: _LinkTaps(
                      onOpenLink: widget.onOpenLink,
                      lines: tail.lines,
                      cols: cols,
                      metrics: metrics,
                      child: CustomPaint(painter: painter(tail)),
                    ),
                  ),
                ),
            ],
          ),
        ),
      );
      if (wheel == null) return body;
      // 굴릴 지난 줄이 없는 화면 — 끌기를 앱의 휠로. 키보드를 내리는 것은 스크롤 상자와 같다.
      return GestureDetector(
        onVerticalDragStart: (_) {
          _wheel.reset();
          FocusManager.instance.primaryFocus?.unfocus();
        },
        onVerticalDragUpdate: (d) =>
            _wheel.add(d.delta.dy, metrics.height, wheel),
        child: body,
      );
    },
  );
}

/// 격자 위 손가락 — 주소를 누르면 열기·복사 시트(2026-09-10 지시 「pane 에서 링크 누르면 브라우저
/// 열리거나 복사」). 주소 위에서 시작한 탭만 받는다 — 나머지 탭은 둘레의 선택 영역이 고름을 걷는 몫이다.
/// [copyLines] 면 아무 줄이나 길게 눌러 그 줄을 복사한다(선택 영역이 없는 셸 줄여 보기).
/// 스크롤·핀치는 바깥이 맡는다.
class _LinkTaps extends StatelessWidget {
  const _LinkTaps({
    required this.lines,
    required this.cols,
    required this.metrics,
    required this.child,
    this.copyLines = false,
    this.onOpenLink,
  });

  final List<List<Run>> lines;
  final int cols;
  final _CellMetrics metrics;
  final bool copyLines;
  final ValueChanged<String>? onOpenLink;
  final Widget child;

  (int, int) _cell(Offset p) =>
      ((p.dy / metrics.height).floor(), (p.dx / metrics.width).floor());

  LinkHit? _link(Offset p) {
    final (row, col) = _cell(p);
    return linkAt(lines, cols, row, col);
  }

  @override
  Widget build(BuildContext context) => RawGestureDetector(
    behavior: HitTestBehavior.opaque,
    gestures: {
      _LinkTap: GestureRecognizerFactoryWithHandlers<_LinkTap>(
        _LinkTap.new,
        (r) => r
          ..onLink = _link
          ..onTapUp = (d) {
            final hit = _link(d.localPosition);
            if (hit != null) {
              if (onOpenLink != null) {
                onOpenLink!(hit.url);
              } else {
                showLinkSheet(context, hit.url);
              }
            }
          },
      ),
      if (copyLines)
        LongPressGestureRecognizer:
            GestureRecognizerFactoryWithHandlers<LongPressGestureRecognizer>(
              LongPressGestureRecognizer.new,
              (r) => r.onLongPressStart = (d) {
                final (row, _) = _cell(d.localPosition);
                if (row < 0 || row >= lines.length) return;
                HapticFeedback.selectionClick();
                copyLine(context, lines[row]);
              },
            ),
    },
    child: child,
  );
}

/// 주소 위에 내린 손가락만 탭 경기에 든다.
class _LinkTap extends TapGestureRecognizer {
  LinkHit? Function(Offset local) onLink = (_) => null;

  @override
  bool isPointerAllowed(PointerDownEvent event) =>
      onLink(event.localPosition) != null && super.isPointerAllowed(event);
}

/// 살아 있는 화면의 꼬리(입력상자 위 테두리부터 끝까지) — 붙잡아 둘 부분만 든 격자.
class _TailGrid implements GridLines {
  _TailGrid(this.live, this.top) : lines = live.lines.sublist(top);

  final GridLines live;
  final int top;
  @override
  final List<List<Run>> lines;
  @override
  List<SpriteSlot> get slots => const [];
  @override
  List<GridImage> get images => const [];
  @override
  int get cols => live.cols;
  @override
  int get rows => lines.length;
  @override
  int get cursorRow => live.cursorRow - top;
  @override
  int get cursorCol => live.cursorCol;
  @override
  bool get cursorVisible => live.cursorVisible && live.cursorRow >= top;
}
