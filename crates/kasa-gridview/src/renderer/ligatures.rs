use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;

use kasa_cells::{Atlas, AtlasEntry, CellInstance, Ligature, LigatureShaper, Shaper};
use kasa_cells::atlas::LigatureGlyphKey;
use kasa_screen::Cell;

use crate::CellSpan;
use crate::images::InlineSlot;

use super::{GridRenderer, Typography};

const BOLD: u16 = 1 << 8;
const ITALIC: u16 = 1 << 9;
const START: u16 = 1 << 10;
const MAX_CACHED_ROWS: usize = 1024;
const MAX_CACHED_RUNS: usize = 4096;

/// Overlays painted separately from the cell grid, in display coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LigatureOverlays {
    blocked: Vec<CellSpan>,
}

impl LigatureOverlays {
    pub fn block(&mut self, row: u16, start: u16, end: u16) {
        if start < end {
            self.blocked.push(CellSpan { row, col_start: start, col_end: end });
        }
    }

    pub fn block_images(
        &mut self,
        images: &[InlineSlot],
        (left, top): (f32, f32),
        (cw, ch): (f32, f32),
        rows: usize,
    ) {
        for image in images {
            let ((x, y, w, h), (cx, cy, clip_w, clip_h)) = (image.rect, image.clip);
            let x0 = x.max(cx);
            let y0 = y.max(cy);
            let x1 = (x + w).min(cx + clip_w);
            let y1 = (y + h).min(cy + clip_h);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let start = (((x0 - left) / cw) + 0.001).floor() as u16;
            let end = (((x1 - left) / cw) - 0.001).ceil() as u16;
            let first = (((y0 - top) / ch) + 0.001).floor() as u16;
            let last = ((((y1 - top) / ch) - 0.001).ceil() as u16).min(rows as u16);
            for row in first..last {
                self.block(row, start, end);
            }
        }
    }
}

#[derive(Debug)]
pub(super) struct StyledLigature {
    pub(super) columns: Range<usize>,
    shape: Arc<Ligature>,
    bold: bool,
    italic: bool,
}

struct ShapeCache<T, const CAPACITY: usize> {
    entries: HashMap<Arc<[u16]>, Arc<[T]>>,
    order: VecDeque<Arc<[u16]>>,
}

impl<T, const CAPACITY: usize> Default for ShapeCache<T, CAPACITY> {
    fn default() -> Self {
        Self { entries: HashMap::new(), order: VecDeque::new() }
    }
}

impl<T, const CAPACITY: usize> ShapeCache<T, CAPACITY> {
    fn get_or_insert_with(&mut self, key: &[u16], shape: impl FnOnce() -> Vec<T>) -> Arc<[T]> {
        if let Some(hit) = self.entries.get(key) {
            return hit.clone();
        }
        let value: Arc<[T]> = shape().into();
        if self.order.len() == CAPACITY {
            if let Some(old) = self.order.pop_front() {
                self.entries.remove(&old);
            }
        }
        let key: Arc<[u16]> = Arc::from(key);
        self.order.push_back(key.clone());
        self.entries.insert(key, value.clone());
        value
    }
}

pub(super) struct LigatureCache {
    shaper: LigatureShaper,
    supports: [bool; 4],
    pub(super) style: (bool, bool),
    rows: ShapeCache<StyledLigature, MAX_CACHED_ROWS>,
    // A changing timestamp or line number invalidates the row without
    // changing the operators elsewhere in it.
    runs: ShapeCache<Arc<Ligature>, MAX_CACHED_RUNS>,
    line: Vec<u16>,
    text: String,
}

impl LigatureCache {
    pub(super) fn new(shaper: &Shaper, typography: Typography) -> Option<Self> {
        let supports = std::array::from_fn(|i| shaper.supports_ligatures(i & 2 != 0, i & 1 != 0));
        supports.iter().any(|&enabled| enabled).then(|| Self {
            shaper: LigatureShaper::default(),
            supports,
            style: (typography.bold, typography.italic),
            rows: ShapeCache::default(),
            runs: ShapeCache::default(),
            line: Vec::new(),
            text: String::new(),
        })
    }

    pub(super) fn row(
        &mut self, shaper: &Shaper, cells: &[Cell], row: u16,
        overlays: &LigatureOverlays, selection: Option<&Range<usize>>, links: &[CellSpan],
    ) -> Arc<[StyledLigature]> {
        encode_row(&mut self.line, cells, row, overlays, selection, links, self.supports, self.style);
        self.rows.get_or_insert_with(&self.line, || {
            let mut shaped = Vec::new();
            let mut start = 0;
            while start < self.line.len() {
                let first = self.line[start];
                if first == 0 {
                    start += 1;
                    continue;
                }
                let end = self.line[start + 1..].iter().position(|&cell| cell == 0 || cell & START != 0)
                    .map_or(self.line.len(), |offset| start + 1 + offset);
                if end - start > 1 {
                    let encoded = &self.line[start..end];
                    let (bold, italic) = (first & BOLD != 0, first & ITALIC != 0);
                    let run = self.runs.get_or_insert_with(encoded, || {
                        self.text.clear();
                        self.text.extend(encoded.iter().map(|&cell| char::from(cell as u8)));
                        self.shaper.shape(shaper, &self.text, bold, italic).into_iter().map(Arc::new).collect()
                    });
                    shaped.extend(run.iter().map(|shape| StyledLigature {
                        columns: (start + shape.columns.start)..(start + shape.columns.end),
                        shape: shape.clone(),
                        bold,
                        italic,
                    }));
                }
                start = end;
            }
            shaped
        })
    }
}

fn same_style(a: &Cell, b: &Cell) -> bool {
    a.fg == b.fg && a.bg == b.bg && a.bold == b.bold && a.italic == b.italic
        && a.inverse == b.inverse && a.dim == b.dim && a.underline == b.underline
        && a.link == b.link
}

fn encode_row(
    encoded: &mut Vec<u16>, cells: &[Cell], row: u16, overlays: &LigatureOverlays,
    selection: Option<&Range<usize>>,
    links: &[CellSpan], supports: [bool; 4], (allow_bold, allow_italic): (bool, bool),
) {
    encoded.clear();
    let blocked: Vec<_> = overlays.blocked.iter().filter(|span| span.row == row).collect();
    let linked: Vec<_> = links.iter().filter(|span| span.row == row).collect();
    let contains = |span: &&CellSpan, col: u16| (span.col_start..span.col_end).contains(&col);
    let mut previous: Option<(&Cell, bool, bool)> = None;
    for (col, cell) in cells.iter().enumerate() {
        let bold = cell.bold && allow_bold;
        let italic = cell.italic && allow_italic;
        let face = usize::from(bold) * 2 + usize::from(italic);
        // Grid cells carry one scalar, without grapheme or bidi metadata.
        // Keep shaping to single-column code text and leave fallback ink,
        // spacers, emoji and the image/IME overlay paths to the cell renderer.
        if !cell.ch.is_ascii_graphic() || cell.hidden || !supports[face]
            || blocked.iter().any(|span| contains(span, col as u16))
        {
            encoded.push(0);
            previous = None;
            continue;
        }
        let selected = selection.is_some_and(|columns| columns.contains(&col));
        let linked = linked.iter().any(|span| contains(span, col as u16));
        let start = previous.is_none_or(|(prev, was_selected, was_linked)| {
            selected != was_selected || linked != was_linked || !same_style(prev, cell)
        });
        encoded.push(cell.ch as u16 | (u16::from(bold) * BOLD)
            | (u16::from(italic) * ITALIC) | (u16::from(start) * START));
        previous = Some((cell, selected, linked));
    }
    encoded.truncate(encoded.iter().rposition(|&cell| cell != 0).map_or(0, |last| last + 1));
}

impl GridRenderer {
    pub fn set_ligatures(&mut self, enabled: bool) {
        if self.ligatures_enabled == enabled {
            return;
        }
        self.ligatures_enabled = enabled;
        self.refresh_ligature_cache();
        self.pane_cells.clear();
    }

    pub fn ligatures_active(&self) -> bool {
        self.ligature_cache.is_some()
    }

    pub(super) fn refresh_ligature_cache(&mut self) {
        self.ligature_cache = self.ligatures_enabled
            .then(|| LigatureCache::new(&self.shaper, self.typography)).flatten();
    }
}

impl LigatureCache {
    pub(super) fn draw(
        &mut self, (atlas, device, queue, shaper): (&mut Atlas, &wgpu::Device, &wgpu::Queue, &Shaper),
        out: &mut Vec<CellInstance>, ligature: &StyledLigature, size_px: u32,
        (cell_x, baseline): (f32, f32), span_width: f32, color: [f32; 4],
    ) -> Option<f32> {
        let first = out.len();
        let size = size_px as f32;
        let mut left: f32 = 0.0;
        let mut right = ligature.shape.advance_em * size;
        for glyph in &ligature.shape.glyphs {
            let key = LigatureGlyphKey { id: glyph.id, size_px, bold: ligature.bold, italic: ligature.italic };
            let Some(AtlasEntry { uv_min, uv_max, px_w, px_h, bearing_x, bearing_y, .. }) =
                atlas.get_or_bake_ligature(device, queue, shaper, &mut self.shaper, key)
            else {
                continue;
            };
            let x = glyph.x_em * size + bearing_x as f32;
            left = left.min(x);
            right = right.max(x + px_w as f32);
            out.push(CellInstance {
                cell_px: [x, baseline - glyph.y_em * size - bearing_y as f32, px_w as f32, px_h as f32],
                uv_min,
                uv_max,
                fg_rgba: color,
                ..Default::default()
            });
        }
        if atlas.ran_out_this_frame() || out.len() == first {
            out.truncate(first);
            return None;
        }
        // Fit the entire substitution to its source columns. Overhangs can
        // cross an interior cell edge but cannot touch the next style/run.
        let fit = span_width / (right - left);
        let mut ink_end: f32 = cell_x;
        for quad in &mut out[first..] {
            quad.cell_px[0] = cell_x + (quad.cell_px[0] - left) * fit;
            quad.cell_px[2] *= fit;
            ink_end = ink_end.max(quad.cell_px[0] + quad.cell_px[2]);
        }
        Some(ink_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_screen::Color;

    fn cells(text: &str) -> Vec<Cell> {
        text.chars().map(|ch| Cell { ch, ..Cell::blank() }).collect()
    }

    fn jetbrains() -> Shaper {
        let font = include_bytes!("../../../../mobile/assets/fonts/JetBrainsMonoNerdFontMono-Regular.ttf");
        Shaper::from_bytes(font.to_vec(), 0).unwrap()
    }

    fn columns(groups: &[StyledLigature]) -> Vec<std::ops::Range<usize>> {
        groups.iter().map(|liga| liga.columns.clone()).collect()
    }

    #[test]
    fn contextual_ligatures_keep_source_columns_and_follow_scrolled_rows() {
        let shaper = jetbrains();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let row = cells("a->b != => z");
        let plain = LigatureOverlays::default();
        let first = cache.row(&shaper, &row, 0, &plain, None, &[]);
        assert_eq!(columns(&first), [1..3, 5..7, 8..10]);
        assert!(Arc::ptr_eq(&first, &cache.row(&shaper, &row, 5, &plain, None, &[])));
    }

    #[test]
    fn repeated_text_reuses_its_shape_at_a_new_column() {
        let shaper = jetbrains();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let overlays = LigatureOverlays::default();
        let first = cache.row(&shaper, &cells("42 ->"), 0, &overlays, None, &[]);
        let next = cache.row(&shaper, &cells("317 ->"), 1, &overlays, None, &[]);
        assert_eq!(first[0].columns, 3..5);
        assert_eq!(next[0].columns, 4..6);
        assert!(Arc::ptr_eq(&first[0].shape, &next[0].shape));
    }

    #[test]
    fn a_single_ligature_glyph_covers_both_source_cells() {
        let font = include_bytes!("../../../../mobile/assets/fonts/Pretendard-Regular.otf");
        let shaper = Shaper::from_bytes(font.to_vec(), 0).unwrap();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let row = cache.row(&shaper, &cells("a -> z"), 0, &LigatureOverlays::default(), None, &[]);
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].columns, 2..4);
        assert_eq!(row[0].shape.glyphs.len(), 1);
    }

    #[test]
    fn mirror_palette_preserves_ligatures_and_respects_semantic_colors() {
        let shaper = jetbrains();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let mut row = cells("-> ->");
        let source = crate::SourcePalette { fg: [20, 40, 60], bg: [230, 240, 250] };
        for cell in &mut row {
            cell.fg = Color::Rgb(20, 40, 60);
            cell.bg = Color::Rgb(230, 240, 250);
        }
        row[4].fg = Color::Idx(1);
        let overlays = LigatureOverlays::default();
        let raw = cache.row(&shaper, &row, 0, &overlays, None, &[]);
        let adapted: Vec<_> = row.iter().map(|cell| crate::adapt_to_viewer(cell, Some(&source)).into_owned()).collect();
        let viewer = cache.row(&shaper, &adapted, 0, &overlays, None, &[]);
        assert_eq!(viewer.len(), 1);
        assert_eq!(viewer[0].columns, 0..2);
        assert!(Arc::ptr_eq(&raw, &viewer));
    }

    #[test]
    fn cursor_selection_link_and_search_highlight_split_the_run() {
        let shaper = jetbrains();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let mut row = cells("-> -> -> -> -> ->");
        row[10].inverse = true;
        row[13].fg = Color::Idx(1);
        row[15].italic = true;
        let mut overlays = LigatureOverlays::default();
        overlays.block(0, 0, 1);
        let links = [CellSpan { row: 0, col_start: 6, col_end: 7 }];
        assert!(cache.row(&shaper, &row, 0, &overlays, Some(&(4..5)), &links).is_empty());
        assert_eq!(columns(&cache.row(&shaper, &row, 1, &overlays, None, &links)), [0..2, 3..5, 6..8]);
    }

    #[test]
    fn font_style_preferences_apply_to_substituted_glyphs() {
        let shaper = jetbrains();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let mut row = cells("->");
        for cell in &mut row {
            cell.bold = true;
            cell.italic = true;
        }
        let overlays = LigatureOverlays::default();
        let styled = cache.row(&shaper, &row, 0, &overlays, None, &[]);
        assert!(styled[0].bold && styled[0].italic);
        cache.style = (false, false);
        let plain = cache.row(&shaper, &row, 0, &overlays, None, &[]);
        assert!(!plain[0].bold && !plain[0].italic);
    }

    #[test]
    fn wide_emoji_preedit_and_inline_images_keep_their_cells() {
        let shaper = jetbrains();
        let mut cache = LigatureCache::new(&shaper, Typography::default()).unwrap();
        let row = cells("한\0글\0界\0🙂\0-> -> ->");
        let mut overlays = LigatureOverlays::default();
        overlays.block(2, 12, 13);
        let image = InlineSlot {
            key: "fixture".into(), path: String::new(),
            rect: (22.5, 12.0, 1.5, 18.0), clip: (0.0, 0.0, 30.0, 30.0),
            fit: crate::images::InlineFit::Contain, below: false, previewable: false,
        };
        overlays.block_images(&[image], (0.0, 0.0), (1.5, 6.0), 4);
        let with_overlays = cache.row(&shaper, &row, 2, &overlays, None, &[]);
        assert_eq!(with_overlays.len(), 1);
        assert_eq!(with_overlays[0].columns, 8..10);
        assert_eq!(columns(&cache.row(&shaper, &row, 1, &overlays, None, &[])), [8..10, 11..13, 14..16]);
        assert_eq!(row[6].ch, '🙂');
        assert_eq!(row[7].ch, '\0');
    }
}
