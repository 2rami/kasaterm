//! 본창 뒤 시스템 재질. wgpu 층의 칸 밖(사이드바·제목 띠·틈)은 팔레트 색을 반투명으로만 칠해 이 재질이 살짝 비친다.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2::MainThreadOnly as _;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindowOrderingMode, NSWorkspace,
};
use winit::window::Window;

use super::host;

thread_local! {
    static VIEW: RefCell<Option<Retained<NSVisualEffectView>>> = const { RefCell::new(None) };
}

/// Puts the material under the winit view, as a sibling inside the window's
/// frame view: a subview of the winit view would take its mouse events and
/// fight wgpu's Metal sublayer for z-order. Starts hidden.
pub(crate) fn install(window: &Window) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some((_, view)) = host::main_view(window) else { return false };
    let Some(frame_view) = (unsafe { view.superview() }) else { return false };
    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), view.frame());
    effect.setMaterial(NSVisualEffectMaterial::Sidebar);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    // 창이 뒤로 가면 평평한 색으로 바뀌는 기본 동작을 쓰지 않는다 — 설정 창에서 「유리」를 고르는 동안 본창은 늘 뒤에 있어,
    // 고른 것이 안 보였다.
    effect.setState(NSVisualEffectState::Active);
    effect.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    effect.setHidden(true);
    frame_view.addSubview_positioned_relativeTo(&effect, NSWindowOrderingMode::Below, Some(&view));
    VIEW.with(|slot| *slot.borrow_mut() = Some(effect));
    true
}

/// Shows or hides the material. Returns whether it is now shown.
pub(crate) fn show(on: bool) -> bool {
    VIEW.with(|slot| {
        let slot = slot.borrow();
        let Some(effect) = slot.as_ref() else { return false };
        if effect.isHidden() == on {
            effect.setHidden(!on);
        }
        on
    })
}

/// 「투명도 줄이기」 — 이때는 재질 대신 팔레트 색을 불투명으로 칠한다.
/// `KASATERM_REDUCE_TRANSPARENCY=1` 은 격리 검증이 OS 설정을 안 건드리고 같은 길을 타게 한다.
pub(crate) fn reduce_transparency() -> bool {
    std::env::var_os("KASATERM_REDUCE_TRANSPARENCY").is_some_and(|v| v == "1")
        || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}
