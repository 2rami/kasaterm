//! 맥의 확인 — 닫으려는 탭·칸·방 머리에 붙는 NSPopover, 가리킬 자리가 없는 확인은 본창의 NSAlert 시트.
//!
//! 상태 모델(`confirm_close`·`account_switch_confirm`·`character_swap_confirm`·`move_confirm`)은 그대로 두고,
//! 매 차례(`about_to_wait`) 그 모델과 떠 있는 AppKit 부품을 맞춘다. 누른 단추는 `bus` 로 돌아와
//! Windows 와 같은 `*_pick` 을 탄다. 모델이 다른 길(소켓·폰)로 먼저 닫히면 부품을 결정 없이 걷는다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_foundation::NSString;
use winit::event_loop::ActiveEventLoop;

use super::bus::{self, Kind, Owner};
use super::popover::{self, Button, Content, Fill, Item, Mark, Role, Row as PopRow, Tone};
use crate::{App, CloseWhy, ConfirmBtn};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Which {
    Close = 1,
    Account = 2,
    Swap = 3,
    Move = 4,
}

const WHICH: [Which; 4] = [Which::Close, Which::Account, Which::Swap, Which::Move];

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Close(ConfirmBtn),
    Account(crate::session::AccountSwitchBtn),
    Swap(crate::session::CharacterSwapBtn),
    Move(crate::drag_transfer::MoveBtn),
}

/// 떠 있는 부품 하나. `generation` 이 바뀌면 옛 부품에서 늦게 온 답을 버린다.
struct Live {
    generation: u64,
    view: View,
    /// 단추·줄 차례 → 고를 것.
    picks: Vec<Pick>,
    /// 결정 없이 닫혔을 때(바깥 누름·Esc) 고를 것.
    dismiss: Pick,
    sheet_key: u64,
    window: winit::window::WindowId,
}

enum View {
    Popover(popover::Shown),
    Sheet(Sheet),
}

/// 시트 하나. 단추를 눌러 끝난 시트는 AppKit 이 이미 걷었으니 다시 거두지 않는다.
struct Sheet {
    alert: Retained<AnyObject>,
    ended: Rc<Cell<bool>>,
}

#[derive(Default)]
struct State {
    live: HashMap<Which, Live>,
    generation: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// 한 확인의 바라는 모습. `anchor` 가 있으면 그 자리에 붙는 팝오버, 없으면 시트다.
struct Want {
    window: std::sync::Arc<winit::window::Window>,
    /// 그 창 뷰의 좌상단 기준 pt.
    anchor: Option<(f64, f64, f64, f64)>,
    title: String,
    info: String,
    rows: Vec<Row>,
    buttons: Vec<(String, Role, Pick)>,
    /// 팝오버 단추마다 글 대신 세울 아이콘. 비면 글 단추다(시트는 늘 글).
    symbols: Vec<&'static str>,
    /// 단추마다 채울 색. 비면 시스템 색이다.
    fills: Vec<Option<Fill>>,
    dismiss: Pick,
    progress: bool,
}

struct Row {
    mark: Option<Mark>,
    name: String,
    status: String,
    pick: Pick,
}

/// tag = 무엇(8bit) | 몇 번째 띄움(40bit) | 단추 차례(16bit). 닫힘은 차례 0xFFFF.
fn tag(which: Which, generation: u64, index: usize) -> u64 {
    ((which as u64) << 56) | ((generation & 0xFF_FFFF_FFFF) << 16) | (index as u64 & 0xFFFF)
}

const CLOSED: usize = 0xFFFF;

fn untag(tag: u64) -> Option<(Which, u64, usize)> {
    let which = WHICH.into_iter().find(|w| *w as u64 == tag >> 56)?;
    Some((which, (tag >> 16) & 0xFF_FFFF_FFFF, (tag & 0xFFFF) as usize))
}

impl App {
    /// 모델과 떠 있는 부품을 맞춘다. 바뀐 것이 없으면 아무것도 짓지 않는다.
    pub(crate) fn mac_confirm_sync(&mut self) {
        self.mac_confirm_rig();
        for which in WHICH {
            let want = self.confirm_want(which);
            STATE.with(|state| sync_one(&mut state.borrow_mut(), which, want));
        }
    }

    fn confirm_want(&self, which: Which) -> Option<Want> {
        match which {
            Which::Close => self.close_want(),
            Which::Account => {
                use crate::session::AccountSwitchBtn as B;
                let p = self.account_switch_confirm.as_ref().filter(|p| p.surface == crate::session::ConfirmSurface::Main)?;
                let (title, lines) = crate::session::account_switch_confirm_text(&p.to_label, &p.impact);
                // 이어붙일 대화가 없는 칸이 섞이면 되돌릴 수 없는 전환이다 — 위험 단추.
                let switch = if p.impact.fresh > 0 { Role::Destructive } else { Role::Default };
                self.sheet_want(title, lines.join("\n"), vec![
                    ("전환".into(), switch, Pick::Account(B::Switch)),
                    ("취소".into(), Role::Cancel, Pick::Account(B::Cancel)),
                ], Pick::Account(B::Cancel))
            }
            Which::Swap => {
                use crate::session::CharacterSwapBtn as B;
                let p = self.character_swap_confirm.as_ref()?;
                let (title, lines) = crate::session::character_swap_confirm_text(&p.to, p.resumable);
                let relaunch = if p.resumable { Role::Default } else { Role::Destructive };
                self.sheet_want(title, lines.join("\n"), vec![
                    ("다시 띄우기".into(), relaunch, Pick::Swap(B::Relaunch)),
                    ("취소".into(), Role::Cancel, Pick::Swap(B::Cancel)),
                ], Pick::Swap(B::Cancel))
            }
            Which::Move => {
                use crate::drag_transfer::MoveBtn as B;
                let p = self.move_confirm.as_ref()?;
                // Return 은 취소다 — 칸에 치던 Return 이 대화를 다른 기기로 보내면 안 된다.
                self.sheet_want(p.title.clone(), p.lines.join("\n"), vec![
                    ("취소".into(), Role::DefaultCancel, Pick::Move(B::Cancel)),
                    ("옮기기".into(), Role::Normal, Pick::Move(B::Move)),
                ], Pick::Move(B::Cancel))
            }
        }
    }

    fn sheet_want(&self, title: String, info: String, buttons: Vec<(String, Role, Pick)>, dismiss: Pick) -> Option<Want> {
        Some(Want { window: self.window.clone()?, anchor: None, title, info, rows: Vec::new(), buttons, symbols: Vec::new(), fills: Vec::new(), dismiss, progress: false })
    }

    fn close_want(&self) -> Option<Want> {
        let dlg = self.confirm_close.as_ref()?;
        let (window, anchor) = match self.close_confirmation_terminal() {
            Some(index) => {
                let t = self.aux.terminals.get(index)?;
                let pt = f64::from(t.gpu.scale()) / t.window.scale_factor();
                let anchor = crate::mirror_close::aux_close_anchor(dlg, &t.tabs_out.tab_hits);
                (t.window.clone(), anchor.map(|r| scale_rect(r, pt)))
            }
            None => {
                let pt = f64::from(self.ui_zoom);
                (self.window.clone()?, self.close_anchor(dlg).map(|r| scale_rect(r, pt)))
            }
        };
        let (title, info) = crate::mirror_close::confirmation_text(dlg);
        let rows = match &dlg.why {
            CloseWhy::Busy(reasons) => crate::close_reason::visible(reasons).0.iter().enumerate().map(|(i, reason)| Row {
                mark: popover::tab_mark(&reason.mark),
                name: reason.name.clone(),
                status: reason.status().to_string(),
                pick: Pick::Close(ConfirmBtn::Show(i)),
            }).collect(),
            _ => Vec::new(),
        };
        // 판에는 포커스 테가 없다 — ←→ 로 옮긴 포커스를 시스템 기본 단추(강조색·Return)로 보여 준다.
        let focused = crate::mirror_close::focused_button(dlg);
        let buttons = crate::mirror_close::button_list(dlg).into_iter().map(|(label, button)| {
            let role = match button {
                b if b == focused && b == ConfirmBtn::Cancel => Role::DefaultCancel,
                b if b == focused => Role::Default,
                ConfirmBtn::Cancel => Role::Cancel,
                ConfirmBtn::Close if matches!(dlg.why, CloseWhy::Mirror { error: Some(_), .. }) => Role::Normal,
                ConfirmBtn::Close => Role::Destructive,
                _ => Role::Normal,
            };
            (label.to_string(), role, Pick::Close(button))
        }).collect();
        let progress = matches!(dlg.why, CloseWhy::Mirror { closing: true, .. });
        let symbols = crate::mirror_close::button_list(dlg).into_iter()
            .map(|(_, button)| crate::mirror_close::button_symbol(dlg, button)).collect();
        let retry = matches!(dlg.why, CloseWhy::Mirror { error: Some(_), .. });
        let fills = crate::mirror_close::button_list(dlg).into_iter().map(|(_, button)| match button {
            ConfirmBtn::Cancel => Some(Fill::Blue),
            ConfirmBtn::Close if !retry => Some(Fill::Red),
            _ => None,
        }).collect();
        Some(Want { window, anchor, title, info, rows, buttons, symbols, fills, dismiss: Pick::Close(ConfirmBtn::Cancel), progress })
    }

    /// 확인 부품에서 온 답. 옛 부품의 늦은 답은 버린다.
    pub(crate) fn mac_confirm_event(&mut self, event: bus::Event, event_loop: &ActiveEventLoop) {
        if super::popover_sheet::owns(event.tag) {
            return self.mac_sheet_event(event, event_loop);
        }
        let Some((which, generation, index)) = untag(event.tag) else { return };
        let pick = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let live = state.live.get(&which).filter(|live| live.generation == generation)?;
            let pick = match (&event.kind, index) {
                (Kind::Closed, _) | (_, CLOSED) => live.dismiss,
                (_, index) => *live.picks.get(index)?,
            };
            // 고른 뒤 모델이 그대로 남는 것(거울 닫는 중)도 있다 — 그때는 다음 맞춤이 같은 부품을 다시 세운다.
            let live = state.live.remove(&which)?;
            let window = live.window;
            close_view(live.view);
            Some((pick, window))
        });
        let Some((pick, window)) = pick else { return };
        if std::env::var_os("KASATERM_MAC_CONFIRM_REARM").is_some() {
            eprintln!("[mac-confirm] {which:?} {:?} → {}", event.kind, pick_name(pick));
        }
        match pick {
            Pick::Close(button) => self.confirm_dialog_pick(button, event_loop),
            Pick::Account(button) => self.account_switch_pick(button),
            Pick::Swap(button) => self.character_swap_pick(button),
            Pick::Move(button) => self.move_confirm_pick(button),
        }
        self.chrome_dirty = true;
        self.restore_focus_after_confirm(window);
        self.mac_confirm_sync();
    }

    /// 검증 리그 — `KASATERM_MAC_CONFIRM_REARM=tab|window`: 확인이 걷히고 1.5초 뒤, 지금 칸이 아직 바쁘면
    /// 그 탭 닫기(`window` 면 앱 종료)를 다시 묻는다. 한 실행에서 Esc·Return·바깥 누름·단추를 차례로 잰다.
    fn mac_confirm_rig(&mut self) {
        thread_local! {
            static IDLE: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
        }
        let Ok(mode) = std::env::var("KASATERM_MAC_CONFIRM_REARM") else { return };
        if self.confirm_close.is_some() {
            IDLE.set(None);
            return;
        }
        let since = IDLE.get().unwrap_or_else(std::time::Instant::now);
        IDLE.set(Some(since));
        if since.elapsed() < std::time::Duration::from_millis(1500) {
            return;
        }
        let Some(pane) = self.ws.lock().unwrap().active_pane.clone() else { return };
        if self.pid_busy(&pane).is_none() {
            return;
        }
        IDLE.set(None);
        if mode == "window" {
            self.confirm_or_close_window();
        } else {
            self.confirm_or_close_tab(&pane, 0);
        }
        eprintln!("[mac-confirm] raised {mode} on {pane}");
    }

    fn restore_focus_after_confirm(&self, id: winit::window::WindowId) {
        if let Some(window) = self.window.as_ref().filter(|w| w.id() == id) {
            super::focus::restore(window);
            window.request_redraw();
        } else if let Some(t) = self.aux.terminals.iter().find(|t| t.window.id() == id) {
            super::focus::restore(&t.window);
            t.window.request_redraw();
        }
    }
}

fn pick_name(pick: Pick) -> String {
    match pick {
        Pick::Close(ConfirmBtn::Cancel) => "close:cancel".into(),
        Pick::Close(ConfirmBtn::Close) => "close:close".into(),
        Pick::Close(ConfirmBtn::Save) => "close:save".into(),
        Pick::Close(ConfirmBtn::Show(i)) => format!("close:show{i}"),
        Pick::Account(b) => format!("account:{b:?}"),
        Pick::Swap(b) => format!("swap:{b:?}"),
        Pick::Move(b) => format!("move:{b:?}"),
    }
}

fn scale_rect((x, y, w, h): (f32, f32, f32, f32), pt: f64) -> (f64, f64, f64, f64) {
    (f64::from(x) * pt, f64::from(y) * pt, f64::from(w) * pt, f64::from(h) * pt)
}

fn sync_one(state: &mut State, which: Which, want: Option<Want>) {
    let Some(want) = want else {
        if let Some(live) = state.live.remove(&which) {
            close_view(live.view);
        }
        return;
    };
    let as_sheet = want.anchor.is_none();
    let key = sheet_key(&want);
    if let Some(live) = state.live.get_mut(&which) {
        let same_window = live.window == want.window.id();
        match &mut live.view {
            // 사람이 바깥을 눌러 접힌 판도 「닫혔다」가 올 때까지 그대로 둔다 — 그사이 다시 세우면 접은 판이 되살아난다.
            View::Popover(shown) if !as_sheet && same_window => {
                let (content, picks) = content_of(&want, which, live.generation);
                shown.sync(want.anchor.unwrap_or_default(), &content);
                live.picks = picks;
                live.dismiss = want.dismiss;
                return;
            }
            View::Sheet(_) if as_sheet && same_window && live.sheet_key == key => return,
            _ => {}
        }
        if let Some(live) = state.live.remove(&which) {
            close_view(live.view);
        }
    }
    state.generation += 1;
    let generation = state.generation;
    let (view, picks) = if let Some(anchor) = want.anchor {
        let (content, picks) = content_of(&want, which, generation);
        let Some(shown) = popover::Shown::open(&want.window, Owner::Confirm, tag(which, generation, CLOSED), anchor, popover::Edge::Below, &content) else { return };
        (View::Popover(shown), picks)
    } else {
        let Some((sheet, picks)) = open_sheet(&want, which, generation) else { return };
        (View::Sheet(sheet), picks)
    };
    state.live.insert(which, Live { generation, view, picks, dismiss: want.dismiss, sheet_key: key, window: want.window.id() });
}

fn close_view(view: View) {
    match view {
        View::Popover(shown) => shown.close(),
        View::Sheet(sheet) if !sheet.ended.get() => unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![&*sheet.alert, window];
            let Some(window) = window else { return };
            let parent: Option<Retained<AnyObject>> = msg_send![&*window, sheetParent];
            if let Some(parent) = parent {
                // 결정 없이 거둔다 — 완료 처리기는 0 을 받아 답하지 않는다.
                let _: () = msg_send![&*parent, endSheet: &*window, returnCode: 0isize];
            }
        },
        View::Sheet(_) => {}
    }
}

fn sheet_key(want: &Want) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    want.title.hash(&mut hasher);
    want.info.hash(&mut hasher);
    for row in &want.rows {
        row.name.hash(&mut hasher);
        row.status.hash(&mut hasher);
    }
    for (label, role, _) in &want.buttons {
        label.hash(&mut hasher);
        role.hash(&mut hasher);
    }
    hasher.finish()
}

/// 말풍선 내용 — 제목, 멈추는 탭 줄, 설명, 단추(판 폭을 똑같이 나눈다).
fn content_of(want: &Want, which: Which, generation: u64) -> (Content, Vec<Pick>) {
    let mut picks = Vec::new();
    let mut items = vec![Item::Title(want.title.clone())];
    for row in &want.rows {
        items.push(Item::Row(tab_row(row, tag(which, generation, picks.len()))));
        picks.push(row.pick);
    }
    if !want.info.is_empty() {
        items.push(Item::Text { text: want.info.clone(), tone: Tone::Secondary, small: false });
    }
    if want.progress {
        items.push(Item::Progress(None));
    }
    if !want.buttons.is_empty() {
        let buttons = want.buttons.iter().enumerate().map(|(i, (label, role, pick))| {
            let button = Button { label: label.clone(), tag: tag(which, generation, picks.len()), role: *role, enabled: true,
                focus: matches!(role, Role::Default | Role::DefaultCancel), symbol: want.symbols.get(i).copied(),
                fill: want.fills.get(i).copied().flatten() };
            picks.push(*pick);
            button
        }).collect();
        items.push(Item::Buttons(buttons));
    }
    // 닫는 중에는 결정을 기다린다 — 바깥을 눌러도 접히지 않는다.
    (Content { items, min_w: 248, max_w: 420, max_h: 480, transient: !want.progress }, picks)
}

/// 멈추는 탭 한 줄 — 표 + 이름 + 흐린 상태 + 「›」. 누르면 닫지 않고 그 탭으로 간다.
fn tab_row(row: &Row, tag: u64) -> PopRow {
    PopRow { mark: row.mark.clone(), name: row.name.clone(), detail: row.status.clone(), tag: Some(tag), go: true, ..PopRow::default() }
}

/// 가운데 확인 — 본창의 NSAlert 시트. 멈추는 탭 줄은 덧붙임 뷰로 단다.
/// NSAlert 는 먼저 단 단추를 오른쪽 끝에 두니 왼쪽부터 적은 단추를 뒤집어 단다.
fn open_sheet(want: &Want, which: Which, generation: u64) -> Option<(Sheet, Vec<Pick>)> {
    let (_, view) = super::host::main_view(&want.window)?;
    let mut picks = Vec::new();
    unsafe {
        let ns_window: Option<Retained<AnyObject>> = msg_send![&*view, window];
        let ns_window = ns_window?;
        let alert: Retained<AnyObject> = msg_send![AnyClass::get(c"NSAlert")?, new];
        let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str(&want.title)];
        let _: () = msg_send![&*alert, setInformativeText: &*NSString::from_str(&want.info)];
        let mut built = None;
        if !want.rows.is_empty() {
            let rows: Vec<Item> = want.rows.iter().map(|row| {
                let item = Item::Row(tab_row(row, tag(which, generation, picks.len())));
                picks.push(row.pick);
                item
            }).collect();
            let content = Content { items: rows, min_w: 300, max_w: 300, max_h: 400, transient: true };
            let made = popover::build(&content, Owner::Confirm);
            let accessory = made.root.clone();
            built = Some(made);
            let size = {
                let _: () = msg_send![&*accessory, layoutSubtreeIfNeeded];
                let size: objc2_foundation::NSSize = msg_send![&*accessory, fittingSize];
                size
            };
            let _: () = msg_send![&*accessory, setTranslatesAutoresizingMaskIntoConstraints: Bool::YES];
            let _: () = msg_send![&*accessory, setFrameSize: size];
            let _: () = msg_send![&*alert, setAccessoryView: &*accessory];
        }
        let first = picks.len();
        let mut escape_button = None;
        for (i, (label, role, pick)) in want.buttons.iter().enumerate().rev() {
            let button: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str(label)];
            if let Some(fill) = want.fills.get(i).copied().flatten() {
                popover::fill_button(&button, fill);
            }
            if *role == Role::DefaultCancel {
                escape_button = Some(button.clone());
            }
            let key = match role {
                Role::Default | Role::DefaultCancel => "\r",
                Role::Cancel => "\u{1b}",
                _ => "",
            };
            let _: () = msg_send![&*button, setKeyEquivalent: &*NSString::from_str(key)];
            if *role == Role::Destructive {
                let _: () = msg_send![&*button, setHasDestructiveAction: Bool::YES];
            }
            if crate::verification_run() && std::env::var("KASATERM_TEST_SHEET_PRESS").is_ok_and(|want| want == *label) {
                let none: *const AnyObject = std::ptr::null();
                let _: () = msg_send![&*button, performSelector: objc2::sel!(performClick:), withObject: none, afterDelay: 1.5f64];
            }
            picks.push(*pick);
        }
        let count = want.buttons.len();
        let keep = RefCell::new(built);
        let ended = Rc::new(Cell::new(false));
        let mark = ended.clone();
        let monitor = escape_button.and_then(|button| escape_monitor(&alert, button));
        let handler = block2::RcBlock::new(move |response: isize| {
            mark.set(true);
            if let Some(monitor) = monitor.as_ref() {
                let _: () = msg_send![AnyClass::get(c"NSEvent").expect("NSEvent"), removeMonitor: &**monitor];
            }
            // 줄 타깃은 시트가 걷힐 때까지 살아 있어야 한다.
            keep.borrow_mut().take();
            // NSAlertFirstButtonReturn = 1000. `close_sheet` 로 거두면 0 이라 답하지 않는다.
            if let Some(index) = usize::try_from(response - 1000).ok().filter(|i| *i < count) {
                bus::post(bus::Event { owner: Owner::Confirm, tag: tag(which, generation, first + index), kind: Kind::Action });
            }
        });
        let _: () = msg_send![&*alert, beginSheetModalForWindow: &*ns_window, completionHandler: &*handler];
        Some((Sheet { alert, ended }, picks))
    }
}

/// Return 과 Esc 가 같은 단추(처음 기본 단추 「취소」)를 누르게 한다. 단추 하나에는 키를 하나만 걸 수 있어,
/// 시트가 떠 있는 동안만 그 시트 창의 Esc 를 받아 그 단추를 누른다.
unsafe fn escape_monitor(alert: &AnyObject, button: Retained<AnyObject>) -> Option<Retained<AnyObject>> {
    unsafe {
        let window: Retained<AnyObject> = msg_send![alert, window];
        let handler = block2::RcBlock::new(move |event: std::ptr::NonNull<AnyObject>| -> *mut AnyObject {
            let event = event.as_ptr();
            let code: u16 = msg_send![event, keyCode];
            let target: *mut AnyObject = msg_send![event, window];
            if code == 53 && target == Retained::as_ptr(&window) as *mut AnyObject {
                let none: *const AnyObject = std::ptr::null();
                let _: () = msg_send![&*button, performClick: none];
                return std::ptr::null_mut();
            }
            event
        });
        // NSEventMaskKeyDown
        msg_send![AnyClass::get(c"NSEvent")?, addLocalMonitorForEventsMatchingMask: 1u64 << 10, handler: &*handler]
    }
}
