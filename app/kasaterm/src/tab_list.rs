//! 칸 머리 탭 띠가 넘칠 때 「+N」 단추가 여는 탭 목록 — docs/design.md 「칸 머리 탭 띠」.
//!
//! 띠는 다 들어가지 않는 탭을 통째로 숨긴다. 숨은 탭이 몇 개인지와 그 탭으로 바로 가는 길을 이 목록이 맡는다.
//! 배치는 순수 함수(`layout`)라 그리기와 누름이 같은 rect 를 쓴다.

use super::*;

type Rect = (f32, f32, f32, f32);

pub(crate) struct TabList {
    pub pane: String,
    /// 사람이 휠로 옮긴 첫 줄. `None` 이면 지금 탭이 가운데 오게 연다.
    scroll: Option<usize>,
    wheel_accum: f32,
    /// 직전 프레임의 배치 — 누름·휠이 이것으로 판정한다.
    drawn: Option<Layout>,
}

/// 목록에 그릴 탭들. 그리기 전에 잠금 안에서 뽑아 둔다.
pub(crate) struct Items {
    pub labels: Vec<String>,
    pub marks: Vec<crate::pane_program::TabMark>,
    pub active: usize,
    /// 지금 탭이 일하는 중 — 띠와 같이 그 탭의 얼굴이 걷는다.
    pub busy: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub panel: Rect,
    pub first: usize,
    pub rows: Vec<(usize, Rect)>,
}

/// 단추 바로 아래 4, 단추 왼쪽 끝에 맞춰 연다. 줄 32 · 안 여백 4 · 창 가장자리 8(docs/design.md 「칸 머리 탭 띠」).
/// 창 밖으로 나가면 안쪽으로 당기고, 높이가 모자라면 보이는 줄만 놓는다.
pub(crate) fn layout(anchor: Rect, width: f32, n: usize, active: usize, scroll: Option<usize>, viewport: (f32, f32)) -> Layout {
    let (row_h, pad, margin) = (32.0, 4.0, 8.0);
    let w = width.min((viewport.0 - 2.0 * margin).max(0.0));
    let x = anchor.0.min(viewport.0 - margin - w).max(margin);
    let top = anchor.1 + anchor.3 + 4.0;
    let room = viewport.1 - margin - top - 2.0 * pad;
    let vis = ((room / row_h).floor().max(1.0) as usize).min(n);
    let max_first = n - vis;
    let first = scroll.unwrap_or_else(|| active.saturating_sub(vis / 2)).min(max_first);
    let rows = (first..first + vis)
        .map(|i| (i, (x + pad, top + pad + (i - first) as f32 * row_h, w - 2.0 * pad, row_h)))
        .collect();
    Layout { panel: (x, top, w, vis as f32 * row_h + 2.0 * pad), first, rows }
}

fn inside(r: &Rect, (x, y): (f32, f32)) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

/// 이름 폭에 맞춘 목록 폭 — 200~320.
pub(crate) fn width(g: &mut gpu::GpuRenderer, items: &Items, font: f32) -> f32 {
    let widest = items.labels.iter().map(|l| g.measure_chrome_text(l, font, true)).fold(0.0, f32::max);
    (widest + 12.0 + lead(items) + 8.0 + 12.0 + 8.0).clamp(200.0, 320.0)
}

/// 표 열의 폭 — 얼굴이 하나라도 서면 모든 줄이 얼굴 폭을 비워 이름 시작이 줄마다 같다.
fn lead(items: &Items) -> f32 {
    items.marks.iter().map(|m| crate::render::tab_mark_size(Some(m), theme::ICON_SIZE)).fold(theme::ICON_SIZE, f32::max)
}

pub(crate) fn paint(g: &mut gpu::GpuRenderer, at: &Layout, items: &Items, font: f32, cursor: (f32, f32)) {
    let (px, py, pw, ph) = at.panel;
    round_rect(g, px, py, pw, ph, theme::radius_md(), theme::surface_active());
    let lead = lead(items);
    for (i, r) in &at.rows {
        let (rx, ry, rw, rh) = *r;
        let active = *i == items.active;
        if inside(r, cursor) {
            hover_rect(g, rx, ry, rw, rh, theme::radius_sm());
        }
        let mark = items.marks.get(*i);
        let icon = mark.map_or("terminal", |m| m.icon);
        let size = crate::render::tab_mark_size(mark, theme::ICON_SIZE);
        let busy = mark.is_some_and(|m| m.busy) || (items.busy && active);
        crate::render::draw_tab_mark(g, mark, icon, rx + 12.0 + (lead - size) / 2.0, ry + rh / 2.0, theme::ICON_SIZE, busy, theme::text_dim());
        let text_x = rx + 12.0 + lead + 8.0;
        let label = items.labels.get(*i).map(String::as_str).unwrap_or("");
        let fitted = crate::info::fit_text(g, label, (rx + rw - 12.0 - text_x).max(0.0), font, active);
        g.draw_text(
            text_x,
            ry + (rh - font) / 2.0,
            &fitted,
            gpu::DrawOpts { font_size: font, color: if active { theme::text() } else { theme::text_dim() }, bold: active, italic: false },
        );
        if active {
            g.rect(rx, ry + 8.0, 2.0, rh - 16.0, theme::accent());
        }
    }
    // 위아래로 더 있는 줄 — 휠로 넘긴다.
    let n = items.labels.len();
    if at.first > 0 {
        g.queue_icon("chevron-up", px + pw - 18.0, py + 2.0, 12.0, theme::text_mute());
    }
    if at.first + at.rows.len() < n {
        g.queue_icon("chevron-down", px + pw - 18.0, py + ph - 14.0, 12.0, theme::text_mute());
    }
}

/// 그리기 뒤 이 프레임의 배치를 남긴다. 칸이나 「+N」 단추가 사라졌으면 목록도 닫는다.
/// 그리기는 GPU 를 빌린 채라 `App` 메서드로 못 부른다.
pub(crate) fn note(menu: &mut Option<TabList>, drawn: Option<Layout>) {
    match (menu.as_mut(), drawn) {
        (Some(open), Some(at)) => open.drawn = Some(at),
        (Some(_), None) => *menu = None,
        _ => {}
    }
}

impl App {
    /// 「+N」 단추 — 같은 칸의 목록이 열려 있으면 닫는다.
    pub(crate) fn toggle_tab_list(&mut self, pane: &str) {
        if self.tab_list.as_ref().is_some_and(|m| m.pane == pane) {
            self.tab_list = None;
        } else {
            self.handle_menu = None;
            self.tab_list = Some(TabList { pane: pane.to_string(), scroll: None, wheel_accum: 0.0, drawn: None });
        }
        self.chrome_dirty = true;
    }

    pub(crate) fn tab_list_items(&self) -> Option<Items> {
        let pane_id = &self.tab_list.as_ref()?.pane;
        let ws = self.ws.lock().unwrap();
        let pane = ws.panes.get(pane_id)?;
        let mut labels = self.pane_tab_labels(&ws, pane_id, pane);
        labels.resize(pane.tabs.len(), String::new());
        let marks = self.pane_tab_marks(&ws, pane_id, pane);
        Some(Items { labels, marks, active: pane.active_tab, busy: self.pane_is_busy(pane_id) })
    }

    pub(crate) fn tab_list_scroll(&self) -> Option<usize> {
        self.tab_list.as_ref()?.scroll
    }

    /// 목록이 열려 있으면 누름은 목록 몫이다 — 줄이면 그 탭으로 가고, 밖이면 닫기만 한다.
    pub(crate) fn tab_list_press(&mut self) -> bool {
        let Some(menu) = self.tab_list.take() else { return false };
        self.chrome_dirty = true;
        let pick = menu.drawn.as_ref().and_then(|at| at.rows.iter().find(|(_, r)| inside(r, self.cursor_px)).map(|(i, _)| *i));
        if let Some(index) = pick {
            self.tab_list_choose(&menu.pane, index);
        }
        true
    }

    /// 목록에서 고른 탭으로 가고 칸에 초점을 준다.
    pub(crate) fn tab_list_choose(&mut self, pane_id: &str, index: usize) {
        {
            let mut ws = self.ws.lock().unwrap();
            if let Some(pane) = ws.panes.get_mut(pane_id) {
                pane.active_tab = index.min(pane.tabs.len().saturating_sub(1));
                pane.dirty = true;
            }
        }
        self.focus_pane(pane_id);
        self.handoff_ime_to_active_surface();
        self.chrome_dirty = true;
    }

    pub(crate) fn tab_list_wheel(&mut self, dy: f32, n: usize) -> bool {
        let cursor = self.cursor_px;
        let Some(menu) = self.tab_list.as_mut() else { return false };
        let Some(at) = menu.drawn.as_ref() else { return false };
        if !inside(&at.panel, cursor) {
            return false;
        }
        let row_h = at.rows.first().map_or(32.0, |(_, r)| r.3);
        menu.wheel_accum += dy;
        let steps = (menu.wheel_accum / row_h).trunc() as i64;
        if steps != 0 {
            menu.wheel_accum -= steps as f32 * row_h;
            let max_first = n.saturating_sub(at.rows.len());
            menu.scroll = Some((at.first as i64 - steps).clamp(0, max_first as i64) as usize);
            self.chrome_dirty = true;
        }
        true
    }

    pub(crate) fn tab_list_key(&mut self, event: &KeyEvent) -> bool {
        if self.tab_list.is_none() || !event.state.is_pressed() {
            return false;
        }
        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
            self.tab_list = None;
            self.chrome_dirty = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: (f32, f32) = (1200.0, 800.0);

    #[test]
    fn opens_under_the_button_and_stays_inside_the_window() {
        let at = layout((100.0, 40.0, 40.0, 26.0), 240.0, 5, 0, None, VIEW);
        assert_eq!(at.panel, (100.0, 70.0, 240.0, 5.0 * 32.0 + 8.0));
        assert_eq!(at.rows.len(), 5);
        assert_eq!(at.rows[0], (0, (104.0, 74.0, 232.0, 32.0)));
        let near_edge = layout((1150.0, 40.0, 40.0, 26.0), 240.0, 5, 0, None, VIEW);
        assert_eq!(near_edge.panel.0 + near_edge.panel.2, VIEW.0 - 8.0);
    }

    #[test]
    fn a_long_list_shows_only_what_fits_and_keeps_the_active_tab() {
        let at = layout((100.0, 40.0, 40.0, 26.0), 240.0, 60, 50, None, VIEW);
        let vis = at.rows.len();
        assert!(vis < 60);
        assert!(at.panel.1 + at.panel.3 <= VIEW.1 - 8.0);
        assert!(at.rows.iter().any(|(i, _)| *i == 50), "active tab scrolled out");
        let end = layout((100.0, 40.0, 40.0, 26.0), 240.0, 60, 0, Some(999), VIEW);
        assert_eq!(end.rows.last().map(|(i, _)| *i), Some(59));
    }

    #[test]
    fn the_mark_column_widens_only_for_a_drawable_face() {
        let mark = |who: Option<&str>| crate::pane_program::TabMark { icon: "terminal", who: who.map(str::to_string), ..Default::default() };
        let items = |marks| Items { labels: Vec::new(), marks, active: 0, busy: false };
        assert_eq!(lead(&items(vec![mark(None), mark(None)])), theme::ICON_SIZE);
        // 이름만 있고 그릴 얼굴이 없는 학생(테마에 없음)은 로고·아이콘으로 서니 열을 넓히지 않는다.
        assert_eq!(lead(&items(vec![mark(Some("테마에 없는 학생"))])), theme::ICON_SIZE);
    }

    #[test]
    fn a_tiny_window_still_offers_one_row() {
        let at = layout((10.0, 40.0, 40.0, 26.0), 240.0, 3, 2, None, (150.0, 60.0));
        assert_eq!(at.rows.len(), 1);
        assert!(at.panel.2 <= 150.0 - 2.0 * 8.0);
    }
}
