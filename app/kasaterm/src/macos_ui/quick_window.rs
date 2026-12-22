//! 빠른 터미널 창의 맥 몫 — 어느 책상·전체 화면 앱 위에서도 서고, 여는 화면과 돌아갈 앱을 안다.

use std::cell::Cell;
use std::time::{Duration, Instant};

use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSEvent, NSFloatingWindowLevel, NSRunningApplication, NSScreen, NSWindow,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWorkspace,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use winit::window::Window;

use super::host;
use crate::pane_options::{QuickEdge, QuickScreen};

thread_local! {
    /// 열기 전에 앞에 있던 앱.
    static BEFORE: Cell<Option<i32>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// 앱이 앞으로 나오는 동안 초점이 한 번 오간다 — 이만큼은 초점을 잃어도 다른 창을 누른 것이 아니다.
const SETTLE: Duration = Duration::from_millis(500);

fn screen(mtm: MainThreadMarker, on: QuickScreen) -> Option<objc2::rc::Retained<NSScreen>> {
    match on {
        // `mainScreen` 은 키 창이 있는 화면, 목록의 첫 화면은 메뉴 막대가 있는 화면이다.
        QuickScreen::Window => return NSScreen::mainScreen(mtm),
        QuickScreen::MenuBar => return NSScreen::screens(mtm).firstObject(),
        QuickScreen::Pointer => {}
    }
    let at = NSEvent::mouseLocation();
    NSScreen::screens(mtm).into_iter().find(|screen| {
        let f = screen.frame();
        at.x >= f.origin.x && at.x < f.origin.x + f.size.width && at.y >= f.origin.y && at.y < f.origin.y + f.size.height
    }).or_else(|| NSScreen::mainScreen(mtm))
}

pub(crate) fn show(window: &Window, on: QuickScreen, edge: QuickEdge, size: (u8, u8), private: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some((ns_window, _)) = host::main_view(window) else { return };
    let me = std::process::id() as i32;
    let front = NSWorkspace::sharedWorkspace().frontmostApplication().map(|app| app.processIdentifier());
    BEFORE.set(front.filter(|pid| *pid != me));
    dress(&ns_window, private);
    if let Some(screen) = screen(mtm, on) {
        let v = screen.visibleFrame();
        // 셈은 위에서 아래로, AppKit 화면은 아래에서 위로 잰다.
        let (x, y, w, h) = crate::auxterm::quick_frame((v.origin.x, 0.0, v.size.width, v.size.height), edge, size);
        let bottom = v.origin.y + v.size.height - y - h;
        ns_window.setFrame_display(NSRect::new(NSPoint::new(x, bottom), NSSize::new(w, h)), true);
    }
    // 앱을 깨우기 전에 이 창을 키·주 창으로 세운다 — 깨어날 때 AppKit 은 그 둘만 앞으로 가져온다. 먼저 깨우면
    // 본창이 쓰던 앱을 덮으며 나와 초점을 가져갔다.
    ns_window.makeKeyAndOrderFront(None);
    ns_window.makeMainWindow();
    SHOWN.set(Some(Instant::now()));
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

/// 막 연 창이 초점을 잃었으면 도로 가져온다. 그랬으면 `true`.
pub(crate) fn settle(window: &Window) -> bool {
    if !SHOWN.get().is_some_and(|at| at.elapsed() < SETTLE) {
        return false;
    }
    if let Some((ns_window, _)) = host::main_view(window) {
        ns_window.makeKeyAndOrderFront(None);
    }
    true
}

fn dress(window: &NSWindow, private: bool) {
    window.setLevel(NSFloatingWindowLevel);
    window.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary);
    window.setSharingType(if private { NSWindowSharingType::None } else { NSWindowSharingType::ReadOnly });
}

/// 숨기기 전 — `back` 이면 열기 전에 쓰던 앱을 도로 앞으로. 창부터 치우면 AppKit 이 본창을 키 창으로 세운다.
pub(crate) fn leave(back: bool) {
    SHOWN.set(None);
    let Some(pid) = BEFORE.take().filter(|_| back) else { return };
    if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        app.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}
