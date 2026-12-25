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
use objc2_foundation::{MainThreadMarker, NSAttributedString, NSDictionary, NSPoint, NSString, NSObjectProtocol};

use super::bus::{self, UiTarget};
use super::look;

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

impl Shortcut {
    /// 맥 표기(`⇧⌘D`)를 키와 수정키로. 글자 하나로 끝나지 않으면(init.lua 의 다른 표기 등) 없다.
    pub(crate) fn from_label(label: &str) -> Option<Self> {
        let mut shortcut = Self::default();
        let mut rest = label.trim();
        loop {
            let mut chars = rest.chars();
            match chars.next()? {
                '⌘' => shortcut.cmd = true,
                '⇧' => shortcut.shift = true,
                '⌥' => shortcut.alt = true,
                '⌃' => shortcut.ctrl = true,
                _ => break,
            }
            rest = chars.as_str();
        }
        let mut chars = rest.chars();
        let key = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        shortcut.key = key.to_lowercase().collect();
        Some(shortcut)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    Item(Item),
    Separator,
    Submenu { label: String, symbol: Option<&'static str>, enabled: bool, entries: Vec<Entry> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) id: String,
    pub(crate) label: String,
    /// SF Symbols 이름.
    pub(crate) symbol: Option<&'static str>,
    /// 심볼 색. 없으면 글자색을 따른다.
    pub(crate) tint: Option<[u8; 3]>,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) checked: bool,
    /// 되돌리기 어려운 동작 — 붉은 글로 보인다.
    pub(crate) danger: bool,
    pub(crate) enabled: bool,
    /// 글 아래 흐린 둘째 줄(macOS 14.4+, 그 앞 판에서는 툴팁).
    pub(crate) detail: Option<String>,
}

impl Item {
    pub(crate) fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self { id: id.into(), label: label.into(), symbol: None, tint: None, shortcut: None, checked: false, danger: false, enabled: true, detail: None }
    }
    pub(crate) fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
    pub(crate) fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    pub(crate) fn detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }
    pub(crate) fn dot(mut self, tint: [u8; 3]) -> Self {
        (self.symbol, self.tint) = (Some("circle.fill"), Some(tint));
        self
    }
    pub(crate) fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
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

        #[unsafe(method(kasaPickMenu:))]
        fn pick_menu(&self, path: Option<&NSString>) {
            if let Some(path) = path {
                pick(&path.to_string());
            }
        }
    }
);

/// 뷰 좌표 `at` 에 메뉴를 연다(본창의 winit 뷰면 논리 px, 좌상단 기준). 첫 항목의 왼쪽 위가 그 점에 온다.
/// 고른 항목은 `bus::Event { owner: Menu, tag, kind: Item(id) }`, 그냥 닫히면 `Closed` 로 돌아온다.
/// 앞서 열린 메뉴가 아직 열릴 차례면 그것을 버리고 이것을 연다.
pub(crate) fn open_in(view: Retained<NSView>, tag: u64, entries: &[Entry], at: (f64, f64)) {
    let Some(pending) = build(view, tag, entries, at) else { return };
    PENDING.with(|p| {
        if let Some(old) = p.borrow_mut().replace(pending) {
            old.target.finish_menu();
        }
    });
    schedule_open();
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

/// 화면 아래로 넘칠 만큼만 위로 올린 자리. AppKit 은 자리를 준 메뉴를 옮기지 않고 잘라 굴리게 해서, 창 맨 아래 단추에서 열면 두어 줄만 보였다.
fn fitted(menu: &NSMenu, view: &NSView, at: NSPoint) -> NSPoint {
    let Some(window) = view.window() else { return at };
    let Some(floor) = window.screen().map(|screen| screen.visibleFrame().origin.y) else { return at };
    let top = window.convertPointToScreen(view.convertPoint_toView(at, None)).y;
    let over = floor + 6.0 - (top - menu.size().height);
    if over <= 0.0 { return at; }
    NSPoint::new(at.x, if view.isFlipped() { at.y - over } else { at.y + over })
}

fn run_pending() {
    let Some(pending) = PENDING.with(|p| p.borrow_mut().take()) else { return };
    CURRENT.with(|c| *c.borrow_mut() = Some(pending.menu.clone()));
    pending.target.begin_menu();
    super::capture::menu_opened();
    schedule_rig_pick();
    let opened = std::time::Instant::now();
    let chose = pending.menu.popUpMenuPositioningItem_atLocation_inView(None, fitted(&pending.menu, &pending.view, pending.at), Some(&pending.view));
    if crate::verification_run() {
        eprintln!("macui menu: {:.0}ms 열림, 고름={chose}", opened.elapsed().as_secs_f64() * 1000.0);
    }
    CURRENT.with(|c| *c.borrow_mut() = None);
    pending.target.finish_menu();
}

/// 검증 실행: `KASATERM_MACUI_MENU_PICK="1:좌우로 나누기;2:캐릭터 바꾸기>기본>…"` — 열린 차례(1부터)의 메뉴에서
/// 그 글의 항목(`>` 로 하위 메뉴)을 `KASATERM_MACUI_MENU_PICK_MS`(기본 250) 뒤에 고른다. 고른 항목의 동작은 사람이
/// 누른 것과 같은 bus 길을 탄다. 메뉴가 열린 추적 루프(공통 모드)에서 돌아야 해서 지연 호출을 그 모드로 건다.
fn schedule_rig_pick() {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    if !crate::verification_run() {
        return;
    }
    let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    let path = NEXT_PICK.with(|next| next.borrow_mut().take()).or_else(|| {
        std::env::var("KASATERM_MACUI_MENU_PICK").ok()?
            .split(';')
            .filter_map(|step| step.split_once(':'))
            .find(|(k, _)| k.trim().parse::<u32>().ok() == Some(n))
            .map(|(_, path)| path.trim().to_string())
    });
    let Some(path) = path else { return };
    let delay = std::env::var("KASATERM_MACUI_MENU_PICK_MS").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(250.0);
    let Some(opener) = OPENER.with(|o| o.borrow().clone()) else { return };
    let modes = objc2_foundation::NSArray::from_retained_slice(&[NSString::from_str("kCFRunLoopCommonModes")]);
    unsafe {
        let _: () = msg_send![&*opener, performSelector: sel!(kasaPickMenu:), withObject: &*NSString::from_str(&path), afterDelay: delay / 1000.0, inModes: &*modes];
    }
}

thread_local! {
    static NEXT_PICK: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// 검증 대본(probe)용: 다음에 열리는 메뉴에서 그 항목을 고른다(`KASATERM_MACUI_MENU_PICK` 보다 앞선다).
pub(crate) fn pick_next(path: &str) {
    NEXT_PICK.with(|next| *next.borrow_mut() = Some(path.to_string()));
}

fn pick(path: &str) {
    let Some(top) = CURRENT.with(|c| c.borrow().clone()) else { return };
    let mut menu = top.clone();
    let mut steps = path.split('>').map(str::trim).peekable();
    while let Some(title) = steps.next() {
        let Some(item) = menu.itemWithTitle(&NSString::from_str(title)) else {
            let there: Vec<String> = menu.itemArray().iter().map(|item| item.title().to_string()).filter(|title| !title.is_empty()).collect();
            eprintln!("macui menu: 「{title}」 항목이 없다 — 있는 것: {}", there.join(" / "));
            break;
        };
        if steps.peek().is_none() {
            menu.performActionForItemAtIndex(menu.indexOfItem(&item));
            eprintln!("macui menu: 「{path}」 고름");
            break;
        }
        let Some(sub) = item.submenu() else { break };
        menu = sub;
    }
    top.cancelTracking();
}

fn build(view: Retained<NSView>, tag: u64, entries: &[Entry], at: (f64, f64)) -> Option<Pending> {
    let mtm = MainThreadMarker::new()?;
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
            Entry::Separator => {}
        }
    }
}

fn make_menu(mtm: MainThreadMarker, entries: &[Entry], target: &UiTarget, next: &mut usize) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(""));
    menu.setAutoenablesItems(false);
    for entry in entries {
        match entry {
            Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(mtm)),
            Entry::Item(item) => {
                let ns = make_item(mtm, &item.label, item.symbol);
                if let (Some([r, g, b]), Some(image)) = (item.tint, ns.image()) {
                    let color = NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0);
                    ns.setImage(Some(&look::tinted_symbol(&image, &color)));
                }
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
                if let Some(detail) = &item.detail {
                    let detail = NSString::from_str(detail);
                    if ns.respondsToSelector(sel!(setSubtitle:)) {
                        ns.setSubtitle(Some(&detail));
                    } else {
                        ns.setToolTip(Some(&detail));
                    }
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

#[cfg(test)]
mod tests {
    use super::Shortcut;

    #[test]
    fn mac_labels_become_key_equivalents() {
        let split = Shortcut::from_label("⇧⌘D").unwrap();
        assert_eq!((split.key.as_str(), split.cmd, split.shift, split.alt), ("d", true, true, false));
        assert_eq!(Shortcut::from_label("⌘,").unwrap().key, ",");
        assert!(Shortcut::from_label("Ctrl+Shift+D").is_none());
        assert!(Shortcut::from_label("").is_none());
    }
}
