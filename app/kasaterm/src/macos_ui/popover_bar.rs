//! 하단바의 팝오버 — 계정 메뉴와 하단바 칸(사용량·터널·크롬·포트·예약·기기·쪽지·덮어도 마저 하기·클립보드)을
//! 맥에서 NSPopover 로 띄운다. 상태 모델과 누름 처리는 Windows 와 같은 것을 쓴다.
//! 내용은 그리는 판 옆(`account_popover.rs`·`statusbar/appkit.rs`)에서 같은 모델로 짓는다.

use super::popover::Edge;
use super::popovers::{Act, Tagger, Want, Which};
use crate::App;

impl App {
    /// 하단바 계정 메뉴. 닫혀 있으면 None.
    pub(crate) fn account_pop_want(&self, tags: &mut Tagger) -> Option<Want> {
        if !self.account_menu {
            return None;
        }
        let window = self.window.clone()?;
        let anchor = self.bar_pop_anchor(self.account_menu_anchor?);
        let room = self.bar_pop_room(&window, anchor);
        let content = self.account_menu_content(tags, room.fit as u32);
        Some(Want { window, anchor, edge: edge_of(anchor), identity: "account".into(), content, acts: tags.take() })
    }

    /// 하단바 칸 팝오버. 닫혀 있으면 None.
    pub(crate) fn statusbar_pop_want(&self, tags: &mut Tagger) -> Option<Want> {
        let (kind, chip) = self.statusbar.popover?;
        let window = self.window.clone()?;
        let anchor = self.bar_pop_anchor(chip);
        let room = self.bar_pop_room(&window, anchor);
        let content = crate::statusbar::appkit::content(&self.statusbar, &self.info.view, tags, room)?;
        // 칸 종류가 같으면 같은 판 — 사용량 숫자가 바뀌어도 그 자리에서 내용만 바뀐다.
        Some(Want { window, anchor, edge: edge_of(anchor), identity: format!("{kind:?}"), content, acts: tags.take() })
    }

    /// 판에서 누른 것 — 그리던 판의 누름과 같은 동작으로 보낸다.
    pub(crate) fn bar_pop_act(&mut self, act: Act) {
        match act {
            Act::Account(item) => self.account_menu_action(item),
            Act::Status(hit) => self.statusbar_popover_act(hit),
            Act::Tab(..) => {}
        }
    }

    /// 사람이 바깥을 누르거나 Esc 로 접었다 — 모델도 닫는다.
    pub(crate) fn bar_pop_closed(&mut self, which: Which) {
        match which {
            Which::Account => self.close_account_menu(),
            Which::Statusbar => {
                self.statusbar.popover = None;
                self.statusbar.clip_menu = None;
            }
            Which::TabList => {}
        }
        self.chrome_dirty = true;
    }

    /// 칩 자리(그리기 논리 px) → 본창 뷰 좌상단 기준 pt.
    fn bar_pop_anchor(&self, (x, y, w, h): (f32, f32, f32, f32)) -> (f64, f64, f64, f64) {
        let zoom = f64::from(self.ui_zoom);
        (f64::from(x) * zoom, f64::from(y) * zoom, f64::from(w) * zoom, f64::from(h) * zoom)
    }

    /// 판이 설 자리 — 칩 위(제목줄 아래)와 아래 중 넓은 쪽. 위가 모자라면 NSPopover 가 아래로 뒤집는다.
    fn bar_pop_room(&self, window: &winit::window::Window, anchor: (f64, f64, f64, f64)) -> crate::statusbar::appkit::Room {
        // 판 화살과 창 가장자리 몫.
        const EDGE: f64 = 24.0;
        let scale = window.scale_factor();
        let size = window.inner_size();
        let (w, h) = (f64::from(size.width) / scale, f64::from(size.height) / scale);
        let above = anchor.1 - f64::from(crate::title_h() * self.ui_zoom) - EDGE;
        let below = h - anchor.1 - anchor.3 - EDGE;
        crate::statusbar::appkit::Room { window: (w, h), fit: above.max(below).max(120.0) }
    }
}

/// 이름 줄 메뉴에 붙는 판은 아래로, 하단바 칩에 붙는 판은 위로 연다.
fn edge_of(anchor: (f64, f64, f64, f64)) -> Edge {
    if anchor.1 < 120.0 { Edge::Below } else { Edge::Above }
}
