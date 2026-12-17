//! 본창(winit)의 NSWindow·NSView 를 꺼내 AppKit 부품을 얹고 거두는 자리.
//!
//! winit 의 뷰는 `isFlipped = YES` 라 좌상단이 원점이다. 그래서 앱이 쓰는 논리 px 사각형이
//! 그대로 그 뷰의 좌표다 — y 를 뒤집지 않는다. 물리 px 는 창 배율로 나누기만 한다.

use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// 본창의 NSWindow 와 winit 이 그리는 NSView(contentView).
pub(crate) fn main_view(window: &Window) -> Option<(Retained<NSWindow>, Retained<NSView>)> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return None };
    // SAFETY: winit 이 살아 있는 NSView 를 준다. 메인 스레드에서만 불린다(창 처리기 안).
    let view: Retained<NSView> = unsafe { Retained::retain(handle.ns_view.as_ptr().cast())? };
    let ns_window = view.window()?;
    Some((ns_window, view))
}

/// 좌상단 기준 논리 px 사각형 → winit 뷰 좌표.
pub(crate) fn view_rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w.max(0.0), h.max(0.0)))
}

/// 좌상단 기준 물리 px 사각형 → winit 뷰 좌표.
pub(crate) fn view_rect_phys(x: f64, y: f64, w: f64, h: f64, scale: f64) -> NSRect {
    let s = if scale > 0.0 { scale } else { 1.0 };
    view_rect(x / s, y / s, w / s, h / s)
}

pub(crate) fn attach(parent: &NSView, child: &NSView) {
    parent.addSubview(child);
}

pub(crate) fn detach(child: &NSView) {
    child.removeFromSuperview();
}

impl crate::App {
    /// 앱 좌표(`cursor_px`·그리기 사각형 단위 = 논리 px ÷ ui_zoom) → winit 뷰 좌표.
    pub(crate) fn mac_view_point(&self, (x, y): (f32, f32)) -> (f64, f64) {
        let zoom = f64::from(self.ui_zoom);
        (f64::from(x) * zoom, f64::from(y) * zoom)
    }

    pub(crate) fn mac_view_rect(&self, (x, y, w, h): (f32, f32, f32, f32)) -> NSRect {
        let (x, y) = self.mac_view_point((x, y));
        let (w, h) = self.mac_view_point((w, h));
        view_rect(x, y, w, h)
    }
}
