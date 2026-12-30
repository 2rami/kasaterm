//! 앞에 있지 않은 본창 위의 포인터. AppKit 은 키 창에만 마우스 움직임을 주고 winit 도 그 길만 쓴다 — 다른 앱을 쓰다
//! 거울 칸에 마우스를 올려도 창을 누르기 전에는 크기를 못 되찾았다. 항상 켜진 추적 영역 하나가 그 움직임만 따로 받아
//! 거울 크기 되찾기에 넘긴다. 다른 호버 표시는 건드리지 않는다.

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AllocAnyThread, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSTrackingArea, NSTrackingAreaOptions, NSWindow};
use objc2_foundation::{MainThreadMarker, NSRect};
use winit::window::Window;

use super::{bus, host};
use crate::App;

/// 되찾을 칸이 있을 때만 앱을 깨운다.
static WANTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_wanted(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

define_class!(
    // SAFETY: NSObject 는 서브클래싱 제약이 없고, HoverWatch 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermHoverWatch"]
    struct HoverWatch;

    impl HoverWatch {
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, event: &NSEvent) {
            if !WANTED.load(Ordering::Relaxed) {
                return;
            }
            let Some(mtm) = MainThreadMarker::new() else { return };
            let Some(window) = event.window(mtm).filter(|window| !window.isKeyWindow()) else { return };
            if !on_top(&window, mtm) {
                return;
            }
            let Some(view) = window.contentView() else { return };
            let at = view.convertPoint_fromView(event.locationInWindow(), None);
            post(bus::Kind::Action, (at.x as f32, at.y as f32));
        }

        /// 할 일은 없다. 드나듦을 함께 청한 영역이라 AppKit 이 들어올 때도 부르고, 받는 메서드가 없으면 예외를 던진다.
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event: &NSEvent) {}

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &NSEvent) {
            if WANTED.load(Ordering::Relaxed) {
                post(bus::Kind::Closed, (0.0, 0.0));
            }
        }
    }
);

/// 다른 창에 가려진 자리면 그 창을 보는 것이다.
fn on_top(window: &NSWindow, mtm: MainThreadMarker) -> bool {
    NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(NSEvent::mouseLocation(), 0, mtm) == window.windowNumber()
}

fn post(kind: bus::Kind, (x, y): (f32, f32)) {
    bus::post(bus::Event { owner: bus::Owner::Hover, tag: (u64::from(x.to_bits()) << 32) | u64::from(y.to_bits()), kind });
}

impl App {
    /// 본창이 선 직후 한 번.
    pub(crate) fn install_mac_hover(&mut self, window: &Window) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some((_, view)) = host::main_view(window) else { return };
        let watch: Retained<HoverWatch> = unsafe { msg_send![HoverWatch::alloc(mtm), init] };
        let owner: &AnyObject = &watch;
        let options = NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: 추적 영역은 주인을 약하게 쥔다 — 본창과 함께 앱이 끝날 때까지 살려 둔다.
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(owner), None) };
        view.addTrackingArea(&area);
        std::mem::forget(watch);
    }

    pub(super) fn mac_hover_event(&mut self, event: bus::Event) {
        match event.kind {
            bus::Kind::Action => {
                let zoom = self.ui_zoom.max(0.1);
                let (x, y) = (f32::from_bits((event.tag >> 32) as u32), f32::from_bits(event.tag as u32));
                self.mirror_pointer_moved((x / zoom, y / zoom));
            }
            _ => self.mirror_pointer_left(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{sel, ClassType};

    #[test]
    fn the_watch_answers_every_message_its_tracking_area_sends() {
        for message in [sel!(mouseMoved:), sel!(mouseEntered:), sel!(mouseExited:)] {
            assert!(HoverWatch::class().instance_method(message).is_some(), "{message}");
        }
    }
}
