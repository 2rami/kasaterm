//! 하단바의 팝오버 — 계정 메뉴와 하단바 칸(사용량·터널·크롬·포트·예약·기기·쪽지·덮어도 마저 하기·클립보드)을
//! 맥에서 NSPopover 로 띄운다. 상태 모델과 누름 처리는 Windows 와 같은 것을 쓴다.

use super::popovers::{Act, Tagger, Want, Which};
use crate::App;

impl App {
    /// 하단바 계정 메뉴. 닫혀 있으면 None.
    pub(crate) fn account_pop_want(&self, _tags: &mut Tagger) -> Option<Want> {
        None
    }

    /// 하단바 칸 팝오버. 닫혀 있으면 None.
    pub(crate) fn statusbar_pop_want(&self, _tags: &mut Tagger) -> Option<Want> {
        None
    }

    /// 판에서 누른 것 — 그리던 판의 누름과 같은 동작으로 보낸다.
    pub(crate) fn bar_pop_act(&mut self, _act: Act) {}

    /// 사람이 바깥을 누르거나 Esc 로 접었다 — 모델도 닫는다.
    pub(crate) fn bar_pop_closed(&mut self, _which: Which) {}
}
