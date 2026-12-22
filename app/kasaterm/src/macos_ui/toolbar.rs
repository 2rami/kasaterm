//! 본창 제목 띠 — 항목 없는 통합 툴바(NSToolbar). 신호등 자리와 띠 높이만 AppKit 에 맡긴다.
//! 띠 위에는 칸 머리(탭 줄)·사이드바 맨 윗줄 단추를 앱이 그리므로, 신호등 오른쪽 띠 전체를 얇은 뷰
//! (`Passthrough`)가 winit 뷰로 돌려보낸다 — 창 끌기·두 번 눌러 확대는 앱의 제목줄 처리(`titlebar_drag_pending`)가 맡는다.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSToolbar, NSToolbarDisplayMode, NSView, NSWindow, NSWindowButton, NSWindowToolbarStyle};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use winit::window::Window;

use super::host;
use crate::App;

define_class!(
    // SAFETY: NSView allows subclassing and Passthrough adds no state or Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermBandPassthrough"]
    struct Passthrough;

    impl Passthrough {
        /// The band is drawn by wgpu (pane tab strips, sidebar row), so its clicks
        /// belong to the winit view rather than to the toolbar's empty space.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            passthrough_target(self, point)
        }
    }
);

/// AppKit drags a window by its titlebar on its own, alongside the events it delivers: dragging a tab in the band
/// moved the tab and the whole window at once. It asks the view under the pointer, which is winit's, and a view that
/// is not opaque answers yes by default. The app starts the window drags it wants with `drag_window`.
fn keep_window_still(view: &NSView) {
    extern "C-unwind" fn never(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }
    let class: *const AnyClass = view.class();
    // SAFETY: the method takes no arguments and returns BOOL; winit's view class does not define it, so this adds an
    // override of NSView's and touches no other class.
    unsafe {
        let imp: Imp = std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(never);
        let types = objc2::ffi::method_getTypeEncoding(objc2::ffi::class_getInstanceMethod(class, sel!(mouseDownCanMoveWindow)));
        objc2::ffi::class_addMethod(class.cast_mut(), sel!(mouseDownCanMoveWindow), imp, types);
    }
}

fn passthrough_target(view: &Passthrough, point: NSPoint) -> Option<Retained<NSView>> {
    if view.isHidden() {
        return None;
    }
    // SAFETY: AppKit calls hitTest on the main thread while the view is in the window.
    let local = view.convertPoint_fromView(point, unsafe { view.superview() }.as_deref());
    let b = view.bounds();
    let inside = local.x >= b.origin.x
        && local.y >= b.origin.y
        && local.x < b.origin.x + b.size.width
        && local.y < b.origin.y + b.size.height;
    if !inside {
        return None;
    }
    // The content view shares this view's superview, so the point needs no conversion.
    // Asking it (not returning it) keeps controls attached inside the winit view clickable.
    let content = view.window()?.contentView()?;
    content.hitTest(point).or(Some(content))
}

struct State {
    window: Retained<NSWindow>,
    view: Retained<NSView>,
    passthrough: Retained<Passthrough>,
    band: f64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Height of a unified toolbar window's band before AppKit reports one.
const DEFAULT_BAND: f64 = 52.0;
/// The traffic lights and the space left of them stay with AppKit.
const TRAFFIC_LIGHTS_PT: f64 = 80.0;

impl App {
    /// 본창이 선 직후 한 번.
    pub(crate) fn install_mac_toolbar(&mut self, window: &Window) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some((ns_window, view)) = host::main_view(window) else { return };
        let Some(frame_view) = (unsafe { view.superview() }) else { return };
        keep_window_still(&view);
        // 항목이 없어도 통합 툴바는 띠를 52pt 로 세우고 신호등을 그 가운데(y=26)에 놓는다 — 칸 머리 가운데와 맞출 기준이다.
        let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str("kasaterm.main"));
        toolbar.setAllowsUserCustomization(false);
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        ns_window.setToolbar(Some(&toolbar));
        ns_window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        let passthrough: Retained<Passthrough> = unsafe { msg_send![Passthrough::alloc(mtm), init] };
        // Added last so it sits above the titlebar views in hit-test order.
        frame_view.addSubview(&passthrough);
        STATE.with(|state| {
            *state.borrow_mut() = Some(State { window: ns_window, view, passthrough, band: DEFAULT_BAND });
        });
        self.sync_mac_toolbar();
    }

    /// 매 장면 앞에 부른다. 띠 높이를 다시 재 `title_h()`·`rex_band()` 를 맞추고 돌려보내는 뷰를 띠에 깐다.
    pub(crate) fn sync_mac_toolbar(&mut self) {
        let zoom = f64::from(self.ui_zoom.max(0.1));
        let band_row = !self.lite && !self.tabs_on_top;
        let relayout = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let Some(state) = state.as_mut() else { return false };
            let height = state.view.frame().size.height;
            let band = (height - state.window.contentLayoutRect().size.height).max(0.0);
            // 전체 화면은 띠가 숨어 0 으로 잰다 — 창 모습의 높이를 지켜 사이드바 맨 윗줄이 들썩이지 않게 한다.
            if band > 1.0 {
                state.band = band;
            }
            place_passthrough(state);
            crate::set_title_h((state.band / zoom) as f32) | crate::set_rex_band(band_row)
        });
        let relayout = self.sync_band() || relayout;
        STATE.with(|state| {
            if let Some(state) = state.borrow().as_ref() {
                show_traffic_lights(state);
            }
        });
        if relayout && self.window.is_some() {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.chrome_dirty = true;
        }
    }
}

/// 띠를 숨긴 동안 신호등도 숨긴다 — 남겨 두면 그 자리로 올라온 내용을 덮는다.
fn show_traffic_lights(state: &State) {
    let hidden = crate::band::now() == crate::band::Band::Hidden;
    for kind in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(button) = state.window.standardWindowButton(kind).filter(|button| button.isHidden() != hidden) {
            button.setHidden(hidden);
        }
    }
}

/// The whole band right of the traffic lights goes back to the winit view, all of it while the band is hidden.
fn place_passthrough(state: &State) {
    let Some(frame_view) = (unsafe { state.view.superview() }) else { return };
    let width = state.view.frame().size.width;
    let lights = if crate::band::now() == crate::band::Band::Hidden { 0.0 } else { TRAFFIC_LIGHTS_PT };
    let strip = NSRect::new(
        NSPoint::new(lights, 0.0),
        NSSize::new((width - lights).max(0.0), state.band),
    );
    let frame = frame_view.convertRect_fromView(strip, Some(&state.view));
    if state.passthrough.frame() != frame {
        state.passthrough.setFrame(frame);
    }
}
