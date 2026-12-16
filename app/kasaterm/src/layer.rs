//! 화면의 위아래 차례 정본. 떠 있는 것은 그리는 자리와 상관없이 이 층으로 쌓인다 — 엔진은 넣은 차례로
//! 그려서, 프레임 중간에 그린 셸 선택판·⋮ 메뉴가 뒤에 그린 칸 머리·커서·Info 열·상태줄에 깔렸다
//! (2026-12-16). 새로 떠 있는 것을 만들면 여기서 층을 고르고 [`with`] 로 감싼다.

use crate::gpu::GpuRenderer;

/// 아래에서 위로. 같은 층 안은 그린 차례다. 층을 열지 않은 그리기(칸·칸 머리·사이드바·칼럼·상태줄·
/// 첫 실행 패널)는 엔진의 0 층으로 맨 아래다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Layer {
    /// 앱 안에서 끌어 옮기는 창: 그림·영상 미리보기.
    Window = 1,
    /// 모서리 카드: 복원 진행·파일 올리기·새 판.
    Card,
    /// 사람이 방금 연 것: 메뉴·드롭다운·셸 선택판·탭 목록·상태줄 펼침.
    Popup,
    /// 답할 때까지 다른 입력을 막는 것: 확인 카드·복원 고르기·커밋 대화.
    Modal,
    /// 끄는 중인 것을 따라오는 알약.
    Drag,
    /// 툴팁·호버 명단·호버 카드.
    Tooltip,
    /// 테마 전환 덮개 — 화면 전체를 한 장으로 덮는다.
    Transition,
}

/// 메뉴·선택판·카드가 설 수 있는 세로 자리 `(위, 아래)` — 제목줄 아래부터 상태줄 위까지.
/// 창 전체 높이로 가두던 메뉴들이 상태줄을 덮었다(2026-12-16).
pub(crate) fn float_span(viewport_h: f32, status_h: f32) -> (f32, f32) {
    let top = crate::TITLE_HEIGHT;
    (top, (viewport_h - status_h).max(top))
}

/// 길이 `len` 을 바라는 자리 `want` 에서 `span` 안으로 민다. 다 안 들어가면 위에 붙인다.
pub(crate) fn clamp_into(want: f32, len: f32, span: (f32, f32)) -> f32 {
    want.min(span.1 - len).max(span.0)
}

/// 상태줄 칩 위로 여는 팝오버의 위 끝 한계 — 제목줄 바로 아래. 넘친 팝오버가 y=8 까지 올라가
/// 제목줄(Windows 창 조작부)을 덮었다.
const ABOVE_TOP: f32 = crate::TITLE_HEIGHT + 4.0;

/// 칩 위 6 부터 제목줄 아래까지, 칩 위로 여는 팝오버가 쓸 수 있는 높이.
pub(crate) fn room_above(anchor_top: f32) -> f32 {
    (anchor_top - 6.0 - ABOVE_TOP).max(1.0)
}

/// 높이 `h` 인 팝오버의 위 끝. 굴릴 수 있는 팝오버는 높이를 [`room_above`] 로 줄여 제목줄 아래에 들게 한다.
/// 높이가 고정이라 그래도 넘치면 창 안(8)까지만 올린다 — 아래가 창 밖으로 잘리는 것보다 낫다.
pub(crate) fn top_above(anchor_top: f32, h: f32) -> f32 {
    (anchor_top - h - 6.0).max(8.0)
}

pub(crate) fn with<R>(g: &mut GpuRenderer, layer: Layer, paint: impl FnOnce(&mut GpuRenderer) -> R) -> R {
    g.begin_layer(layer as u8);
    let out = paint(g);
    g.end_layer();
    out
}

impl crate::App {
    /// 팝업 층에 무엇이 떠 있나. 입력도 그리는 차례를 따라야 해서, 그 아래 층(미리보기 창·모서리 카드)은
    /// 이것이 참인 동안 누름을 가져가지 않는다 — 위에 그린 메뉴가 받고, 밖을 누르면 메뉴가 닫힌다.
    pub(crate) fn popup_open(&self) -> bool {
        self.shell_picker.is_open()
            || self.handle_menu.is_some()
            || self.tab_list.is_some()
            || self.statusbar.popover.is_some()
            || self.account_menu
            || self.file_tree.ctx_menu.is_some()
            || self.sidebar_menu.is_some()
            || self.info.pane_menu.is_some()
            || self.info.machine_menu.is_some()
            || self.info.navigation.room_menu.is_some()
            || self.git.panel_menu_open()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_stand_between_the_title_bar_and_the_status_bar() {
        let span = float_span(420.0, 24.0);
        assert_eq!(span, (crate::TITLE_HEIGHT, 396.0));
        assert_eq!(clamp_into(380.0, 100.0, span), 296.0);
        assert_eq!(clamp_into(0.0, 100.0, span), crate::TITLE_HEIGHT);
        assert_eq!(clamp_into(200.0, 1000.0, span), crate::TITLE_HEIGHT);
        assert_eq!(float_span(20.0, 24.0), (crate::TITLE_HEIGHT, crate::TITLE_HEIGHT));
    }

    #[test]
    fn popovers_that_fit_stay_below_the_title_bar() {
        let anchor = 396.0;
        let room = room_above(anchor);
        assert_eq!(anchor - 6.0 - room, crate::TITLE_HEIGHT + 4.0);
        assert_eq!(top_above(anchor, room), crate::TITLE_HEIGHT + 4.0);
        assert_eq!(top_above(anchor, 100.0), 290.0);
        assert_eq!(top_above(anchor, 900.0), 8.0);
    }
}
