//! 맥 설정 창의 AppKit 껍데기 — 사이드바(검색 칸·쪽 목록)와 제목줄(뒤로·앞으로·쪽 이름), 그리고 본문 자리.
//!
//! winit 은 창의 contentView 를 늘 제 뷰로 바꿔 읽는다(winit 0.30 `window_delegate.rs` `view()` 의
//! `Retained::cast`). 그래서 winit 뷰를 본문 자리로 옮기지 않고, 그 위에 NSSplitViewController 의 뷰를 덮어 얹는다.
//! 분할 뷰와 본문 칸은 클릭을 받지 않고 아래 winit 뷰로 흘려(`hitTest:` 가 nil), AppKit 폼이 아직 없는 쪽은
//! wgpu 페인터가 본문 자리에 그대로 그린다. AppKit 폼이 있는 쪽은 본문 칸 위에 폼을 얹는다.

mod form;
mod key_field;
pub(super) use key_field::{event_chord, key_code};
// 남은 쪽(터미널·창과 칸·코딩 에이전트·캐릭터·계정·연결 기기·알림·피드백)이 쓸 부품이 함께 들어 있다 —
// 그 쪽들이 오르면 이 허용을 걷는다.
#[allow(dead_code, unused_imports)]
mod page;
mod sidebar;

#[allow(unused_imports)]
pub(crate) use page::{Art, Button, ButtonStyle, Choice, Control, Group, Mark, Meter, Notice, Page, Paint, Ramp, Row, RowArt, Tone};

use std::cell::RefCell;
use std::sync::{Arc, Weak};


use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{define_class, msg_send, sel, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSControlTextEditingDelegate, NSImage, NSScrollView, NSSearchField,
    NSSearchFieldDelegate, NSSplitView, NSSplitViewController, NSSplitViewDividerStyle, NSSplitViewItem,
    NSTableColumn, NSTableView, NSTableViewStyle, NSTextFieldDelegate, NSTextView, NSToolbar,
    NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarItem, NSTrackingSeparatorToolbarItem, NSView,
    NSViewController, NSWindow, NSWindowTitleVisibility, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSNotification, NSPoint, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::{bus, focus};
use crate::{App, SettingsCat, SettingsInput};

/// 사이드바 폭(포인트). Rex·시스템 설정의 사이드바와 같은 자리다.
const SIDEBAR_W: f64 = 220.0;

/// 껍데기 자신의 bus tag. 폼 부품의 tag(`form::SLOT_BITS` 로 차례·자리를 싼 값)와 겹치지 않게 맨 위 비트를 쓴다.
const SHELL: u64 = 1 << 63;
const TAG_BACK: u64 = SHELL | 1;
const TAG_FORWARD: u64 = SHELL | 2;
const TAG_SELECT: u64 = SHELL | 3;
const TAG_SEARCH: u64 = SHELL | 4;
const TAG_SUBMIT: u64 = SHELL | 5;
const TAG_CLOSE: u64 = SHELL | 6;
const TAG_FIND: u64 = SHELL | 7;
/// 폼이 내려갔다 — 비워 둔 자리(`Control::Canvas`)를 wgpu 가 다시 그린다.
const TAG_REDRAW: u64 = SHELL | 8;

enum Msg {
    Fire(u64),
    Text(u64, String),
    Select(SettingsCat),
    Search(String),
    Submit,
    Back,
    Forward,
    Close,
    Find,
}

/// 델리게이트·블록에서 온 것도 타깃과 같은 길(`UserEvent::MacUi`)로 보낸다.
fn post(tag: u64, kind: bus::Kind) {
    bus::post(bus::Event { owner: bus::Owner::Settings, tag, kind });
}

fn ns(value: &str) -> Retained<NSString> {
    NSString::from_str(&crate::native_strings::text(value))
}

pub(crate) struct HubState {
    split: RefCell<Option<Retained<NSSplitView>>>,
    back: Retained<bus::UiTarget>,
    forward: Retained<bus::UiTarget>,
}

define_class!(
    // SAFETY: NSObject 는 서브클래싱 제약이 없고, Hub 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsHub"]
    #[ivars = HubState]
    pub(crate) struct Hub;

    unsafe impl NSObjectProtocol for Hub {}

    impl Hub {
        /// 폼이 내려갔다 — 비워 둔 자리가 있으면 wgpu 가 그 자리를 따라 다시 그린다.
        #[unsafe(method(clipChanged:))]
        fn clip_changed(&self, _notification: &NSNotification) {
            if form::CANVAS_ON.load(std::sync::atomic::Ordering::Relaxed) {
                post(TAG_REDRAW, bus::Kind::Action);
            }
        }
    }

    unsafe impl NSControlTextEditingDelegate for Hub {
        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, notification: &NSNotification) {
            if let Some(field) = notification.object().and_then(|object| object.downcast::<NSSearchField>().ok()) {
                post(TAG_SEARCH, bus::Kind::Item(field.stringValue().to_string()));
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, control: &objc2_app_kit::NSControl, _view: &NSTextView, command: Sel) -> bool {
            let submit = command == sel!(insertNewline:) && control.isKindOfClass(NSSearchField::class());
            if submit {
                post(TAG_SUBMIT, bus::Kind::Action);
            }
            submit
        }
    }

    unsafe impl NSTextFieldDelegate for Hub {}
    unsafe impl NSSearchFieldDelegate for Hub {}

    unsafe impl NSToolbarDelegate for Hub {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(&self, _toolbar: &NSToolbar, identifier: &NSString, _insert: bool) -> Option<Retained<NSToolbarItem>> {
            self.toolbar_item(identifier)
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn defaults(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar_items()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar_items()
        }
    }
);

const SEPARATOR: &str = "kasaterm.settings.separator";
const BACK: &str = "kasaterm.settings.back";
const FORWARD: &str = "kasaterm.settings.forward";

fn toolbar_items() -> Retained<NSArray<NSString>> {
    NSArray::from_retained_slice(&[NSString::from_str(SEPARATOR), NSString::from_str(BACK), NSString::from_str(FORWARD)])
}

impl Hub {
    fn toolbar_item(&self, identifier: &NSString) -> Option<Retained<NSToolbarItem>> {
        let mtm = MainThreadMarker::from(self);
        match identifier.to_string().as_str() {
            SEPARATOR => {
                let split = self.ivars().split.borrow().clone()?;
                let item = NSTrackingSeparatorToolbarItem::trackingSeparatorToolbarItemWithIdentifier_splitView_dividerIndex(
                    identifier, &split, 0,
                );
                Some(Retained::into_super(item))
            }
            BACK | FORWARD => {
                let back = identifier.to_string() == BACK;
                let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                let symbol = if back { "chevron.left" } else { "chevron.right" };
                item.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), None).as_deref());
                item.setLabel(&ns(if back { "뒤로" } else { "앞으로" }));
                item.setToolTip(Some(&ns(if back { "뒤로" } else { "앞으로" })));
                item.setNavigational(true);
                item.setBordered(true);
                item.setAutovalidates(false);
                item.setEnabled(false);
                let target: &AnyObject = if back { &self.ivars().back } else { &self.ivars().forward };
                unsafe {
                    item.setTarget(Some(target));
                    item.setAction(Some(bus::action()));
                }
                Some(item)
            }
            _ => None,
        }
    }

    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(HubState {
            split: RefCell::new(None),
            back: bus::target(bus::Owner::Settings, TAG_BACK),
            forward: bus::target(bus::Owner::Settings, TAG_FORWARD),
        });
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: NSSplitView 는 서브클래싱 제약이 없고, 이 뷰는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSSplitView, NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsSplitView"]
    struct PassSplitView;

    impl PassSplitView {
        /// 사이드바 밖(본문 칸·나눔선)은 아래 winit 뷰가 받는다 — 폭은 고정이라 나눔선을 끌 일도 없다.
        /// 분할 뷰 항목은 칸마다 감싸개 뷰를 한 겹 두므로, 나 자신과 내 바로 아래 감싸개가 잡히면 흘린다.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            let me: *const NSView = &***self;
            // SAFETY: super 가 돌려준 뷰는 이 뷰 아래에 살아 있고, 부모 뷰 읽기는 메인 스레드에서만 한다.
            let wrapper = unsafe { hit.as_ref().and_then(|view| view.superview()) }.is_some_and(|parent| std::ptr::eq(&*parent, me));
            if std::ptr::eq(hit.cast_const(), me) || wrapper { std::ptr::null_mut() } else { hit }
        }
    }
);

define_class!(
    // SAFETY: NSView 는 서브클래싱 제약이 없고, 이 뷰는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsPassView"]
    #[ivars = bool]
    struct PassView;

    impl PassView {
        /// 빈 자리는 winit 뷰로 흘린다. 본문 칸은 자기만, 맨 바깥 칸은 바로 아래 감싸개까지 흘린다 —
        /// 분할 뷰 컨트롤러는 분할 뷰를 평범한 NSView 한 겹에 싸서 내주는데, 그 감싸개가 wgpu 쪽 본문 클릭을 먹었다.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            let me: *const NSView = &**self;
            // SAFETY: super 가 돌려준 뷰는 이 뷰 아래에 살아 있고, 부모 뷰 읽기는 메인 스레드에서만 한다.
            let child = *self.ivars() && unsafe { hit.as_ref().and_then(|view| view.superview()) }.is_some_and(|parent| std::ptr::eq(&*parent, me));
            if std::ptr::eq(hit.cast_const(), me) || child { std::ptr::null_mut() } else { hit }
        }
    }
);

impl PassSplitView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

impl PassView {
    /// `children` 이면 바로 아래 자식 뷰가 잡혀도 흘린다(맨 바깥 칸).
    fn new(mtm: MainThreadMarker, children: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(children);
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Default)]
struct History {
    back: Vec<SettingsCat>,
    forward: Vec<SettingsCat>,
    current: Option<SettingsCat>,
    /// 뒤로·앞으로로 옮긴 걸음은 다시 기록하지 않는다.
    travelling: bool,
}

/// 쪽 하나를 그리는 데 껍데기가 알아야 할 것 — `native_settings` 가 그 프레임의 스냅숏에서 만든다.
pub(crate) struct Frame {
    pub category: SettingsCat,
    pub active: SettingsCat,
    pub title: String,
    pub query: String,
    pub results: Vec<SettingsCat>,
    pub page: Option<Page>,
    /// 이 이름의 묶음이 보이게 폼을 내린다(날씨·앱 하단바 칸으로 들어올 때).
    pub jump: Option<&'static str>,
}

pub(crate) struct Shell {
    window: Retained<NSWindow>,
    host: Retained<NSView>,
    split: Retained<NSSplitViewController>,
    hub: Retained<Hub>,
    source: Retained<sidebar::Source>,
    table: Retained<NSTableView>,
    search: Retained<NSSearchField>,
    toolbar: Retained<NSToolbar>,
    body: Retained<PassView>,
    form: form::Form,
    form_on: bool,
    history: History,
    title: String,
    focus_field: Option<SettingsInput>,
    keys: Option<Retained<AnyObject>>,
    winit: Weak<Window>,
    jumped: Option<&'static str>,
}

impl Shell {
    /// `KASATERM_SETTINGS_APPKIT=0` 이면 예전 wgpu 설정 창 그대로 — 전후 비교와 되돌리기 길이다.
    pub(crate) fn install(window: &Arc<Window>) -> Option<Self> {
        if std::env::var("KASATERM_SETTINGS_APPKIT").as_deref() == Ok("0") {
            return None;
        }
        let mtm = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: winit 의 창 손잡이는 살아 있는 NSView 를 가리킨다.
        let host: Retained<NSView> = unsafe { Retained::retain(handle.ns_view.as_ptr().cast())? };
        let ns_window = host.window()?;

        let hub = Hub::new(mtm);
        let search = NSSearchField::new(mtm);
        search.setPlaceholderString(Some(&ns("검색")));
        unsafe { search.setDelegate(Some(ProtocolObject::from_ref(&*hub))) };
        search.setTranslatesAutoresizingMaskIntoConstraints(false);

        let table = NSTableView::new(mtm);
        table.setStyle(NSTableViewStyle::SourceList);
        table.setHeaderView(None);
        table.setFloatsGroupRows(false);
        table.setIntercellSpacing(objc2_foundation::NSSize::new(0.0, 2.0));
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &NSString::from_str("page"));
        column.setWidth(SIDEBAR_W - 24.0);
        table.addTableColumn(&column);
        table.setColumnAutoresizingStyle(objc2_app_kit::NSTableViewColumnAutoresizingStyle::FirstColumnOnlyAutoresizingStyle);
        let source = sidebar::Source::new(mtm);
        source.install(&table);
        let list = NSScrollView::new(mtm);
        list.setDocumentView(Some(&table));
        list.setDrawsBackground(false);
        list.setHasVerticalScroller(true);
        list.setAutohidesScrollers(true);
        list.setTranslatesAutoresizingMaskIntoConstraints(false);

        let side = NSView::new(mtm);
        side.addSubview(&search);
        side.addSubview(&list);
        let guide = side.safeAreaLayoutGuide();
        search.topAnchor().constraintEqualToAnchor_constant(&guide.topAnchor(), 6.0).setActive(true);
        search.leadingAnchor().constraintEqualToAnchor_constant(&side.leadingAnchor(), 10.0).setActive(true);
        side.trailingAnchor().constraintEqualToAnchor_constant(&search.trailingAnchor(), 10.0).setActive(true);
        list.topAnchor().constraintEqualToAnchor_constant(&search.bottomAnchor(), 8.0).setActive(true);
        list.leadingAnchor().constraintEqualToAnchor(&side.leadingAnchor()).setActive(true);
        list.trailingAnchor().constraintEqualToAnchor(&side.trailingAnchor()).setActive(true);
        list.bottomAnchor().constraintEqualToAnchor(&side.bottomAnchor()).setActive(true);
        let side_controller = NSViewController::new(mtm);
        side_controller.setView(&side);

        let body = PassView::new(mtm, false);
        let body_controller = NSViewController::new(mtm);
        body_controller.setView(&body);

        let split = NSSplitViewController::new(mtm);
        let split_view = PassSplitView::new(mtm);
        split_view.setVertical(true);
        split_view.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split.setSplitView(&split_view);
        let side_item = NSSplitViewItem::sidebarWithViewController(&side_controller);
        side_item.setMinimumThickness(SIDEBAR_W);
        side_item.setMaximumThickness(SIDEBAR_W);
        side_item.setCanCollapse(false);
        side_item.setAllowsFullHeightLayout(true);
        split.addSplitViewItem(&side_item);
        split.addSplitViewItem(&NSSplitViewItem::splitViewItemWithViewController(&body_controller));
        let fill = NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
        let root = PassView::new(mtm, true);
        root.setFrame(host.bounds());
        root.setAutoresizingMask(fill);
        host.addSubview(&root);
        let content = split.view();
        content.setFrame(root.bounds());
        content.setAutoresizingMask(fill);
        root.addSubview(&content);

        *hub.ivars().split.borrow_mut() = Some(Retained::into_super(split_view));
        let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str("kasaterm.settings"));
        toolbar.setDelegate(Some(ProtocolObject::from_ref(&*hub)));
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        toolbar.setAllowsUserCustomization(false);
        ns_window.setToolbar(Some(&toolbar));
        ns_window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        ns_window.setTitleVisibility(NSWindowTitleVisibility::Visible);
        ns_window.makeFirstResponder(Some(&host));

        let keys = key_monitor(&ns_window);
        let form = form::Form::new(mtm);
        let clip = form.scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        // SAFETY: Drop 에서 같은 관찰자를 거둔다.
        unsafe {
            objc2_foundation::NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                &hub,
                sel!(clipChanged:),
                Some(objc2_app_kit::NSViewBoundsDidChangeNotification),
                Some(&clip),
            );
        }
        Some(Self {
            window: ns_window,
            host,
            split,
            hub,
            source,
            table,
            search,
            toolbar,
            body,
            form,
            form_on: false,
            history: History::default(),
            title: String::new(),
            focus_field: None,
            keys,
            winit: Arc::downgrade(window),
            jumped: None,
        })
    }

    /// 본문 자리(포인트, 창 왼쪽 위 기준) — 사이드바 오른쪽, 제목줄 아래.
    pub(crate) fn body(&self) -> (f64, f64, f64, f64) {
        let bounds = self.host.bounds();
        let layout = self.window.contentLayoutRect();
        let top = (bounds.size.height - (layout.origin.y + layout.size.height)).clamp(0.0, bounds.size.height);
        // 분할 뷰 항목은 본문 칸을 한 겹 더 싸서 놓는다 — 제 frame 이 아니라 winit 뷰 좌표로 바꿔 잰다.
        let left = self.body.convertRect_toView(self.body.bounds(), Some(&self.host)).origin.x.clamp(0.0, bounds.size.width);
        (left, top, bounds.size.width - left, bounds.size.height - top)
    }

    /// wgpu 가 그릴 자리 — (id, 자리, 보이는 칸) 포인트, 창 내용 왼쪽 위 기준.
    pub(crate) fn canvases(&self) -> Vec<(&'static str, (f64, f64, f64, f64), (f64, f64, f64, f64))> {
        let rect = |r: objc2_foundation::NSRect| (r.origin.x, r.origin.y, r.size.width, r.size.height);
        if !self.form_on {
            return Vec::new();
        }
        self.form.canvases(&self.host).into_iter().map(|(id, at, clip)| (id, rect(at), rect(clip))).collect()
    }

    pub(crate) fn focus_search(&self) {
        self.window.makeFirstResponder(Some(&self.search));
    }

    /// AppKit 글 칸(검색·폼)이 글자를 받는 중 — 메뉴의 ⌘C·⌘V 를 그 칸에 넘길 때 본다.
    pub(crate) fn editing_text(&self) -> bool {
        self.window.firstResponder().is_some_and(|responder| responder.isKindOfClass(objc2_app_kit::NSText::class()))
    }

    pub(crate) fn searching(&self) -> bool {
        self.search.currentEditor().is_some()
    }

    /// 리그 한 걸음(`KASATERM_AUTOSETTINGS_APPKIT`). 사이드바·제목줄 걸음은 여기서, 폼 걸음은 폼이 받는다.
    /// `select:<칸 키>` · `search:<글>` · `submit` · `back` · `forward` · `find`.
    pub(crate) fn rig(&self, step: &str) -> bool {
        let (verb, rest) = step.split_once(':').unwrap_or((step, ""));
        match verb {
            "select" => {
                let Some(cat) = SettingsCat::from_web_key(rest) else { return false };
                let Some(row) = self.source.row_of(cat) else { return false };
                self.table.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
            }
            "search" | "submit" => {
                if verb == "search" {
                    self.search.setStringValue(&NSString::from_str(rest));
                    post(TAG_SEARCH, bus::Kind::Item(rest.to_owned()));
                } else {
                    post(TAG_SUBMIT, bus::Kind::Action);
                }
            }
            "find" => self.focus_search(),
            "key" => {
                // 앱 이벤트 줄 끝에 키를 넣는다 — 사람 키처럼 로컬 감시(key_monitor)와 첫 응답자를 지난다.
                use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
                let (flags, key, code) = match rest {
                    "cmd+w" => (NSEventModifierFlags::Command, "w", 13u16),
                    "cmd+f" => (NSEventModifierFlags::Command, "f", 3),
                    "cmd+," => (NSEventModifierFlags::Command, ",", 43),
                    "esc" => (NSEventModifierFlags::empty(), "\u{1b}", 53),
                    _ => return false,
                };
                let characters = NSString::from_str(key);
                let event: Option<Retained<NSEvent>> = unsafe {
                    msg_send![objc2_app_kit::NSEvent::class(),
                        keyEventWithType: NSEventType::KeyDown,
                        location: NSPoint::new(0.0, 0.0),
                        modifierFlags: flags,
                        timestamp: 0.0f64,
                        windowNumber: self.window.windowNumber(),
                        context: std::ptr::null::<AnyObject>(),
                        characters: &*characters,
                        charactersIgnoringModifiers: &*characters,
                        isARepeat: false,
                        keyCode: code]
                };
                let Some(event) = event else { return false };
                NSApplication::sharedApplication(MainThreadMarker::from(&*self.window)).postEvent_atStart(&event, false);
            }
            "shot" => {
                let path = std::path::PathBuf::from(rest);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    if let Err(error) = super::capture::shoot(&path) {
                        eprintln!("[autosettings-appkit] shot failed: {error}");
                    }
                });
            }
            "hit" => {
                // 창 내용 왼쪽 위 기준 포인트. NSWindow 가 마우스를 보낼 뷰를 그대로 묻는다.
                let (x, y) = rest.split_once(',').map_or((0.0, 0.0), |(x, y)| (x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0)));
                let height = self.host.bounds().size.height;
                let hit = self.host.hitTest(NSPoint::new(x, height - y));
                let mut chain = Vec::new();
                let mut view = hit;
                while let Some(current) = view {
                    chain.push(current.class().name().to_string_lossy().into_owned());
                    view = unsafe { current.superview() };
                }
                eprintln!("[autosettings-appkit] hit {x},{y} → {}", chain.join(" < "));
            }
            "back" | "forward" => {
                let id = if verb == "back" { BACK } else { FORWARD };
                let Some(item) = self.toolbar.items().iter().find(|item| item.itemIdentifier().to_string() == id) else {
                    return false;
                };
                if !item.isEnabled() {
                    return false;
                }
                let mtm = MainThreadMarker::from(&*self.toolbar);
                unsafe {
                    objc2_app_kit::NSApplication::sharedApplication(mtm).sendAction_to_from(
                        item.action().unwrap_or(sel!(kasaBack:)),
                        item.target().as_deref(),
                        Some(&item),
                    );
                }
            }
            _ => return self.form_on && self.form.rig(verb, rest),
        }
        true
    }

    pub(crate) fn scroll_form_page(&self) -> bool {
        self.form_on && self.form.scroll_page()
    }

    /// 창 서버 번호 — AppKit 부품까지 찍으려면 GPU 프레임이 아니라 이 창을 찍는다.
    pub(crate) fn window_number(&self) -> isize {
        self.window.windowNumber()
    }

    pub(crate) fn first_result(&self) -> Option<SettingsCat> {
        self.source.first_page()
    }

    /// 그린 프레임에 맞춰 사이드바 줄·고른 쪽·제목·뒤로/앞으로·본문 폼을 맞춘다.
    /// 비워 둔 자리가 바뀌었으면 `true` — 그리기를 한 번 더 부른다.
    pub(crate) fn sync(&mut self, frame: Frame) -> bool {
        let before = self.canvases();
        let lines = sidebar_lines(&frame.query, &frame.results);
        self.source.show(&self.table, lines, frame.active);
        if frame.query.is_empty() && !self.searching() && self.search.stringValue().length() > 0 {
            self.search.setStringValue(&NSString::from_str(""));
        }
        let moved = self.history.current != Some(frame.category);
        if moved {
            self.form.forget_scroll();
        }
        if self.history.current != Some(frame.category) {
            if let Some(previous) = self.history.current.filter(|_| !self.history.travelling) {
                self.history.back.push(previous);
                self.history.forward.clear();
            }
            self.history.current = Some(frame.category);
        }
        self.history.travelling = false;
        self.enable(BACK, !self.history.back.is_empty());
        self.enable(FORWARD, !self.history.forward.is_empty());
        if self.title != frame.title {
            self.window.setTitle(&ns(&frame.title));
            self.title = frame.title;
        }
        match frame.page {
            Some(page) => {
                if !self.form_on {
                    self.body.addSubview(&self.form.scroll);
                    let guide = self.body.safeAreaLayoutGuide();
                    let scroll = &self.form.scroll;
                    scroll.topAnchor().constraintEqualToAnchor(&guide.topAnchor()).setActive(true);
                    scroll.leadingAnchor().constraintEqualToAnchor(&self.body.leadingAnchor()).setActive(true);
                    scroll.trailingAnchor().constraintEqualToAnchor(&self.body.trailingAnchor()).setActive(true);
                    scroll.bottomAnchor().constraintEqualToAnchor(&self.body.bottomAnchor()).setActive(true);
                    self.form_on = true;
                }
                self.form.show(&page);
                if let Some(title) = frame.jump.filter(|title| self.jumped != Some(*title)) {
                    self.form.reveal(title);
                }
                self.jumped = frame.jump;
                if let Some(field) = self.focus_field.take() {
                    if let Some(input) = self.form.field(field) {
                        self.window.makeFirstResponder(Some(&input));
                    }
                }
            }
            None if self.form_on => {
                self.form.scroll.removeFromSuperview();
                self.form.clear();
                self.form_on = false;
                if let Some(window) = self.winit.upgrade() {
                    focus::restore(&window);
                }
            }
            None => {}
        }
        if self.form_on {
            self.form.scroll.layoutSubtreeIfNeeded();
        }
        before != self.canvases()
    }

    fn enable(&self, identifier: &str, enabled: bool) {
        for item in self.toolbar.items().iter() {
            if item.itemIdentifier().to_string() == identifier && item.isEnabled() != enabled {
                item.setEnabled(enabled);
            }
        }
    }

    fn travel(&mut self, back: bool) -> Option<SettingsCat> {
        let current = self.history.current?;
        let (from, to) = if back {
            (&mut self.history.back, &mut self.history.forward)
        } else {
            (&mut self.history.forward, &mut self.history.back)
        };
        let next = from.pop()?;
        to.push(current);
        self.history.travelling = true;
        Some(next)
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        *self.hub.ivars().split.borrow_mut() = None;
        unsafe { objc2_foundation::NSNotificationCenter::defaultCenter().removeObserver(&self.hub) };
        if let Some(monitor) = self.keys.take() {
            unsafe { objc2_app_kit::NSEvent::removeMonitor(&monitor) };
        }
        // 표·검색 칸·제목줄은 위임자를 약하게 쥐지 않는 옛 길도 있어, 창이 남아 있는 동안 먼저 끊는다.
        unsafe {
            self.table.setDelegate(None);
            self.table.setDataSource(None);
            self.search.setDelegate(None);
        }
        self.toolbar.setDelegate(None);
        self.window.setToolbar(None);
        if let Some(root) = unsafe { self.split.view().superview() } {
            root.removeFromSuperview();
        }
    }
}

/// 글 칸이 키를 받는 동안에도 설정 창 단축키(⌘W·⌘, 닫기, ⌘F 검색)가 먹게 한다 — 그 키는 winit 뷰가 아니라
/// 필드 편집기로 가고, 앱 메뉴에 그 단축키 항목이 없어 그냥 두면 삑 소리만 난다.
fn key_monitor(window: &NSWindow) -> Option<Retained<AnyObject>> {
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};
    let ours = window as *const NSWindow as usize;
    let block = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit 이 넘긴 이벤트는 이 블록이 도는 동안 살아 있다.
        let key = unsafe { event.as_ref() };
        let Some(mtm) = MainThreadMarker::new() else { return event.as_ptr() };
        let Some(window) = key.window(mtm).filter(|window| &**window as *const NSWindow as usize == ours) else {
            return event.as_ptr();
        };
        let editing = window.firstResponder().is_some_and(|responder| responder.isKindOfClass(objc2_app_kit::NSText::class()));
        if !editing || !key.modifierFlags().contains(NSEventModifierFlags::Command) {
            return event.as_ptr();
        }
        match key.charactersIgnoringModifiers().map(|text| text.to_string().to_lowercase()).as_deref() {
            Some("w" | ",") => post(TAG_CLOSE, bus::Kind::Action),
            Some("f") => post(TAG_FIND, bus::Kind::Action),
            _ => return event.as_ptr(),
        }
        std::ptr::null_mut()
    });
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) }
}

/// 검색어가 없으면 묶음 사이에 틈을 두고, 있으면 틈 없이 맞는 쪽만(하위 쪽 포함) — wgpu 옆 목록과 같은 순서다.
fn sidebar_lines(query: &str, results: &[SettingsCat]) -> Vec<sidebar::Line> {
    if results.is_empty() {
        return vec![sidebar::Line::Empty];
    }
    let mut lines = Vec::new();
    for (index, cat) in results.iter().enumerate() {
        if query.trim().is_empty() {
            if index > 0 && crate::native_settings::NAV_GROUPS.contains(&index) {
                lines.push(sidebar::Line::Gap);
            }
        }
        lines.push(sidebar::Line::Page(*cat));
    }
    lines
}

impl App {
    /// 설정 창 AppKit 부품의 이벤트(`macos_ui::mac_ui_event` 가 넘긴다).
    pub(crate) fn mac_settings_event(&mut self, event: bus::Event) {
        let message = match (event.tag, event.kind) {
            (TAG_BACK, _) => Msg::Back,
            (TAG_FORWARD, _) => Msg::Forward,
            (TAG_SUBMIT, _) => Msg::Submit,
            (TAG_CLOSE, _) => Msg::Close,
            (TAG_FIND, _) => Msg::Find,
            (TAG_SEARCH, bus::Kind::Item(query)) => Msg::Search(query),
            (TAG_SELECT, bus::Kind::Item(key)) => match SettingsCat::from_web_key(&key) {
                Some(cat) => Msg::Select(cat),
                None => return,
            },
            (TAG_REDRAW, _) => {
                self.settings_request_redraw();
                return;
            }
            (tag, bus::Kind::Action) if tag & SHELL == 0 => Msg::Fire(tag),
            (tag, bus::Kind::Item(text)) if tag & SHELL == 0 => Msg::Text(tag, text),
            _ => return,
        };
        self.mac_settings_message(message);
        self.chrome_dirty = true;
        self.settings_request_redraw();
    }

    fn mac_settings_message(&mut self, message: Msg) {
        match message {
            Msg::Fire(tag) | Msg::Text(tag, _) => {
                let edit = self.mac_settings_shell().and_then(|shell| match &message {
                    Msg::Text(_, text) => shell.form.text(tag, text.clone()),
                    _ => shell.form.edit(tag),
                });
                let Some(edit) = edit else { return };
                self.with_settings_window_input(|app| match edit {
                    form::Edit::Press(target) => {
                        app.native_settings_press(target);
                        // 「직접 지정」·「이름 바꾸기」처럼 글 칸을 여는 동작은 wgpu 글 칸에 초점을 둔다 — 같은 칸의 AppKit 글 칸으로 옮긴다.
                        // 여기서 칸을 놓으면 그 마무리(flush)가 편집 상태를 거둬 AppKit 글 칸이 서기도 전에 사라진다 —
                        // 놓기는 AppKit 글 칸을 떠날 때 한다.
                        if let Some(field) = app.settings_input {
                            if let Some(shell) = app.mac_settings_shell() {
                                shell.focus_field = Some(field);
                            }
                        }
                    }
                    form::Edit::Text { field, value, commit } => app.native_settings_set_field(field, value.as_deref(), commit),
                    form::Edit::Focus(field) => {
                        if app.settings_input != Some(field) {
                            app.native_settings_focus(field);
                        }
                    }
                    form::Edit::Paint(field, rgb) => {
                        app.set_palette_edit = crate::theme::hex_str(rgb);
                        app.apply_color_edit(field);
                    }
                });
            }
            Msg::Select(cat) => self.with_settings_window_input(|app| app.native_settings_open_category(cat)).unwrap_or(()),
            Msg::Search(query) => {
                self.settings_scene.query = query;
                self.settings_scene.invalidate_hits();
            }
            Msg::Submit => {
                if let Some(cat) = self.mac_settings_shell().and_then(|shell| shell.first_result()) {
                    self.with_settings_window_input(|app| app.native_settings_open_category(cat));
                }
            }
            Msg::Close => {
                self.with_settings_window_input(Self::close_settings_window);
            }
            Msg::Find => {
                if let Some(shell) = self.mac_settings_shell() {
                    shell.focus_search();
                }
            }
            Msg::Back | Msg::Forward => {
                let back = matches!(message, Msg::Back);
                if let Some(cat) = self.mac_settings_shell().and_then(|shell| shell.travel(back)) {
                    self.with_settings_window_input(|app| app.native_settings_open_category(cat));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sidebar::Line;
    use crate::SettingsCat;

    #[test]
    fn sidebar_puts_gaps_between_groups_only_without_a_query() {
        let all = SettingsCat::NAV.to_vec();
        let lines = super::sidebar_lines("", &all);
        let gaps: Vec<usize> = lines.iter().enumerate().filter(|(_, line)| **line == Line::Gap).map(|(index, _)| index).collect();
        assert_eq!(lines.len(), all.len() + crate::native_settings::NAV_GROUPS.len() - 1);
        assert_eq!(lines[0], Line::Page(SettingsCat::General));
        assert_eq!(gaps, [2, 5, 12]);
        let found = super::sidebar_lines("계정", &[SettingsCat::Accounts, SettingsCat::Claude]);
        assert_eq!(found, [Line::Page(SettingsCat::Accounts), Line::Page(SettingsCat::Claude)]);
        assert_eq!(super::sidebar_lines("없는말", &[]), [Line::Empty]);
    }
}
