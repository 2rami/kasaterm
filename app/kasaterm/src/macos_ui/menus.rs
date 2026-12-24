//! 앱의 메뉴를 NSMenu 로 여는 자리. 항목마다 고르면 할 일을 함께 넣어 두고, 고른 항목이 bus 로 돌아오면 그 일을 한다.
//!
//! 메뉴는 winit 처리기 밖에서 열리고(`menu.rs`) 고른 항목은 다음 틱에 온다. 그래서 할 일은 연 순간의 대상(칸 id·경로 등)을
//! 붙잡은 닫힘(closure)으로 둔다 — 그 사이 초점·선택이 바뀌어도 연 대상에 한다.

use std::cell::RefCell;

use winit::event_loop::ActiveEventLoop;

use super::bus;
use super::menu::{self, Entry, Item};
use crate::App;

type Act = Box<dyn FnOnce(&mut App, &ActiveEventLoop)>;

/// 메뉴 기술과 항목별 할 일. 항목 id 는 할 일 목록의 번호다.
#[derive(Default)]
pub(crate) struct NativeMenu {
    entries: Vec<Entry>,
    acts: Vec<Option<Act>>,
}

impl NativeMenu {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn item(&mut self, item: Item, act: impl FnOnce(&mut App, &ActiveEventLoop) + 'static) -> &mut Self {
        let entry = self.make(item, Some(Box::new(act)));
        self.entries.push(entry);
        self
    }

    /// 고를 수 없는 줄(상태 글 등). 흐리게 보인다.
    pub(crate) fn note(&mut self, label: impl Into<String>) -> &mut Self {
        let entry = self.make(Item::new(String::new(), label).enabled(false), None);
        self.entries.push(entry);
        self
    }

    pub(crate) fn separator(&mut self) -> &mut Self {
        if !matches!(self.entries.last(), None | Some(Entry::Separator)) {
            self.entries.push(Entry::Separator);
        }
        self
    }


    pub(crate) fn submenu(&mut self, label: impl Into<String>, symbol: Option<&'static str>, build: impl FnOnce(&mut NativeMenu)) -> &mut Self {
        let mut sub = NativeMenu { entries: Vec::new(), acts: std::mem::take(&mut self.acts) };
        build(&mut sub);
        self.acts = sub.acts;
        let enabled = !sub.entries.is_empty();
        self.entries.push(Entry::Submenu { label: label.into(), symbol, enabled, entries: sub.entries });
        self
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// AppKit 뷰의 좌표 `at` 에 연다.
    pub(crate) fn open_in(self, view: objc2::rc::Retained<objc2_app_kit::NSView>, at: (f64, f64)) {
        if self.is_empty() {
            return;
        }
        let tag = NEXT_TAG.with(|t| {
            let tag = t.get();
            t.set(tag + 1);
            tag
        });
        OPEN.with(|o| *o.borrow_mut() = Some(Open { tag, acts: self.acts }));
        menu::open_in(view, tag, &self.entries, at);
    }

    fn make(&mut self, mut item: Item, act: Option<Act>) -> Entry {
        item.id = self.acts.len().to_string();
        self.acts.push(act);
        Entry::Item(item)
    }
}

struct Open {
    tag: u64,
    acts: Vec<Option<Act>>,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static NEXT_TAG: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}

impl App {
    /// 앱 좌표(`cursor_px` 와 같은 단위) `at` 에 메뉴를 연다. 첫 항목의 왼쪽 위가 그 점에 온다.
    pub(crate) fn open_native_menu(&mut self, native: NativeMenu, at: (f32, f32)) {
        let Some(window) = self.window.clone() else { return };
        let at = self.mac_view_point(at);
        Self::open_native_menu_on(&window, native, at);
    }

    /// 다른 창(문서 창 등)의 뷰 좌표 `at` 에 연다.
    pub(crate) fn open_native_menu_on(window: &winit::window::Window, native: NativeMenu, at: (f64, f64)) {
        if let Some((_, view)) = super::host::main_view(window) {
            native.open_in(view, at);
        }
    }

    pub(super) fn native_menu_event(&mut self, event: bus::Event, event_loop: &ActiveEventLoop) {
        let act = OPEN.with(|o| {
            let mut open = o.borrow_mut();
            if open.as_ref().is_none_or(|open| open.tag != event.tag) {
                return None;
            }
            let mut taken = open.take()?;
            match event.kind {
                bus::Kind::Item(id) => id.parse::<usize>().ok().and_then(|i| taken.acts.get_mut(i)?.take()),
                bus::Kind::Closed | bus::Kind::Action => None,
            }
        });
        if let Some(act) = act {
            act(self, event_loop);
        }
        self.chrome_dirty = true;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }
}
