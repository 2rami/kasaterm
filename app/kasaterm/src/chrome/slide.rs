//! 사이드바 여닫기 — 칸 묶음이 미끄러지고 터미널 격자는 한 번만 맞춘다. 값은 `motion.rs`.
use super::super::*;
use crate::motion::{self, Slide};
use crate::pane_geometry::PaneRect;
use std::time::{Duration, Instant};
use winit::event::{MouseScrollDelta, TouchPhase};

/// 옆으로 쓰는 손가락 하나의 여정.
#[derive(Default)]
pub(crate) struct SwipeTravel {
    x: f32,
    last: Option<Instant>,
    spent: bool,
}

impl SwipeTravel {
    /// 이만큼 쓸어야 여닫는다 — 세로로 굴리다 섞인 옆걸음에 사이드바가 튀지 않게.
    const REACH: f32 = 70.0;
    /// 이보다 쉬었으면 새로 쓰는 것이다. 손을 뗀 뒤 밀려오는 관성은 이 안에 이어진다.
    const REST: Duration = Duration::from_millis(180);

    /// 옆으로 쓰는 중이면 `Some(이번에 넘긴 쪽)` — 오른쪽 `Some(true)`, 왼쪽 `Some(false)`, 아직이면 `Some(None)`.
    pub(crate) fn add(&mut self, (dx, dy): (f32, f32), started: bool, now: Instant) -> Option<Option<bool>> {
        if started || self.last.is_none_or(|last| now.saturating_duration_since(last) > Self::REST) {
            *self = Self::default();
        }
        if dx.abs() <= dy.abs() * 2.0 {
            self.x = 0.0;
            return None;
        }
        self.last = Some(now);
        self.x += dx;
        if self.spent || self.x.abs() < Self::REACH {
            return Some(None);
        }
        self.spent = true;
        Some(Some(self.x > 0.0))
    }
}

/// 휠 한 칸 — 한 칸이면 넘어간다.
pub(crate) const NOTCH: f32 = SwipeTravel::REACH;

impl App {
    /// 사이드바·칸 움직임이 도는 중인가 — 도는 동안 펌프가 8ms 로 장면을 부른다.
    pub(crate) fn motion_running(&self) -> bool {
        self.sidebar_slide.is_some() || self.info.navigation.glide.moving() || self.info.navigation.device_turning() || self.pane_motion.moving() || self.scroll_glides.moving()
    }

    /// 사이드바 움직임이 다 가라앉을 때까지(최대 1초) 장면을 그린다. 검증 리그가 사람처럼 접히고 펴진 뒤의 자리를
    /// 보고 다음을 누르게 한다 — 접히는 중에는 아래 머리가 아직 화면 밖일 수 있다.
    pub(crate) fn settle_sidebar_motion(&mut self) {
        let until = Instant::now() + Duration::from_secs(1);
        while self.motion_running() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(8));
            self.chrome_dirty = true;
            self.render_frame();
        }
    }

    /// 사이드바가 펴진 정도 — 0 닫힘, 1 열림. 미끄러지는 중이면 그 사이.
    pub(crate) fn sidebar_open_k(&self) -> f32 {
        match self.sidebar_slide {
            Some(slide) => slide.open_at(self.info.navigation.glide.now()),
            None if self.sidebar_visible => 1.0,
            None => 0.0,
        }
    }

    /// 사이드바 위에서는 옆 기기로 넘기고, 칸 위에서 두 손가락으로 옆으로 쓸면 그쪽으로 사이드바를 밀거나 당긴다. 옆으로 굴릴 것이 있는 칸(그림·문서) 위에서는 그 칸 몫이다.
    pub(crate) fn sidebar_swipe(&mut self, delta: &MouseScrollDelta, phase: TouchPhase) -> bool {
        use crate::pane_options::Swipe;
        if self.turn_cell_tab(delta, phase == TouchPhase::Started) || self.sidebar_device_swipe(delta, phase == TouchPhase::Started) {
            return true;
        }
        let MouseScrollDelta::PixelDelta(p) = delta else { return false };
        let held = self.modifiers.alt_key();
        if self.lite || self.tabs_on_top || match self.pane_options.sidebar_swipe {
            Swipe::Off => true,
            Swipe::Plain => held,
            Swipe::Option => !held,
        } {
            return false;
        }
        let (x, y) = self.cursor_px;
        let sideways = self.px_to_pane_cell(x, y).is_some_and(|(pane, ..)| {
            self.ws.lock().is_ok_and(|ws| ws.panes.get(&pane).is_some_and(|pane| pane.term().is_none()))
        });
        if sideways {
            return false;
        }
        let Some(crossed) = self.swipe_travel.add((p.x as f32, p.y as f32), phase == TouchPhase::Started, Instant::now()) else { return false };
        if let Some(right) = crossed {
            let open = right != self.sidebar_on_right();
            if open != self.sidebar_slide.map_or(self.sidebar_visible, |slide| slide.opening) {
                self.toggle_sidebar();
            }
        }
        true
    }

    pub(crate) fn toggle_sidebar(&mut self) {
        if self.lite {
            return;
        }
        let now = Instant::now();
        let from = self.sidebar_slide.map_or(if self.sidebar_visible { 1.0 } else { 0.0 }, |s| s.open_at(now));
        let opening = !self.sidebar_slide.map_or(self.sidebar_visible, |s| s.opening);
        // 파일트리 칼럼은 미끄러지는 끝을 따라가지 않아 칸 묶음 밑에 덮여 버린다 — 그때는 바로 바꾼다.
        let at_once = motion::still() || self.tabs_on_top || self.window.is_none() || self.file_tree_col_w() > 0.0;
        if at_once {
            self.sidebar_slide = None;
            self.sidebar_visible = opening;
        } else {
            self.sidebar_slide = Some(Slide::new(opening, from, now));
            // 닫을 때는 끝날 때까지 열린 배치를 지킨다 — 사이드바 내용이 제자리에서 덮이고,
            // 격자는 끝난 뒤에 한 번 넓힌다(`settle_sidebar_slide`).
            if opening {
                self.sidebar_visible = true;
            }
        }
        if self.sidebar_visible == opening {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.save_ui_state();
        }
        self.chrome_dirty = true;
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }

    /// 미끄러짐이 끝났으면 닫힌 상태로 접고 격자를 넓힌다. 장면마다 그리기 전에 부른다.
    pub(crate) fn settle_sidebar_slide(&mut self, now: Instant) {
        let Some(slide) = self.sidebar_slide else { return };
        self.chrome_dirty = true;
        if !slide.done(now) {
            return;
        }
        self.sidebar_slide = None;
        if !slide.opening && self.sidebar_visible {
            self.sidebar_visible = false;
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.save_ui_state();
        }
    }

    /// 미끄러지는 동안 사이드바 칼럼이 칠해지는 폭. 내용은 열린 폭 그대로 배치하고 여기까지만 보인다.
    pub(crate) fn sidebar_paint_w(&self, tab_strip_w: f32) -> f32 {
        if self.sidebar_slide.is_none() {
            return tab_strip_w;
        }
        (tab_strip_w * self.sidebar_open_k()).round()
    }

    /// 칸 사각을 미끄러지는 칸 묶음에 맞춘다. 미끄러지지 않으면 그대로.
    pub(crate) fn slid_card(&self, card: PaneRect) -> PaneRect {
        if self.sidebar_slide.is_none() {
            return card;
        }
        let area = self.pane_area().bounds();
        let left = area.x;
        let right = area.x + area.w;
        let slid_left = left - self.tab_strip_w() * (1.0 - self.sidebar_open_k());
        // 오른쪽 사이드바는 칸 묶음의 오른쪽 끝을 따라간다 — 좌우를 뒤집어 같은 식으로 늘린다.
        if self.sidebar_on_right() {
            let (x, w) = motion::stretch_x(left + right - card.x - card.w, card.w, left, right, slid_left);
            return PaneRect { x: left + right - x - w, w, ..card };
        }
        let (x, w) = motion::stretch_x(card.x, card.w, left, right, slid_left);
        PaneRect { x, w, ..card }
    }

    /// 사이드바 토글 단추 — 미끄러지는 동안 열린 자리와 닫힌 자리 사이를 같은 정도로 오간다.
    pub(crate) fn sidebar_toggle_slid(&self, home: f32, open_w: f32) -> (f32, f32, f32, f32) {
        let open = super::sidebar_button_rect(0.0, open_w, home, false);
        if self.sidebar_slide.is_none() {
            return open;
        }
        let closed = super::sidebar_button_rect(0.0, 0.0, home, false);
        let k = self.sidebar_open_k();
        (closed.0 + (open.0 - closed.0) * k, open.1, open.2, open.3)
    }
}

#[cfg(test)]
mod swipe_tests {
    use super::*;

    #[test]
    fn only_a_clear_sideways_swipe_crosses_and_only_once() {
        let (mut travel, start) = (SwipeTravel::default(), Instant::now());
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(travel.add((-30.0, -90.0), true, start), None, "세로로 굴리며 섞인 옆걸음");
        assert_eq!(travel.add((-40.0, 2.0), false, at(10)), Some(None));
        assert_eq!(travel.add((-40.0, 0.0), false, at(20)), Some(Some(false)));
        assert_eq!(travel.add((-90.0, 0.0), false, at(150)), Some(None), "관성으로 이어지는 동안은 한 번뿐");
        assert_eq!(travel.add((80.0, 0.0), false, at(600)), Some(Some(true)), "쉬었다 다시 쓸면 새로 센다");
    }
}
