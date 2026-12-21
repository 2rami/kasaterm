//! 크게 보기 창의 공통 틀 — 그림·PDF(`image_preview`)와 음성·영상(`media_preview`)이 같은 모양과 손을 쓴다.
//! 뒤를 덮고 머리 줄(이름 · 창 채우기 · 닫기), 가운데 어두운 무대, 아래 조작 줄. 바깥을 누르면 닫고, 무대를 두 번
//! 누르면 창을 채운다.

use super::{contains, Frame, Point, Rect};
use crate::inline_media::card::label;
use crate::{gpu, theme};
use std::time::{Duration, Instant};

pub(crate) const TITLE: f32 = 44.0;
pub(crate) const BAR: f32 = 56.0;
/// 무대 바탕 — 비율이 달라 남는 자리가 판 색에 떠 보이지 않고 액자처럼 읽힌다.
pub(crate) const STAGE: [u8; 4] = [8, 8, 10, 255];
/// 아래 줄 조작이 다 들어가는 폭.
const MIN_W: f32 = 480.0;
const DOUBLE: Duration = Duration::from_millis(350);

pub(crate) struct Chrome {
    pub outer: Rect,
    pub stage: Rect,
    /// 아래 조작 줄의 세로 가운데.
    pub mid: f32,
    pub close: Rect,
    pub fill: Option<Rect>,
    radius: f32,
}

/// 처음 열 크기와 최소 크기. `aspect` 비율의 무대를 앱 창 85% 안에 맞추고, `cap`(논리 px)이 있으면 그보다 키우지
/// 않는다 — 작은 그림은 제 크기 창으로 열린다.
pub(crate) fn sizes(size: Point, aspect: Point, cap: Option<Point>) -> (Point, Point) {
    let (aw, ah) = (aspect.0.max(1.0), aspect.1.max(1.0));
    let (max_w, max_h) = (size.0 * 0.85, (size.1 * 0.85 - TITLE - BAR).max(1.0));
    let mut scale = (max_w / aw).min(max_h / ah);
    if let Some(cap) = cap {
        scale = scale.min((cap.0 / aw).min(cap.1 / ah));
    }
    let stage = (aw * scale, (ah * scale).max(160.0));
    ((stage.0.max(MIN_W), stage.1 + TITLE + BAR), (MIN_W - 60.0, TITLE + 180.0 + BAR))
}

impl Frame {
    /// 덮개·판·머리 줄을 그리고 무대 자리를 돌려준다. 머리 단추는 부르는 쪽이 제 동작에 묶는다.
    pub(crate) fn paint_sheet(
        &mut self,
        g: &mut gpu::GpuRenderer,
        size: Point,
        (preferred, minimum): (Point, Point),
        cursor: Point,
        name: &str,
        fillable: bool,
    ) -> Chrome {
        let outer = self.layout(size, Some(preferred), minimum);
        g.rect(0.0, 0.0, size.0, size.1, theme::with_alpha(theme::bg(), 170));
        let radius = if self.fill { 8.0 } else { 12.0 };
        g.round_rect_fill(outer.0, outer.1, outer.2, outer.3, radius, theme::surface());
        use crate::{icon_tooltip::Tip, native_controls::icon_button, shortcuts::Shortcut};
        let right = outer.0 + outer.2 - 8.0;
        let close = icon_button(g, (right - 32.0, outer.1 + 6.0, 32.0, 32.0), cursor, "x", Default::default());
        g.icon_tip(close, Tip::shortcut("닫기", Shortcut::Named(Shortcut::ESCAPE)));
        let fill = fillable.then(|| {
            let icon = if self.fill { "minimize" } else { "maximize" };
            let r = icon_button(g, (close.0 - 36.0, outer.1 + 6.0, 32.0, 32.0), cursor, icon, Default::default());
            g.icon_tip(r, Tip::name(if self.fill { "원래 크기로 (F)" } else { "창 채우기 (F)" }));
            r
        });
        let title_right = fill.unwrap_or(close).0 - 8.0;
        label(g, (outer.0 + 16.0, outer.1 + 13.0, (title_right - outer.0 - 16.0).max(0.0), 18.0), name, 13.0, theme::text(), true);
        let stage = (outer.0, outer.1 + TITLE, outer.2, (outer.3 - TITLE - BAR).max(0.0));
        g.rect(stage.0, stage.1, stage.2, stage.3, STAGE);
        Chrome { outer, stage, mid: outer.1 + outer.3 - BAR / 2.0, close, fill, radius }
    }

    /// 판 테·초점 테·모서리 손잡이 — 무대와 조작을 다 그린 뒤 맨 위에.
    pub(crate) fn finish_sheet(&self, g: &mut gpu::GpuRenderer, chrome: &Chrome, cursor: Point, focus: Option<Rect>) {
        let (x, y, w, h) = chrome.outer;
        g.round_rect_stroke(x, y, w, h, chrome.radius, 1.0, theme::with_alpha(theme::edge_on(theme::surface()), 70));
        if let Some(r) = focus {
            crate::native_controls::focus_ring(g, r);
        }
        self.paint_grip(g, cursor);
    }

    /// 판 둘레 8px 밖 — 크기 조절 손잡이 자리는 뺀다.
    pub(crate) fn outside(&self, point: Point) -> bool {
        self.rect().is_some_and(|(x, y, w, h)| !contains((x - 8.0, y - 8.0, w + 16.0, h + 16.0), point))
    }
}

/// 무대 누름 두 번 — 350ms 안, 4px 안이면 창 채우기.
#[derive(Default)]
pub(crate) struct Clicks(Option<(Instant, Point)>);

impl Clicks {
    pub(crate) fn double(&mut self, point: Point) -> bool {
        match self.0.take() {
            Some((at, p)) if at.elapsed() < DOUBLE && (p.0 - point.0).hypot(p.1 - point.1) <= 4.0 => true,
            _ => {
                self.0 = Some((Instant::now(), point));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_opens_at_its_own_ratio_inside_most_of_the_window() {
        let (open, _) = sizes((1100.0, 900.0), (1280.0, 720.0), None);
        assert_eq!(open.0, 1100.0 * 0.85);
        assert!((open.0 / (open.1 - TITLE - BAR) - 16.0 / 9.0).abs() < 0.01, "{open:?}");
        let (tall, _) = sizes((1100.0, 900.0), (720.0, 1280.0), None);
        assert_eq!(tall.1, 900.0 * 0.85, "a portrait stage fills the height");
        assert_eq!(tall.0, MIN_W, "but keeps room for the control row");
    }

    #[test]
    fn a_small_picture_opens_at_its_own_size() {
        let (open, minimum) = sizes((1100.0, 900.0), (600.0, 400.0), Some((600.0, 400.0)));
        assert_eq!(open, (600.0, 400.0 + TITLE + BAR));
        assert!(minimum.0 <= open.0 && minimum.1 <= open.1);
    }

    #[test]
    fn only_two_close_presses_fill() {
        let mut clicks = Clicks::default();
        assert!(!clicks.double((10.0, 10.0)));
        assert!(clicks.double((12.0, 11.0)));
        assert!(!clicks.double((12.0, 11.0)), "a third press starts over");
        assert!(!clicks.double((40.0, 11.0)), "a far press is a new first press");
    }
}
