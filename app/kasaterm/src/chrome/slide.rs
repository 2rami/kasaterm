//! 사이드바 여닫기 — 칸 묶음이 미끄러지고 터미널 격자는 한 번만 맞춘다. 값은 `motion.rs`.
use super::super::*;
use crate::motion::{self, Slide};
use crate::pane_geometry::PaneRect;
use std::time::{Duration, Instant};

impl App {
    /// 사이드바·칸 움직임이 도는 중인가 — 도는 동안 펌프가 8ms 로 장면을 부른다.
    pub(crate) fn motion_running(&self) -> bool {
        self.sidebar_slide.is_some() || self.info.navigation.glide.moving() || self.pane_motion.moving()
            || crate::render::sidebar_rows_fading()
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

    pub(crate) fn toggle_sidebar(&mut self) {
        if self.lite {
            return;
        }
        let now = Instant::now();
        let from = self.sidebar_slide.map_or(if self.sidebar_visible { 1.0 } else { 0.0 }, |s| s.open_at(now));
        let opening = !self.sidebar_slide.map_or(self.sidebar_visible, |s| s.opening);
        // 파일트리 칼럼은 미끄러지는 끝을 따라가지 않아 칸 묶음 밑에 덮여 버린다 — 그때는 바로 바꾼다.
        let at_once = motion::reduced() || self.tabs_on_top || self.window.is_none() || self.file_tree_col_w() > 0.0;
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
