//! 떠 있는 칸·빠른 터미널에서 글자 고르기와 복사·붙여넣기. 규칙은 본창 칸과 같다 — 끌면 고르고, 두 번 누르면 낱말, 세 번
//! 누르면 줄이다. 마우스를 받는 프로그램에는 누름을 넘기고, ⇧ 를 누르면 우리가 고른다.

use super::*;
use std::time::Duration;
use kasa_gridview::overlay::Selection;

type Cell = (u16, u16);

/// 두 번째 누름을 낱말로 치는 사이.
const AGAIN: Duration = Duration::from_millis(400);

#[derive(Default)]
pub(super) struct Picking {
    pub(super) shown: Option<Selection>,
    /// 누른 채 끄는 중인 처음 칸.
    anchor: Option<Cell>,
    /// 누름을 넘겨준 프로그램이 보고 있는 칸.
    lent: Option<Cell>,
    last: Option<(Instant, Cell, u8)>,
    /// 지금 화면에 그린 줄 — 고른 글은 보이는 그대로 복사한다.
    pub(super) rows: Arc<Vec<Vec<crate::GridCell>>>,
}

impl Picking {
    /// 같은 칸을 잇달아 누른 횟수(1~3).
    fn count(&mut self, cell: Cell, now: Instant) -> u8 {
        let n = match self.last {
            Some((at, was, n)) if was == cell && now.saturating_duration_since(at) < AGAIN => n % 3 + 1,
            _ => 1,
        };
        self.last = Some((now, cell, n));
        n
    }
}

impl AuxTerminal {
    /// 커서 밑의 칸. `clamp` 면 본문 밖으로 끌고 나간 손을 가장자리 칸으로 본다.
    fn cell_under(&self, clamp: bool) -> Option<Cell> {
        let (cols, rows) = self.grid_cells();
        let (x, y) = (self.cursor_px.0 - self.cell_left(), self.cursor_px.1 - self.cell_top());
        let (cw, ch) = (self.gpu.cell_w.max(1.0), self.gpu.cell_h.max(1.0));
        if !clamp && (x < 0.0 || y < 0.0 || x >= f32::from(cols) * cw || y >= f32::from(rows) * ch) {
            return None;
        }
        let at = |v: f32, step: f32, max: u16| ((v / step).max(0.0) as u16).min(max.saturating_sub(1));
        Some((at(x, cw, cols), at(y, ch, rows)))
    }
}

impl App {
    /// 본문을 눌렀다. 본문 밖이면 `false`.
    pub(super) fn aux_pick_start(&mut self, idx: usize) -> bool {
        let Some((cell, pane)) = self.aux.terminals.get(idx).and_then(|t| Some((t.cell_under(false)?, t.pane_id.clone()))) else { return false };
        let lend = self.pane_takes_mouse(&pane);
        if lend {
            self.send_mouse_sgr(&pane, 0, cell.0, cell.1, true);
        }
        let Some(t) = self.aux.terminals.get_mut(idx) else { return false };
        let picking = &mut t.picking;
        (picking.shown, picking.anchor, picking.lent) = (None, None, lend.then_some(cell));
        if !lend {
            let count = picking.count(cell, Instant::now());
            match picking.rows.get(usize::from(cell.1)).filter(|_| count > 1) {
                Some(row) => {
                    let (from, to) = if count == 2 { Self::word_span(row, cell.0.into()) } else { (0, row.len().saturating_sub(1) as u16) };
                    picking.shown = Some(Selection { anchor: (from, cell.1), end: (to, cell.1) });
                }
                None => picking.anchor = Some(cell),
            }
        }
        t.redraw();
        true
    }

    pub(super) fn aux_pick_move(&mut self, idx: usize) {
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        let Some(cell) = t.cell_under(true) else { return };
        if let Some(anchor) = t.picking.anchor {
            let shown = Selection { anchor, end: cell };
            if t.picking.shown != Some(shown) {
                t.picking.shown = Some(shown);
                t.redraw();
            }
        } else if t.picking.lent.is_some_and(|was| was != cell) {
            t.picking.lent = Some(cell);
            let pane = t.pane_id.clone();
            self.send_mouse_sgr(&pane, 32, cell.0, cell.1, true);
        }
    }

    pub(super) fn aux_pick_end(&mut self, idx: usize) {
        let copy = self.terminal_prefs.copy_on_selection;
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        if let Some(cell) = t.picking.lent.take() {
            let pane = t.pane_id.clone();
            self.send_mouse_sgr(&pane, 0, cell.0, cell.1, false);
            return;
        }
        t.picking.anchor = None;
        if t.picking.shown.is_some_and(|s| s.anchor == s.end) {
            t.picking.shown = None;
            t.redraw();
        } else if copy {
            self.aux_copy(idx);
        }
    }

    /// 화면이 바뀌면 고른 자리의 글도 바뀐다 — 치거나 굴리면 고른 것을 놓는다.
    pub(super) fn aux_unpick(&mut self, idx: usize) {
        if let Some(t) = self.aux.terminals.get_mut(idx).filter(|t| t.picking.shown.is_some()) {
            t.picking.shown = None;
            t.redraw();
        }
    }

    /// 고른 글을 복사한다. 고른 것이 없으면 `false`.
    pub(super) fn aux_copy(&mut self, idx: usize) -> bool {
        let Some(text) = self.aux.terminals.get(idx).and_then(|t| Some(crate::extract_selection(&t.picking.rows, t.picking.shown?))) else { return false };
        if text.is_empty() {
            return true;
        }
        if crate::verification_run() {
            if let Some(path) = std::env::var_os("KASATERM_TEST_COPY_PATH") {
                let _ = std::fs::write(path, text);
            }
        } else if let Err(error) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)) {
            eprintln!("[kasaterm] clipboard write failed: {error}");
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_presses_on_one_cell_count_up_and_start_over() {
        let (mut picking, start) = (Picking::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!([0, 150, 300, 450].map(|ms| picking.count((3, 1), at(ms))), [1, 2, 3, 1]);
        assert_eq!(picking.count((4, 1), at(500)), 1, "다른 칸이면 처음부터");
        assert_eq!(picking.count((4, 1), at(1200)), 1, "쉬었다 누르면 처음부터");
    }
}
