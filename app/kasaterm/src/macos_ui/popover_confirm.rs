//! 맥의 확인 — 닫으려는 탭·칸·방 머리에 붙는 NSPopover, 가리킬 자리가 없는 확인은 같은 내용의 본창 시트.
//! 시트를 NSAlert 로 띄우던 때는 macOS 26 이 단추의 그림을 글 위에 겹쳐 그리고 색도 칠하지 않았다(2026-12-22).
//!
//! 상태 모델(`confirm_close`·`account_switch_confirm`·`character_swap_confirm`·`move_confirm`·지우는 중인 `machine_edit`)은 그대로 두고,
//! 매 차례(`about_to_wait`) 그 모델과 떠 있는 AppKit 부품을 맞춘다. 누른 단추는 `bus` 로 돌아와
//! Windows 와 같은 `*_pick` 을 탄다. 모델이 다른 길(소켓·폰)로 먼저 닫히면 부품을 결정 없이 걷는다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use winit::event_loop::ActiveEventLoop;

use super::bus::{self, Kind, Owner};
use super::popover_sheet::Sheet;
use super::popover::{self, Button, Content, Item, Mark, Role, Row as PopRow, Tone};
use crate::confirm_card::Face;
use crate::native_settings::devices::RemoveBtn;
use crate::{App, CloseWhy, ConfirmBtn};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Which {
    Close = 1,
    Account = 2,
    Swap = 3,
    Move = 4,
    Machine = 5,
}

const WHICH: [Which; 5] = [Which::Close, Which::Account, Which::Swap, Which::Move, Which::Machine];

#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Close(ConfirmBtn),
    Account(crate::session::AccountSwitchBtn),
    Swap(crate::session::CharacterSwapBtn),
    Move(crate::drag_transfer::MoveBtn),
    Machine(RemoveBtn),
}

/// 떠 있는 부품 하나. `generation` 이 바뀌면 옛 부품에서 늦게 온 답을 버린다.
struct Live {
    generation: u64,
    view: View,
    /// 단추·줄 차례 → 고를 것.
    picks: Vec<Pick>,
    /// 결정 없이 닫혔을 때(바깥 누름·Esc) 고를 것.
    dismiss: Pick,
    window: winit::window::WindowId,
}

enum View {
    Popover(popover::Shown),
    Sheet(Sheet),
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
    buttons: Vec<WantButton>,
    dismiss: Pick,
    progress: bool,
}

/// 글 대신 아이콘이 서는 단추. 이름은 툴팁과 VoiceOver 로 남는다.
struct WantButton {
    label: &'static str,
    role: Role,
    pick: Pick,
    face: Face,
}

impl WantButton {
    fn symbol(&self) -> Option<&'static str> { super::app_menus::symbol(self.face.icon) }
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
                let p = self.account_switch_confirm.as_ref()?;
                let window = match p.surface {
                    crate::session::ConfirmSurface::Main => self.window.clone()?,
                    crate::session::ConfirmSurface::Settings => self.settings_window_handle()?.clone(),
                    // 웹 확인은 그 화면이 스스로 묻는다.
                    crate::session::ConfirmSurface::Web => return None,
                };
                let (title, lines) = crate::session::account_switch_confirm_text(&p.to_label, &p.impact);
                // 이어붙일 대화가 없는 칸이 섞이면 되돌릴 수 없는 전환이다 — 위험 단추.
                let risky = p.impact.fresh > 0;
                let switch = if risky { Role::Destructive } else { Role::Default };
                let button = |label, role, b: B| WantButton { label, role, pick: Pick::Account(b), face: b.face(risky) };
                sheet_want(window, title, lines.join("\n"),
                    vec![button("전환", switch, B::Switch), button("취소", Role::Cancel, B::Cancel)], Pick::Account(B::Cancel))
            }
            Which::Swap => {
                use crate::session::CharacterSwapBtn as B;
                let p = self.character_swap_confirm.as_ref()?;
                let (title, lines) = crate::session::character_swap_confirm_text(&p.to, p.resumable);
                let relaunch = if p.resumable { Role::Default } else { Role::Destructive };
                let button = |label, role, b: B| WantButton { label, role, pick: Pick::Swap(b), face: b.face(!p.resumable) };
                sheet_want(self.window.clone()?, title, lines.join("\n"),
                    vec![button("다시 띄우기", relaunch, B::Relaunch), button("취소", Role::Cancel, B::Cancel)], Pick::Swap(B::Cancel))
            }
            Which::Move => {
                use crate::drag_transfer::MoveBtn as B;
                let p = self.move_confirm.as_ref()?;
                // Return 은 취소다 — 칸에 치던 Return 이 대화를 다른 기기로 보내면 안 된다.
                let button = |label, role, b: B| WantButton { label, role, pick: Pick::Move(b), face: b.face() };
                sheet_want(self.window.clone()?, p.title.clone(), p.lines.join("\n"),
                    vec![button("취소", Role::DefaultCancel, B::Cancel), button("옮기기", Role::Normal, B::Move)], Pick::Move(B::Cancel))
            }
            Which::Machine => {
                use RemoveBtn as B;
                let (title, note) = self.machine_removal()?.removal_text();
                // Return 은 취소다 — 되돌리려면 주소를 다시 넣어야 한다.
                let button = |label, role, b: B| WantButton { label, role, pick: Pick::Machine(b), face: b.face() };
                sheet_want(self.settings_window_handle()?.clone(), title, note,
                    vec![button("취소", Role::DefaultCancel, B::Cancel), button("연결 제거", Role::Destructive, B::Remove)], Pick::Machine(B::Cancel))
            }
        }
    }

    fn close_want(&self) -> Option<Want> {
        let dlg = self.shown_confirm()?;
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
        let rows = crate::close_reason::visible(crate::mirror_close::dialog_reasons(&dlg.why)).0.iter().enumerate().map(|(i, reason)| Row {
            mark: popover::tab_mark(&reason.mark),
            name: reason.name.clone(),
            status: reason.status().to_string(),
            pick: Pick::Close(ConfirmBtn::Show(i)),
        }).collect();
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
            WantButton { label, role, pick: Pick::Close(button), face: crate::mirror_close::button_face(dlg, button) }
        }).collect();
        let progress = matches!(dlg.why, CloseWhy::Mirror { closing: true, .. });
        Some(Want { window, anchor, title, info, rows, buttons, dismiss: Pick::Close(ConfirmBtn::Cancel), progress })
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
            Pick::Machine(button) => { self.with_settings_window_input(|app| app.machine_removal_pick(button)); }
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
        } else if self.settings_window_id() == Some(id) {
            self.settings_request_redraw();
        }
    }
}

fn sheet_want(window: std::sync::Arc<winit::window::Window>, title: String, info: String, buttons: Vec<WantButton>, dismiss: Pick) -> Option<Want> {
    Some(Want { window, anchor: None, title, info, rows: Vec::new(), buttons, dismiss, progress: false })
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
        Pick::Machine(b) => format!("machine:{b:?}"),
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
            View::Sheet(sheet) if as_sheet && same_window => {
                let (content, picks) = content_of(&want, which, live.generation);
                sheet.sync(&content);
                live.picks = picks;
                live.dismiss = want.dismiss;
                return;
            }
            _ => {}
        }
        if let Some(live) = state.live.remove(&which) {
            close_view(live.view);
        }
    }
    state.generation += 1;
    let generation = state.generation;
    let (content, picks) = content_of(&want, which, generation);
    let closed = tag(which, generation, CLOSED);
    let view = match want.anchor {
        Some(anchor) => popover::Shown::open(&want.window, Owner::Confirm, closed, anchor, popover::Edge::Below, &content).map(View::Popover),
        None => Sheet::open(&want.window, Owner::Confirm, closed, &content).map(View::Sheet),
    };
    let Some(view) = view else { return };
    if want.anchor.is_none() {
        press_for_test(&want, which, generation);
    }
    state.live.insert(which, Live { generation, view, picks, dismiss: want.dismiss, window: want.window.id() });
}

fn close_view(view: View) {
    match view {
        View::Popover(shown) => shown.close(),
        View::Sheet(sheet) => sheet.close(),
    }
}

/// 말풍선과 시트의 내용 — 제목, 멈추는 탭 줄, 설명, 단추(판 폭을 똑같이 나눈다).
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
        let buttons = want.buttons.iter().map(|want| {
            let button = Button { label: want.label.into(), tag: tag(which, generation, picks.len()), role: want.role, enabled: true,
                focus: matches!(want.role, Role::Default | Role::DefaultCancel), symbol: want.symbol(), fill: want.face.fill };
            picks.push(want.pick);
            button
        }).collect();
        items.push(Item::Buttons(buttons));
    }
    // 닫는 중에는 결정을 기다린다 — 바깥을 눌러도 접히지 않는다.
    (Content { items, min_w: if want.anchor.is_some() { 248 } else { 300 }, max_w: 420, max_h: 480, transient: !want.progress }, picks)
}

/// 멈추는 탭 한 줄 — 표 + 이름 + 흐린 상태 + 「›」. 누르면 닫지 않고 그 탭으로 간다.
fn tab_row(row: &Row, tag: u64) -> PopRow {
    PopRow { mark: row.mark.clone(), name: row.name.clone(), detail: row.status.clone(), tag: Some(tag), go: true, ..PopRow::default() }
}

/// 검증 리그 — `KASATERM_TEST_SHEET_PRESS=<단추 이름>`: 시트가 뜬 1.5초 뒤 그 단추를 누른 것으로 친다.
fn press_for_test(want: &Want, which: Which, generation: u64) {
    if !crate::verification_run() {
        return;
    }
    let Ok(name) = std::env::var("KASATERM_TEST_SHEET_PRESS") else { return };
    let Some(index) = want.buttons.iter().position(|button| button.label == name) else { return };
    let tag = tag(which, generation, want.rows.len() + index);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        bus::post(bus::Event { owner: Owner::Confirm, tag, kind: Kind::Action });
    });
}
