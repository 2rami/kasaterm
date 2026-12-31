//! 맥의 시트 — 창에 붙어 내려오는 NSPanel. 복원 고르기처럼 고를 것이 많은 확인은 본창에, 폰 설치 안내는 설정 창에 띄운다.
//!
//! 내용은 팝오버와 같은 `popover::Content` 로 적는다. 모델(`restore_prompt`·`phone_setup`)은 Windows 와
//! 같고, 매 차례 그 모델에서 내용을 지어 떠 있는 시트와 맞춘다. 누른 것은 같은 `*_pick` 으로 보낸다.
//! Esc 는 뿌리 뷰가 받아 닫힘(복원 보류·안내 닫기)으로 보낸다.

use std::cell::RefCell;

use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::{NSPoint, NSRect};
use winit::event_loop::ActiveEventLoop;

use super::bus::{self, Kind, Owner};
use super::popover::{self, Content};
use crate::native_settings::phone_setup;
use crate::{home_base, App, RestoreBtn};

/// 떠 있는 시트 하나.
pub(crate) struct Sheet {
    panel: Retained<AnyObject>,
    parent: Retained<AnyObject>,
    built: popover::Built,
    closer: Retained<bus::UiTarget>,
    signature: u64,
    owner: Owner,
}

impl Sheet {
    /// 본창에 시트를 붙인다. 사람이 Esc 로 접으면 `tag == id` 인 동작이 온다.
    pub(crate) fn open(window: &winit::window::Window, owner: Owner, id: u64, content: &Content) -> Option<Self> {
        let (parent, _) = super::host::main_view(window)?;
        let parent: Retained<AnyObject> = unsafe { Retained::cast_unchecked(parent) };
        let closer = bus::target(owner, id);
        let built = popover::build(content, owner);
        let root = popover::root(built.root.clone(), &closer);
        unsafe {
            let size = popover::fitting(&root);
            let panel: Allocated<AnyObject> = msg_send![AnyClass::get(c"NSPanel")?, alloc];
            // NSWindowStyleMaskTitled — 시트는 제목줄 없이 본창 제목줄 밑에 붙는다.
            let panel: Retained<AnyObject> = msg_send![
                panel,
                initWithContentRect: NSRect::new(NSPoint::new(0.0, 0.0), size),
                styleMask: 1usize,
                backing: 2usize,
                defer: Bool::NO
            ];
            let _: () = msg_send![&*panel, setReleasedWhenClosed: Bool::NO];
            let _: () = msg_send![&*panel, setAppearance: &*super::look::appearance()];
            let _: () = msg_send![&*panel, setContentView: &*root];
            let done = block2::RcBlock::new(|_response: isize| {});
            let _: () = msg_send![&*parent, beginSheet: &*panel, completionHandler: &*done];
            Some(Self { panel, parent, built, closer, signature: content.signature(), owner })
        }
    }

    /// 내용이 바뀌었으면 그 자리에서 다시 짓는다. 굴러 있던 자리와 쓰던 글은 잇는다.
    pub(crate) fn sync(&mut self, content: &Content) {
        let signature = content.signature();
        if signature == self.signature {
            return;
        }
        let built = popover::build(content, self.owner);
        let root = popover::root(built.root.clone(), &self.closer);
        unsafe {
            let size = popover::fitting(&root);
            let _: () = msg_send![&*self.panel, setContentView: &*root];
            let _: () = msg_send![&*self.panel, setContentSize: size];
        }
        built.keep_scroll(&self.built);
        self.built = built;
        self.signature = signature;
    }


    pub(crate) fn close(self) {
        unsafe {
            let _: () = msg_send![&*self.parent, endSheet: &*self.panel];
            let none: *const AnyObject = std::ptr::null();
            let _: () = msg_send![&*self.panel, orderOut: none];
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Which {
    Restore = 0x21,
    Phone = 0x22,
    Home = 0x23,
}

const WHICH: [Which; 3] = [Which::Restore, Which::Phone, Which::Home];

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Restore(RestoreBtn),
    Phone(phone_setup::Press),
    Home(home_base::Press),
}

struct Live {
    generation: u64,
    sheet: Sheet,
    acts: Vec<Act>,
    window: winit::window::WindowId,
}

#[derive(Default)]
struct State {
    live: Vec<(Which, Live)>,
    generation: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

const CLOSED: usize = 0xFFFF;

fn tag(which: Which, generation: u64, index: usize) -> u64 {
    ((which as u64) << 56) | ((generation & 0xFF_FFFF_FFFF) << 16) | (index as u64 & 0xFFFF)
}

/// 확인 쪽 tag 공간(`popover_confirm`) 안에서 시트 몫인가.
pub(crate) fn owns(tag: u64) -> bool {
    WHICH.into_iter().any(|w| w as u64 == tag >> 56)
}

fn untag(tag: u64) -> Option<(Which, u64, usize)> {
    let which = WHICH.into_iter().find(|w| *w as u64 == tag >> 56)?;
    Some((which, (tag >> 16) & 0xFF_FFFF_FFFF, (tag & 0xFFFF) as usize))
}

/// 폰 카메라가 조금 떨어져서도 잡는 크기(pt).
const PHONE_QR: u32 = 200;

fn phone_content(view: &phone_setup::View, tag: &mut dyn FnMut(phone_setup::Press) -> u64) -> Content {
    use popover::{Button, Item, Role, Tone};
    let text = |value: &str| crate::native_strings::text(value).into_owned();
    let mut items = vec![Item::Heading { title: text(view.title()), note: text(view.note()) }];
    match view.link.as_deref().and_then(|link| crate::statusbar::appkit::qr_picture(link, PHONE_QR)) {
        Some(picture) => items.push(Item::Image { picture, side: PHONE_QR, tag: None }),
        None => items.push(Item::Text { text: text(view.waiting()), tone: Tone::Secondary, small: false }),
    }
    let buttons = view.buttons();
    let last = buttons.len() - 1;
    items.push(Item::Buttons(buttons.into_iter().enumerate().map(|(at, (label, press))| Button {
        role: if at == last { Role::Default } else { Role::Normal },
        ..Button::new(text(label), tag(press))
    }).collect()));
    Content { items, min_w: 360, max_w: 360, max_h: 560, transient: false }
}

fn home_content(view: &home_base::View, tag: &mut dyn FnMut(home_base::Press) -> u64) -> Content {
    use popover::{Button, Check, Item, Mark, Role, Row, Tone};
    let text = |value: &str| crate::native_strings::text(value).into_owned();
    let mut items = vec![Item::Title(text(view.title())), Item::Text { text: text(view.note()), tone: Tone::Secondary, small: true }];
    for choice in &view.choices {
        let look = crate::device_icons::look(&choice.label);
        let icon = crate::device_icons::PRESETS.iter().map(|(key, _)| *key).find(|key| *key == look.icon).unwrap_or("laptop");
        items.push(Item::Row(Row {
            check: Some(if choice.picked { Check::On } else { Check::Off }),
            radio: true,
            mark: Some(Mark::Icon { name: icon, tint: Some(look.tint) }),
            name: text(&choice.name),
            detail: text(&choice.note),
            detail_tone: if choice.usable { Tone::Secondary } else { Tone::Warning },
            below: true,
            trailing: choice.best.then(|| (text("추천"), Tone::Secondary)),
            tag: choice.usable.then(|| tag(home_base::Press::Pick(choice.id))),
            ..Row::default()
        }));
    }
    items.push(Item::Text { text: text(home_base::PRIVACY), tone: Tone::Secondary, small: true });
    let buttons = view.buttons();
    let last = buttons.len() - 1;
    items.push(Item::Buttons(buttons.into_iter().enumerate().map(|(at, (label, press, enabled))| Button {
        role: if at == last { Role::Default } else { Role::Normal },
        enabled,
        ..Button::new(text(label), tag(press))
    }).collect()));
    Content { items, min_w: 440, max_w: 440, max_h: 560, transient: false }
}

impl App {
    pub(crate) fn mac_sheet_sync(&mut self) {
        for which in WHICH {
            let (live_generation, next) = STATE.with(|state| {
                let state = state.borrow();
                (state.live.iter().find(|(w, _)| *w == which).map(|(_, live)| live.generation), state.generation + 1)
            });
            let generation = live_generation.unwrap_or(next);
            let mut acts = Vec::new();
            let mut tagger = |act: Act| {
                acts.push(act);
                tag(which, generation, acts.len() - 1)
            };
            let want = self.panel_want(which, &mut tagger);
            let window = match which {
                Which::Restore => self.window.clone(),
                Which::Phone | Which::Home => self.settings_window_handle().cloned(),
            };
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                let at = state.live.iter().position(|(w, _)| *w == which);
                match (want, at, window) {
                    (None, Some(at), window) => {
                        state.live.remove(at).1.sheet.close();
                        // 모델이 다른 길로 닫았어도 키는 터미널로 돌아와야 한다.
                        if let Some(window) = window.as_deref() {
                            super::focus::restore(window);
                        }
                    }
                    (Some(content), Some(at), _) => {
                        let live = &mut state.live[at].1;
                        live.sheet.sync(&content);
                        live.acts = acts;
                    }
                    (Some(content), None, Some(window)) => {
                        state.generation = generation;
                        if let Some(sheet) = Sheet::open(&window, Owner::Confirm, tag(which, generation, CLOSED), &content) {
                            state.live.push((which, Live { generation, sheet, acts, window: window.id() }));
                        }
                    }
                    _ => {}
                }
            });
        }
    }


    fn panel_want(&self, which: Which, tag: &mut dyn FnMut(Act) -> u64) -> Option<Content> {
        let window = self.window.as_ref()?;
        let max_h = (window.inner_size().height as f64 / window.scale_factor() - 120.0).max(240.0) as u32;
        match which {
            Which::Restore => {
                self.restore_prompt.as_ref()?;
                Some(self.restore_picker.mac_content(&mut |button| tag(Act::Restore(button)), max_h))
            }
            Which::Phone => Some(phone_content(&self.phone_setup_view()?, &mut |press| tag(Act::Phone(press)))),
            Which::Home => Some(home_content(&self.home_view()?, &mut |press| tag(Act::Home(press)))),
        }
    }


    /// 시트에서 온 누름·닫힘(`popover_confirm` 이 tag 로 가려 넘긴다).
    pub(crate) fn mac_sheet_event(&mut self, event: bus::Event, _event_loop: &ActiveEventLoop) {
        let Some((which, generation, index)) = untag(event.tag) else { return };
        let picked = STATE.with(|state| {
            let state = state.borrow();
            let (_, live) = state.live.iter().find(|(w, live)| *w == which && live.generation == generation)?;
            let act = (event.kind != Kind::Closed && index != CLOSED).then(|| live.acts.get(index).copied()).flatten();
            Some((act, live.window))
        });
        let Some((act, window)) = picked else { return };
        match (which, act) {
            (Which::Restore, Some(Act::Restore(button))) => self.restore_dialog_pick(button),
            (Which::Restore, _) => self.restore_dialog_pick(RestoreBtn::Dismiss),
            (Which::Phone, Some(Act::Phone(press))) => self.phone_setup_press(press),
            (Which::Phone, _) => self.phone_setup_press(phone_setup::Press::Close),
            (Which::Home, Some(Act::Home(press))) => self.home_press(press),
            (Which::Home, _) => self.home_press(home_base::Press::Close),
        }
        self.chrome_dirty = true;
        self.mac_sheet_sync();
        if let Some(main) = self.window.as_ref().filter(|w| w.id() == window) {
            let still_open = STATE.with(|state| state.borrow().live.iter().any(|(w, _)| *w == which));
            if !still_open {
                super::focus::restore(main);
            }
            main.request_redraw();
        }
    }
}
