//! 메뉴 기술(플랫폼 공통 모양) → NSMenu, 고른 항목은 bus 로 돌아온다.
//!
//! 메뉴는 winit 처리기 밖에서 연다. `popUpMenuPositioningItem:atLocation:inView:` 는 메뉴가 닫힐 때까지 돌아오지 않는
//! 안쪽 실행 루프인데, 처리기 안에서 부르면 winit 이 처리기를 쥔 채라(`event_handler.ready() == false`) 그동안
//! 사용자 이벤트·다시 그리기·`about_to_wait` 를 모두 건너뛴다 — 터미널 출력이 메뉴가 닫힐 때까지 선다.
//! 지연 호출(`performSelector:afterDelay:0`)로 넘기면 메뉴는 실행 루프 꼭대기에서 열리고, 그 추적 루프(공통 모드)에서
//! winit 관찰자가 계속 돌아 그리기가 이어진다.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AllocAnyThread, MainThreadOnly};
use objc2_app_kit::{
    NSAppearanceCustomization, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags,
    NSForegroundColorAttributeName, NSImage, NSMenu, NSMenuItem, NSView,
};
use objc2::runtime::NSObject;
use objc2_foundation::{MainThreadMarker, NSAttributedString, NSDictionary, NSPoint, NSString};
use winit::window::Window;

use super::bus::{self, UiTarget};
use super::{host, look};

/// 단축키 표시. 띄운 메뉴가 열린 동안에만 그 키로 고를 수 있다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shortcut {
    /// 소문자 글자나 AppKit 기능키 글자(예: "\u{8}" 지우기).
    pub(crate) key: String,
    pub(crate) cmd: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    pub(crate) ctrl: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Item(Item),
    Separator,
    /// 고를 수 없는 묶음 제목.
    Header(String),
    Submenu { label: String, symbol: Option<&'static str>, enabled: bool, entries: Vec<Entry> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) id: String,
    pub(crate) label: String,
    /// SF Symbols 이름.
    pub(crate) symbol: Option<&'static str>,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) checked: bool,
    /// 되돌리기 어려운 동작 — 붉은 글로 보인다.
    pub(crate) danger: bool,
    pub(crate) enabled: bool,
}

impl Item {
    pub(crate) fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self { id: id.into(), label: label.into(), symbol: None, shortcut: None, checked: false, danger: false, enabled: true }
    }
    pub(crate) fn symbol(mut self, name: &'static str) -> Self {
        self.symbol = Some(name);
        self
    }
    pub(crate) fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
    pub(crate) fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    pub(crate) fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub(crate) fn shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }
}

impl From<Item> for Entry {
    fn from(item: Item) -> Self {
        Entry::Item(item)
    }
}

/// 열린(또는 열 차례인) 메뉴 하나. 메뉴가 닫힐 때까지 타깃·메뉴를 쥐고 있는다.
struct Pending {
    menu: Retained<NSMenu>,
    view: Retained<NSView>,
    at: NSPoint,
    target: Retained<UiTarget>,
}

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static OPENER: RefCell<Option<Retained<Opener>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: 상위 NSObject 는 서브클래싱 제약이 없고, Opener 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermMenuOpener"]
    struct Opener;

    impl Opener {
        #[unsafe(method(kasaOpenMenu:))]
        fn open_menu(&self, _arg: Option<&AnyObject>) {
            run_pending();
        }
    }
);

/// 논리 px(좌상단 기준) `at` 에 메뉴를 연다. 첫 항목의 왼쪽 위가 그 점에 온다.
/// 고른 항목은 `bus::Event { owner: Menu, tag, kind: Item(id) }`, 그냥 닫히면 `Closed` 로 돌아온다.
/// 앞서 열린 메뉴가 아직 열릴 차례면 그것을 버리고 이것을 연다.
pub(crate) fn open(window: &Window, tag: u64, entries: &[Entry], at: (f64, f64)) {
    let Some(pending) = build(window, tag, entries, at) else { return };
    PENDING.with(|p| {
        if let Some(old) = p.borrow_mut().replace(pending) {
            old.target.finish_menu();
        }
    });
    schedule_open();
}

/// 열린 메뉴를 닫는다(검증 실행의 자동 닫기 등). 고른 항목 없이 닫히므로 `Closed` 가 온다.
pub(crate) fn cancel_open() {
    CURRENT.with(|c| {
        if let Some(menu) = c.borrow().as_ref() {
            menu.cancelTracking();
        }
    });
}

thread_local! {
    static CURRENT: RefCell<Option<Retained<NSMenu>>> = const { RefCell::new(None) };
}

fn schedule_open() {
    let mtm = MainThreadMarker::new().expect("메뉴는 메인 스레드에서 연다");
    let opener = OPENER.with(|o| {
        o.borrow_mut()
            .get_or_insert_with(|| unsafe { msg_send![Opener::alloc(mtm), init] })
            .clone()
    });
    unsafe {
        let _: () = msg_send![&*opener, performSelector: sel!(kasaOpenMenu:), withObject: Option::<&AnyObject>::None, afterDelay: 0.0f64];
    }
}

fn run_pending() {
    let Some(pending) = PENDING.with(|p| p.borrow_mut().take()) else { return };
    CURRENT.with(|c| *c.borrow_mut() = Some(pending.menu.clone()));
    pending.target.begin_menu();
    super::capture::menu_opened();
    pending.menu.popUpMenuPositioningItem_atLocation_inView(None, pending.at, Some(&pending.view));
    CURRENT.with(|c| *c.borrow_mut() = None);
    pending.target.finish_menu();
}

fn build(window: &Window, tag: u64, entries: &[Entry], at: (f64, f64)) -> Option<Pending> {
    let mtm = MainThreadMarker::new()?;
    let (_, view) = host::main_view(window)?;
    let mut ids = Vec::new();
    collect_ids(entries, &mut ids);
    let target = bus::menu_target(tag, ids);
    let mut next = 0usize;
    let menu = make_menu(mtm, entries, &target, &mut next);
    menu.setAppearance(Some(&look::appearance()));
    Some(Pending { menu, view, at: NSPoint::new(at.0, at.1), target })
}

fn collect_ids(entries: &[Entry], out: &mut Vec<String>) {
    for entry in entries {
        match entry {
            Entry::Item(item) => out.push(item.id.clone()),
            Entry::Submenu { entries, .. } => collect_ids(entries, out),
            Entry::Separator | Entry::Header(_) => {}
        }
    }
}

fn make_menu(mtm: MainThreadMarker, entries: &[Entry], target: &UiTarget, next: &mut usize) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));
    menu.setAutoenablesItems(false);
    for entry in entries {
        match entry {
            Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            Entry::Header(title) => menu.addItem(&NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(title), mtm)),
            Entry::Item(item) => {
                let ns = make_item(mtm, &item.label, item.symbol);
                bus::wire_item(&ns, target, *next);
                *next += 1;
                ns.setEnabled(item.enabled);
                ns.setState(if item.checked { NSControlStateValueOn } else { NSControlStateValueOff });
                if let Some(shortcut) = &item.shortcut {
                    ns.setKeyEquivalent(&NSString::from_str(&shortcut.key));
                    ns.setKeyEquivalentModifierMask(modifiers(shortcut));
                }
                if item.danger && item.enabled {
                    ns.setAttributedTitle(Some(&danger_title(&item.label)));
                }
                menu.addItem(&ns);
            }
            Entry::Submenu { label, symbol, enabled, entries } => {
                let ns = make_item(mtm, label, *symbol);
                let sub = make_menu(mtm, entries, target, next);
                ns.setSubmenu(Some(&sub));
                ns.setEnabled(*enabled);
                menu.addItem(&ns);
            }
        }
    }
    menu
}

fn make_item(mtm: MainThreadMarker, label: &str, symbol: Option<&str>) -> Retained<NSMenuItem> {
    let ns = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(label),
            None,
            &NSString::from_str(""),
        )
    };
    if let Some(image) = symbol.and_then(|name| NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)) {
        ns.setImage(Some(&image));
    }
    ns
}

fn modifiers(shortcut: &Shortcut) -> NSEventModifierFlags {
    let mut flags = NSEventModifierFlags::empty();
    if shortcut.cmd {
        flags |= NSEventModifierFlags::Command;
    }
    if shortcut.shift {
        flags |= NSEventModifierFlags::Shift;
    }
    if shortcut.alt {
        flags |= NSEventModifierFlags::Option;
    }
    if shortcut.ctrl {
        flags |= NSEventModifierFlags::Control;
    }
    flags
}

fn danger_title(label: &str) -> Retained<NSAttributedString> {
    let red = NSColor::systemRedColor();
    // SAFETY: AppKit 이 내보내는 속성 이름 상수다.
    let key = unsafe { NSForegroundColorAttributeName };
    let attrs = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[&*red as &AnyObject]);
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &NSString::from_str(label), Some(&attrs)) }
}
