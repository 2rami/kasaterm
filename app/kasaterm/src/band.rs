//! 도구 막대(창 맨 윗줄 띠) 숨기기 — 신호등·사이드바 단추, 탭을 위에 둔 배치면 방 탭이 앉는 줄. 맥 본창만.
//!
//! 숨기면 내용이 창 위 끝까지 올라가고, 커서가 띠가 있던 위 끝에 닿으면 내용은 그대로 둔 채 띠만 위에 떠서 나타난다 —
//! 올릴 때마다 칸 크기가 바뀌면 도는 프로그램이 매번 화면을 다시 그린다.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::{App, gpu, theme};

type Rect = (f32, f32, f32, f32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Band {
    /// 늘 보인다. 내용은 띠 아래에서 시작한다.
    Shown,
    /// 숨었다. 내용이 창 위 끝까지 올라간다.
    Hidden,
    /// 숨긴 채로 내용 위에 잠깐 떠 있다.
    Over,
}

static BAND: AtomicU8 = AtomicU8::new(Band::Shown as u8);

pub(crate) fn now() -> Band {
    match BAND.load(Ordering::Relaxed) {
        1 => Band::Hidden,
        2 => Band::Over,
        _ => Band::Shown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode { Always, Hover, Hidden }

impl Mode {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::Always, "always", "항상"),
        (Self::Hover, "hover", "마우스를 올릴 때"),
        (Self::Hidden, "hidden", "숨김"),
    ];
}

/// 위 끝에서 이만큼 안에 닿으면 편다.
const REACH: f32 = 5.0;
/// 편 뒤에는 이만큼 벗어나야 접는다 — 가장자리에서 깜빡이지 않게.
const LEAVE: f32 = 10.0;

/// 커서가 띠를 부르는 자리에 있나. `rects` 는 폈을 때 띠가 차지하는 자리다.
fn calls(rects: &[Rect], over: bool, (x, y): (f32, f32)) -> bool {
    y >= 0.0 && rects.iter().any(|r| {
        let (side, reach) = if over { (LEAVE, r.3 + LEAVE) } else { (0.0, REACH) };
        x >= r.0 - side && x < r.0 + r.2 + side && y < reach
    })
}

fn state(mode: Mode, flipped: bool, called: bool) -> Band {
    match (mode, flipped) {
        (Mode::Always, false) | (Mode::Hover | Mode::Hidden, true) => Band::Shown,
        (Mode::Hover, false) if called => Band::Over,
        _ => Band::Hidden,
    }
}

impl App {
    /// 폈을 때 띠가 차지하는 자리 — 위에 탭을 둔 배치는 창 너비, 아니면 신호등·단추 묶음과 사이드바 맨 윗줄.
    pub(crate) fn band_rects(&self) -> Vec<Rect> {
        let h = crate::band_h();
        if self.tabs_on_top {
            let width = self.window.as_ref().map_or(0.0, |w| w.inner_size().width as f32 / self.effective_scale());
            return vec![(0.0, 0.0, width, h)];
        }
        let tree = self.file_tree_toggle_rect();
        let (x, w) = (self.tab_strip_x(), self.tab_strip_w());
        if self.sidebar_on_right() {
            let width = self.window.as_ref().map_or(0.0, |win| win.inner_size().width as f32 / self.effective_scale());
            let left = (tree.0 - 12.0).min(if w > 0.0 { x } else { width });
            return vec![(0.0, 0.0, crate::TRAFFIC_LIGHT_WIDTH + 12.0, h), (left, 0.0, width - left, h)];
        }
        let lead = (0.0, 0.0, tree.0 + tree.2 + 12.0, h);
        if w <= 0.0 {
            vec![lead]
        } else if x <= 0.0 {
            vec![(0.0, 0.0, w.max(lead.2), h)]
        } else {
            vec![lead, (x, 0.0, w, h)]
        }
    }

    /// 잠깐 떠 있는 띠가 이 자리를 덮나 — 덮인 내용은 눌리지 않아야 한다.
    pub(crate) fn band_covers(&self, (x, y): (f32, f32)) -> bool {
        now() == Band::Over && self.band_rects().iter().any(|r| x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3)
    }

    /// 설정과 커서에 띠를 맞춘다. 내용이 설 자리가 바뀌었으면 `true` — 부른 쪽이 칸 크기를 다시 맞춘다.
    pub(crate) fn sync_band(&mut self) -> bool {
        let was = now();
        // 띠의 탭을 끄는 동안 접으면 놓을 자리가 사라진다.
        let holding = was == Band::Over && (!self.pressed_pointer_buttons.is_empty() || self.room_rename.editing.is_some());
        let called = holding || calls(&self.band_rects(), was == Band::Over, self.cursor_px);
        let mode = if cfg!(target_os = "macos") && !self.lite { self.pane_options.toolbar } else { Mode::Always };
        let next = state(mode, self.band_flipped, called);
        if next == was {
            return false;
        }
        BAND.store(next as u8, Ordering::Relaxed);
        self.chrome_dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        (next == Band::Shown) != (was == Band::Shown)
    }

    /// 「도구 막대 보이기」 — 숨긴 띠는 다시 부를 때까지 펴 두고, 늘 보이던 띠는 숨긴다. 설정은 그대로다.
    pub(crate) fn toggle_band(&mut self) {
        self.band_flipped = !self.band_flipped;
        self.chrome_dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

/// 떠 있는 띠의 바탕.
pub(crate) fn paint(g: &mut gpu::GpuRenderer, rects: &[Rect], fill: [u8; 4]) {
    for &(x, y, w, h) in rects {
        // 창 가장자리에 닿는 쪽 모서리는 창 밖으로 밀어 안쪽 아래 모서리만 둥글린다.
        let r = theme::radius_md();
        let edge = theme::edge_on(fill);
        g.round_rect_fill(x - r - 1.0, y - r - 1.0, w + r + 2.0, h + r + 2.0, r, edge);
        g.round_rect_fill(x - r, y - r, w + r, h + r, r, fill);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_comes_at_the_top_edge_and_leaves_a_little_later() {
        let rects = [(0.0, 0.0, 200.0, 52.0)];
        assert!(calls(&rects, false, (90.0, 2.0)));
        assert!(!calls(&rects, false, (90.0, 20.0)), "내용을 누르러 가는 길에는 안 편다");
        assert!(!calls(&rects, false, (400.0, 2.0)), "띠가 서지 않는 자리의 위 끝");
        assert!(calls(&rects, true, (90.0, 58.0)));
        assert!(!calls(&rects, true, (90.0, 64.0)));
        assert!(!calls(&rects, true, (-1.0, -1.0)), "커서가 창을 떠났다");
    }

    #[test]
    fn calling_the_toolbar_turns_the_setting_around() {
        assert_eq!(state(Mode::Always, false, false), Band::Shown);
        assert_eq!(state(Mode::Always, true, true), Band::Hidden);
        assert_eq!((state(Mode::Hover, false, false), state(Mode::Hover, false, true)), (Band::Hidden, Band::Over));
        assert_eq!(state(Mode::Hidden, false, true), Band::Hidden);
        assert_eq!((state(Mode::Hover, true, false), state(Mode::Hidden, true, false)), (Band::Shown, Band::Shown));
    }
}
