//! 맥 본창에 AppKit 부품을 얹는 공통 바탕. 터미널 칸은 wgpu 로 그리고, 그 둘레의 메뉴·팝오버·확인·창 크롬·설정 창을
//! 맥에서는 진짜 AppKit 부품으로 띄운다. Windows 는 이 모듈 없이 지금 그리는 길을 그대로 쓴다.
//!
//! - `host` 본창 NSWindow·winit NSView 꺼내기, 서브뷰 얹기·거두기, 좌표(논리 px = winit 뷰 좌표).
//! - `bus` 타깃-액션·델리게이트 → `UserEvent::MacUi` → `App::mac_ui_event`.
//! - `focus` 부품이 닫힌 뒤 first responder 를 winit 뷰로.
//! - `look` 팔레트 밝기 → NSAppearance, 강조색 → tint.
//! - `capture` 검증 실행의 창 서버 캡처(메뉴·팝오버 창 포함).
//! - `menu` 메뉴 기술 → NSMenu. `menus` 항목별 할 일을 붙여 앱 메뉴를 여는 자리(`NativeMenu`·`open_native_menu`).
//! - `app_menus` 그리는 메뉴의 열림 상태를 거둬 NSMenu 로 연다. `tooltip` 툴팁 자리 → 시스템 툴팁.

// 바탕 API 중 팝오버·확인·창 크롬·설정 창 부품이 쓸 것은 그 부품이 오르기 전까지 호출처가 없다.
#[allow(dead_code)]
pub(crate) mod bus;
pub(crate) mod capture;
#[allow(dead_code)]
pub(crate) mod focus;
#[allow(dead_code)]
pub(crate) mod host;
pub(crate) mod hotkey;
pub(crate) mod hover;
#[allow(dead_code)]
pub(crate) mod look;
pub(crate) mod app_menus;
pub(crate) mod material;
pub(crate) mod memo_window;
pub(crate) mod menu;
pub(crate) mod menu_bar;
pub(crate) mod menus;
pub(crate) mod notice;
pub(crate) mod popover;
pub(crate) mod popover_bar;
pub(crate) mod popover_confirm;
pub(crate) mod popover_sheet;
pub(crate) mod popovers;
pub(crate) mod quick_window;
pub(crate) mod settings;
pub(crate) mod toolbar;
pub(crate) mod tooltip;

use std::sync::OnceLock;
use std::time::Instant;

use winit::event_loop::{ActiveEventLoop, EventLoopProxy};

use crate::{App, UserEvent};

static BOOT: OnceLock<Instant> = OnceLock::new();

/// 앱 시작 시각 — 검증 리그의 예약 시각이 이 기준이다.
pub(crate) fn boot_instant() -> Instant {
    *BOOT.get_or_init(Instant::now)
}

/// 이벤트 루프를 만든 직후 한 번.
pub(crate) fn boot(proxy: EventLoopProxy<UserEvent>) {
    let started = boot_instant();
    bus::install(proxy);
    capture::start(started);
}

impl App {
    /// 부품 묶음별 처리 함수로 넘긴다. 새 묶음은 여기에 한 줄을 더한다.
    pub(crate) fn mac_ui_event(&mut self, event: bus::Event, event_loop: &ActiveEventLoop) {
        match event.owner {
            bus::Owner::Menu => self.native_menu_event(event, event_loop),
            bus::Owner::Update => self.mac_update_event(event),
            bus::Owner::Hover => self.mac_hover_event(event),
            bus::Owner::HotKey => {
                if let Some(id) = hotkey::ACTIONS.get(event.tag as usize) {
                    self.run_app_action(event_loop, id);
                }
            }
            bus::Owner::Settings => self.mac_settings_event(event),
            bus::Owner::Popover => self.mac_popover_event(event, event_loop),
            bus::Owner::Confirm => self.mac_confirm_event(event, event_loop),
        }
    }
}
