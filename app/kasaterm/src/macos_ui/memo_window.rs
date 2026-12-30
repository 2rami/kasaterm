//! 화면에 붙는 메모 창(docs/design.md 「메모」). 메모 하나가 창 하나이고, 내용의 정본은 `kasa_socket::memo` 다.
//!
//! 창은 앱을 앞으로 끌어내지 않는 판(nonactivating NSPanel)이라 다른 앱을 쓰다가 눌러 적어도 카사텀 본창이 따라
//! 나오지 않는다. 고친 것은 이 파일이 바로 저장소에 쓰고, 저장소가 바뀌면 [`sync`] 가 창을 맞춘다 — 캐릭터나 다른
//! 기기가 고친 것도 같은 길로 온다.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;

use kasa_socket::memo::{self, Alarm, Memo, Patch, when};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearanceCustomization, NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSBezierPath, NSButton,
    NSCellImagePosition, NSColor, NSControl, NSDatePicker, NSDatePickerElementFlags, NSDatePickerStyle, NSEvent, NSEventMask, NSEventType,
    NSFloatingWindowLevel, NSFocusRingType, NSFont, NSImage, NSLineBreakMode, NSNormalWindowLevel, NSPanel, NSPopover,
    NSPopoverBehavior, NSResponder, NSScreen, NSTextDelegate, NSTextField, NSTextInputClient, NSTextView,
    NSTextViewDelegate, NSView, NSViewController, NSWindow, NSWindowButton, NSWindowDelegate,
    NSWindowStyleMask, NSWindowTitleVisibility,
};
use super::menu::Item;
use super::menus::NativeMenu;
use objc2_foundation::{NSDate, NSNotification, NSPoint, NSRect, NSRectEdge, NSSize, NSString};

const SIZE: NSSize = NSSize::new(260.0, 230.0);
const MIN: NSSize = NSSize::new(190.0, 130.0);
/// 숨긴 제목줄과 같은 높이라야 띠 전체가 끌리는 자리가 된다.
const STRIP: f64 = 28.0;
const FOOT: f64 = 32.0;
/// 색 점 하나의 누르는 폭. 여섯이 가장 좁은 종이에서도 새 메모와 고정핀 사이에 든다.
const DOT: f64 = 15.0;
/// 치는 동안에는 저장하지 않는다 — 저장마다 다른 기기가 받아 간다.
const SAVE_AFTER: f64 = 0.6;

type Rgb = [u8; 3];

/// (종이, 띠) — 밝을 때와 어두울 때.
fn paper(color: &str, light: bool) -> (Rgb, Rgb) {
    let (day, night) = match color {
        "green" => (([0xEA, 0xF7, 0xE3], [0xC2, 0xE5, 0xB0]), ([0x27, 0x32, 0x24], [0x3B, 0x55, 0x33])),
        "pink" => (([0xFD, 0xEB, 0xF2], [0xF6, 0xC3, 0xD6]), ([0x39, 0x28, 0x30], [0x5E, 0x38, 0x49])),
        "purple" => (([0xF2, 0xEC, 0xFC], [0xD7, 0xC8, 0xF3]), ([0x30, 0x2A, 0x3C], [0x4B, 0x3F, 0x68])),
        "blue" => (([0xE7, 0xF2, 0xFC], [0xB8, 0xD9, 0xF5]), ([0x24, 0x30, 0x3C], [0x34, 0x50, 0x69])),
        "gray" => (([0xF4, 0xF4, 0xF2], [0xDC, 0xDB, 0xD7]), ([0x2E, 0x2E, 0x2E], [0x48, 0x48, 0x48])),
        _ => (([0xFF, 0xF8, 0xD8], [0xFB, 0xE6, 0x90]), ([0x39, 0x34, 0x22], [0x5B, 0x50, 0x26])),
    };
    if light { day } else { night }
}

/// 고르는 점의 색. 띠와 같은 옅은 색이면 띠 위에서 안 보인다.
fn swatch(color: &str) -> Rgb {
    match color {
        "green" => [0x6F, 0xBF, 0x53],
        "pink" => [0xEE, 0x7F, 0xA6],
        "purple" => [0xA5, 0x83, 0xE4],
        "blue" => [0x5B, 0xA6, 0xE8],
        "gray" => [0xA3, 0xA1, 0x9B],
        _ => [0xF0, 0xBE, 0x2E],
    }
}

fn ns(rgb: Rgb, alpha: f64) -> Retained<NSColor> {
    let [r, g, b] = rgb.map(|c| f64::from(c) / 255.0);
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, alpha)
}

fn ink(light: bool, alpha: f64) -> Retained<NSColor> {
    ns(if light { [0x2B, 0x2A, 0x26] } else { [0xEF, 0xED, 0xE6] }, alpha)
}

fn fill(view: &NSView, color: &NSColor) {
    view.setWantsLayer(true);
    // SAFETY: `setWantsLayer` 뒤에는 레이어가 있고, `CGColor` 는 부르는 동안 살아 있다.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        let color: *mut std::ffi::c_void = msg_send![color, CGColor];
        let _: () = msg_send![layer, setBackgroundColor: color];
    }
}

/// 풍선 도움말과 손쉬운 사용 이름을 같은 말로.
fn label(view: &NSView, name: &str) {
    let name = NSString::from_str(name);
    view.setToolTip(Some(&name));
    // SAFETY: 모든 NSView 가 받는 손쉬운 사용 이름이다.
    unsafe { let _: () = msg_send![view, setAccessibilityLabel: &*name]; }
}

fn symbol(name: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
}

define_class!(
    // SAFETY: NSPanel 은 서브클래싱을 허용하고, 이 클래스는 ivar 도 Drop 도 두지 않는다.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermMemoPanel"]
    struct Panel;

    impl Panel {
        // 앱 메뉴의 복사·붙여넣기는 터미널 것이다 — 메모의 편집 키는 메뉴보다 먼저 여기서 글 칸에 준다.
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            self.edit_key(event) || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        // 글 칸은 제 메뉴를 연다. 여기까지 오는 것은 띠와 아래 줄에서 누른 것이다.
        #[unsafe(method(rightMouseDown:))]
        fn right_click(&self, event: &NSEvent) {
            if let Some(sheet) = self.sheet() { sheet.open_menu(event.locationInWindow()); }
        }
    }
);

define_class!(
    // SAFETY: NSButton 은 서브클래싱을 허용하고, 이 클래스는 ivar 도 Drop 도 두지 않는다.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermMemoButton"]
    struct Press;

    impl Press {
        // 다른 앱을 쓰다가 눌러도 한 번에 듣는다.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }
    }
);

#[derive(Default)]
struct Swatch {
    color: Cell<&'static str>,
    on: Cell<bool>,
}

define_class!(
    // SAFETY: NSButton 은 서브클래싱을 허용하고, 이 클래스는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermMemoDot"]
    #[ivars = Swatch]
    struct Dot;

    impl Dot {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // 점 여섯이 띠의 가운데를 차지한다. 끌면 창이 따라와야 띠를 잡을 자리가 남는다.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let Some(window) = self.window() else { return };
            let from = event.locationInWindow();
            while let Some(next) = window.nextEventMatchingMask(NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp) {
                let at = next.locationInWindow();
                if next.r#type() == NSEventType::LeftMouseUp {
                    if inside(self.convertPoint_fromView(at, None), self.bounds()) {
                        // SAFETY: 세울 때 준 동작과 받는 이 그대로다.
                        unsafe { self.sendAction_to(self.action(), self.target().as_deref()) };
                    }
                    return;
                }
                if (at.x - from.x).hypot(at.y - from.y) > 3.0 {
                    window.performWindowDragWithEvent(event);
                    return;
                }
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _dirty: NSRect) {
            let (bounds, light) = (self.bounds(), super::look::is_light());
            let circle = |size: f64| {
                let origin = NSPoint::new((bounds.size.width - size) / 2.0, (bounds.size.height - size) / 2.0);
                NSBezierPath::bezierPathWithOvalInRect(NSRect::new(origin, NSSize::new(size, size)))
            };
            ns(swatch(self.ivars().color.get()), 1.0).setFill();
            circle(if self.ivars().on.get() { 7.0 } else { 9.0 }).fill();
            if self.ivars().on.get() {
                ink(light, 0.8).setStroke();
                let ring = circle(11.5);
                ring.setLineWidth(1.5);
                ring.stroke();
            }
        }
    }
);

impl Panel {
    fn edit_key(&self, event: &NSEvent) -> bool {
        let edit = match super::settings::event_chord(event).unwrap_or_default().as_str() {
            "cmd+c" => sel!(copy:),
            "cmd+x" => sel!(cut:),
            "cmd+v" => sel!(pasteAsPlainText:),
            "cmd+a" => sel!(selectAll:),
            "cmd+z" => sel!(undo:),
            "shift+cmd+z" => sel!(redo:),
            "cmd+w" => {
                self.ask(sel!(kasaClose:));
                return true;
            }
            "cmd+n" => {
                self.ask(sel!(kasaNew:));
                return true;
            }
            _ => return false,
        };
        // SAFETY: 모두 보낸 이 하나를 받는 표준 편집 동작이다.
        unsafe { NSApplication::sharedApplication(self.mtm()).sendAction_to_from(edit, None, Some(self)) };
        true
    }

    fn sheet(&self) -> Option<Retained<Sheet>> {
        let object: Retained<AnyObject> = self.delegate()?.into();
        object.downcast::<Sheet>().ok()
    }

    fn ask(&self, action: Sel) {
        if let Some(sheet) = self.sheet() {
            // SAFETY: `Sheet` 가 가진 동작이고, 보낸 이는 쓰지 않는다.
            unsafe { NSApplication::sharedApplication(self.mtm()).sendAction_to_from(action, Some(&sheet), Some(self)) };
        }
    }
}

struct Parts {
    panel: Retained<Panel>,
    strip: Retained<NSView>,
    text: Retained<NSTextView>,
    author: Retained<NSTextField>,
    icons: [Retained<NSButton>; 3],
    dots: Vec<Retained<Dot>>,
    alarm: Retained<NSButton>,
    done: Retained<NSButton>,
}

#[derive(Default)]
struct State {
    memo: RefCell<Memo>,
    parts: OnceCell<Parts>,
    dirty: Cell<bool>,
    /// 떠 있는 달력 — (판, 날짜, 시각).
    calendar: RefCell<Option<(Retained<NSPopover>, Retained<NSDatePicker>, Retained<NSDatePicker>)>>,
}

define_class!(
    // SAFETY: NSObject 는 서브클래싱 제약이 없고, Sheet 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermMemoSheet"]
    #[ivars = State]
    struct Sheet;

    unsafe impl NSObjectProtocol for Sheet {}

    unsafe impl NSTextDelegate for Sheet {
        #[unsafe(method(textDidChange:))]
        fn text_changed(&self, _note: &NSNotification) {
            self.ivars().dirty.set(true);
            self.save_later();
        }
    }

    unsafe impl NSTextViewDelegate for Sheet {}

    unsafe impl NSWindowDelegate for Sheet {
        #[unsafe(method(windowDidMove:))]
        fn moved(&self, _note: &NSNotification) {
            self.keep_frame();
        }

        #[unsafe(method(windowDidEndLiveResize:))]
        fn resized(&self, _note: &NSNotification) {
            self.keep_frame();
        }

        #[unsafe(method(windowDidResignKey:))]
        fn left(&self, _note: &NSNotification) {
            self.flush();
        }
    }

    impl Sheet {
        #[unsafe(method(kasaSave:))]
        fn save(&self, _sender: Option<&AnyObject>) {
            self.flush();
        }

        #[unsafe(method(kasaNew:))]
        fn new_memo(&self, _sender: Option<&AnyObject>) {
            create(Some(self));
        }

        #[unsafe(method(kasaClose:))]
        fn close(&self, _sender: Option<&AnyObject>) {
            self.put_away();
        }

        #[unsafe(method(kasaDone:))]
        fn done(&self, _sender: Option<&AnyObject>) {
            self.flush();
            self.edit(Patch { done: Some(true), ..Default::default() });
        }

        #[unsafe(method(kasaPin:))]
        fn pin(&self, _sender: Option<&AnyObject>) {
            let pin = !self.ivars().memo.borrow().pin;
            self.edit(Patch { pin: Some(pin), ..Default::default() });
        }

        #[unsafe(method(kasaColor:))]
        fn color(&self, sender: Option<&Dot>) {
            if let Some(dot) = sender {
                self.edit(Patch { color: Some(dot.ivars().color.get().into()), ..Default::default() });
            }
        }

        #[unsafe(method(kasaAlarm:))]
        fn alarm(&self, sender: Option<&NSButton>) {
            if let Some(button) = sender { self.open_alarms(button); }
        }

        #[unsafe(method(kasaSetDate:))]
        fn set_date(&self, _sender: Option<&AnyObject>) {
            let Some((popover, date, clock)) = self.ivars().calendar.take() else { return };
            popover.close();
            let at = |picker: &NSDatePicker| picker.dateValue().timeIntervalSince1970().max(0.0) as u64;
            if let Some(at) = when::on_day(at(&date), 0, when::minute(at(&clock))) {
                self.edit(Patch { alarm: Some(Alarm::At(at)), ..Default::default() });
            }
        }
    }
);

impl Sheet {
    fn id(&self) -> u64 {
        self.ivars().memo.borrow().id
    }

    fn parts(&self) -> &Parts {
        self.ivars().parts.get().expect("세울 때 채운다")
    }

    /// 저장소를 고치고 창에도 곧바로 입힌다 — 저장소가 알리기를 기다리지 않는다.
    fn edit(&self, patch: Patch) {
        if let Some(memo) = edit(self.id(), patch) { self.apply(&memo); }
    }

    fn save_later(&self) {
        let none: Option<&AnyObject> = None;
        // SAFETY: 제 메서드를 제 스레드의 실행 루프에 다시 거는 일이다 — 앞에 건 것은 거둔다.
        unsafe {
            let _: () = msg_send![Self::class(), cancelPreviousPerformRequestsWithTarget: self, selector: sel!(kasaSave:), object: none];
            let _: () = msg_send![self, performSelector: sel!(kasaSave:), withObject: none, afterDelay: SAVE_AFTER];
        }
    }

    fn flush(&self) {
        if self.ivars().dirty.replace(false) {
            self.edit(Patch { text: Some(self.parts().text.string().to_string()), ..Default::default() });
        }
    }

    /// 아무것도 안 적은 메모는 닫을 때 지운다.
    fn put_away(&self) {
        self.flush();
        if self.parts().text.string().to_string().trim().is_empty() {
            let _ = memo::remove(self.id());
        } else {
            self.edit(Patch { open: Some(false), ..Default::default() });
        }
    }

    fn keep_frame(&self) {
        let f = self.parts().panel.frame();
        keep_frame(self.id(), [f.origin.x, f.origin.y, f.size.width, f.size.height]);
    }

    fn open_menu(&self, at: NSPoint) {
        let id = self.id();
        let Some(root) = self.parts().panel.contentView() else { return };
        let mut menu = NativeMenu::new();
        menu.item(Item::new("", "메모 지우기…").danger(true), move |_, _| with_sheet(id, Self::confirm_delete));
        let at = root.convertPoint_fromView(at, None);
        menu.open_in(root, (at.x, at.y));
    }

    fn open_alarms(&self, button: &NSButton) {
        self.flush();
        let memo = self.ivars().memo.borrow().clone();
        let (id, now) = (memo.id, memo::now_secs());
        let set = move |alarm| with_sheet(id, |sheet| sheet.edit(Patch { alarm: Some(alarm), ..Default::default() }));
        let mut menu = NativeMenu::new();
        let round = |at: u64| Some(at.div_ceil(60) * 60);
        for (name, at) in [
            ("10분 뒤", round(now + 600)), ("1시간 뒤", round(now + 3600)),
            ("오늘 저녁", when::on_day(now, 0, 18 * 60)), ("내일 아침", when::on_day(now, 1, 9 * 60)),
        ] {
            let Some(at) = at.filter(|at| *at > now) else { continue };
            let label = when::label(at, now);
            // 「오늘 저녁 오늘 18:00」 처럼 날을 두 번 말하지 않는다.
            let clock = label.rsplit(' ').next().unwrap_or(&label);
            menu.item(Item::new("", format!("{name}  {clock}")), move |_, _| set(Alarm::At(at)));
        }
        menu.item(Item::new("", "날짜와 시각 고르기…"), move |_, _| with_sheet(id, Self::open_calendar));
        if memo::host().has_lid {
            let leave = Item::new("", "덮개 닫을 때").checked(memo.leave).detail("저녁 6시부터 새벽 5시 사이, 하루 한 번 폰으로");
            menu.separator().item(leave, move |_, _| set(Alarm::Leave));
        }
        if memo.leave || memo.at.is_some() {
            menu.separator().item(Item::new("", "알림 끄기"), move |_, _| set(Alarm::Off));
        }
        menu.open_in(Retained::into_super(Retained::into_super(button.retain())), (0.0, button.bounds().size.height + 4.0));
    }

    fn open_calendar(&self) {
        let mtm = self.mtm();
        let now = memo::now_secs();
        let start = self.ivars().memo.borrow().at.filter(|at| *at > now).unwrap_or(now.div_ceil(3600) * 3600);
        let picker = |style, elements| {
            let picker = NSDatePicker::new(mtm);
            picker.setDatePickerStyle(style);
            picker.setDatePickerElements(elements);
            picker.setDateValue(&NSDate::dateWithTimeIntervalSince1970(start as f64));
            picker.setFocusRingType(NSFocusRingType::None);
            picker
        };
        let date = picker(NSDatePickerStyle::ClockAndCalendar, NSDatePickerElementFlags::YearMonthDay);
        date.setMinDate(Some(&NSDate::dateWithTimeIntervalSince1970(now as f64)));
        let clock = picker(NSDatePickerStyle::TextFieldAndStepper, NSDatePickerElementFlags::HourMinute);
        // SAFETY: `kasaSetDate:` 는 보낸 이 하나를 받는 이 클래스의 동작이다.
        let set = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str("이때 알리기"), Some(self), Some(sel!(kasaSetDate:)), mtm) };
        set.setKeyEquivalent(&NSString::from_str("\r"));
        // 스택의 안쪽 여백은 판 크기를 잴 때 빠져 달력이 가장자리에서 잘렸다 — 자리를 직접 준다.
        let (views, pad): ([&NSView; 3], f64) = ([&set, &clock, &date], 14.0);
        let size = views.map(|view| view.fittingSize());
        let width = size.iter().map(|size| size.width).fold(0.0, f64::max) + pad * 2.0;
        let body = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        let mut y = pad;
        for (view, size) in views.into_iter().zip(size) {
            view.setFrame(NSRect::new(NSPoint::new((width - size.width) / 2.0, y), size));
            body.addSubview(view);
            y += size.height + 12.0;
        }
        let controller = NSViewController::new(mtm);
        controller.setView(&body);
        let popover = NSPopover::new(mtm);
        popover.setBehavior(NSPopoverBehavior::Transient);
        popover.setContentViewController(Some(&controller));
        popover.setContentSize(NSSize::new(width, y - 12.0 + pad));
        let button = &self.parts().alarm;
        popover.showRelativeToRect_ofView_preferredEdge(button.bounds(), button, NSRectEdge::MaxY);
        self.ivars().calendar.replace(Some((popover, date, clock)));
    }

    fn confirm_delete(&self) {
        let id = self.id();
        if self.parts().text.string().to_string().trim().is_empty() {
            let _ = memo::remove(id);
            return;
        }
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str("이 메모를 지울까요?"));
        alert.setInformativeText(&NSString::from_str("지운 메모는 되돌릴 수 없어요. 「끝냄」으로 두면 30일 동안 되돌릴 수 있어요."));
        let delete = alert.addButtonWithTitle(&NSString::from_str("지우기"));
        delete.setHasDestructiveAction(true);
        delete.setKeyEquivalent(&NSString::new());
        alert.addButtonWithTitle(&NSString::from_str("취소")).setKeyEquivalent(&NSString::from_str("\u{1b}"));
        let answer = block2::RcBlock::new(move |response| {
            if response == NSAlertFirstButtonReturn {
                let _ = memo::remove(id);
            }
        });
        alert.beginSheetModalForWindow_completionHandler(&self.parts().panel, Some(&answer));
    }

    fn apply(&self, memo: &Memo) {
        let parts = self.parts();
        // 치던 글은 곧 저장돼 이긴다 — 그 전에 들어온 옛 글로 덮지 않는다.
        if !self.ivars().dirty.get() && !parts.text.hasMarkedText() && parts.text.string().to_string() != memo.text {
            let at = parts.text.selectedRange();
            parts.text.setString(&NSString::from_str(&memo.text));
            let end = parts.text.string().length();
            parts.text.setSelectedRange(objc2_foundation::NSRange::new(at.location.min(end), 0));
        }
        self.ivars().memo.replace(memo.clone());
        self.dress();
    }

    /// 색·표지·층 — 메모가 바뀌거나 앱 밝기가 바뀌면 다시 입힌다.
    fn dress(&self) {
        let (memo, parts) = (self.ivars().memo.borrow(), self.parts());
        let light = super::look::is_light();
        let (sheet, strip) = paper(&memo.color, light);
        let (strong, soft) = (ink(light, 1.0), ink(light, 0.68));
        parts.panel.setAppearance(Some(&super::look::appearance()));
        parts.panel.setBackgroundColor(Some(&ns(sheet, 1.0)));
        fill(&parts.strip, &ns(strip, 1.0));
        parts.text.setTextColor(Some(&strong));
        parts.text.setInsertionPointColor(Some(&strong));
        parts.author.setStringValue(&NSString::from_str(&memo.author));
        parts.author.setTextColor(Some(&soft));
        for button in parts.icons.iter().chain([&parts.alarm, &parts.done]) {
            button.setContentTintColor(Some(&soft));
        }
        let pin = &parts.icons[1];
        pin.setImage(symbol(if memo.pin { "pin.fill" } else { "pin" }).as_deref());
        pin.setContentTintColor(Some(if memo.pin { &strong } else { &soft }));
        label(pin, if memo.pin { "고정 풀기" } else { "항상 위에 고정" });
        for dot in &parts.dots {
            dot.ivars().on.set(dot.ivars().color.get() == memo.color);
            let view: &NSView = dot;
            view.setNeedsDisplay(true);
        }
        let now = memo::now_secs();
        let label = memo.alarm_label(now);
        let passed = memo.at.is_some_and(|at| at <= now);
        parts.alarm.setImage(symbol(match (&label, passed) { (None, _) => "bell", (_, true) => "bell.badge", _ => "bell.fill" }).as_deref());
        parts.alarm.setTitle(&NSString::from_str(label.as_deref().unwrap_or("알림")));
        parts.panel.setLevel(if memo.pin { NSFloatingWindowLevel } else { NSNormalWindowLevel });
        parts.panel.setTitle(&NSString::from_str(memo.title()));
    }

    fn icon(&self, name: &str, tip: &str, action: Sel) -> Retained<NSButton> {
        let button = self.button(name, action);
        button.setImagePosition(NSCellImagePosition::ImageOnly);
        label(&button, tip);
        button
    }

    fn dot(&self, color: &'static str, name: &str) -> Retained<Dot> {
        let dot = Dot::alloc(self.mtm()).set_ivars(Swatch { color: Cell::new(color), ..Default::default() });
        let dot: Retained<Dot> = unsafe { msg_send![super(dot), initWithFrame: NSRect::ZERO] };
        dot.setBordered(false);
        // SAFETY: `kasaColor:` 는 이 단추를 보낸 이로 받는 이 클래스의 동작이고, 창 목록이 단추보다 오래 이 객체를 쥔다.
        unsafe {
            dot.setTarget(Some(self));
            dot.setAction(Some(sel!(kasaColor:)));
        }
        label(&dot, name);
        dot
    }

    fn button(&self, name: &str, action: Sel) -> Retained<NSButton> {
        let image = symbol(name).unwrap_or_else(|| NSImage::initWithSize(NSImage::alloc(), NSSize::new(14.0, 14.0)));
        // SAFETY: `action` 은 보낸 이 하나를 받는 이 클래스의 동작이고, 창 목록이 단추보다 오래 이 객체를 쥔다.
        let button: Retained<Press> = unsafe { msg_send![Press::class(), buttonWithImage: &*image, target: self, action: action] };
        let button = Retained::into_super(button);
        button.setBordered(false);
        button.setFont(Some(&NSFont::systemFontOfSize(12.0)));
        button.setImageHugsTitle(true);
        button
    }

    fn build(mtm: MainThreadMarker, memo: &Memo, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State { memo: RefCell::new(memo.clone()), ..Default::default() });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable | NSWindowStyleMask::FullSizeContentView | NSWindowStyleMask::NonactivatingPanel;
        // SAFETY: NSPanel 의 지정 초기화 그대로다.
        let panel: Retained<Panel> = unsafe {
            msg_send![super(Panel::alloc(mtm).set_ivars(())), initWithContentRect: frame, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
        };
        // SAFETY: 이 파일이 `Retained` 로 쥐므로 AppKit 이 닫을 때 놓지 않게 한다.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitlebarAppearsTransparent(true);
        panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        for button in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
            if let Some(button) = panel.standardWindowButton(button) { button.setHidden(true); }
        }
        panel.setHidesOnDeactivate(false);
        // 본창을 닫으면(트레이로) 앱이 숨는다 — 붙여 둔 메모는 남아야 한다.
        panel.setCanHide(false);
        panel.setContentMinSize(MIN);
        panel.setDelegate(Some(ProtocolObject::from_ref(&*this)));

        use NSAutoresizingMaskOptions as Mask;
        let (w, h) = (frame.size.width, frame.size.height);
        let rect = |x: f64, y: f64, w: f64, h: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
        let root = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, w, h));
        let strip = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, h - STRIP, w, STRIP));
        strip.setAutoresizingMask(Mask::ViewWidthSizable | Mask::ViewMinYMargin);
        let place = |view: &NSView, parent: &NSView, frame: NSRect, mask: Mask| {
            view.setFrame(frame);
            view.setAutoresizingMask(mask);
            parent.addSubview(view);
        };
        let author = NSTextField::labelWithString(&NSString::new(), mtm);
        author.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        author.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        let icons = [
            this.icon("plus", "새 메모", sel!(kasaNew:)),
            this.icon("pin", "항상 위에 고정", sel!(kasaPin:)),
            this.icon("xmark", "닫기 — 메모 메뉴에 남아 있어요", sel!(kasaClose:)),
        ];
        place(&icons[0], &strip, rect(4.0, 2.0, 26.0, 24.0), Mask::ViewMaxXMargin);
        let dots: Vec<_> = memo::COLORS.iter().map(|(color, name)| this.dot(color, name)).collect();
        let first = w - 62.0 - DOT * dots.len() as f64;
        place(&author, &strip, rect(34.0, 6.0, (first - 38.0).max(0.0), 16.0), Mask::ViewWidthSizable);
        for (i, dot) in dots.iter().enumerate() {
            place(dot, &strip, rect(first + DOT * i as f64, 2.0, DOT, 24.0), Mask::ViewMinXMargin);
        }
        place(&icons[1], &strip, rect(w - 58.0, 2.0, 26.0, 24.0), Mask::ViewMinXMargin);
        place(&icons[2], &strip, rect(w - 30.0, 2.0, 26.0, 24.0), Mask::ViewMinXMargin);

        let scroll = NSTextView::scrollableTextView(mtm);
        scroll.setDrawsBackground(false);
        scroll.setAutohidesScrollers(true);
        let text = scroll.documentView().and_then(|view| view.downcast::<NSTextView>().ok()).expect("글 칸이 든 스크롤");
        text.setDrawsBackground(false);
        text.setRichText(false);
        text.setAllowsUndo(true);
        text.setAutomaticQuoteSubstitutionEnabled(false);
        text.setAutomaticDashSubstitutionEnabled(false);
        text.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        text.setTextContainerInset(NSSize::new(8.0, 8.0));
        text.setString(&NSString::from_str(&memo.text));
        text.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        place(&scroll, &root, rect(0.0, FOOT, w, h - STRIP - FOOT), Mask::ViewWidthSizable | Mask::ViewHeightSizable);

        let alarm = this.button("bell", sel!(kasaAlarm:));
        alarm.setImagePosition(NSCellImagePosition::ImageLeading);
        alarm.setAlignment(objc2_app_kit::NSTextAlignment::Left);
        alarm.setToolTip(Some(&NSString::from_str("맥과 폰에 알릴 때")));
        let done = this.button("checkmark.circle", sel!(kasaDone:));
        done.setImagePosition(NSCellImagePosition::ImageLeading);
        done.setAlignment(objc2_app_kit::NSTextAlignment::Right);
        done.setTitle(&NSString::from_str("끝냄"));
        done.setToolTip(Some(&NSString::from_str("화면에서 치워요. 메모 메뉴에서 30일 동안 되돌릴 수 있어요")));
        place(&alarm, &root, rect(9.0, 4.0, w - 9.0 - 74.0, 24.0), Mask::ViewWidthSizable | Mask::ViewMaxYMargin);
        place(&done, &root, rect(w - 72.0, 4.0, 62.0, 24.0), Mask::ViewMinXMargin | Mask::ViewMaxYMargin);
        root.addSubview(&strip);
        panel.setContentView(Some(&root));
        panel.setInitialFirstResponder(Some(&text));
        let _ = this.ivars().parts.set(Parts { panel, strip, text, author, icons, dots, alarm, done });
        this.dress();
        this
    }
}

mod rig;

thread_local! {
    static SHEETS: RefCell<HashMap<u64, Retained<Sheet>>> = RefCell::new(HashMap::new());
    static FRAMES: RefCell<Option<HashMap<String, [f64; 4]>>> = const { RefCell::new(None) };
    static LIGHT: Cell<Option<bool>> = const { Cell::new(None) };
}

fn with_frames<R>(f: impl FnOnce(&mut HashMap<String, [f64; 4]>) -> R) -> R {
    FRAMES.with(|held| {
        f(held.borrow_mut().get_or_insert_with(|| {
            memo::frames_path().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
        }))
    })
}

fn save_frames() {
    let Some(path) = memo::frames_path() else { return };
    let text = with_frames(|frames| serde_json::to_string(frames).unwrap_or_default());
    if let Err(error) = std::fs::write(path, text) {
        eprintln!("[memo] 창 자리를 못 적음: {error}");
    }
}

fn keep_frame(id: u64, frame: [f64; 4]) {
    if with_frames(|frames| frames.insert(id.to_string(), frame)) != Some(frame) {
        save_frames();
    }
}

fn inside(point: NSPoint, r: NSRect) -> bool {
    point.x >= r.origin.x && point.x < r.origin.x + r.size.width && point.y >= r.origin.y && point.y < r.origin.y + r.size.height
}

/// 지난 자리. 처음이거나 그 화면이 빠졌으면 마우스가 있는 화면의 오른쪽 위에 조금씩 어긋나게 세운다.
fn frame_for(mtm: MainThreadMarker, id: u64) -> NSRect {
    let screens = NSScreen::screens(mtm);
    if let Some([x, y, w, h]) = with_frames(|frames| frames.get(&id.to_string()).copied()) {
        let grip = NSPoint::new(x + w / 2.0, y + h - STRIP / 2.0);
        if screens.iter().any(|screen| inside(grip, screen.visibleFrame())) {
            return NSRect::new(NSPoint::new(x, y), NSSize::new(w.max(MIN.width), h.max(MIN.height)));
        }
    }
    let pointer = NSEvent::mouseLocation();
    let screen = screens.iter().find(|screen| inside(pointer, screen.frame())).or_else(|| NSScreen::mainScreen(mtm));
    let v = screen.map_or(NSRect::new(NSPoint::ZERO, NSSize::new(1280.0, 800.0)), |screen| screen.visibleFrame());
    let step = (SHEETS.with(|sheets| sheets.borrow().len()) % 8) as f64 * 28.0;
    NSRect::new(NSPoint::new(v.origin.x + v.size.width - SIZE.width - 24.0 - step, v.origin.y + v.size.height - SIZE.height - 24.0 - step), SIZE)
}

fn edit(id: u64, patch: Patch) -> Option<Memo> {
    memo::update(id, &patch).inspect_err(|error| eprintln!("[memo] {error:#}")).ok()
}

fn with_sheet(id: u64, f: impl FnOnce(&Sheet)) {
    if let Some(sheet) = SHEETS.with(|sheets| sheets.borrow().get(&id).cloned()) {
        f(&sheet);
    }
}

fn sheets() -> Vec<Retained<Sheet>> {
    SHEETS.with(|sheets| sheets.borrow().values().cloned().collect())
}

/// 저장소와 창을 맞춘다. 새로 선 창은 초점을 가져가지 않는다.
pub(crate) fn sync() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    rig::step();
    let mut open: Vec<Memo> = memo::list().into_iter().filter(|memo| memo.open).collect();
    open.reverse();
    for sheet in sheets() {
        if !open.iter().any(|memo| memo.id == sheet.id()) {
            sheet.flush();
            sheet.parts().panel.orderOut(None);
            SHEETS.with(|sheets| sheets.borrow_mut().remove(&sheet.id()));
        }
    }
    for memo in &open {
        let held = SHEETS.with(|sheets| sheets.borrow().get(&memo.id).cloned());
        if let Some(sheet) = held {
            sheet.apply(memo);
            continue;
        }
        let sheet = Sheet::build(mtm, memo, frame_for(mtm, memo.id));
        sheet.parts().panel.orderFront(None);
        SHEETS.with(|sheets| sheets.borrow_mut().insert(memo.id, sheet));
    }
    // 지운 메모의 자리는 버린다.
    let kept: Vec<String> = memo::list().iter().chain(&memo::finished()).map(|memo| memo.id.to_string()).collect();
    let dropped = with_frames(|frames| {
        let before = frames.len();
        frames.retain(|id, _| kept.contains(id));
        frames.len() != before
    });
    if dropped { save_frames(); }
}

fn focus(id: u64) {
    with_sheet(id, |sheet| {
        let parts = sheet.parts();
        parts.panel.orderFrontRegardless();
        parts.panel.makeKeyWindow();
        parts.panel.makeFirstResponder(Some(&parts.text));
    });
}

/// 새 메모를 붙이고 바로 적게 한다. 메모에서 만들었으면 같은 색으로 그 곁에.
fn create_near(from: Option<&Sheet>) -> anyhow::Result<()> {
    let color = from.map(|sheet| sheet.ivars().memo.borrow().color.clone());
    let memo = memo::add("", "", &Patch { color, ..Default::default() })?;
    if let Some(sheet) = from {
        let f = sheet.parts().panel.frame();
        keep_frame(memo.id, [f.origin.x + 28.0, f.origin.y + f.size.height - SIZE.height - 28.0, SIZE.width, SIZE.height]);
    }
    sync();
    focus(memo.id);
    Ok(())
}

pub(crate) fn create(from: Option<&NSObject>) {
    let from = from.and_then(|from| from.downcast_ref::<Sheet>());
    if let Err(error) = create_near(from) {
        eprintln!("[memo] {error:#}");
    }
}

/// 알림이나 메뉴에서 고른 메모를 앞에 세운다. 닫았거나 끝낸 것이면 다시 붙인다.
pub(crate) fn reveal(id: u64) {
    if memo::update(id, &Patch { open: Some(true), done: Some(false), ..Default::default() }).is_ok() {
        sync();
        focus(id);
    }
}

pub(crate) fn bring_all_to_front() {
    let live = memo::list();
    for memo in live.iter().filter(|memo| !memo.open) {
        let _ = memo::update(memo.id, &Patch { open: Some(true), ..Default::default() });
    }
    sync();
    for sheet in sheets() {
        sheet.parts().panel.orderFrontRegardless();
    }
}

pub(crate) fn close_all() {
    sheets().iter().for_each(|sheet| sheet.put_away());
}

pub(crate) fn flush_all() {
    sheets().iter().for_each(|sheet| sheet.flush());
}

/// 앱 밝기가 바뀌었으면 종이 색을 따라 바꾼다.
pub(crate) fn follow_look() {
    let light = super::look::is_light();
    if LIGHT.replace(Some(light)) != Some(light) {
        sheets().iter().for_each(|sheet| sheet.dress());
    }
}
