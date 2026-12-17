//! AppKit 부품이 닫힌 뒤 키 초점을 터미널(winit 뷰)로 되돌린다.
//!
//! winit 뷰가 다시 first responder 가 되면 AppKit 이 그 뷰의 NSTextInputContext 를 다시 활성화한다 —
//! 한글 입력기도 그 뷰로 돌아온다. 팝업 메뉴는 first responder 를 바꾸지 않으므로(추적 중에만 키를 가져간다)
//! 메뉴 뒤에는 부를 일이 없지만, 불러도 이미 winit 뷰면 아무것도 하지 않는다.
//!
//! 메뉴의 단축키 표시(keyEquivalent)는 띄운 메뉴가 열려 있는 동안에만 키를 받는다. 주 메뉴에 걸린 키는
//! 터미널 키를 가로채므로(handler.rs 의 편집 메뉴 복사·붙여넣기 기록) 주 메뉴에는 새 키를 걸지 않는다.

use objc2_app_kit::NSResponder;
use winit::window::Window;

use super::host;

pub(crate) fn restore(window: &Window) {
    let Some((ns_window, view)) = host::main_view(window) else { return };
    if winit_view_focused(window) {
        return;
    }
    let responder: &NSResponder = &view;
    ns_window.makeFirstResponder(Some(responder));
}

pub(crate) fn winit_view_focused(window: &Window) -> bool {
    let Some((ns_window, view)) = host::main_view(window) else { return false };
    ns_window.firstResponder().is_some_and(|r| {
        let r: *const NSResponder = &*r;
        let v: *const NSResponder = &**view;
        std::ptr::eq(r, v)
    })
}
