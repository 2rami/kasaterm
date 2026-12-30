//! 한 칸을 크게 보는 동안 그 오른쪽에 서는 띠 — 되돌리는 단추와 가려진 칸의 얼굴.
//!
//! 크게 본 칸만 그리면 처음부터 칸이 하나인 방과 똑같아 보인다. 띠는 칸 자리(`App::pane_area`)에서 폭을 떼어 서므로 칸을 덮지 않는다.
use super::*;
use crate::room_row::{Person, Seat};

type Rect = (f32, f32, f32, f32);

const W: f32 = 46.0;
const SEAT: f32 = 36.0;
const GAP: f32 = 4.0;
/// 되돌리는 단추와 얼굴 사이.
const PART: f32 = 10.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Restore,
    Pane(String),
    /// 다 못 세운 칸의 수. 누르면 모두 보이게 되돌린다.
    More(usize),
}

/// 띠 안의 자리들. `top` 은 칸의 위쪽 끝, `bottom` 은 아래쪽 끝이다.
fn spots(x: f32, top: f32, bottom: f32, hidden: &[String]) -> Vec<(Spot, Rect)> {
    let mut out = vec![(Spot::Restore, (x, top, SEAT, SEAT))];
    let first = top + SEAT + PART;
    let fit = (((bottom - first + GAP) / (SEAT + GAP)).floor().max(0.0)) as usize;
    let shown = if hidden.len() <= fit { hidden.len() } else { fit.saturating_sub(1) };
    let at = |i: usize| (x, first + i as f32 * (SEAT + GAP), SEAT, SEAT);
    out.extend(hidden[..shown].iter().enumerate().map(|(i, id)| (Spot::Pane(id.clone()), at(i))));
    if shown < hidden.len() && fit > 0 { out.push((Spot::More(hidden.len() - shown), at(shown))); }
    out
}

fn inside(r: Rect, at: (f32, f32)) -> bool {
    at.0 >= r.0 && at.0 < r.0 + r.2 && at.1 >= r.1 && at.1 < r.1 + r.3
}

/// 얼굴 왼쪽에 그 칸의 이름. 아래로 내면 다음 얼굴을 덮는다.
fn name_tag(g: &mut gpu::GpuRenderer, title: &str, seat: Rect) {
    const H: f32 = 26.0;
    if title.is_empty() { return; }
    crate::layer::with(g, crate::layer::Layer::Tooltip, |g| {
        let text = crate::screenread::clip_px(g, title, 12.0, false, 260.0);
        let w = g.measure_chrome_text(&text, 12.0, false) + 20.0;
        let (x, y) = (seat.0 - 8.0 - w, seat.1 + (seat.3 - H) * 0.5);
        panel_rect_outlined(g, x, y, w, H, theme::radius_sm(), theme::surface());
        g.draw_text(x + 10.0, y + 6.5, &text, gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: false, italic: false });
    });
}

/// 띠를 그리고 누를 자리를 돌려준다. `area` 는 띠를 뗀 칸 자리, `people` 은 가려진 칸을 배치 나무의 차례로.
pub(crate) fn paint(g: &mut gpu::GpuRenderer, area: Rect, people: &[Person], cursor: (f32, f32)) -> Vec<(Spot, Rect)> {
    let inset = theme::PANE_CARD_GAP;
    let ids: Vec<String> = people.iter().map(|p| p.pane.clone()).collect();
    let spots = spots(area.0 + area.2 + (W - inset - SEAT) * 0.5, area.1 + inset, area.1 + area.3 - inset, &ids);
    for (spot, rect) in &spots {
        let hover = inside(*rect, cursor);
        g.hover_pointer |= hover;
        let plate = theme::lerp(theme::window_ground(), theme::text(), if hover { 0.18 } else { 0.1 });
        match spot {
            Spot::Restore => {
                g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, 11.0, plate);
                g.queue_icon("minimize", rect.0 + 10.0, rect.1 + 10.0, 16.0, theme::text());
                g.icon_tip(*rect, crate::icon_tooltip::Tip::name("원래 배치로"));
            }
            Spot::Pane(id) => {
                let Some(person) = people.iter().find(|p| p.pane == *id) else { continue };
                // 도는 칸은 걷는 그림이 말한다. 그림표는 사람을 부르거나 끝난 칸에만.
                let mark = person.mark().filter(|_| person.signal.is_some());
                crate::room_row::cell(g, *rect, person, mark.as_ref(), Seat { hover, ..Default::default() });
                if hover { name_tag(g, &person.title, *rect); }
            }
            Spot::More(n) => {
                g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, 11.0, plate);
                let text = format!("+{n}");
                let w = g.measure_chrome_text(&text, 12.0, true);
                g.draw_text(rect.0 + (rect.2 - w) * 0.5, rect.1 + 11.0, &text, gpu::DrawOpts { font_size: 12.0, color: theme::text(), bold: true, italic: false });
            }
        }
    }
    spots
}

impl App {
    /// 크게 본 칸에 가려진 칸들. 배치 나무의 차례다.
    pub(crate) fn zoom_hidden(&self) -> Vec<String> {
        let (Some(zoomed), Some(tree)) = (self.live_zoom(), self.pty_layout.as_ref()) else { return Vec::new() };
        tree.leaves().into_iter().filter(|leaf| *leaf != zoomed).map(str::to_owned).collect()
    }

    /// 칸 자리에서 띠가 떼어 가는 폭.
    pub(crate) fn zoom_strip_w(&self) -> f32 {
        if self.zoom_hidden().is_empty() { 0.0 } else { W }
    }

    /// 확대를 푸는 길이 여럿이라(나누기·칸 닫기·방 옮기기) 띠가 서거나 걷힌 것을 여기서 보고 격자를 다시 맞춘다.
    pub(crate) fn settle_zoom_strip(&mut self) {
        let shown = !self.zoom_hidden().is_empty();
        if std::mem::replace(&mut self.zoom_strip_shown, shown) == shown { return; }
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.chrome_dirty = true;
    }

    /// 띠를 눌렀으면 `true`. 얼굴이면 그 칸으로 크게 보기가 옮겨 간다.
    pub(crate) fn zoom_strip_click(&mut self, at: (f32, f32)) -> bool {
        let Some(spot) = self.zoom_strip_rects.iter().find(|(_, r)| inside(*r, at)).map(|(spot, _)| spot.clone()) else { return false };
        match spot {
            Spot::Restore | Spot::More(_) => self.set_zoom(None),
            Spot::Pane(id) => { self.focus_pane(&id); }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> { (0..n).map(|i| format!("%{i}")).collect() }

    #[test]
    fn every_hidden_pane_gets_a_seat_below_the_restore_button() {
        let all = spots(100.0, 10.0, 600.0, &ids(3));
        assert_eq!(all.iter().map(|(spot, _)| spot.clone()).collect::<Vec<_>>(),
            [Spot::Restore, Spot::Pane("%0".into()), Spot::Pane("%1".into()), Spot::Pane("%2".into())]);
        assert!(all.windows(2).all(|pair| pair[1].1.1 >= pair[0].1.1 + pair[0].1.3), "seats overlap");
    }

    #[test]
    fn panes_that_do_not_fit_are_counted_and_nothing_leaves_the_strip() {
        for bottom in [40.0, 90.0, 140.0, 220.0, 400.0] {
            let all = spots(0.0, 10.0, bottom, &ids(9));
            assert!(all[1..].iter().all(|(_, r)| r.1 + r.3 <= bottom), "{bottom}: {all:?}");
            let seated = all.iter().filter(|(spot, _)| matches!(spot, Spot::Pane(_))).count();
            let more = all.iter().find_map(|(spot, _)| if let Spot::More(n) = spot { Some(*n) } else { None });
            if all.len() > 1 { assert_eq!(seated + more.unwrap_or(0), 9, "{bottom}"); }
        }
    }
}
