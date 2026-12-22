//! 맥에서 단추·칸 자리에 붙는 팝오버들 — 칸 머리 「+N」 탭 목록, 하단바 계정 메뉴, 하단바 팝오버.
//!
//! 각 화면의 상태 모델(`tab_list`·`account_menu`·`statusbar.popover`)은 Windows 와 같다. 매 차례 그 모델에서
//! 바라는 판(자리·내용·누를 것)을 만들어 떠 있는 NSPopover 와 맞추고, 누른 것은 같은 동작 함수로 보낸다.
//! 사람이 바깥을 누르거나 Esc 로 접으면 모델도 닫는다.

use std::cell::RefCell;
use std::collections::HashMap;

use super::bus::{self, Kind, Owner};
use super::popover::{self, Content, Item, Row};
use crate::App;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Which {
    TabList = 1,
    Account = 2,
    Statusbar = 3,
}

const WHICH: [Which; 3] = [Which::TabList, Which::Account, Which::Statusbar];

#[derive(Clone, PartialEq)]
pub(crate) enum Act {
    Tab(String, usize),
    Account(crate::AccountMenuItem),
    Status(crate::state::StatusbarHit),
}

pub(crate) struct Want {
    pub(crate) window: std::sync::Arc<winit::window::Window>,
    /// 그 창 뷰의 좌상단 기준 pt.
    pub(crate) anchor: (f64, f64, f64, f64),
    /// 자리의 어느 쪽에 붙나 — 하단바 판은 위(`Above`).
    pub(crate) edge: popover::Edge,
    /// 이것이 바뀌면 판을 새로 연다(다른 칸의 목록 등). 같으면 그 자리에서 내용만 바꾼다.
    pub(crate) identity: String,
    pub(crate) content: Content,
    pub(crate) acts: Vec<Act>,
}

struct Live {
    generation: u64,
    shown: popover::Shown,
    acts: Vec<Act>,
    identity: String,
    window: winit::window::WindowId,
}

#[derive(Default)]
struct State {
    live: HashMap<Which, Live>,
    generation: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

const CLOSED: usize = 0xFFFF;

fn tag(which: Which, generation: u64, index: usize) -> u64 {
    ((which as u64) << 56) | ((generation & 0xFF_FFFF_FFFF) << 16) | (index as u64 & 0xFFFF)
}

fn untag(tag: u64) -> Option<(Which, u64, usize)> {
    let which = WHICH.into_iter().find(|w| *w as u64 == tag >> 56)?;
    Some((which, (tag >> 16) & 0xFF_FFFF_FFFF, (tag & 0xFFFF) as usize))
}

/// 바라는 판을 짓는 동안 누를 것에 차례대로 tag 를 매긴다.
pub(crate) struct Tagger {
    which: Which,
    generation: u64,
    acts: Vec<Act>,
}

impl Tagger {
    pub(crate) fn tag(&mut self, act: Act) -> u64 {
        self.acts.push(act);
        tag(self.which, self.generation, self.acts.len() - 1)
    }

    pub(crate) fn take(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.acts)
    }
}

impl App {
    pub(crate) fn mac_popover_sync(&mut self) {
        self.mac_popover_rig();
        for which in WHICH {
            // 떠 있는 판과 같은 것이면 그 판의 차례로, 새로 열 판이면 다음 차례로 tag 를 매긴다.
            let (live, next) = STATE.with(|state| {
                let state = state.borrow();
                (state.live.get(&which).map(|live| (live.generation, live.identity.clone())), state.generation + 1)
            });
            let build = |app: &Self, generation| app.popover_want(which, &mut Tagger { which, generation, acts: Vec::new() });
            let mut want = build(self, live.as_ref().map_or(next, |(generation, _)| *generation));
            if live.as_ref().zip(want.as_ref()).is_some_and(|((_, identity), want)| *identity != want.identity) {
                want = build(self, next);
            }
            STATE.with(|state| sync_one(&mut state.borrow_mut(), which, want));
        }
    }

    fn popover_want(&self, which: Which, tags: &mut Tagger) -> Option<Want> {
        match which {
            Which::TabList => self.tab_list_want(tags),
            Which::Account => self.account_pop_want(tags),
            Which::Statusbar => self.statusbar_pop_want(tags),
        }
    }

    /// 칸 머리 「+N」 단추 아래 탭 목록 — 지금 탭은 굵게, 누르면 그 탭으로 가고 칸에 초점이 간다.
    fn tab_list_want(&self, tags: &mut Tagger) -> Option<Want> {
        let pane = self.tab_list.as_ref()?.pane.clone();
        let window = self.window.clone()?;
        let zoom = f64::from(self.ui_zoom);
        let (x, y, w, h) = self.pane_tab_more_rects.iter().find(|(id, _)| *id == pane).map(|(_, r)| *r)?;
        let anchor = (f64::from(x) * zoom, f64::from(y) * zoom, f64::from(w) * zoom, f64::from(h) * zoom);
        let items = self.tab_list_items()?;
        let rows = items.labels.iter().enumerate().map(|(i, label)| Item::Row(Row {
            mark: items.marks.get(i).and_then(popover::tab_mark),
            name: label.clone(),
            current: i == items.active,
            tag: Some(tags.tag(Act::Tab(pane.clone(), i))),
            ..Row::default()
        })).collect();
        let room = window.inner_size().height as f64 / window.scale_factor() - anchor.1 - anchor.3 - 32.0;
        let content = Content { items: rows, min_w: 200, max_w: 320, max_h: room.max(120.0) as u32, transient: true };
        Some(Want { window, anchor, edge: popover::Edge::Below, identity: pane, content, acts: tags.take() })
    }

    /// 검증 리그 — `KASATERM_MAC_POPOVER_RIG=tablist`: 「+N」 단추가 서면 그 칸의 탭 목록을 열고, 닫히면 1.5초 뒤
    /// 다시 연다(세 번까지). 고른 것은 `[mac-popover]` 줄로 남긴다.
    fn mac_popover_rig(&mut self) {
        use std::cell::Cell;
        thread_local! {
            static RIG: Cell<(u32, Option<std::time::Instant>)> = const { Cell::new((0, None)) };
        }
        if std::env::var("KASATERM_MAC_POPOVER_RIG").as_deref() != Ok("tablist") {
            return;
        }
        let (opened, idle) = RIG.get();
        if self.tab_list.is_some() || opened >= 3 {
            RIG.set((opened, None));
            return;
        }
        let Some(pane) = self.pane_tab_more_rects.first().map(|(id, _)| id.clone()) else { return };
        let since = idle.unwrap_or_else(std::time::Instant::now);
        RIG.set((opened, Some(since)));
        if since.elapsed() < std::time::Duration::from_millis(1500) {
            return;
        }
        RIG.set((opened + 1, None));
        self.toggle_tab_list(&pane);
        eprintln!("[mac-popover] opened tab list on {pane}");
    }

    /// 팝오버에서 온 누름·닫힘. 이전 버전의 늦은 답은 버린다.
    pub(crate) fn mac_popover_event(&mut self, event: bus::Event, _event_loop: &winit::event_loop::ActiveEventLoop) {
        let Some((which, generation, index)) = untag(event.tag) else { return };
        let act = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let live = state.live.get(&which).filter(|live| live.generation == generation)?;
            let act = (event.kind != Kind::Closed && index != CLOSED).then(|| live.acts.get(index).cloned()).flatten();
            let window = live.window;
            // 하단바 판은 고른 뒤에도 대개 열려 있다(제공자 칸·스위치·사용량 탭) — 판을 두고 모델만 바꾼다.
            // 모델이 닫았으면 다음 맞춤이 걷는다. 탭 목록은 고르면 닫힌다.
            let keep = act.is_some() && matches!(which, Which::Account | Which::Statusbar);
            if !keep {
                state.live.remove(&which)?.shown.close();
            }
            Some((act, window))
        });
        let Some((act, window)) = act else { return };
        if std::env::var_os("KASATERM_MAC_POPOVER_RIG").is_some() {
            let picked = match &act {
                Some(Act::Tab(pane, index)) => format!("tab {pane} {index}"),
                Some(Act::Status(hit)) => format!("status {hit:?}"),
                Some(Act::Account(_)) => "account".into(),
                None => "dismiss".into(),
            };
            eprintln!("[mac-popover] {which:?} {:?} → {picked}", event.kind);
        }
        match (which, act) {
            (Which::TabList, Some(Act::Tab(pane, index))) => {
                self.tab_list = None;
                self.tab_list_choose(&pane, index);
            }
            (Which::TabList, _) => self.tab_list = None,
            (_, Some(act @ (Act::Account(_) | Act::Status(_)))) => self.bar_pop_act(act),
            (which, _) => self.bar_pop_closed(which),
        }
        self.chrome_dirty = true;
        if let Some(main) = self.window.as_ref().filter(|w| w.id() == window) {
            super::focus::restore(main);
            main.request_redraw();
        }
    }
}

fn sync_one(state: &mut State, which: Which, want: Option<Want>) {
    let Some(want) = want else {
        if let Some(live) = state.live.remove(&which) {
            live.shown.close();
        }
        return;
    };
    if let Some(live) = state.live.get_mut(&which) {
        // 사람이 접은 판도 「닫혔다」가 올 때까지 그대로 둔다 — 그사이 다시 세우면 접은 판이 되살아난다.
        if live.identity == want.identity && live.window == want.window.id() {
            live.shown.sync(want.anchor, &want.content);
            live.acts = want.acts;
            return;
        }
        if let Some(live) = state.live.remove(&which) {
            live.shown.close();
        }
    }
    state.generation += 1;
    let generation = state.generation;
    let Some(shown) = popover::Shown::open(&want.window, Owner::Popover, tag(which, generation, CLOSED), want.anchor, want.edge, &want.content) else { return };
    state.live.insert(which, Live { generation, shown, acts: want.acts, identity: want.identity, window: want.window.id() });
}
