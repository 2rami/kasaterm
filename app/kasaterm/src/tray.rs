//! 트레이(맥 메뉴 막대·Windows 알림 영역) — 창의 닫기 단추는 앱을 숨기기만 하고, 여기 「종료」로만 끈다. 학생 세션이
//! 창을 닫았다고 같이 꺼지면 안 된다(2026-11-19 「x하면 트레이로 가게, 거기서 종료해야 꺼지게, 클로드앱처럼」).
//! 맥은 숨기기가 ⌘H 와 같아(앱 숨김) Dock 아이콘·⌘Tab 으로도 돌아온다. ⌘Q 는 그대로 끈다. 맥 메뉴에는 바탕화면 펫을
//! 다루는 카사펫 칸도 있다(`pet.rs`).
//!
//! 카사런처가 돌면 아이콘을 내리고 런처의 우산 하나에 맡긴다 — 런처 판의 카사텀 줄이 백그라운드에서 도는 셸 수를
//! 보이고(`pty_holder` 에 직접 묻는다, 앱이 꺼져 있어도) 열기·설정·종료를 든다. 런처가 꺼지면 아이콘이 돌아온다.
//! 런처의 「카사텀 끝내기」는 트레이 「종료」와 같은 길로 끈다: 맥은 분산 알림 [`QUIT_NOTE`], Windows 는 등록 메시지
//! `kasaterm.quit`(`session_end` 의 숨은 창이 받는다).

#[cfg(target_os = "macos")]
mod pet;

use std::time::{Duration, Instant};

use muda::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::{App, UserEvent};

/// 카사런처가 이 이름의 분산 알림을 보내면 끈다(맥).
#[cfg(target_os = "macos")]
const QUIT_NOTE: &str = "com.kasa.kasaterm.quit";

/// 런처가 떴는지와 셸 수를 다시 보는 사이 — 메뉴가 열릴 때를 알 길이 없어 이만큼마다 맞춰 둔다.
const STATUS_EVERY: Duration = Duration::from_secs(2);

pub(crate) struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    shells: usize,
    pub open: MenuItem,
    pub update: MenuItem,
    pub settings: MenuItem,
    pub quit: MenuItem,
    #[cfg(target_os = "macos")]
    pub pet: Option<pet::PetMenu>,
    launcher_present: bool,
    icon_visible: bool,
    icon_enabled: bool,
    next_look: Instant,
    #[cfg(target_os = "macos")]
    _quit_watch: Option<objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>>,
}

/// 트레이를 세운다. 격리 검증 실행·lite 는 사람의 메뉴 막대를 어지럽히지 않게 세우지 않고 예전처럼 닫기가 끈다.
pub(crate) fn create(proxy: &winit::event_loop::EventLoopProxy<UserEvent>) -> Option<Tray> {
    if crate::verification_run() && std::env::var_os("KASATERM_TEST_TRAY").is_none() {
        return None;
    }
    let shells = crate::pty_holder::attached_count();
    let status = MenuItem::new(status_line(shells), false, None);
    let version = MenuItem::new(concat!("카사텀 ", env!("CARGO_PKG_VERSION")), false, None);
    let open = MenuItem::new("카사텀 열기", true, None);
    let update = MenuItem::new("업데이트 확인…", true, None);
    let settings = MenuItem::new("설정…", true, None);
    let quit = MenuItem::new("종료", true, None);
    let menu = Menu::new();
    let line = PredefinedMenuItem::separator;
    menu.append_items(&[&status, &version, &line(), &open, &line(), &update, &settings, &line()]).ok()?;
    #[cfg(target_os = "macos")]
    let pet = pet::PetMenu::new();
    #[cfg(target_os = "macos")]
    if let Some(pet) = pet.as_ref() {
        menu.append_items(&pet.items()).ok()?;
        menu.append(&PredefinedMenuItem::separator()).ok()?;
    }
    menu.append(&quit).ok()?;
    let icon = tray_icon_image()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_icon(icon)
        .with_tooltip(status_line(shells))
        // 맥 메뉴 막대 아이콘은 글자색을 따르는 본뜨기 그림이라야 밝은·어두운 막대에서 다 보인다.
        .with_icon_as_template(cfg!(target_os = "macos"))
        // Windows 는 왼쪽 누름이 창을 열고 오른쪽 누름이 메뉴다(알림 영역 관례). 맥은 누르면 메뉴.
        .with_menu_on_left_click(cfg!(target_os = "macos"))
        .build()
        .map_err(|e| eprintln!("[tray] 트레이를 못 세웠다: {e}"))
        .ok()?;
    #[cfg(target_os = "macos")]
    let quit_watch = watch_quit(proxy);
    let clicks = proxy.clone();
    tray_icon::TrayIconEvent::set_event_handler(Some(move |event: tray_icon::TrayIconEvent| {
        if let tray_icon::TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. } = event {
            let _ = clicks.send_event(UserEvent::ShowMainWindow);
        }
    }));
    let mut tray = Tray {
        icon: tray,
        status,
        shells,
        open,
        update,
        settings,
        quit,
        #[cfg(target_os = "macos")]
        pet,
        launcher_present: false,
        icon_visible: true,
        icon_enabled: true,
        next_look: Instant::now(),
        #[cfg(target_os = "macos")]
        _quit_watch: quit_watch,
    };
    // 런처가 이미 돌면 아이콘이 한 번 섰다 사라지지 않게 바로 본다.
    tray.refresh_status();
    Some(tray)
}

/// 앱을 꺼도 도는 셸이 있으면 그 수까지, 없으면 앱이 떠 있음만 말한다.
fn status_line(shells: usize) -> String {
    match shells {
        0 => "카사텀 실행 중".into(),
        n => format!("백그라운드에서 셸 {n}개 실행 중"),
    }
}

impl Tray {
    /// 카사런처가 돌면 아이콘을 내리고, 꺼지면 다시 세운다. 셸 수가 바뀌었으면 메뉴 첫 줄과 아이콘 설명을 고친다.
    /// 때가 안 됐으면 아무것도 안 한다.
    pub(crate) fn refresh_status(&mut self) {
        if Instant::now() < self.next_look {
            return;
        }
        self.next_look = Instant::now() + STATUS_EVERY;
        self.launcher_present = launcher_running();
        if let Err(error) = self.sync_icon_visibility() {
            eprintln!("[tray] 아이콘 표시를 바꾸지 못했다: {error}");
        }
        let shells = crate::pty_holder::attached_count();
        if shells == self.shells {
            return;
        }
        self.shells = shells;
        let line = status_line(shells);
        self.status.set_text(&line);
        if let Err(error) = self.icon.set_tooltip(Some(&line)) {
            eprintln!("[tray] 아이콘 설명을 바꾸지 못했다: {error}");
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn set_icon_enabled(&mut self, enabled: bool) -> bool {
        let before = self.icon_enabled;
        self.icon_enabled = enabled;
        if self.sync_icon_visibility().is_err() {
            self.icon_enabled = before;
            return false;
        }
        true
    }

    fn sync_icon_visibility(&mut self) -> Result<(), tray_icon::Error> {
        let visible = self.icon_enabled && !self.launcher_present;
        if visible != self.icon_visible {
            self.icon.set_visible(visible)?;
            self.icon_visible = visible;
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn launcher_running() -> bool {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str("com.kasa.launcher"))
        .iter()
        .any(|app| !app.isTerminated())
}

/// 런처 판 창이 곧 런처다 — 알림 영역 아이콘의 주인 창이라 런처가 도는 동안 늘 있다.
#[cfg(windows)]
fn launcher_running() -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    unsafe { FindWindowW(w!("KasaLauncherPanel"), PCWSTR::null()) }.is_ok_and(|hwnd| !hwnd.is_invalid())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn launcher_running() -> bool {
    false
}

/// 런처의 「카사텀 종료」를 듣는다. 보낸 쪽 스레드에서 불려도 되게 이벤트만 넘긴다.
#[cfg(target_os = "macos")]
fn watch_quit(
    proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
) -> Option<objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>> {
    use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSString};
    let proxy = proxy.clone();
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
        let _ = proxy.send_event(UserEvent::QuitFromLauncher);
    });
    let center = NSDistributedNotificationCenter::defaultCenter();
    // SAFETY: 이름은 NSString, 보낸 객체는 가리지 않고, 블록은 센터가 쥐는 동안 살아 있는 RcBlock 이다.
    Some(unsafe { center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(QUIT_NOTE)), None, None, &block) })
}

/// 터미널 창 표(설정 「터미널」과 같은 그림). 맥은 검정 본뜨기, Windows 는 강조색 판이 창을 대신해 흰 프롬프트만 얹는다.
fn tray_icon_image() -> Option<Icon> {
    let (svg, px) = if cfg!(target_os = "macos") {
        let window = include_str!("../../../mobile/assets/icons/settings/terminal.svg");
        (window.replace("currentColor", "#000000").replace("stroke-width=\"1.8\"", "stroke-width=\"2\""), 36)
    } else {
        (
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\" rx=\"6\" fill=\"#2F6FD4\"/>\
             <path d=\"M6.5 7.5l4.5 4.5-4.5 4.5M13 16.5h5\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"2.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>"
                .to_string(),
            32,
        )
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let size = tree.size();
    let scale = px as f32 / size.width().max(size.height());
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny_skia 는 미리 곱한 알파로 내고 트레이는 곧은 알파를 받는다 — 안 되돌리면 가장자리가 어둡게 번진다.
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Icon::from_rgba(rgba, px, px).ok()
}

/// 이 창이 트레이로 숨는 본창이라는 표 — 바로가기로 다시 실행된 프로세스가 숨은 창을 찾는다(`hand_off`).
#[cfg(windows)]
pub(crate) fn mark_main(window: &winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::UI::WindowsAndMessaging::SetPropW;
    let Ok(handle) = window.window_handle() else { return };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
        let _ = unsafe { SetPropW(hwnd, MAIN_MARK, Some(HANDLE(1 as *mut core::ffi::c_void))) };
    }
}

#[cfg(windows)]
const MAIN_MARK: windows::core::PCWSTR = windows::core::w!("kasaterm.main");

/// 다른 프로세스의 숨은 본창을 찾아 보이고 앞으로 올린다. 찾았으면 참 — 이 실행은 아무것도 쓰지 않고 물러난다. Windows 는
/// 바로가기를 다시 누를 때마다 새 프로세스가 떠, 그대로 두면 숨긴 창과 같은 세션을 쓰는 앱이 둘이 된다.
#[cfg(windows)]
pub(crate) fn hand_off() -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetPropW, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let found = unsafe { &mut *(data.0 as *mut Option<HWND>) };
        if !unsafe { GetPropW(hwnd, MAIN_MARK) }.0.is_null() {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if pid != std::process::id() {
                *found = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut Option<HWND> as isize));
    }
    let Some(hwnd) = found else { return false };
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

impl App {
    /// 닫기 단추 — 트레이가 있으면 앱을 숨기고 돌린다. 없으면(검증 실행·lite) 예전처럼 끄는 길로 간다.
    pub(crate) fn close_main_window(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.tray.is_none() {
            self.quit_app(event_loop);
            return;
        }
        self.hide_main_window();
    }

    pub(crate) fn hide_main_window(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            objc2_app_kit::NSApplication::sharedApplication(mtm).hide(None);
        }
        #[cfg(not(target_os = "macos"))]
        if let Some(w) = self.window.as_ref() {
            w.set_visible(false);
        }
    }

    /// 이 앱이 앞에 있나 — 설정·떠 있는 창이 초점을 쥐었어도 앞이다.
    pub(crate) fn in_front(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            return objc2_app_kit::NSApplication::sharedApplication(mtm).isActive();
        }
        self.window_focused
    }

    /// 트레이 「카사텀 열기」·트레이 누름·알림 누름 — 숨긴 창을 다시 앞으로.
    pub(crate) fn show_main_window(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            app.unhide(None);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
        if let Some(w) = self.window.as_ref() {
            w.set_visible(true);
            w.set_minimized(false);
            w.focus_window();
            w.request_redraw();
        }
        self.chrome_dirty = true;
    }

    /// 앱을 끈다 — 열린 문서를 먼저 저장하게 하고, 도는 일이 있으면 창 안에서 묻는다(그래서 창을 먼저 보인다).
    pub(crate) fn quit_app(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.tray.is_some() {
            self.show_main_window();
        }
        if self.aux_flush_for_app_close() {
            return;
        }
        if !self.confirm_or_close_window() {
            event_loop.exit();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_line_counts_shells_that_outlive_the_app() {
        assert_eq!(super::status_line(0), "카사텀 실행 중");
        assert_eq!(super::status_line(7), "백그라운드에서 셸 7개 실행 중");
        assert!(super::tray_icon_image().is_some());
    }
}
