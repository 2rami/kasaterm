//! 칸 여백을 프로그램 바탕색으로 잇기 — vim 처럼 화면을 통째로 칠하는 프로그램이 칸 안에서 액자처럼 떠 보이지 않게 한다.

use crate::pane_geometry::PaneRect;
use crate::{gpu, theme};

type Color = Option<[u8; 4]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fill { Automatic, Off, Always }

impl Fill {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::Automatic, "auto", "자동"),
        (Self::Off, "off", "끔"),
        (Self::Always, "always", "항상"),
    ];
}

/// 가장자리 칸의 색 — 프로그램이 칠하지 않은 칸은 `None`.
#[derive(Default)]
pub(crate) struct Edges { left: Vec<Color>, right: Vec<Color>, top: Vec<Color>, bottom: Vec<Color> }

impl Edges {
    pub(crate) fn read(g: &gpu::GpuRenderer, slot: &gpu::PaneSlot<'_>) -> Self {
        let at = |row: usize, col: usize| g.cell_backdrop(slot, row, col);
        let (rows, cols) = (slot.rows.len(), slot.rows.first().map_or(0, Vec::len));
        if rows == 0 || cols == 0 {
            return Self::default();
        }
        Self {
            left: (0..rows).map(|r| at(r, 0)).collect(),
            right: (0..rows).map(|r| at(r, cols - 1)).collect(),
            top: (0..cols).map(|c| at(0, c)).collect(),
            bottom: (0..cols).map(|c| at(rows - 1, c)).collect(),
        }
    }

    /// 가장자리의 절반을 넘게 덮은 한 색. 줄 번호·상태줄 때문에 네 변이 다 같은 프로그램은 드물다.
    pub(crate) fn main_color(&self) -> Color {
        let all: Vec<Color> = [&self.left, &self.right, &self.top, &self.bottom].into_iter().flatten().copied().collect();
        let mut counts = std::collections::HashMap::new();
        for color in all.iter().flatten() {
            *counts.entry(*color).or_insert(0usize) += 1;
        }
        counts.into_iter().max_by_key(|(_, n)| *n).filter(|(_, n)| n * 2 > all.len()).map(|(color, _)| color)
    }
}

/// 이어진 같은 색을 (색, 처음, 끝)으로 묶는다.
fn runs(colors: &[Color]) -> Vec<(Color, usize, usize)> {
    let mut out: Vec<(Color, usize, usize)> = Vec::new();
    for (i, color) in colors.iter().enumerate() {
        match out.last_mut().filter(|run| run.0 == *color) {
            Some(run) => run.2 = i + 1,
            None => out.push((*color, i, i + 1)),
        }
    }
    out
}

/// 머리까지 칠해도 머리 글자가 읽히나.
pub(crate) fn header_reads_on(color: [u8; 4]) -> bool {
    use kasa_gridview::palette::{contrast_of, luminance};
    contrast_of(luminance(color), luminance(theme::text())) >= 3.0
}

pub(crate) struct Frame {
    pub pane: String,
    pub card: PaneRect,
    /// 머리 아랫변.
    pub neck: f32,
    pub body: (f32, f32),
    pub cell: (f32, f32),
    pub grid: (usize, usize),
    pub radius: f32,
    /// 화면을 통째로 쓰는 프로그램이 도는가(대체 화면).
    pub full_screen: bool,
}

/// 카드 모양 안쪽의 한 조각만 칠한다 — 둥근 모서리는 카드가 자른다.
fn piece(g: &mut gpu::GpuRenderer, f: &Frame, (x0, y0, x1, y1): (f32, f32, f32, f32), color: [u8; 4]) {
    let (cx, cy, cw, ch) = f.card.tuple();
    let (x0, y0, x1, y1) = (x0.max(cx), y0.max(cy), x1.min(cx + cw), y1.min(cy + ch));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    g.push_clip(x0, y0, x1 - x0, y1 - y0);
    g.round_rect_fill(cx, cy, cw, ch, f.radius, color);
    g.pop_clip();
}

/// 여백을 칠하고, 가장자리를 다스리는 색이 있으면 돌려준다.
pub(crate) fn paint(g: &mut gpu::GpuRenderer, f: &Frame, slot: &gpu::PaneSlot<'_>, fill: Fill) -> Color {
    if fill == Fill::Automatic && !f.full_screen {
        return None;
    }
    let edges = Edges::read(g, slot);
    let (cx, cy, cw, ch) = f.card.tuple();
    let (right, bottom) = (cx + cw, cy + ch);
    let main = edges.main_color();
    if fill == Fill::Automatic {
        if let Some(color) = main {
            piece(g, f, (cx, f.neck, right, bottom), color);
        }
        return main;
    }
    let ((bx, by), (cell_w, cell_h), (cols, rows)) = (f.body, f.cell, f.grid);
    let (grid_r, grid_b) = (bx + cols as f32 * cell_w, by + rows as f32 * cell_h);
    for (colors, x0, x1) in [(&edges.left, cx, bx), (&edges.right, grid_r, right)] {
        for (color, a, b) in runs(colors) {
            let Some(color) = color else { continue };
            let y0 = if a == 0 { f.neck } else { by + a as f32 * cell_h };
            let y1 = if b == rows { bottom } else { by + b as f32 * cell_h };
            piece(g, f, (x0, y0, x1, y1), color);
        }
    }
    for (colors, y0, y1) in [(&edges.top, f.neck, by), (&edges.bottom, grid_b, bottom)] {
        for (color, a, b) in runs(colors) {
            let Some(color) = color else { continue };
            piece(g, f, (bx + a as f32 * cell_w, y0, bx + b as f32 * cell_w, y1), color);
        }
    }
    main
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_padding_takes_a_color_only_when_it_rules_the_edges() {
        let (ink, bar) = (Some([10, 20, 30, 255]), Some([90, 90, 90, 255]));
        let vim = Edges { left: vec![ink; 40], right: vec![ink; 40], top: vec![ink; 100], bottom: vec![bar; 100] };
        assert_eq!(vim.main_color(), ink, "상태줄이 다른 색이어도 본문 색을 잇는다");
        let shell = Edges { left: vec![None; 40], right: vec![None; 40], top: vec![bar; 100], bottom: vec![None; 100] };
        assert_eq!(shell.main_color(), None, "한 줄만 칠한 화면은 그대로 둔다");
        assert_eq!(runs(&[ink, ink, None, bar]), [(ink, 0, 2), (None, 2, 3), (bar, 3, 4)]);
    }
}
