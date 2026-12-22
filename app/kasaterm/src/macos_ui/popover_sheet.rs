//! 맥의 시트 — 본창에 붙어 내려오는 NSPanel. 복원 고르기와 git 커밋처럼 고를 것·쓸 것이 많은 확인을 띄운다.
//!
//! 내용은 팝오버와 같은 `popover::Content` 로 적는다. 모델(`restore_prompt`·`git.commit_modal_open`)은 Windows 와
//! 같고, 매 차례 그 모델에서 내용을 지어 떠 있는 시트와 맞춘다. 누른 것은 같은 `*_pick` 으로 보낸다.
//! Esc 는 뿌리 뷰가 받아 닫힘(복원 보류·커밋 취소)으로 보낸다.

use std::cell::RefCell;

use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::{NSPoint, NSRect};
use winit::event_loop::ActiveEventLoop;

use super::bus::{self, Kind, Owner};
use super::popover::{self, Button, Content, Item, Line, Mark, Role, Row, Tone};
use crate::{App, GitModalBtn, RestoreBtn};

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
            built.focus_field();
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
        built.keep_fields(&self.built);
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

    pub(crate) fn field_text(&self, index: usize) -> Option<String> {
        self.built.field_text(index)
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
    Commit = 0x22,
}

const WHICH: [Which; 2] = [Which::Restore, Which::Commit];

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Restore(RestoreBtn),
    Commit(GitModalBtn),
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

impl App {
    pub(crate) fn mac_sheet_sync(&mut self) {
        self.mac_sheet_rig();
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
            let window = self.window.clone();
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

    /// 검증 리그 — `KASATERM_MAC_SHEET_RIG=commit`: 시작 8초 뒤 git 커밋 시트를 한 번 연다(리그는 git 열을 안 띄워도 되게
    /// 모델만 세운다). 고른 것은 `[mac-sheet]` 줄로 남긴다.
    fn mac_sheet_rig(&mut self) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static DONE: AtomicBool = AtomicBool::new(false);
        if std::env::var("KASATERM_MAC_SHEET_RIG").as_deref() != Ok("commit") || DONE.load(Ordering::Relaxed) {
            return;
        }
        if super::boot_instant().elapsed() < std::time::Duration::from_secs(8) {
            return;
        }
        DONE.store(true, Ordering::Relaxed);
        self.git.commit_modal_open = true;
        self.git.commit_msg = "리그 커밋 메시지".into();
        eprintln!("[mac-sheet] opened commit sheet");
    }

    fn panel_want(&self, which: Which, tag: &mut dyn FnMut(Act) -> u64) -> Option<Content> {
        let window = self.window.as_ref()?;
        let max_h = (window.inner_size().height as f64 / window.scale_factor() - 120.0).max(240.0) as u32;
        match which {
            Which::Restore => {
                self.restore_prompt.as_ref()?;
                Some(self.restore_picker.mac_content(&mut |button| tag(Act::Restore(button)), max_h))
            }
            Which::Commit => self.git.commit_modal_open.then(|| self.commit_content(tag, max_h)),
        }
    }

    /// git 커밋 시트 — 브랜치, 바뀐 파일 수와 줄 수, 「Include unstaged」, 파일 목록, 커밋 메시지 칸, 단추.
    fn commit_content(&self, tag: &mut dyn FnMut(Act) -> u64, max_h: u32) -> Content {
        let view = self.git.col_frame.clone().unwrap_or_default();
        let branch = if view.branch.is_empty() { "—".to_string() } else { view.branch.clone() };
        let files = view.staged.len() + view.unstaged.len();
        let mut items = vec![
            Item::Title("Commit your changes".into()),
            Item::Row(Row { mark: Some(Mark::Icon { name: "git-branch", tint: None }), name: branch, detail: "Branch".into(), ..Row::default() }),
            Item::Switch { label: "Include unstaged".into(), on: self.git.commit_modal_include_unstaged, tag: tag(Act::Commit(GitModalBtn::IncludeUnstaged)) },
            Item::Text { text: format!("{files} files  +{}  -{}", view.insertions, view.deletions), tone: Tone::Secondary, small: true },
        ];
        for (_, path) in view.staged.iter().chain(view.unstaged.iter()) {
            let name = path.rsplit('/').next().unwrap_or(path.as_str());
            let dir = path.strip_suffix(name).unwrap_or("").trim_end_matches('/');
            let counts = view.numstat.get(path).map(|(ins, del)| format!("+{ins} -{del}"));
            items.push(Item::Row(Row {
                name: name.to_string(),
                detail: dir.to_string(),
                trailing: counts.map(|c| (c, Tone::Secondary)),
                lines: Vec::<Line>::new(),
                ..Row::default()
            }));
        }
        items.push(Item::Text { text: "Commit message".into(), tone: Tone::Secondary, small: true });
        items.push(Item::Field { placeholder: "변경 사항 설명…".into(), text: self.git.commit_msg.clone() });
        items.push(Item::Buttons(vec![
            Button { label: "Cancel".into(), tag: tag(Act::Commit(GitModalBtn::Cancel)), role: Role::Cancel, enabled: true, focus: false, symbol: None, fill: None },
            Button::new("Commit and push", tag(Act::Commit(GitModalBtn::CommitAndPush))),
            Button { label: "Commit".into(), tag: tag(Act::Commit(GitModalBtn::Commit)), role: Role::Default, enabled: true, focus: false, symbol: None, fill: None },
        ]));
        Content { items, min_w: 480, max_w: 560, max_h, transient: false }
    }

    /// 시트에서 온 누름·닫힘(`popover_confirm` 이 tag 로 가려 넘긴다).
    pub(crate) fn mac_sheet_event(&mut self, event: bus::Event, _event_loop: &ActiveEventLoop) {
        let Some((which, generation, index)) = untag(event.tag) else { return };
        let picked = STATE.with(|state| {
            let state = state.borrow();
            let (_, live) = state.live.iter().find(|(w, live)| *w == which && live.generation == generation)?;
            let message = live.sheet.field_text(0);
            let act = (event.kind != Kind::Closed && index != CLOSED).then(|| live.acts.get(index).copied()).flatten();
            Some((act, message, live.window))
        });
        let Some((act, message, window)) = picked else { return };
        if std::env::var_os("KASATERM_MAC_SHEET_RIG").is_some() {
            let picked = match act {
                Some(Act::Commit(GitModalBtn::Commit)) => "commit",
                Some(Act::Commit(GitModalBtn::CommitAndPush)) => "commit-push",
                Some(Act::Commit(GitModalBtn::IncludeUnstaged)) => "include",
                Some(Act::Commit(_)) => "cancel",
                Some(Act::Restore(_)) => "restore",
                None => "dismiss",
            };
            eprintln!("[mac-sheet] {which:?} → {picked} message={message:?}");
        }
        match (which, act) {
            (Which::Restore, Some(Act::Restore(button))) => self.restore_dialog_pick(button),
            (Which::Restore, _) => self.restore_dialog_pick(RestoreBtn::Dismiss),
            (Which::Commit, act) => {
                // 쓰던 글은 AppKit 입력칸이 들고 있다 — 고를 때 모델로 옮긴다.
                if let Some(message) = message {
                    self.git.commit_msg = message;
                    self.git.commit_cursor = self.git.commit_msg.chars().count();
                }
                match act {
                    Some(Act::Commit(GitModalBtn::IncludeUnstaged)) => {
                        self.git.commit_modal_include_unstaged = !self.git.commit_modal_include_unstaged;
                    }
                    Some(Act::Commit(GitModalBtn::Commit)) => self.run_commit_modal(false),
                    Some(Act::Commit(GitModalBtn::CommitAndPush)) => self.run_commit_modal(true),
                    _ => self.close_commit_modal(),
                }
            }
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
