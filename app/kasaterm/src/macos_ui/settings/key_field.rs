//! 단축키 칸 — 누르면 다음에 누른 키를 받는다. Esc 는 그만두기, ⌫ 는 키 떼기.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBezelStyle, NSButton, NSControl, NSEvent, NSEventModifierFlags, NSResponder, NSView};
use objc2_foundation::{MainThreadMarker, NSObject, NSString};

use crate::macos_ui::bus;

pub(crate) struct State {
    tag: u64,
    shown: RefCell<String>,
    recording: Cell<bool>,
}

define_class!(
    // SAFETY: NSButton 은 서브클래싱을 허용하고, KeyField 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermKeyField"]
    #[ivars = State]
    pub(crate) struct KeyField;

    impl KeyField {
        #[unsafe(method(kasaRecord:))]
        fn record(&self, _sender: Option<&NSObject>) {
            if let Some(window) = self.window() {
                self.ivars().recording.set(window.makeFirstResponder(Some(self)));
                self.paint();
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if !self.take(event) {
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }

        // ⌘ 와 함께 누른 키와 ⌃Tab 은 `keyDown:` 보다 여기로 먼저 온다.
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            self.take(event) || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign(&self) -> bool {
            self.ivars().recording.set(false);
            self.paint();
            unsafe { msg_send![super(self), resignFirstResponder] }
        }
    }
);

/// ANSI 자판의 물리 키 번호와 `parse_chord` 의 키 이름. winit 의 `KeyCode` 와 같은 자리를 가리킨다.
const KEYS: &[(u16, &str)] = &[
    (0, "a"), (1, "s"), (2, "d"), (3, "f"), (4, "h"), (5, "g"), (6, "z"), (7, "x"), (8, "c"), (9, "v"), (11, "b"),
    (12, "q"), (13, "w"), (14, "e"), (15, "r"), (16, "y"), (17, "t"), (18, "1"), (19, "2"), (20, "3"), (21, "4"),
    (22, "6"), (23, "5"), (24, "="), (25, "9"), (26, "7"), (27, "-"), (28, "8"), (29, "0"), (30, "]"), (31, "o"),
    (32, "u"), (33, "["), (34, "i"), (35, "p"), (36, "enter"), (37, "l"), (38, "j"), (39, "'"), (40, "k"), (41, ";"),
    (42, "\\"), (43, ","), (44, "/"), (45, "n"), (46, "m"), (47, "."), (48, "tab"), (49, "space"), (50, "`"),
    (51, "backspace"), (53, "escape"), (76, "enter"), (96, "f5"), (97, "f6"), (98, "f7"), (99, "f3"), (100, "f8"),
    (101, "f9"), (103, "f11"), (109, "f10"), (111, "f12"), (115, "home"), (116, "pageup"), (117, "delete"),
    (118, "f4"), (119, "end"), (120, "f2"), (121, "pagedown"), (122, "f1"), (123, "left"), (124, "right"),
    (125, "down"), (126, "up"),
];

fn key_name(code: u16) -> Option<&'static str> {
    KEYS.iter().find(|(c, _)| *c == code).map(|(_, name)| *name)
}

/// 숫자판 Enter 처럼 이름이 같은 키가 둘이면 앞의 것(본 자판)이다.
pub(crate) fn key_code(name: &str) -> Option<u16> {
    KEYS.iter().find(|(_, n)| *n == name).map(|(code, _)| *code)
}

/// 누른 키의 글자(`shift+cmd+d`). 이름 없는 키면 없다.
pub(crate) fn event_chord(event: &NSEvent) -> Option<String> {
    let key = key_name(event.keyCode())?;
    let flags = event.modifierFlags();
    let mut text = String::new();
    for (flag, name) in [
        (NSEventModifierFlags::Control, "ctrl+"),
        (NSEventModifierFlags::Option, "alt+"),
        (NSEventModifierFlags::Shift, "shift+"),
        (NSEventModifierFlags::Command, "cmd+"),
    ] {
        if flags.contains(flag) {
            text.push_str(name);
        }
    }
    Some(text + key)
}

impl KeyField {
    pub(super) fn new(mtm: MainThreadMarker, tag: u64, shown: &str) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State { tag, shown: RefCell::new(shown.into()), recording: Cell::new(false) });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setBezelStyle(NSBezelStyle::Push);
        unsafe {
            this.setTarget(Some(&this));
            this.setAction(Some(sel!(kasaRecord:)));
        }
        this.widthAnchor().constraintGreaterThanOrEqualToConstant(96.0).setActive(true);
        this.paint();
        this
    }

    pub(super) fn show(&self, shown: &str) {
        *self.ivars().shown.borrow_mut() = shown.into();
        self.paint();
    }

    fn paint(&self) {
        let shown = self.ivars().shown.borrow();
        let title = if self.ivars().recording.get() {
            "키를 누르세요"
        } else if shown.is_empty() {
            "없음"
        } else {
            &shown
        };
        self.setTitle(&NSString::from_str(&crate::native_strings::text(title)));
    }

    /// 받는 중이면 이 키를 삼킨다.
    fn take(&self, event: &NSEvent) -> bool {
        if !self.ivars().recording.get() {
            return false;
        }
        let Some(text) = event_chord(event) else { return true };
        self.ivars().recording.set(false);
        self.paint();
        let text = match text.as_str() {
            "escape" => return true,
            "backspace" => String::new(),
            _ => text,
        };
        bus::post(bus::Event { owner: bus::Owner::Settings, tag: self.ivars().tag, kind: bus::Kind::Item(text) });
        true
    }
}
