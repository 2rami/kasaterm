use super::*;
mod responsive_probe;
mod device_order;
mod devices;
mod device_probe;
mod hidden_devices;
mod hide_probe;
mod room_cards;
pub(crate) use room_cards::RoomId;
pub(crate) use devices::local_fold;

type Rect = (f32, f32, f32, f32);

/// 접힌 방 카드 둘레가 말할 것 — 하나라도 일하면 일하는 중, 아니면 뒤에서 도는 것이 있을 때만.
pub(crate) fn room_activity(cells: impl IntoIterator<Item = (bool, bool)>) -> Option<theme::Activity> {
    let (mut busy, mut background) = (false, false);
    for (b, g) in cells {
        busy |= b;
        background |= g;
    }
    if busy { Some(theme::Activity::Working) } else if background { Some(theme::Activity::Background) } else { None }
}

pub(crate) fn collapsed_summary(busy: usize, attention: usize) -> String {
    format!("작업 {busy} · 확인 {attention}")
}

fn remote_collapsed_summary(online: bool, rows: &[&state::MachinesColRow], done: &DoneMarks, label: &str) -> String {
    if !online {
        return "연결 끊김".into();
    }
    let stacks = decks(rows);
    collapsed_summary(
        stacks.iter().filter(|deck| deck.iter().any(|r| !r.closed
            && matches!(r.status.as_str(), "working" | "compacting"))).count(),
        stacks.iter().filter(|deck| deck.iter().any(|r| r.needs_you()) || deck_done(done, label, deck).is_some()).count(),
    )
}

/// (기기 라벨, 원격 %id) → 깜빡임을 멈췄는가. 끝났는데 아직 안 본 원격 칸만 담긴다(`chrome::sync_remote_done_marks`).
type DoneMarks = std::collections::HashMap<(String, String), bool>;

fn collect_indicator(g: &mut gpu::GpuRenderer, machine: &state::MachinesColMachine, deck: &[&state::MachinesColRow], rect: Rect) {
    use crate::weather::indicator::{Phase, RemoteIndicator};
    if !g.custom_indicators || !machine.online { return; }
    let Some(head) = deck.first().filter(|p| !p.closed) else { return };
    let deadline = deck.iter().filter_map(|p| p.done_until_ms).max().filter(|v| *v > kasa_socket::board::now_ms());
    let phase = if let Some(p) = deck.iter().find(|p| p.needs_you()) {
        if p.attention_kind.as_deref() == Some("permission") { Phase::Permission } else { Phase::Question }
    } else if deck.iter().any(|p| p.status == "compacting") { Phase::Compacting }
    else if deck_busy(deck) { Phase::Working }
    else if deck.iter().any(|p| p.error.is_some()) { Phase::Error }
    else if deck.iter().any(|p| p.background) { Phase::Background }
    else if deadline.is_some() { Phase::Done }
    else if deck.iter().any(|p| p.status == "idle" || p.attention_kind.as_deref() == Some("idle")) { Phase::Idle }
    else { return };
    g.remote_indicators.push(RemoteIndicator {
        key: crate::weather::key_of(&format!("remote:{}:{}", machine.label, head.remote_id)),
        rect: [rect.0, rect.1, rect.2, rect.3], phase, done_until_ms: deadline,
    });
}

/// 칸(바깥 pane 과 그 탭들) 중 못 본 끝남이 있나 — 값은 전부 깜빡임을 멈췄는가. 닫힌 칸은 묻지 않는다.
fn deck_done(done: &DoneMarks, label: &str, deck: &[&state::MachinesColRow]) -> Option<bool> {
    deck.iter().filter(|r| !r.closed)
        .filter_map(|r| done.get(&(label.to_string(), r.remote_id.clone())).copied())
        .reduce(|a, b| a && b)
}
pub(crate) const HEADER_H: f32 = 48.0;
const PANE_H: f32 = 44.0;
const SECTION_H: f32 = 36.0;

#[derive(Default)]
pub(crate) struct NavigationState {
    /// 사이드바 줄·배치도 칸·카드 높이가 가라앉는 자리(`motion.rs`).
    pub(crate) glide: crate::motion::Glide,
    pub(crate) shared: crate::shared_rooms::Nav,
    pub(crate) room_cards: room_cards::RoomCards,
    device_order: device_order::Order,
    collapsed_devices: std::collections::HashSet<String>,
    /// 기기 메뉴 「기기 숨기기」로 치운 기기 라벨(`hidden_devices.rs`).
    hidden_devices: std::collections::BTreeSet<String>,
    /// 기기 목록 끝 「숨긴 기기 N」을 펼쳤나.
    hidden_devices_open: bool,
    device_drag: Option<devices::DeviceDrag>,
    device_sections: Vec<device_order::Section>,
    device_heads: Vec<(String, Rect)>,
    device_viewport: Option<Rect>,
    pub(crate) local_content_h: f32,
    pub(crate) shared_scroll: f32,
    pub(crate) room_numbers: Vec<(String, Option<u64>, String, usize)>,
    /// 지금 보는 창이 어느 기계의 어떤 원격 pane 들인가 — 그 방 카드를 활성으로 그린다.
    /// 렌더가 프레임마다 `App::remote_view_of_window` 로 채운다.
    pub(crate) viewing: Option<(String, Vec<String>)>,
    /// 보는 중인 원격 방에서 지금 포커스한 칸의 원격 pane id.
    pub(crate) viewing_cur: Option<String>,
    device_views: Vec<(String, Rect)>,
    /// 이 기기 머리줄 — 다른 기기 칸을 여기 놓으면 이 기기 새 방으로 데려온다.
    home: Option<Rect>,
    /// 기기 머리의 이름·상태 자리 — 올리면 그 기기의 연결 기록이 뜬다(`hover_history`).
    heads: Vec<(String, Rect)>,
    pub(crate) collapsed_rooms: std::collections::HashSet<String>,
    /// 방마다 고른 본문 보기와 전체 기본 — 본기기 카드의 「목록으로 보기」와 같다.
    pub(crate) list_rooms: RoomViews,
    /// 펼친 「창 밖 셸」 줄 — 기기 라벨, 이 기기는 빈 문자열.
    web_open: std::collections::HashSet<String>,
    /// 방 카드 우클릭 메뉴. 본기기 방 메뉴와 같은 항목(본문 보기·이름·닫기).
    /// 칸(pane)에서 열면 칸 메뉴가 된다.
    pub(crate) room_menu: Option<RoomMenu>,
    /// 배치도 칸을 잡아 끄는 중 — 놓은 자리의 칸과 자리를 바꾼다(그쪽 `surface.move`).
    pub(crate) cell_drag: Option<CellDrag>,
    room_menu_rects: Vec<(RoomMenuAction, Rect)>,
    /// 이름을 고치는 원격 방의 카드 키와 편집 화면. 라벨에 커서 글자를 섞지 않는다.
    pub(crate) rename: Option<(String, crate::lineedit::SingleLine)>,
    hits: Vec<(Action, Rect)>,
}

impl NavigationState {
    pub(crate) fn shared_verification_hits(&self) -> Vec<(String, Rect)> {
        self.hits.iter().filter_map(|(action, rect)| {
            let name = match action {
                Action::SharedOpen(id) => format!("open:{id}"),
                Action::SharedCreate => "new".into(), Action::SharedJoin => "join".into(),
                Action::SharedToggle => "toggle".into(), _ => return None,
            };
            Some((name, *rect))
        }).collect()
    }
}

/// 방 카드 우클릭 메뉴 — 어느 기기의 어느 방인가와 뜬 자리. `pane` 이 있으면 **칸 메뉴**다.
#[derive(Clone)]
pub(crate) struct RoomMenu {
    x: f32,
    y: f32,
    label: String,
    window: Option<u64>,
    room: String,
    key: String,
    pane: Option<String>,
    /// 칸 메뉴면 그 칸의 숨김 열쇠(`cell_key`) — 숨긴 칸은 「다시 보이기」 한 줄만 낸다.
    cell: Option<String>,
}

/// 다른 기기 방의 본문 보기 — 방마다 고른 것이 전체 기본(`sidebar_body`)을 이긴다.
#[derive(Default)]
pub(crate) struct RoomViews {
    chosen: std::collections::HashMap<String, bool>,
    pub(crate) default_list: bool,
}

impl RoomViews {
    pub(crate) fn listed(&self, key: &str) -> bool {
        self.chosen.get(key).copied().unwrap_or(self.default_list)
    }
}

impl FromIterator<String> for RoomViews {
    fn from_iter<I: IntoIterator<Item = String>>(keys: I) -> Self {
        Self { chosen: keys.into_iter().map(|key| (key, true)).collect(), default_list: false }
    }
}

/// 문턱을 넘어야 끌기가 되어 방을 여는 클릭과 pane 이동을 구분한다.
pub(crate) struct CellDrag {
    label: String,
    room: String,
    window: Option<u64>,
    pane: String,
    start: (f32, f32),
    pub(crate) active: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum RoomMenuAction {
    ListBody,
    MapBody,
    Rename,
    Close,
    Hide,
    ResetSize,
    ClosePane,
    HidePane,
    ShowPane,
    SplitBeside,
    NewTab,
    TogglePulse,
}

#[derive(Clone)]
enum Action {
    SharedToggle,
    SharedOpen(String),
    SharedCreate,
    SharedJoin,
    HiddenRooms(String),
    ShowHiddenRoom(RoomId),
    /// 기기 목록 끝 「숨긴 기기 N」 접기·펴기.
    HiddenDevices,
    ShowHiddenDevice(String),
    Menu(String),
    /// 방 접기·펴기(배지).
    Room(String),
    /// 그 기기의 방을 여기 방으로 연다 — 카드 머리나 칸. `focus` 는 누른 칸의 원격 id.
    Open { label: String, window: Option<u64>, room: String, focus: Option<String> },
    /// 그 기기에 새 방을 만들고 바로 보기 창으로 연다(절 머리의 +).
    NewRoom(String),
    /// 이 기기에 새 방 — 머리줄의 +. 기기 절과 같은 자리·같은 모양(2026-09-17 지시).
    NewLocalRoom,
    /// 기기 머리줄은 우클릭 메뉴와 pane 이동의 대상이 된다.
    Section(String),
    /// 카드 머리의 × — 그 기기의 방을 닫는다(확인은 본기기 방과 같은 모달).
    CloseRoom { label: String, window: Option<u64>, room: String },
    /// 「창 밖 셸」 줄 접기·펴기. 라벨이 비면 이 기기.
    WebShells(String),
    /// 창 밖 셸 하나를 포커스된 칸의 탭으로 본다.
    OpenWebShell { label: String, id: String, cwd: String },
    /// 창 밖 셸 하나를 닫는다. 폰·웹 화면이 붙어 있으면 그쪽이 거절한다.
    CloseWebShell { label: String, id: String },
    /// 도는 명령이 없는 창 밖 셸만 한꺼번에 닫는다.
    CloseIdleWebShells(String),
}

fn hit(p: (f32, f32), r: Rect) -> bool {
    p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3
}

fn clipped(r: Rect, viewport: Rect) -> Option<Rect> {
    let left = r.0.max(viewport.0);
    let top = r.1.max(viewport.1);
    let right = (r.0 + r.2).min(viewport.0 + viewport.2);
    let bottom = (r.1 + r.3).min(viewport.1 + viewport.3);
    (right > left && bottom > top).then_some((left, top, right - left, bottom - top))
}

fn room_key(machine: &str, window: Option<u64>, room: &str) -> String {
    let identity = match window {
        Some(window) => format!("window:{window}"),
        None => format!("name:{room}"),
    };
    format!("{}:{machine}{identity}", machine.len())
}

/// 다른 기기 칸(바깥 칸과 그 탭) 숨김 열쇠. 원본이 싣는 surface_key 로 짓는다 — 칸 번호는 그 기기가 다시
/// 켜지면 남의 칸이 받는다. 열쇠를 안 싣는 옛 판만 번호로 물러선다.
fn cell_key(machine: &str, row: &state::MachinesColRow) -> String {
    match row.surface_key.as_deref() {
        Some(key) => format!("{}:{machine}surface:{key}", machine.len()),
        None => format!("{}:{machine}pane:{}", machine.len(), row.remote_id),
    }
}

/// 누른 칸(탭일 수 있다)이 앉은 칸의 숨김 열쇠 — `split_decks` 와 같이 묶어 그 칸 첫 줄의 열쇠를 쓴다.
fn deck_cell_key(machine: &state::MachinesColMachine, pane: &str) -> Option<String> {
    decks(&rows(machine)).into_iter().find(|deck| deck.iter().any(|r| r.remote_id == pane))
        .map(|deck| cell_key(&machine.label, deck[0]))
}

type Deck<'a> = Vec<&'a state::MachinesColRow>;

/// 방의 칸을 배치도·목록에 서는 것과 숨긴 꼬리 줄로 가른다.
fn split_decks<'a>(machine: &str, list: &[&'a state::MachinesColRow], cards: &room_cards::RoomCards) -> (Vec<Deck<'a>>, Vec<Deck<'a>>) {
    decks(list).into_iter().partition(|deck| !cards.cell_hidden(&cell_key(machine, deck[0])))
}

/// 펼친 방 카드의 본문과 숨긴 칸 꼬리 줄 높이 — 접고 펴는 높이는 `room_body` 가 이것으로 가라앉힌다. 칸이 다 숨으면 본문은 0.
fn card_body(width: f32, shown: usize, tucked: usize, listed: bool, id: &RoomId, cards: &room_cards::RoomCards) -> (f32, f32) {
    let metrics = crate::chrome::SidebarMetrics::new(width);
    let body = if shown == 0 { 0.0 } else { cards.height(id, metrics.body_h(shown, listed), listed) };
    (body, tucked as f32 * metrics.retained_h())
}

fn rows(machine: &state::MachinesColMachine) -> Vec<&state::MachinesColRow> {
    if !machine.online { return Vec::new(); }
    let mut rows: Vec<_> = machine.remote.iter().chain(machine.mirrored.iter()).collect();
    // 장마다 기기마다 몇 번씩 정렬한다 — 비교마다 칸 번호를 다시 풀지 않게 열쇠를 한 번만 만든다.
    rows.sort_by_cached_key(|&r| (r.room.as_str(), r.remote_id.trim_start_matches('%').parse::<u64>().unwrap_or(u64::MAX)));
    rows
}

/// 기기의 줄을 방으로 묶는다 — 정본은 원본 기기의 방 번호(`window`)다. 이름으로 묶으면
/// 옛 판 기기가 pane 마다 폴더 꼬리로 이름을 달아 한 방이 셋으로 갈라진다. 번호가 없는
/// 줄(옛 판·닫힘)만 이름으로 묶는다. 방 이름은 그 방 첫 줄의 것.
pub(crate) fn rooms(machine: &state::MachinesColMachine) -> Vec<(String, Vec<&state::MachinesColRow>)> {
    let mut out: Vec<(Option<u64>, String, Vec<&state::MachinesColRow>)> = Vec::new();
    for row in rows(machine) {
        let slot = out.iter_mut().find(|(w, room, _)| match (w, row.window) {
            (Some(a), Some(b)) => *a == b,
            (None, None) => *room == row.room,
            _ => false,
        });
        match slot {
            Some((_, _, list)) => list.push(row),
            None => out.push((row.window, row.room.clone(), vec![row])),
        }
    }
    out.sort_by_key(|(w, _, _)| w.unwrap_or(u64::MAX));
    out.into_iter().map(|(_, room, list)| (room, list)).collect()
}

/// 배치도 칸 하나에 앉는 줄들 — 바깥 pane 과 그 탭들. 첫 줄이 칸의 대표(좌표·얼굴).
fn decks<'a>(list: &[&'a state::MachinesColRow]) -> Vec<Vec<&'a state::MachinesColRow>> {
    let mut out: Vec<(&'a str, Vec<&'a state::MachinesColRow>)> = Vec::new();
    for &row in list {
        let key = row.tab_of.as_deref().unwrap_or(&row.remote_id);
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some((_, deck)) => {
                if row.tab_of.is_none() { deck.insert(0, row); } else { deck.push(row); }
            }
            None => out.push((key, vec![row])),
        }
    }
    out.into_iter().map(|(_, deck)| deck).collect()
}

/// 원본이 준 방 이름은 「이름 · 폴더」 한 줄이다 — 본기기 카드처럼 두 줄로 가른다.
fn room_title(room: &str) -> (&str, &str) {
    if room.is_empty() {
        return ("방 이름 없음", "");
    }
    room.split_once(" · ").unwrap_or((room, ""))
}

fn content_height(
    machine: &state::MachinesColMachine,
    collapsed: &std::collections::HashSet<String>,
    listed: &RoomViews,
    width: f32,
    cards: &room_cards::RoomCards,
    glide: &crate::motion::Glide,
) -> f32 {
    let groups = rooms(machine);
    let mut height = 0.0;
    for (room, list) in &groups {
        let key = room_key(&machine.label, list[0].window, room);
        let id = RoomId::Remote(key.clone());
        if cards.hidden(&id) { continue; }
        let (shown, tucked) = split_decks(&machine.label, list, cards);
        height += SIDEBAR_TAB_H + room_body(glide, cards, &key, collapsed.contains(&key), (shown.len(), tucked.len()), listed.listed(&key), width);
        height += SIDEBAR_TAB_GAP;
    }
    if groups.is_empty() { height = PANE_H; }
    if machine.closed > 0 { height += PANE_H; }
    height + cards.hidden_height(&machine.label, room_cards::remote_hidden(machine, cards).len()) + 8.0
}

/// 다른 기기 방 몸통(배치도·목록과 숨긴 칸 꼬리 줄)의 지금 높이 — 접고 펴거나 칸 수가 바뀌면 새 높이로 가라앉는다.
/// 기기 절 높이와 그리기가 같은 값을 본다. `decks` 는 (서는 칸, 숨긴 칸).
fn room_body(glide: &crate::motion::Glide, cards: &room_cards::RoomCards, key: &str, collapsed: bool, decks: (usize, usize),
    listed: bool, width: f32) -> f32 {
    let id = RoomId::Remote(key.to_string());
    let (map, tail) = card_body(width, decks.0, decks.1, listed, &id, cards);
    glide.scalar(&format!("nav:{key}"), if collapsed { 0.0 } else { map + tail }).round()
}

/// 배치도 칸 — 원본 기기가 준 칸(0..1)을 상자에 얹는다. 옛 판 기기라 칸이 없으면
/// 가로로 고르게 나눈다. 1px 씩 깎아 칸 사이 틈을 낸다(본기기 배치도와 같은 규칙).
fn cell_rects(list: &[&state::MachinesColRow], ma: Rect) -> Vec<Rect> {
    let n = list.len().max(1) as f32;
    let placed = list.iter().all(|r| r.rect.is_some());
    list.iter().enumerate().map(|(k, row)| {
        let [x, y, w, h] = match row.rect {
            Some(r) if placed => r,
            _ => [k as f32 / n, 0.0, 1.0 / n, 1.0],
        };
        (ma.0 + x * ma.2, ma.1 + y * ma.3, (w * ma.2 - 1.0).max(2.0), (h * ma.3 - 1.0).max(2.0))
    }).collect()
}

/// 기기 표시를 옮겨도 방 단축키는 같은 방을 가리켜야 한다.
pub(crate) fn section_labels(info: &state::InfoState) -> Vec<String> {
    info.machines_col.machines.iter().map(|m| m.label.clone()).collect()
}

/// 「창 밖 셸」 줄 높이 — 요약 한 줄, 펴면 셸마다 목록 줄.
fn web_block_h(shells: &[state::WebShell], open: bool, width: f32) -> f32 {
    if shells.is_empty() { return 0.0; }
    PANE_H + if open { shells.len() as f32 * crate::chrome::SidebarMetrics::new(width).retained_h() + SIDEBAR_ROW_PAD } else { 0.0 }
}

/// 목록 줄 이름 — 폴더 꼬리가 있으면 그것, 없으면 셸 id 앞 여덟 글자로 가른다. 「창 밖 셸」
/// 머리 아래라 「셸」은 다시 안 붙인다(기본 폭 200 에서 이름이 잘렸다).
fn web_shell_name(shell: &state::WebShell) -> String {
    let tail = shell.cwd.trim_end_matches('/').rsplit('/').next().filter(|t| !t.is_empty());
    match tail {
        Some(tail) => tail.to_string(),
        None => shell.id.trim_start_matches("web-").chars().take(8).collect(),
    }
}

/// 창 없는 웹 셸 묶음을 `y` 에서부터 그리고 쓴 높이를 돌려준다. 방 카드와 같은 들여쓰기.
#[allow(clippy::too_many_arguments)]
fn draw_web_shells(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(Action, Rect)>,
    label: &str,
    shells: &[state::WebShell],
    open: bool,
    cursor: (f32, f32),
    width: f32,
    y: f32,
    view: Rect,
) -> f32 {
    if shells.is_empty() { return 0.0; }
    let x = SIDEBAR_TAB_INSET;
    let w = (width - 2.0 * SIDEBAR_TAB_INSET).max(0.0);
    let idle = shells.iter().filter(|s| s.job.is_none()).count();
    let busy = shells.len() - idle;
    let row = (x, y, w, PANE_H);
    let button_label = "빈 셸 닫기";
    let compact = width < SIDEBAR_DENSE_FULL;
    let bw = if compact { 26.0 } else { g.measure_chrome_text(button_label, 10.5, false) + 16.0 };
    let button = (x + w - bw - 4.0, y + ((PANE_H - 22.0) / 2.0).round(), bw, 22.0);
    let row_hover = clipped(row, view).is_some_and(|r| hit(cursor, r));
    if row_hover { panel_rect(g, row.0, row.1, row.2, row.3, theme::radius_md(), theme::surface_hover()); }
    g.hover_pointer |= row_hover;
    g.queue_icon(if open { "chevron-down" } else { "chevron-right" }, x + 6.0, y + 9.0, 12.0, theme::text_mute());
    let text_right = if idle > 0 { button.0 - 6.0 } else { x + w - 8.0 };
    text(g, &format!("창 밖 셸 {}", shells.len()), x + 24.0, y + 6.0, text_right - x - 24.0, 11.5, theme::text_dim(), false);
    let sub = if busy == 0 { "모두 비어 있음".to_string() } else if idle == 0 { "모두 도는 중".to_string() } else { format!("도는 것 {busy}") };
    text(g, &sub, x + 24.0, y + 23.0, text_right - x - 24.0, 9.5, theme::text_mute(), false);
    if idle > 0 {
        let hover = hit(cursor, button);
        outline_rect(g, button.0, button.1, button.2, button.3, theme::radius_sm(),
            if hover { theme::text_dim() } else { theme::border() }, 1.0,
            if row_hover { theme::surface_hover() } else { theme::panel_bg() });
        if compact {
            g.queue_icon("x", button.0 + 6.0, button.1 + 4.0, 14.0, theme::text_dim());
        } else {
            g.draw_text(button.0 + 8.0, button.1 + 5.0, button_label, gpu::DrawOpts {
                font_size: 10.5, color: if hover { theme::text() } else { theme::text_dim() }, bold: false, italic: false });
        }
        if let Some(r) = clipped(button, view) {
            if compact {
                g.icon_tip(r, crate::icon_tooltip::Tip::name("빈 셸 닫기"));
            }
            hits.push((Action::CloseIdleWebShells(label.to_string()), r));
        }
    }
    if let Some(r) = clipped(row, view) { hits.push((Action::WebShells(label.to_string()), r)); }
    if !open { return PANE_H; }
    let row_h = crate::chrome::SidebarMetrics::new(width).retained_h();
    for (k, shell) in shells.iter().enumerate() {
        let line = (x + 8.0, y + PANE_H + SIDEBAR_ROW_PAD / 2.0 + k as f32 * row_h, w - 16.0, row_h);
        let close = (line.0 + line.2 - 18.0, line.1 + (row_h - 16.0) / 2.0, 16.0, 16.0);
        let x_hover = hit(cursor, close);
        let line_hover = !x_hover && clipped(line, view).is_some_and(|r| hit(cursor, r));
        if line_hover { hover_rect(g, line.0, line.1, line.2, line.3, theme::radius_sm()); }
        g.hover_pointer |= line_hover;
        if x_hover { hover_rect(g, close.0, close.1, close.2, close.3, theme::radius_sm()); }
        g.queue_icon("x", close.0 + 2.0, close.1 + 2.0, 12.0, if x_hover { theme::text() } else { theme::text_mute() });
        let (state_text, state_color) = match &shell.job {
            Some(job) => (job.clone(), theme::text()),
            None => ("비어 있음".to_string(), theme::text_mute()),
        };
        let full = g.measure_chrome_text(&state_text, 10.5, false);
        let sw = full.min(line.2 * 0.45);
        if full <= sw {
            g.draw_text(close.0 - 6.0 - sw, line.1 + 4.0, &state_text,
                gpu::DrawOpts { font_size: 10.5, color: state_color, bold: false, italic: false });
        } else {
            text(g, &state_text, close.0 - 6.0 - sw, line.1 + 4.0, sw, 10.5, state_color, false);
        }
        text(g, &web_shell_name(shell), line.0 + 16.0, line.1 + 4.0, (close.0 - 12.0 - sw - line.0 - 16.0).max(0.0),
            11.0, theme::text_dim(), false);
        if Density::sidebar(width).is_wide() {
            text(g, &shell.cwd, line.0 + 16.0, line.1 + 22.0, close.0 - line.0 - 22.0, 10.5, theme::text_mute(), false);
        }
        if let Some(r) = clipped(close, view) {
            g.icon_tip(r, crate::icon_tooltip::Tip::name("창 밖 셸 닫기"));
            hits.push((Action::CloseWebShell { label: label.to_string(), id: shell.id.clone() }, r));
        }
        if let Some(r) = clipped(line, view) {
            hits.push((Action::OpenWebShell { label: label.to_string(), id: shell.id.clone(), cwd: shell.cwd.clone() }, r));
        }
    }
    web_block_h(shells, true, width)
}

fn text(g: &mut gpu::GpuRenderer, value: &str, x: f32, y: f32, width: f32, size: f32, color: [u8; 4], bold: bool) {
    crate::sidebar_map::with_fitted(g, value, width.max(0.0), size, bold, 0, |g, fit| {
        let line = fit.first().map_or("", |(line, _)| line.as_str());
        g.draw_text(x, y, line, gpu::DrawOpts { font_size: size, color, bold, italic: false });
    });
}

fn status(machine: &state::MachinesColMachine) -> String {
    if machine.online {
        let mut line = String::from("연결됨");
        if !machine.link.verdict.is_empty() { line.push_str(&format!(" · {}", machine.link.verdict)); }
        if machine.outdated { line.push_str(" · 업데이트 필요"); }
        line
    } else {
        crate::machinescol::offline_status(&machine.link, machine.ago_secs)
    }
}

/// 배치도 칸 하나 — 본기기 배치도 칸(render.rs)과 **같은 문법·같은 치수**: 테두리 2px 둥근
/// 사각, 기다림이면 칸째 숨쉬기, 얼굴·걷기, 바닥 working 바, 탭은 점 줄. 눌리는 사각은
/// 잘린 칸이다 — 보이지 않는 부분이 눌리면 안 된다.
fn draw_cell(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(Action, Rect)>,
    machine: &state::MachinesColMachine,
    room: &str,
    deck: &[&state::MachinesColRow],
    cur: bool,
    cell: Rect,
    cursor: (f32, f32),
    view: Rect,
    drag: Option<&str>,
    done: Option<bool>,
) {
    let row = deck[0];
    let (mx, my, mw, mh) = cell;
    let Some(visible) = clipped(cell, view) else { return };
    collect_indicator(g, machine, deck, visible);
    let hover = hit(cursor, visible);
    // 끌고 있는 칸은 옅게, 놓일 칸은 테두리로 — 본기기 pane 끌기와 같은 신호.
    let dragging = drag.is_some_and(|d| d == row.remote_id.as_str());
    let drop_here = drag.is_some_and(|d| d != row.remote_id.as_str()) && hover;
    g.hover_pointer |= hover && !row.closed;
    let busy = deck_busy(deck);
    let waiting = machine.online && deck.iter().any(|r| r.needs_you());
    // 본기기 배치도 칸과 같은 갈래 — 기다림이 이기고, 못 본 끝남은 느린 숨이다. 방을 보러 와 멈췄으면 서 있는다.
    let quiet = !waiting && done == Some(true);
    let signal = if waiting {
        Some((theme::attention(), 0.9))
    } else {
        done.map(|_| (theme::accent(), 1.6))
    };
    round_rect(g, mx, my, mw, mh, 2.0, if drop_here {
        theme::accent()
    } else if let Some((c, _)) = signal {
        c
    } else if cur {
        theme::accent()
    } else if hover {
        theme::surface_hover()
    } else {
        theme::with_alpha(theme::border(), 0x66)
    });
    if mw > 5.0 && mh > 5.0 {
        round_rect(g, mx + 1.5, my + 1.5, mw - 3.0, mh - 3.0, 1.5,
            theme::panel_bg());
    }
    if let Some((col, period)) = signal {
        if mw > 5.0 && mh > 5.0 {
            let mut c = col;
            c[3] = if quiet { 90 } else { (30.0 + 120.0 * crate::sprites::blinking(period)) as u8 };
            round_rect(g, mx + 1.5, my + 1.5, mw - 3.0, mh - 3.0, 1.5, c);
        }
    }
    let metrics = crate::chrome::SidebarMetrics::new(view.2);
    let (fx, fy, face) = metrics.face_box(cell);
    if metrics.map_label(mw, mh) {
        crate::sidebar_map::paint_title(g, cell, &crate::sidebar_pulse::row_title(&row.title, "터미널"));
    }
    let phase = crate::sprites::anim_phase_secs();
    let who = deck.iter().find(|r| !r.name.is_empty()).map_or("", |r| r.name.as_str());
    let walked = busy && crate::sprites::draw_student_walk(g, who, fx, fy, face, phase);
    if !walked && !crate::sprites::draw_student_face_anim(g, who, fx, fy, face, phase) {
        let size = face.min(16.0);
        let icon = crate::pane_program::program_icon(row.program);
        g.queue_icon(icon, fx + (face - size) / 2.0, fy + (face - size) / 2.0, size, theme::text_dim());
    }
    let has_bar = crate::render::minimap_has_bar(mw, mh);
    if signal.is_none() && !g.custom_indicators {
        crate::render::activity_mark(g, (mx, my, mw, mh), 2.0, busy, false, cur, if cur { 1.5 } else { 0.0 });
    }
    // 탭은 바닥의 점 줄 — 첫 점(바깥 자리)이 넓고, 나머지는 흐리게. 본기기와 같은 그림.
    if deck.len() > 1 && mw > 16.0 && mh > 16.0 {
        let (dot, gap) = (2.5, 1.5);
        let dy = if has_bar {
            my + mh - crate::render::MINI_BAR_H - crate::render::MINI_BAR_PAD - dot - 2.0
        } else {
            my + mh - dot - 2.0
        };
        let mut dx = mx + 3.0;
        for (k, _) in deck.iter().take(6).enumerate() {
            let w = if k == 0 { dot * 1.8 } else { dot };
            let col = if k == 0 { theme::text_dim() } else { theme::with_alpha(theme::text_mute(), 0x70) };
            round_rect(g, dx, dy, w, dot, dot / 2.0, col);
            dx += w + gap;
        }
    }
    if dragging && mw > 5.0 && mh > 5.0 {
        round_rect(g, mx + 1.5, my + 1.5, mw - 3.0, mh - 3.0, 1.5, theme::with_alpha(theme::bg(), 0x88));
    }
    if !row.closed {
        hits.push((Action::Open {
            label: machine.label.clone(), window: row.window, room: room.to_string(),
            focus: Some(deck.iter().find(|r| !r.name.is_empty()).unwrap_or(&row).remote_id.clone()),
        }, visible));
    }
}

/// 다른 기기 학생 한 줄의 글 — 이 기기 줄(`App::row_student`)과 같은 규칙: 얼굴 열쇠와 세션 이름.
fn remote_student(machine: &state::MachinesColMachine, deck: &[&state::MachinesColRow], done: &DoneMarks) -> crate::sidebar_pulse::RowStudent {
    let head = deck.iter().find(|r| !r.name.is_empty()).copied().unwrap_or(deck[0]);
    let waiting = machine.online && deck.iter().any(|r| r.needs_you());
    let unread = machine.online && deck_done(done, &machine.label, deck).is_some();
    crate::sidebar_pulse::RowStudent {
        who: head.name.clone(),
        title: crate::sidebar_pulse::row_title(&head.title, "터미널"),
        turn: crate::sidebar_pulse::row_turn(waiting, unread, deck_busy(deck)),
        agent: String::new(),
        pane: format!("{}{}", machine.label, head.remote_id),
    }
}

/// 칸(바깥 pane 과 그 탭들) 중 하나라도 도는가 — 배치도 칸과 목록 줄이 같은 답을 쓴다.
fn deck_busy(deck: &[&state::MachinesColRow]) -> bool {
    deck.iter().any(|r| matches!(r.status.as_str(), "working" | "compacting"))
}

#[allow(clippy::too_many_arguments)]
fn draw_list_row(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(Action, Rect)>,
    machine: &state::MachinesColMachine,
    room: &str,
    deck: &[&state::MachinesColRow],
    student: &crate::sidebar_pulse::RowStudent,
    cur: bool,
    row: Rect,
    cursor: (f32, f32),
    view: Rect,
    done: Option<bool>,
    detail: Option<&str>,
) {
    let head = deck.iter().find(|r| !r.name.is_empty()).copied().unwrap_or(deck[0]);
    let Some(visible) = clipped(row, view) else { return };
    collect_indicator(g, machine, deck, visible);
    let hover = hit(cursor, visible);
    g.hover_pointer |= hover && !head.closed;
    crate::sidebar_pulse::paint_row(g, row, &crate::sidebar_pulse::RowPaint {
        custom_indicators: g.custom_indicators,
        student,
        detail,
        icon: crate::pane_program::program_icon(deck[0].program),
        cur,
        hover,
        // 다른 기기 배치도 칸(`draw_cell`)과 같은 값 — 도는 중이면 쓸림 띠, compact %·시간은 저쪽이 안 넘긴다.
        busy: deck_busy(deck),
        waiting: machine.online && deck.iter().any(|r| r.needs_you()),
        unread: done.is_some(),
        quiet: done == Some(true),
        compact_pct: None,
        bg_active: false,
        busy_secs: None,
        muted: head.closed,
        trouble: deck.iter().find_map(|r| r.error.as_deref()).filter(|_| machine.online),
    });
    if !head.closed {
        hits.push((Action::Open {
            label: machine.label.clone(), window: head.window, room: room.to_string(),
            focus: Some(head.remote_id.clone()),
        }, visible));
    }
}

/// 좁은 사이드바의 숨긴 칸 꼬리 줄 — 이 기기 숨긴 칸 줄과 같은 한 줄(얼굴·「직접 숨김 · 이름」·빼기 표시).
/// 누르면 그 칸을 보러 가고(보기는 숨김과 상관없다), 우클릭은 「다시 보이기」 메뉴다.
#[allow(clippy::too_many_arguments)]
fn draw_tucked_row(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(Action, Rect)>,
    machine: &state::MachinesColMachine,
    room: &str,
    deck: &[&state::MachinesColRow],
    row: Rect,
    cursor: (f32, f32),
    view: Rect,
) {
    let head = deck.iter().find(|r| !r.name.is_empty()).copied().unwrap_or(deck[0]);
    let Some(visible) = clipped(row, view) else { return };
    let (rx, ry, rw, rh) = row;
    if hit(cursor, visible) {
        round_rect(g, rx, ry, rw, rh, theme::radius_sm(), theme::surface_hover());
        g.hover_pointer |= !head.closed;
    }
    let face = (rh - 6.0).max(0.0);
    let phase = crate::sprites::anim_phase_secs();
    if !crate::sprites::draw_student_face_anim(g, &head.name, rx + 7.0, ry + 3.0, face, phase) {
        let isz = face.min(12.0);
        g.queue_icon(crate::pane_program::program_icon(deck[0].program), rx + 7.0 + (face - isz) / 2.0, ry + (rh - isz) / 2.0, isz, theme::text_dim());
    }
    let name_x = rx + 7.0 + face + 6.0;
    let label = format!("직접 숨김 · {}", crate::sidebar_pulse::row_title(&head.title, "터미널"));
    text(g, &label, name_x, ry + (rh - 11.0) / 2.0, (rx + rw - 14.0 - name_x).max(0.0), 11.0, theme::text_mute(), false);
    g.queue_icon("minus", rx + rw - 7.5, ry + rh / 2.0 - 4.5, 9.0, theme::text_mute());
    if !head.closed {
        hits.push((Action::Open {
            label: machine.label.clone(), window: head.window, room: room.to_string(),
            focus: Some(head.remote_id.clone()),
        }, visible));
    }
}

/// 방 카드 우클릭 메뉴 — 본기기 방 메뉴와 같은 골격·치수·자리 규칙(사이드바 안에 가둔다).
/// 렌더가 칼럼의 맨 끝에 부른다 — 카드 위에 떠야 한다.
/// 방·칸 메뉴의 항목. 그리는 메뉴와 맥 NSMenu 가 같이 쓴다.
fn room_menu_items<'a>(nav: &NavigationState, menu: &RoomMenu, pulse_label: &'a str) -> Vec<(RoomMenuAction, &'a str)> {
    let listed = nav.list_rooms.listed(&menu.key);
    // 칸에서 열었으면 칸 메뉴 — 본기기 pane 메뉴와 같은 자리에 같은 골격으로 뜬다.
    let hidden = menu.cell.as_deref().is_some_and(|key| nav.room_cards.cell_hidden(key));
    if hidden {
        vec![(RoomMenuAction::ShowPane, "다시 보이기")]
    } else if menu.pane.is_some() {
        // 본기기 칸 메뉴와 **같은 항목**이어야 한다 — 자리가 같은데 줄이 다르면 누른
        // 사람이 기계마다 다른 것을 외우게 된다(2026-09-21 지시 「세우기 없애고 닫기랑
        // 숨기기만」). 세우기는 방 카드 쪽 「+」 로 남는다.
        vec![(RoomMenuAction::ClosePane, "칸 닫기"), (RoomMenuAction::HidePane, "칸 숨기기")]
    } else {
        vec![
            if listed { (RoomMenuAction::MapBody, "배치도로 보기") } else { (RoomMenuAction::ListBody, "목록으로 보기") },
            (RoomMenuAction::Rename, "이름 바꾸기"),
            (RoomMenuAction::ResetSize, "미니맵 크기 초기화"),
            (RoomMenuAction::Hide, "방 숨기기"),
            (RoomMenuAction::Close, "방 닫기"),
            (RoomMenuAction::TogglePulse, pulse_label),
        ]
    }
}

pub(crate) fn draw_menu(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, cursor: (f32, f32), width: f32, bottom: f32, pulse_label: &str) {
    let nav = &mut info.navigation;
    nav.room_menu_rects.clear();
    let Some(menu) = nav.room_menu.as_ref() else { return };
    let items = room_menu_items(nav, menu, pulse_label);
    const MIH: f32 = 28.0;
    let widest = items.iter().map(|(_, l)| g.measure_chrome_text(l, 13.0, false)).fold(0.0f32, f32::max);
    let mw = (widest + 32.0).min((width - 8.0).max(80.0));
    let mh = 12.0 + items.len() as f32 * MIH;
    let mx = menu.x.min((width - mw - 4.0).max(4.0)).max(4.0);
    let my = menu.y.min((bottom - mh - 6.0).max(title_h())).max(title_h());
    panel_rect_outlined(g, mx, my, mw, mh, theme::radius_md(), theme::surface());
    for (i, (action, label)) in items.iter().enumerate() {
        let r = (mx + 4.0, my + 6.0 + i as f32 * MIH, mw - 8.0, MIH);
        let hov = hit(cursor, r);
        g.hover_pointer |= hov;
        if hov { hover_rect(g, r.0, r.1, r.2, r.3, theme::radius_sm()); }
        text(g, label, r.0 + 12.0, r.1 + (MIH - 13.0) / 2.0, r.2 - 24.0, 13.0, theme::text(), false);
        nav.room_menu_rects.push((*action, r));
    }
}

/// 한 기기의 방을 본기기와 같은 **카드 + 배치도**로 `view` 안에 그린다. 위 목록과
/// 기기가 달라도 카드의 상태와 조작은 같은 문법을 따른다.
struct RowsCtx<'a> {
    numbers: &'a [(String, Option<u64>, String, usize)],
    collapsed: &'a std::collections::HashSet<String>,
    listed: &'a RoomViews,
    /// 지금 끌고 있는 칸의 원격 pane id.
    drag: Option<&'a str>,
    viewing: Option<&'a (String, Vec<String>)>,
    viewing_cur: Option<&'a str>,
    rename: Option<&'a (String, crate::lineedit::SingleLine)>,
    web_open: &'a std::collections::HashSet<String>,
    done: &'a DoneMarks,
    glide: &'a crate::motion::Glide,
}

fn draw_rows(
    g: &mut gpu::GpuRenderer,
    hits: &mut Vec<(Action, Rect)>,
    cards: &mut room_cards::RoomCards,
    ctx: &RowsCtx,
    machine: &state::MachinesColMachine,
    cursor: (f32, f32),
    width: f32,
    view: Rect,
    scroll: f32,
) {
    g.push_clip(view.0, view.1, view.2, view.3);
    let tab_x = SIDEBAR_TAB_INSET;
    let tab_w = (width - 2.0 * SIDEBAR_TAB_INSET).max(0.0);
    let mut y = view.1 - scroll;
    let all_groups = rooms(machine);
    let empty = all_groups.is_empty();
    let hidden = room_cards::remote_hidden(machine, cards);
    let groups: Vec<_> = all_groups.into_iter().filter(|(room, list)|
        !cards.hidden(&RoomId::Remote(room_key(&machine.label, list[0].window, room)))).collect();
    if empty && machine.online {
        text(g, "열린 pane 없음", 16.0, y + 12.0, width - 32.0, 11.0, theme::text_dim(), false);
        y += PANE_H;
    } else if empty {
        // 끊긴 기기는 지우지 않고 이유를 둔다 — 머리 줄은 잘리니 여기서 이유를 온전히, 그 아래
        // 마지막으로 닿은 때. 방은 다시 붙으면 폴링이 저절로 되돌린다.
        let reason = if !machine.link.verdict_note.is_empty() { machine.link.verdict_note.as_str() }
            else if machine.link.reason.is_empty() { "이유 확인 중" } else { machine.link.reason.as_str() };
        text(g, reason, 16.0, y + 8.0, width - 32.0, 11.0, theme::text_dim(), false);
        text(g, &crate::machinescol::offline_note(&machine.link), 16.0, y + 25.0, width - 32.0, 10.0,
            theme::text_mute(), false);
        y += PANE_H;
    }
    let active_room = groups.iter().position(|(_, list)| ctx.viewing.is_some_and(|(label, ids)| {
        *label == machine.label && list.iter().any(|r| ids.contains(&r.remote_id))
    }));
    for (index, (room, list)) in groups.iter().enumerate() {
        let key = room_key(&machine.label, list[0].window, room);
        let collapsed = ctx.collapsed.contains(&key);
        let listed = ctx.listed.listed(&key);
        let (stacks, tucked) = split_decks(&machine.label, list, cards);
        let id = RoomId::Remote(key.clone());
        let body_h = room_body(ctx.glide, cards, &key, collapsed, (stacks.len(), tucked.len()), listed, width);
        let (map_h, tail_h) = card_body(width, stacks.len(), tucked.len(), listed, &id, cards);
        let h = SIDEBAR_TAB_H + body_h;
        let head = (tab_x, y, tab_w, SIDEBAR_TAB_H);
        let active = active_room == Some(index);
        if let Some(head_visible) = clipped(head, view) {
            let hover = hit(cursor, head_visible);
            g.hover_pointer |= hover;
            if active {
                panel_rect(g, tab_x, y, tab_w, h, theme::radius_md(), theme::surface_active());
            } else if hover {
                panel_rect(g, tab_x, y, tab_w, h, theme::radius_md(), theme::surface_hover());
            }
            // 본기기 카드와 같은 문법: 카드 사이 흐린 구분선(활성 카드 앞뒤엔 없음).
            if !active && index + 1 < groups.len() && active_room != Some(index + 1) {
                let ly = (y + h + SIDEBAR_TAB_GAP / 2.0).round();
                g.rect(tab_x + 10.0, ly, tab_w - 20.0, 1.0, theme::with_alpha(theme::border(), 0x60));
            }
            // 접힌 방의 기다림·못 본 끝남은 머리의 점이 말한다 — 펴진 방은 칸이 말하므로 조용히.
            let waits = machine.online && list.iter().any(|r| r.needs_you());
            let done = machine.online.then(|| deck_done(ctx.done, &machine.label, list)).flatten();
            if collapsed && machine.online {
                let kind = room_activity(list.iter().filter(|r| !r.closed)
                    .map(|r| (matches!(r.status.as_str(), "working" | "compacting"), r.background)));
                if let Some(kind) = kind { crate::render::collapsed_room_glow(g, (tab_x, y, tab_w, h), theme::radius_md(), kind); }
            }
            if collapsed && waits {
                crate::sprites::blink_dot(g, tab_x + 12.0, y + 13.0, 9.0, theme::attention(), 0.9);
            } else if collapsed && done == Some(true) {
                circle_rect(g, tab_x + 12.0, y + 13.0, 9.0, theme::accent());
            } else if collapsed && done.is_some() {
                crate::sprites::blink_dot(g, tab_x + 12.0, y + 13.0, 9.0, theme::accent(), 1.6);
            }
            // 펼침 배지 — 본기기 `window_expand_rect` 와 같은 pill(칸 수 포함).
            let badge_w = if stacks.len() >= 10 { 44.0 } else { 37.0 };
            let badge = (tab_x + tab_w - 8.0 - badge_w, y + 26.0, badge_w, 20.0);
            let (name, folder) = room_title(room);
            let summary = remote_collapsed_summary(machine.online, list, ctx.done, &machine.label);
            let folder = if collapsed { summary.as_str() } else { folder };
            let compact = tab_w < 180.0;
            let text_x = tab_x + if compact { 8.0 } else { 26.0 };
            let tab_right = tab_x + tab_w;
            // 이름 줄 오른쪽엔 ×(본기기 카드와 같은 자리: 이름 줄 가운데, 오른쪽 끝 3px).
            let cs = 14.0;
            let close = (tab_x + tab_w - cs - 3.0, y + 11.0, cs, cs);
            let number = ctx.numbers.iter().find(|(label, window, fallback, _)| {
                label == &machine.label && match (*window, list[0].window) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => fallback == room,
                    _ => false,
                }
            }).map(|(_, _, _, n)| *n);
            let kbd = number.filter(|n| *n < 9).map(|n| format!("⌘{}", n + 1));
            let kbd_w = kbd.as_ref().map_or(0.0, |k| g.measure_chrome_text(k, 11.0, false) + 6.0);
            let mut name_budget = if compact { tab_right - 8.0 - text_x } else { close.0 - 6.0 - kbd_w - text_x }.max(0.0);
            if Density::sidebar(width).is_wide() && !collapsed {
                let summary_w = g.measure_chrome_text(&summary, 10.5, false);
                if name_budget - summary_w - 12.0 >= 100.0 {
                    let summary_x = text_x + name_budget - summary_w - 6.0;
                    name_budget -= summary_w + 18.0;
                    text(g, &summary, summary_x, y + 13.0, summary_w, 10.5, theme::text_dim(), false);
                }
            }
            if let Some(kbd) = kbd {
                let (kx, ky, kw) = if compact { (text_x, y + 31.0, (badge.0 - 4.0 - text_x).max(0.0)) }
                    else { (close.0 - 6.0 - kbd_w, y + 13.0, kbd_w) };
                text(g, &kbd, kx, ky, kw, 11.0, theme::text_mute(), false);
            }
            let folder_budget = (tab_right - 8.0 - (badge_w + 14.0) - text_x).max(0.0);
            let name_y = if folder.is_empty() && !compact { y + ((SIDEBAR_TAB_H - 17.0) / 2.0).round() } else { y + 11.0 };
            if let Some((_, field)) = ctx.rename.filter(|(k, _)| *k == key) {
                field.paint(g, (text_x - 4.0, name_y - 4.0, name_budget + 4.0, 23.5), 13.5, active, Some(view));
            } else {
                text(g, name, text_x, name_y, name_budget, 13.5,
                    if active { theme::text() } else { theme::text_dim() }, active);
            }
            if !compact {
                let x_hover = hit(cursor, close);
                if x_hover { hover_rect(g, close.0, close.1, close.2, close.3, theme::radius_sm()); }
                g.queue_icon("x", close.0 + (cs - 12.0) / 2.0, close.1 + (cs - 12.0) / 2.0, 12.0,
                    if x_hover { theme::text() } else { theme::text_mute() });
            }
            if !folder.is_empty() && !compact {
                text(g, folder, text_x, y + 30.0, folder_budget, 11.0, theme::text_dim(), false);
            }
            let badge_hover = hit(cursor, badge);
            if badge_hover { hover_rect(g, badge.0, badge.1, badge.2, badge.3, theme::radius_sm()); }
            let fg = if badge_hover { theme::text() } else { theme::lerp(theme::text_dim(), theme::text(), 0.55) };
            g.queue_icon(if collapsed { "chevron-right" } else { "chevron-down" }, badge.0 + 5.0, badge.1 + 3.0, 14.0, fg);
            g.draw_text(badge.0 + 21.0, badge.1 + 5.0, &stacks.len().to_string(),
                gpu::DrawOpts { font_size: 11.0, color: fg, bold: false, italic: false });
            // 배지는 접고 펴고, 머리 나머지는 본기기 방 탭처럼 그 방으로 간다. 배지가
            // 앞이어야 한다 — 맞춤은 앞선 것이 이긴다.
            if let Some(c) = (!compact).then(|| clipped(close, view)).flatten() {
                g.icon_tip(c, crate::icon_tooltip::Tip::name("방 닫기"));
                hits.push((Action::CloseRoom { label: machine.label.clone(), window: list[0].window, room: room.clone() }, c));
            }
            if let Some(b) = clipped(badge, view) {
                g.icon_tip(b, crate::icon_tooltip::Tip::name(if collapsed { "방 펼치기" } else { "방 접기" }));
                hits.push((Action::Room(key.clone()), b));
            }
            hits.push((Action::Open {
                label: machine.label.clone(), window: list[0].window, room: room.clone(), focus: None,
            }, head_visible));
        }
        // 몸통은 카드 경계로 잘라 그린다 — 접고 펴는 동안 경계가 덮고 드러내며, 펴진 정도만큼 흐리다.
        let body_view = clipped((tab_x, y, tab_w, h), view).filter(|_| body_h > 0.0);
        if let Some(card) = body_view {
            let open = ctx.glide.scalar(&format!("nav-open:{key}"), if collapsed { 0.0 } else { 1.0 });
            g.push_clip(card.0, card.1, card.2, card.3);
            let body_mark = g.chrome_mark();
            // 접는 중인 몸통은 그림만 남고 누를 수 없다.
            let mut gone = Vec::new();
            let hits: &mut Vec<(Action, Rect)> = if collapsed { &mut gone } else { hits };
            if listed {
                // 목록 보기 — 배치도 자리에 학생 줄(본기기 목록 줄과 같은 기하·같은 순서).
                let mut rows: Vec<(crate::sidebar_pulse::RowStudent, &Vec<&state::MachinesColRow>)> =
                    stacks.iter().map(|deck| (remote_student(machine, deck, ctx.done), deck)).collect();
                rows.sort_by_key(|(student, _)| student.turn);
                let row_h = crate::chrome::SidebarMetrics::new(width).row_h();
                for (k, (student, deck)) in rows.iter().enumerate() {
                    let key = format!("nrow:{}:{}", machine.label, deck[0].remote_id);
                    let at = ctx.glide.scalar(&key, crate::sidebar_pulse::LIST_TOP_GAP + k as f32 * row_h);
                    let row = (tab_x + 8.0, y + SIDEBAR_TAB_H + at, tab_w - 16.0, row_h);
                    let cur = active && ctx.viewing_cur.is_some_and(|c| deck.iter().any(|r| r.remote_id == c));
                    let done = machine.online.then(|| deck_done(ctx.done, &machine.label, deck)).flatten();
                    let mark = g.chrome_mark();
                    draw_list_row(g, hits, machine, room, deck, student, cur, row, cursor, card, done, None);
                    g.fade_since(mark, ctx.glide.appear(&key));
                }
            } else if map_h > 0.0 {
                let ma = (tab_x + 10.0, y + SIDEBAR_TAB_H + 3.0, tab_w - 20.0, map_h - 8.0);
                let heads: Vec<&state::MachinesColRow> = stacks.iter().map(|d| d[0]).collect();
                for (deck, cell) in stacks.iter().zip(cell_rects(&heads, ma)) {
                    // 칸은 배치도 안 자리를 기억한다 — 원본에서 나누고 닫으면 남은 칸이 새 몫으로 늘고 준다.
                    let key = format!("ncell:{}:{}", machine.label, deck[0].remote_id);
                    let [cx, cy, cw, ch] = ctx.glide.at(&key, [cell.0 - ma.0, cell.1 - ma.1, cell.2, cell.3]);
                    let cell = (ma.0 + cx, ma.1 + cy, cw, ch);
                    let cur = active && ctx.viewing_cur.is_some_and(|c| deck.iter().any(|r| r.remote_id == c));
                    let done = machine.online.then(|| deck_done(ctx.done, &machine.label, deck)).flatten();
                    let mark = g.chrome_mark();
                    draw_cell(g, hits, machine, room, deck, cur, cell, cursor, card, ctx.drag, done);
                    g.fade_since(mark, ctx.glide.appear(&key));
                }
            }
            // 숨긴 칸 — 이 기기 방의 숨긴 칸처럼 본문 아래 꼬리 줄로 남긴다. 어디에도 안 보이면 되살릴 길이 없다.
            let retained_h = tail_h / tucked.len().max(1) as f32;
            for (k, deck) in tucked.iter().enumerate() {
                let row = (tab_x + 8.0, y + SIDEBAR_TAB_H + map_h + k as f32 * retained_h, tab_w - 16.0, retained_h);
                if Density::sidebar(width).is_wide() {
                    let student = remote_student(machine, deck, ctx.done);
                    let done = machine.online.then(|| deck_done(ctx.done, &machine.label, deck)).flatten();
                    draw_list_row(g, hits, machine, room, deck, &student, false, row, cursor, card, done, Some("직접 숨김"));
                } else {
                    draw_tucked_row(g, hits, machine, room, deck, row, cursor, card);
                }
            }
            g.fade_since(body_mark, crate::motion::smooth(open));
            g.pop_clip();
        }
        if !collapsed && !listed && map_h > 0.0 {
            cards.push_grip(id, (tab_x, y, tab_w, SIDEBAR_TAB_H + (body_h - tail_h).max(0.0)), map_h, view);
        }
        y += h + SIDEBAR_TAB_GAP;
    }
    y += room_cards::draw_hidden(g, hits, cards, &machine.label, &hidden, cursor, width, y, view);
    if machine.closed > 0 {
        text(g, &format!("닫힌 pane {} · 원본에서 되살리기", machine.closed), 16.0, y + 12.0, width - 32.0, 10.0, theme::text_dim(), false);
        y += PANE_H;
    }
    draw_web_shells(g, hits, &machine.label, &machine.web_shells, ctx.web_open.contains(&machine.label),
        cursor, width, y, view);
    g.pop_clip();
}

fn draw_device_section(g: &mut gpu::GpuRenderer, label: &str, area: Rect) {
    let rect = (area.0 + 4.0, area.1 + 2.0, (area.2 - 8.0).max(0.0), (area.3 - 4.0).max(0.0));
    if rect.2 <= 0.0 || rect.3 <= 0.0 { return; }
    let base = theme::panel_bg();
    g.round_rect_stroke(rect.0, rect.1, rect.2, rect.3, 12.0, 1.0,
        crate::render::pane_identity::device_section_border(base, label));
}

pub(crate) fn draw(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, cursor: (f32, f32), width: f32, viewport: Rect, new_room_key: bool) {
    let sections = if width > 0.0 { devices::sections(info, width, info.navigation.local_content_h) } else { Vec::new() };
    let nav = &mut info.navigation;
    nav.hits.clear();
    nav.device_views.clear();
    nav.heads.clear();
    nav.device_heads.clear();
    nav.device_sections.clear();
    nav.device_viewport = None;
    nav.home = None;
    if width <= 0.0 { return; }
    nav.device_viewport = Some(viewport);
    nav.device_sections = sections.into_iter().map(|mut section| {
        section.top += viewport.1 - nav.shared_scroll;
        section
    }).collect();
    let local = nav.device_sections.iter().find(|section| section.key.is_empty()).unwrap();
    let local_top = local.top;
    let local_height = local.height;
    let local_closed = nav.collapsed_devices.contains("");
    let label = crate::info::local_machine_name();
    let label = if label.is_empty() { "이 기기" } else { label };
    let compact = width < 180.0;
    g.push_clip(viewport.0, viewport.1, viewport.2, viewport.3);
    draw_shared_section(g, nav, cursor, width, viewport);
    draw_device_section(g, label, (0.0, local_top, width, local_height));
    let head = (8.0, local_top + 4.0, width - 16.0, HEADER_H - 8.0);
    nav.home = clipped(head, viewport);
    let wide = Density::sidebar(width).is_wide();
    let plus_w = if wide { 76.0 } else { 28.0 };
    let plus = (width - 8.0 - plus_w, head.1, plus_w, head.3);
    let text_x = if compact { 28.0 } else { 48.0 };
    g.queue_icon(if local_closed { "chevron-right" } else { "chevron-down" }, 12.0, head.1 + 15.0, 10.0, theme::text_dim());
    if !compact { g.queue_icon(&crate::device_icons::icon(label), 27.0, head.1 + 12.0, 16.0, theme::text_dim()); }
    let name = crate::render::pane_identity::local_device_name().filter(|n| !n.is_empty()).unwrap_or_else(|| label.to_string());
    text(g, &name, text_x, head.1 + 4.0, plus.0 - text_x - 4.0, 12.0, theme::text(), true);
    let (sub, sub_color) = crate::drag_transfer::arriving("")
        .map_or(("이 기기".to_string(), theme::text_dim()), |stage| (stage, theme::accent()));
    text(g, &sub, text_x, head.1 + 22.0, plus.0 - text_x - 4.0, 10.0, sub_color, false);
    if clipped(plus, viewport).is_some_and(|r| hit(cursor, r)) { g.rect(plus.0, plus.1, plus.2, plus.3, theme::surface_hover()); }
    g.hover_pointer |= clipped(head, viewport).is_some_and(|r| hit(cursor, r));
    g.queue_icon("plus", plus.0 + 7.0, plus.1 + 13.0, 14.0, theme::text_dim());
    if wide { text(g, "새 방", plus.0 + 27.0, plus.1 + 13.0, plus.2 - 31.0, 11.0, theme::text_dim(), false); }
    if let Some(r) = clipped(plus, viewport) {
        if !wide {
            g.icon_tip(r, crate::icon_tooltip::Tip::name("새 방").with_shortcut(new_room_key.then_some(crate::shortcuts::Shortcut::NewRoom)));
        }
        nav.hits.push((Action::NewLocalRoom, r));
    }
    if let Some(r) = clipped(head, viewport) { nav.hits.push((Action::Section(String::new()), r)); }
    if let Some(r) = clipped((head.0, head.1, (plus.0 - head.0).max(0.0), head.3), viewport) {
        nav.device_heads.push((String::new(), r));
    }
    if !local_closed { g.rect(12.0, local_top + HEADER_H, (width - 24.0).max(0.0), 1.0, theme::border()); }

    let NavigationState { collapsed_rooms, hits, viewing, viewing_cur, list_rooms, rename, cell_drag,
        local_content_h, room_numbers, device_views, heads, web_open, device_heads, device_sections, collapsed_devices, room_cards,
        glide, hidden_devices, hidden_devices_open, .. } = nav;
    let ctx = RowsCtx {
        numbers: room_numbers,
        collapsed: collapsed_rooms,
        listed: list_rooms,
        drag: cell_drag.as_ref().filter(|d| d.active).map(|d| d.pane.as_str()),
        viewing: viewing.as_ref(),
        viewing_cur: viewing_cur.as_deref(),
        rename: rename.as_ref(),
        web_open,
        done: &info.machines_col.done_marks,
        glide,
    };
    let local_open = devices::reveal(glide, collapsed_devices, "");
    if local_open > 0.0 {
        // 접고 펴는 동안은 묶음 경계에 가둔다 — 경계가 덮고 드러내며, 펴진 정도만큼 흐리다.
        let fold = clipped((0.0, local_top + HEADER_H, width, local_height - HEADER_H), viewport).filter(|_| local_open < 1.0);
        if let Some(r) = fold { g.push_clip(r.0, r.1, r.2, r.3); }
        let mark = g.chrome_mark();
        let view = fold.unwrap_or(viewport);
        let hidden_y = local_top + HEADER_H + devices::LOCAL_GAP + *local_content_h;
        let hidden_h = room_cards::draw_hidden(g, hits, room_cards, "", &room_cards.local_hidden, cursor, width, hidden_y, view);
        draw_web_shells(g, hits, "", &info.machines_col.local_web_shells, web_open.contains(""),
            cursor, width, hidden_y + hidden_h, view);
        if fold.is_some() {
            g.fade_since(mark, crate::motion::smooth(local_open));
            g.pop_clip();
        }
    }
    for section in device_sections.iter().filter(|section| !section.key.is_empty()) {
        let Some(machine) = info.machines_col.machines.iter().find(|machine| machine.label == section.key) else { continue };
        let y = section.top;
        let body_h = section.height - SECTION_H;
        draw_device_section(g, &machine.label, (0.0, y, width, section.height));
        let head = (8.0, y + 2.0, width - 16.0, SECTION_H - 4.0);
        let menu = (width - 30.0, y + 7.0, 22.0, 22.0);
        let plus = (width - 54.0, y + 7.0, 22.0, 22.0);
        let text_x = if compact { 28.0 } else { 46.0 };
        let text_right = plus.0 - 4.0;
        g.queue_icon(if collapsed_devices.contains(&machine.label) { "chevron-right" } else { "chevron-down" }, 12.0, y + 13.0, 10.0, theme::text_dim());
        if !compact { g.queue_icon(&crate::device_icons::icon(&machine.label), 27.0, y + 11.0, 14.0, theme::text_dim()); }
        // 켜짐 점 — 아이콘 오른쪽 아래(좁으면 펼침 화살표 오른쪽). 글을 안 읽어도 기기가 살아 있는지 보인다.
        let dot = if compact { (19.0, y + 5.0) } else { (35.5, y + 20.0) };
        round_rect(g, dot.0 - 1.5, dot.1 - 1.5, 9.0, 9.0, 4.5, theme::panel_bg());
        round_rect(g, dot.0, dot.1, 6.0, 6.0, 3.0, crate::machinescol::presence_color(machine.online, &machine.link));
        text(g, &crate::render::pane_identity::device_name(&machine.label), text_x, y + 4.0, text_right - text_x, 11.5, theme::text(), true);
        let (line, line_color) = crate::drag_transfer::arriving(&machine.label)
            .map_or_else(|| (status(machine), theme::text_dim()), |stage| (stage, theme::accent()));
        text(g, &line, text_x, y + 20.0, text_right - text_x, 9.5, line_color, false);
        g.hover_pointer |= clipped(head, viewport).is_some_and(|r| hit(cursor, r));
        if machine.online {
            g.queue_icon("plus", plus.0 + 4.0, plus.1 + 4.0, 14.0, theme::text_dim());
            if let Some(r) = clipped(plus, viewport) {
                g.icon_tip(r, crate::icon_tooltip::Tip::name("이 기기에 새 방"));
                hits.push((Action::NewRoom(machine.label.clone()), r));
            }
        }
        g.queue_icon("ellipsis-horizontal", menu.0 + 4.0, menu.1 + 4.0, 14.0, theme::text_dim());
        if let Some(r) = clipped(menu, viewport) {
            g.icon_tip(r, crate::icon_tooltip::Tip::name("기기 메뉴"));
            hits.push((Action::Menu(machine.label.clone()), r));
        }
        if let Some(r) = clipped(head, viewport) { hits.push((Action::Section(machine.label.clone()), r)); }
        if let Some(r) = clipped((head.0, head.1, (plus.0 - head.0).max(0.0), head.3), viewport) {
            heads.push((machine.label.clone(), r));
            device_heads.push((machine.label.clone(), r));
        }
        let body = (viewport.0, y + SECTION_H, viewport.2, body_h);
        if let Some(visible) = clipped(body, viewport) {
            device_views.push((machine.label.clone(), visible));
            let open = devices::reveal(glide, collapsed_devices, &machine.label);
            if open < 1.0 { g.push_clip(visible.0, visible.1, visible.2, visible.3); }
            let mark = g.chrome_mark();
            // 접는 중인 기기의 방은 그림만 남고 누를 수 없다(손잡이도 안 선다).
            if collapsed_devices.contains(&machine.label) {
                let grips = room_cards.grip_mark();
                draw_rows(g, &mut Vec::new(), room_cards, &ctx, machine, cursor, width, visible, visible.1 - body.1);
                room_cards.drop_grips_since(grips);
            } else {
                draw_rows(g, hits, room_cards, &ctx, machine, cursor, width, visible, visible.1 - body.1);
            }
            if open < 1.0 {
                g.fade_since(mark, crate::motion::smooth(open));
                g.pop_clip();
            }
        }
    }
    if let Some(last) = device_sections.last() {
        hidden_devices::draw(g, hits, *hidden_devices_open, hidden_devices, &info.machines_col.machines,
            cursor, width, last.top + last.height, viewport);
    }
    g.pop_clip();
}

fn draw_shared_section(g: &mut gpu::GpuRenderer, nav: &mut NavigationState, cursor: (f32, f32), width: f32, viewport: Rect) {
    let y = viewport.1 - nav.shared_scroll;
    let plus = (width - 30.0, y + 9.0, 22.0, 26.0);
    let join = (width - 68.0, y + 9.0, 34.0, 26.0);
    let head = (8.0, y + 4.0, (join.0 - 12.0).max(0.0), 36.0);
    g.queue_icon(if nav.shared.collapsed { "chevron-right" } else { "chevron-down" }, 12.0, y + 17.0, 10.0, theme::text_dim());
    text(g, "공유방", 28.0, y + 13.0, (join.0 - 32.0).max(0.0), 12.0, theme::text(), true);
    g.queue_icon("plus", plus.0 + 3.0, plus.1 + 5.0, 16.0, theme::text_dim());
    if let Some(r) = clipped(plus, viewport) {
        g.icon_tip(r, crate::icon_tooltip::Tip::name("공유방 만들기"));
    }
    text(g, "참여", join.0 + 3.0, join.1 + 6.0, join.2 - 6.0, 11.0, theme::text_dim(), false);
    for (action, rect) in [(Action::SharedCreate, plus), (Action::SharedJoin, join), (Action::SharedToggle, head)] {
        if let Some(rect) = clipped(rect, viewport) {
            g.hover_pointer |= hit(cursor, rect);
            nav.hits.push((action, rect));
        }
    }
    if nav.shared.collapsed { return; }
    for (i, (id, title, own, count)) in nav.shared.rows.iter().enumerate() {
        let rect = (8.0, y + 44.0 + i as f32 * 44.0, (width - 16.0).max(0.0), 42.0);
        let Some(visible) = clipped(rect, viewport) else { continue; };
        let hover = hit(cursor, visible);
        if hover || nav.shared.active.as_deref() == Some(id) {
            g.round_rect_fill(rect.0, rect.1, rect.2, rect.3, theme::radius_sm(), theme::surface_active());
        }
        text(g, title, rect.0 + 8.0, rect.1 + 5.0, rect.2 - 16.0, 12.0, theme::text(), true);
        text(g, &format!("{} · 대화 {count}", if *own { "내가 공유" } else { "참여 중" }),
            rect.0 + 8.0, rect.1 + 23.0, rect.2 - 16.0, 10.0, theme::text_dim(), false);
        g.hover_pointer |= hover;
        nav.hits.push((Action::SharedOpen(id.clone()), visible));
    }
}

/// 방 카드 높이 손잡이 — 카드의 일부라 층을 열지 않는다. 끌기 층에 두면 그 위로 연 메뉴를 가로질렀다(2026-12-16).
pub(crate) fn draw_room_grips(g: &mut gpu::GpuRenderer, info: &state::InfoState, cursor: (f32, f32)) {
    room_cards::draw_grips(g, info, cursor);
}

pub(crate) fn draw_device_drag(g: &mut gpu::GpuRenderer, info: &state::InfoState, cursor: (f32, f32)) {
    devices::draw_drag(g, info, cursor);
}

/// 커서가 기기 머리의 이름·상태 위면 그 기기의 연결 기록 글.
pub(crate) fn hover_history(info: &state::InfoState, cursor: (f32, f32)) -> Option<String> {
    if info.navigation.device_drag.is_some() { return None; }
    let (label, _) = info.navigation.heads.iter().find(|(_, r)| hit(cursor, *r))?;
    let machine = info.machines_col.machines.iter().find(|m| &m.label == label)?;
    Some(crate::machinescol::link_history(&crate::render::pane_identity::device_name(label), &machine.link))
}

impl App {
    /// 격리 앱에서 사이드바 탐색을 단계별로 눌러 보는 프로브. 켜려면 네 가지가 함께
    /// 필요하다 — `KASATERM_WINDOW_SIZE`(검증 실행 표시) · `KASATERM_AUTODECKTIP=1`
    /// (사이드바가 기본으로 열림) · `KASATERM_AUTOINFO=rooms` + `KASATERM_AUTOINFO_MS=2000`
    /// (「맥북」 픽스처는 Info 타이머가 돌아야 심긴다) · `KASATERM_MACHINES='[]'`.
    /// 결과는 `KASATERM_AUTONAV_DIR/navigation.log` 와 단계별 png.
    pub(crate) fn run_pending_sidebar_navigation_probe(&mut self, event_loop: &ActiveEventLoop) {
        self.run_pending_sidebar_room_cards_probe(event_loop);
        self.run_pending_sidebar_device_probe(event_loop);
        self.run_pending_sidebar_hide_probe(event_loop);
        self.run_pending_sidebar_responsive_probe(event_loop);
        use std::sync::{Mutex, OnceLock};
        if !crate::verification_run()
            || !std::env::var("KASATERM_AUTOINFO").is_ok_and(|v| v == "rooms")
            || !std::env::var("KASATERM_MACHINES").is_ok_and(|v| v == "[]")
        { return; }
        let Ok(folder) = std::env::var("KASATERM_AUTONAV_DIR") else { return; };
        static STEP: OnceLock<Mutex<(Instant, usize)>> = OnceLock::new();
        let mut step = STEP.get_or_init(|| Mutex::new((Instant::now(), 0))).lock().unwrap();
        // Autoinfo rebuilds its display-only fixture every tick, including between probe stages.
        if step.1 >= 6 {
            if let Some(machine) = self.info.machines_col.machines.iter_mut().find(|m| m.label == "맥북") {
                if !machine.remote.iter().any(|row| row.remote_id == "%nav-probe-0") {
                    if let Some(template) = machine.remote.first().or(machine.mirrored.first()).cloned() {
                        for number in 0..6 {
                            let mut row = template.clone();
                            row.pane.clear();
                            row.remote_id = format!("%nav-probe-{number}");
                            row.window = Some(9000 + number);
                            row.room = format!("탐색 검사 {}", number + 1);
                            row.tab_of = None;
                            machine.remote.push(row);
                        }
                    }
                }
            }
        }
        if step.1 >= 20 || step.0.elapsed().as_millis() < if step.1 == 0 { 10000 } else { 700 } { return; }
        let Some(window) = self.window.as_ref().map(|w| w.id()) else { return; };
        let click = |app: &mut Self, r: Rect| {
            app.cursor_px = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
            for state in [ElementState::Pressed, ElementState::Released] {
                app.window_event(event_loop, window, WindowEvent::MouseInput {
                    device_id: winit::event::DeviceId::dummy(), state, button: MouseButton::Left,
                });
            }
        };
        let mut report = String::new();
        let stage = step.1;
        match stage {
            0 => {
                report = format!("direct_devices={} local_rooms_visible={}", section_labels(&self.info).len(), !self.window_tab_rects.is_empty());
            }
            1 => {
                let menu = self.info.navigation.hits.iter().find_map(|(a, r)| matches!(a, Action::Menu(_)).then_some(*r));
                if let Some(r) = menu { click(self, r); }
                report = format!("machine_menu={}", self.info.machine_menu.is_some());
            }
            2 => {
                report = format!("machine_menu={} local_rooms_visible={}", self.info.machine_menu.is_some(), !self.window_tab_rects.is_empty());
            }
            3 => {
                click(self, (self.tab_strip_w() + 360.0, 150.0, 1.0, 1.0));
                report = format!("menu_closed={}", self.info.machine_menu.is_none());
                let room = self.info.navigation.hits.iter().find_map(|(a, r)| matches!(a, Action::Room(_)).then_some(*r));
                if let Some(r) = room { click(self, r); }
                report.push_str(&format!(" room_collapsed={}", !self.info.navigation.collapsed_rooms.is_empty()));
            }
            4 => {
                let room = self.info.navigation.hits.iter().find_map(|(a, r)| matches!(a, Action::Room(_)).then_some(*r));
                if let Some(r) = room { click(self, r); }
                report = format!("room_expanded={}", self.info.navigation.collapsed_rooms.is_empty());
            }
            5 => {
                report = format!("canonical_device_order={}", section_labels(&self.info) == self.info.machines_col.machines.iter().map(|m| m.label.clone()).collect::<Vec<_>>());
            }
            6 => {
                self.cursor_px = (30.0, self.sidebar_content_top() + 100.0);
                self.handle_wheel(MouseScrollDelta::LineDelta(0.0, -100.0));
                report = format!("shared_scroll={}", self.sidebar_scroll_px > 0.0);
            }
            7 => {
                report = format!("remote_rooms_reachable={} no_remote_sessions={}", self.info.navigation.hits.iter().any(|(a, _)| matches!(a, Action::Open { .. })), self.pty.keys().all(|id| !kasa_remote::remote::is_remote_pane(id)));
                report.push_str(&format!(" room_navigation_count={} remote_room_count={}", self.room_navigation_count(), self.remote_room_navigation().len()));
            }
            8 => {
                report = format!("remote_numbers_available={}", !self.info.navigation.room_numbers.is_empty());
            }
            9 => {
                report = format!("local_add_available={}", self.info.navigation.hits.iter().any(|(a, _)| matches!(a, Action::NewLocalRoom)));
            }
            10 => {
                report = format!("device_count={}", section_labels(&self.info).len());
            }
            11 => {
                let win_h = self.window.as_ref().map_or(0.0, |w| w.inner_size().height as f32 / self.effective_scale());
                report = format!("shared_viewport={} remote_hits={}",
                    self.sidebar_avail_h(win_h) == self.sidebar_full_avail_h(win_h),
                    self.info.navigation.hits.iter().any(|(a, _)| matches!(a, Action::Open { label, .. } if label == "맥북")));
            }
            12 => {
                // 기기의 방 카드도 본기기 방과 같은 우클릭 메뉴를 제공해야 한다.
                let head = self.info.navigation.hits.iter()
                    .find_map(|(a, r)| matches!(a, Action::Open { label, focus: None, .. } if label == "맥북").then_some(*r));
                if let Some(r) = head {
                    self.cursor_px = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
                    self.sidebar_navigation_right_click(self.cursor_px);
                }
                report = format!("room_menu={}", self.info.navigation.room_menu.is_some());
            }
            13 => {
                // 첫 항목(목록으로 보기) — 본문이 학생 줄로 바뀌고 메뉴는 닫힌다.
                let item = self.info.navigation.room_menu_rects.first().map(|(_, r)| *r);
                if let Some(r) = item { self.sidebar_navigation_menu_click((r.0 + r.2 / 2.0, r.1 + r.3 / 2.0)); }
                let nav = &self.info.navigation;
                report = format!("listed={} menu_closed={}", nav.list_rooms.chosen.values().any(|v| *v), nav.room_menu.is_none());
            }
            14 => {
                // 다시 우클릭 — 항목 사각은 다음 프레임의 그리기가 채우므로 누르기는 다음 단계.
                let head = self.info.navigation.hits.iter()
                    .find_map(|(a, r)| matches!(a, Action::Open { label, focus: None, .. } if label == "맥북").then_some(*r));
                if let Some(r) = head {
                    self.cursor_px = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
                    self.sidebar_navigation_right_click(self.cursor_px);
                }
                let close = self.info.navigation.hits.iter()
                    .find_map(|(a, r)| matches!(a, Action::CloseRoom { label, .. } if label == "맥북").then_some(*r));
                report = format!("room_menu_again={} close_hit={} close_accessible={} close={:?} scale={}", self.info.navigation.room_menu.is_some(),
                    close.is_some(), close.is_some() || self.info.navigation.room_menu.as_ref().is_some_and(|m| m.pane.is_none()), close, self.effective_scale());
            }
            15 => {
                // 둘째 항목(이름 바꾸기) — 편집칸(캐럿)이 카드 머리에 선다.
                let item = self.info.navigation.room_menu_rects.iter()
                    .find(|(action, _)| *action == RoomMenuAction::Rename).map(|(_, rect)| *rect);
                if let Some(r) = item { self.sidebar_navigation_menu_click((r.0 + r.2 / 2.0, r.1 + r.3 / 2.0)); }
                report = format!("renaming={}", self.room_rename.remote.is_some());
            }
            16 => {
                self.cancel_room_rename();
                report = format!("rename_cancelled={}", self.room_rename.remote.is_none() && self.room_rename.editing.is_none());
            }
            17 => {
                // 배치도 칸 우클릭 — 방 메뉴가 아니라 **칸 메뉴**가 떠야 한다.
                let cell = self.info.navigation.hits.iter().find_map(|(a, r)|
                    matches!(a, Action::Open { label, focus: Some(_), .. } if label == "맥북").then_some(*r));
                if let Some(r) = cell {
                    self.cursor_px = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
                    self.sidebar_navigation_right_click(self.cursor_px);
                }
                report = format!("cell_menu={}", self.info.navigation.room_menu.as_ref().is_some_and(|m| m.pane.is_some()));
            }
            18 => {
                let items = self.info.navigation.room_menu_rects.len();
                let first = self.info.navigation.room_menu_rects.first().map(|(_, r)| *r);
                if let Some(r) = first { self.sidebar_navigation_menu_click((r.0 + r.2 / 2.0, r.1 + r.3 / 2.0)); }
                report = format!("cell_menu_items={items} menu_closed={}", self.info.navigation.room_menu.is_none());
            }
            19 => {
                let terminals = self.pty.len();
                let viewport = self.window.as_ref().map(|w| (w.inner_size().width as f32 / self.effective_scale(), w.inner_size().height as f32 / self.effective_scale()));
                let visible = self.room_list_add_rect.zip(viewport).is_some_and(|(r, (w, h))|
                    r.0 >= 0.0 && r.1 >= 0.0 && r.0 + r.2 <= w && r.1 + r.3 <= h);
                if let Some(rect) = self.room_list_add_rect { click(self, rect); }
                report = format!("device_settings={} no_new_terminal={} add_field_focused={} add_button_visible={visible}",
                    self.settings_window_open() && self.settings_scene.category() == SettingsCat::Machines,
                    self.pty.len() == terminals, self.machine_edit.is_some());
            }
            _ => {}
        }
        self.chrome_dirty = true;
        if let Some(window) = &self.window { window.request_redraw(); }
        let capture = std::env::var("KASATERM_AUTONAV_CAPTURE_STAGES")
            .map(|stages| stages.split(',').filter_map(|v| v.trim().parse::<usize>().ok()).any(|v| v == stage))
            .unwrap_or(true);
        if capture {
            if let Some(g) = &mut self.gpu { g.capture_next = Some(format!("{folder}/stage-{stage}.png")); }
        }
        let path = std::path::Path::new(&folder).join("navigation.log");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            use std::io::Write;
            let _ = writeln!(file, "stage={stage} {report}");
        }
        step.0 = Instant::now();
        step.1 += 1;
    }

    /// 격리 앱에서 「창 밖 셸」 줄을 눌러 보는 프로브 — 펴기 → 하나 열기 → 빈 셸 닫기 → 남은 수. 켜려면
    /// `KASATERM_WINDOW_SIZE`(검증 실행)와 `KASATERM_AUTOWEBSHELL_DIR`. 셸은 부르는 쪽이 그 앱의
    /// `/term/spawn` 으로 미리 띄운다. 결과는 그 폴더의 `web-shells.log` 와 단계별 png.
    pub(crate) fn run_pending_web_shell_probe(&mut self, event_loop: &ActiveEventLoop) {
        use std::sync::{Mutex, OnceLock};
        if !crate::verification_run() { return; }
        let Ok(folder) = std::env::var("KASATERM_AUTOWEBSHELL_DIR") else { return; };
        static STEP: OnceLock<Mutex<(Instant, usize)>> = OnceLock::new();
        let mut step = STEP.get_or_init(|| Mutex::new((Instant::now(), 0))).lock().unwrap();
        if step.1 >= 7 || step.0.elapsed().as_millis() < if step.1 == 0 { 12000 } else { 2500 } { return; }
        let Some(window) = self.window.as_ref().map(|w| w.id()) else { return; };
        let click = |app: &mut Self, r: Rect| {
            app.cursor_px = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
            for state in [ElementState::Pressed, ElementState::Released] {
                app.window_event(event_loop, window, WindowEvent::MouseInput {
                    device_id: winit::event::DeviceId::dummy(), state, button: MouseButton::Left,
                });
            }
        };
        let find = |app: &Self, want: &dyn Fn(&Action) -> bool| {
            app.info.navigation.hits.iter().find_map(|(a, r)| want(a).then_some(*r))
        };
        let local = &self.info.machines_col.local_web_shells;
        let counts = format!("local={} idle={} remote={}", local.len(), local.iter().filter(|s| s.job.is_none()).count(),
            self.info.machines_col.machines.iter().map(|m| format!("{}:{}", m.label, m.web_shells.len())).collect::<Vec<_>>().join(","));
        let stage = step.1;
        let report = match stage {
            0 => counts,
            1 => {
                let row = find(self, &|a| matches!(a, Action::WebShells(l) if l.is_empty()));
                if let Some(r) = row { click(self, r); }
                format!("row_hit={} open={}", row.is_some(), self.info.navigation.web_open.contains(""))
            }
            2 => {
                let line = find(self, &|a| matches!(a, Action::OpenWebShell { label, .. } if label.is_empty()));
                if let Some(r) = line { click(self, r); }
                format!("open_line={}", line.is_some())
            }
            3 => {
                let ws = self.ws.lock().unwrap();
                let tab = ws.active_pane.as_ref().map(|p| ws.active_tab_pid(p)).unwrap_or_default();
                drop(ws);
                format!("active_tab={tab} view={} kind={:?}", kasa_remote::remote::is_view_pane(&tab), self.mirror_kind(&tab))
            }
            4 => {
                let rows = self.info.navigation.hits.iter().filter(|(a, _)| matches!(a, Action::CloseWebShell { label, .. } if label.is_empty())).count();
                let button = find(self, &|a| matches!(a, Action::CloseIdleWebShells(l) if l.is_empty()));
                if let Some(r) = button { click(self, r); }
                format!("close_buttons={rows} idle_button={}", button.is_some())
            }
            5 => counts,
            6 => {
                let remote = find(self, &|a| matches!(a, Action::WebShells(l) if !l.is_empty()));
                if let Some(r) = remote { click(self, r); }
                format!("remote_row={}", remote.is_some())
            }
            _ => String::new(),
        };
        self.info.machines_col.last_refresh = None;
        self.chrome_dirty = true;
        if let Some(window) = &self.window { window.request_redraw(); }
        if let Some(g) = &mut self.gpu { g.capture_next = Some(format!("{folder}/web-{stage}.png")); }
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true)
            .open(std::path::Path::new(&folder).join("web-shells.log")) {
            use std::io::Write;
            let _ = writeln!(file, "stage={stage} {report}");
        }
        step.0 = Instant::now();
        step.1 += 1;
    }

    pub(crate) fn sidebar_content_top(&self) -> f32 { self.sidebar_head_top() }

    /// 보기 전환 줄은 기기 묶음과 함께 스크롤되지 않아야 한다.
    pub(crate) fn sidebar_head_top(&self) -> f32 { title_h() + self.sidebar_pulse_h() }

    pub(crate) fn sidebar_navigation_click(&mut self, cursor: (f32, f32)) -> bool {
        if self.tabs_on_top || self.tab_strip_w() <= 0.0 { return false; }
        let action = self.info.navigation.hits.iter().find(|(_, r)| hit(cursor, *r)).map(|(a, _)| a.clone());
        let Some(action) = action else { return false; };
        match action {
            Action::SharedToggle => { self.info.navigation.shared.collapsed = !self.info.navigation.shared.collapsed; }
            Action::SharedOpen(room) => { self.open_shared_room_view(Some(&room)); }
            Action::SharedCreate => { self.open_shared_room_view(None); self.shared_action(crate::shared_rooms::Action::New); }
            Action::SharedJoin => { self.open_shared_room_view(None); self.shared_action(crate::shared_rooms::Action::Join); }
            Action::HiddenRooms(label) => self.toggle_hidden_sidebar_rooms(label),
            Action::ShowHiddenRoom(room) => self.show_sidebar_room(room),
            Action::HiddenDevices => self.toggle_hidden_sidebar_devices(),
            Action::ShowHiddenDevice(label) => self.show_sidebar_device(&label),
            Action::Menu(label) => {
                self.info.machine_menu = Some((cursor.0, cursor.1, label));
                self.info.machines_col.last_refresh = None;
            }
            Action::Section(label) => {
                self.close_freeze.thaw();
                self.info.navigation.room_cards.cancel_resize();
                self.info.navigation.cell_drag = None;
                self.info.navigation.device_drag = Some(devices::DeviceDrag::new(label, cursor));
            }
            Action::Open { label, window, room, focus } => match focus {
                // 칸은 잡아 끌 수 있다 — 문턱을 안 넘고 놓으면 그냥 연다.
                Some(pane) => {
                    if let Some(machine) = kasa_device::machines::find(&label) {
                        self.begin_drag_identity(crate::drag_transfer::DragEndpoint::RemotePane {
                            label: label.clone(), base: machine.base, pane: pane.clone(),
                        });
                    }
                    self.info.navigation.cell_drag = Some(CellDrag {
                        label, room, window, pane, start: cursor, active: false,
                    });
                }
                None => {
                    match self.open_remote_room(&label, window, &room, None) {
                        Ok(_) => self.visit_remote_room(&label, window, &room),
                        Err(e) => self.set_toast(format!("방 열기 실패 — {e:#}")),
                    }
                    self.info.machines_col.last_refresh = None;
                }
            },
            Action::NewRoom(label) => {
                self.new_remote_room(&label, None);
                self.info.machines_col.last_refresh = None;
            }
            Action::NewLocalRoom => self.request_new_window(),
            Action::CloseRoom { label, window, room } => {
                self.confirm_or_close_remote_room(&label, window, &room);
            }
            Action::Room(key) => {
                if !self.info.navigation.collapsed_rooms.remove(&key) { self.info.navigation.collapsed_rooms.insert(key); }
                self.session_touched = true;
            }
            Action::WebShells(label) => {
                if !self.info.navigation.web_open.remove(&label) { self.info.navigation.web_open.insert(label); }
            }
            Action::OpenWebShell { label, id, cwd } => {
                let label = if label.is_empty() { kasa_device::machines::self_label() } else { label };
                if let Err(e) = self.mirror_remote_pane(&label, &id, "", &cwd) {
                    self.set_toast(format!("창 밖 셸 열기 실패 — {e:#}"));
                }
            }
            Action::CloseWebShell { label, id } => self.close_web_shells(&label, vec![id]),
            Action::CloseIdleWebShells(label) => {
                let shells = if label.is_empty() { &self.info.machines_col.local_web_shells } else {
                    match self.info.machines_col.machines.iter().find(|m| m.label == label) {
                        Some(m) => &m.web_shells,
                        None => return true,
                    }
                };
                let ids = shells.iter().filter(|s| s.job.is_none()).map(|s| s.id.clone()).collect();
                self.close_web_shells(&label, ids);
            }
        }
        self.chrome_dirty = true;
        true
    }

    /// 다른 기기 학생의 쪽지를 눌렀다 — 사이드바에서 그 칸을 누른 것과 같은 길로 그 방을 연다. 그 칸이 이제
    /// 없으면(닫혔거나 명부가 아직 모름) 거짓.
    pub(crate) fn open_remote_note_pane(&mut self, label: &str, remote_id: &str) -> bool {
        let Some((window, room)) = self.info.machines_col.machines.iter().find(|m| m.label == label)
            .and_then(|m| m.remote.iter().chain(m.mirrored.iter()).find(|r| !r.closed && r.remote_id == remote_id))
            .map(|r| (r.window, r.room.clone())) else { return false };
        match self.open_remote_room(label, window, &room, Some(remote_id)) {
            Ok(_) => self.visit_remote_room(label, window, &room),
            Err(e) => self.set_toast(format!("방 열기 실패 — {e:#}")),
        }
        self.info.machines_col.last_refresh = None;
        true
    }

    /// 다른 기기 방을 보러 왔다 — 본기기 방으로 옮겨 올 때처럼 그 방 칸들의 깜빡임을 멈춘다.
    fn visit_remote_room(&mut self, label: &str, window: Option<u64>, room: &str) {
        let ids: Vec<String> = self.remote_room_panes(label, window, room).into_iter().map(|r| r.remote_id.clone()).collect();
        self.quiet_remote_room(label, &ids);
    }

    /// 창 밖 셸을 닫는다 — 이 기기면 붙들기를 놓고 셸이 끝나는지 보고, 다른 기기면 그쪽
    /// `DELETE /term/session` 으로 놓는다. 폰·웹 화면이 붙어 있는 셸은 그 화면이 닫힐 때 끝난다.
    fn close_web_shells(&mut self, label: &str, ids: Vec<String>) {
        if ids.is_empty() { return; }
        let base = if label.is_empty() { None } else {
            match kasa_device::machines::find(label) {
                Some(m) => Some(m.base),
                None => {
                    self.set_toast(format!("{label} 가 명부(machines.json)에 없어요"));
                    return;
                }
            }
        };
        let proxy = self.proxy.clone();
        let (who, total) = (if label.is_empty() { "이 기기".to_string() } else { label.to_string() }, ids.len());
        self.set_toast(format!("{who} 의 창 밖 셸 {total}개 닫는 중…"));
        std::thread::spawn(move || {
            let mut kept = 0usize;
            for id in &ids {
                let result = match &base {
                    None => crate::socket::release_web_shell(id, std::time::Duration::from_secs(2)),
                    Some(base) => kasa_remote::remote::release_remote_web_shell(base, id).and_then(|released| {
                        anyhow::ensure!(released, "{id} 은 이미 없거나 놓을 수 없다");
                        Ok(())
                    }),
                };
                if let Err(e) = result {
                    kept += 1;
                    eprintln!("[web-shell] {id} close failed: {e:#}");
                }
            }
            kasa_device::machines::poke();
            let note = if kept == 0 { format!("{who} 의 창 밖 셸 {total}개를 닫았어요") }
                else { format!("{who} 의 창 밖 셸 {}개 닫음 · {kept}개는 못 닫았어요(열린 화면이 있거나 이미 없음)", total - kept) };
            let _ = proxy.send_event(UserEvent::SocketToast(note));
        });
        self.info.machines_col.last_refresh = None;
    }

    /// 문턱을 넘은 칸 끌기는 다른 hover 처리가 가로채지 않게 한다.
    pub(crate) fn sidebar_navigation_drag_move(&mut self) -> bool {
        let cursor = self.cursor_px;
        if let Some(device) = self.info.navigation.device_drag.as_mut() {
            let (dx, dy) = (cursor.0 - device.start.0, cursor.1 - device.start.1);
            if !device.active && dx * dx + dy * dy > 16.0 { device.active = true; }
            if device.active { self.chrome_dirty = true; }
            return device.active;
        }
        if let Some(cell) = self.info.navigation.cell_drag.as_mut() {
            let (dx, dy) = (cursor.0 - cell.start.0, cursor.1 - cell.start.1);
            if !cell.active && dx * dx + dy * dy > 9.0 { cell.active = true; }
            if cell.active { self.chrome_dirty = true; }
            return cell.active;
        }
        false
    }

    /// 클릭은 방을 열고, 끌기는 실제 pane 이동 경로로 전달한다.
    pub(crate) fn sidebar_navigation_release(&mut self, cursor: (f32, f32)) -> bool {
        if self.sidebar_device_release(cursor) { return true; }
        if let Some(cell) = self.info.navigation.cell_drag.take() {
            if !cell.active {
                match self.open_remote_room(&cell.label, cell.window, &cell.room, Some(&cell.pane)) {
                    Ok(_) => self.visit_remote_room(&cell.label, cell.window, &cell.room),
                    Err(e) => self.set_toast(format!("방 열기 실패 — {e:#}")),
                }
                self.info.machines_col.last_refresh = None;
            } else {
                self.drop_remote_cell(&cell, cursor);
            }
            self.chrome_dirty = true;
            return true;
        }
        false
    }

    pub(crate) fn sidebar_navigation_right_click(&mut self, cursor: (f32, f32)) -> bool {
        let action = self.info.navigation.hits.iter()
            .find(|(a, r)| matches!(a, Action::Open { .. }) && hit(cursor, *r))
            .or_else(|| self.info.navigation.hits.iter().find(|(_, r)| hit(cursor, *r)))
            .map(|(a, _)| a.clone());
        // 작은 버튼 위에서 우클릭해도 그 버튼이 속한 방의 메뉴를 연다.
        let action = match action {
            Some(Action::Open { label, window, room, focus }) => {
                let key = room_key(&label, window, &room);
                let cell = focus.as_deref().and_then(|pane| self.info.machines_col.machines.iter()
                    .find(|m| m.label == label).and_then(|m| deck_cell_key(m, pane)));
                self.info.navigation.room_menu = Some(RoomMenu { x: cursor.0, y: cursor.1, label, window, room, key, pane: focus, cell });
                self.info.machine_menu = None;
                self.chrome_dirty = true;
                return true;
            }
            Some(Action::CloseRoom { label, window, room }) => {
                let key = room_key(&label, window, &room);
                self.info.navigation.room_menu = Some(RoomMenu { x: cursor.0, y: cursor.1, label, window, room, key, pane: None, cell: None });
                self.info.machine_menu = None;
                self.chrome_dirty = true;
                return true;
            }
            other => other,
        };
        let label = match action {
            Some(Action::Menu(label) | Action::Section(label) | Action::NewRoom(label)) => Some(label),
            _ => None,
        };
        let Some(label) = label else { return false; };
        if label.is_empty() { return true; }
        self.info.machine_menu = Some((cursor.0, cursor.1, label));
        self.chrome_dirty = true;
        true
    }

    pub(crate) fn sidebar_navigation_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        use winit::keyboard::{Key, NamedKey};
        if event.state.is_pressed() && self.info.navigation.room_menu.is_some()
            && matches!(event.logical_key, Key::Named(NamedKey::Escape))
        {
            self.info.navigation.room_menu = None;
            self.chrome_dirty = true;
            return true;
        }
        false
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn content_height(machine: &state::MachinesColMachine, collapsed: &std::collections::HashSet<String>, listed: &RoomViews, width: f32) -> f32 {
        super::content_height(machine, collapsed, listed, width, &room_cards::RoomCards::default(), &crate::motion::Glide::default())
    }

    #[test]
    fn a_collapsed_room_glows_for_work_before_background_and_stays_dark_when_idle() {
        assert_eq!(room_activity([(false, true), (true, false)]), Some(theme::Activity::Working));
        assert_eq!(room_activity([(false, false), (false, true)]), Some(theme::Activity::Background));
        assert_eq!(room_activity([(false, false)]), None);
        assert_eq!(room_activity([]), None);
    }

    #[test]
    fn collapsed_room_summary_counts_cells_not_tabs_and_does_not_guess_offline() {
        let mut m = machine();
        m.remote[0].status = "working".into();
        m.remote[1].status = "compacting".into();
        m.remote[1].tab_of = Some(m.remote[0].remote_id.clone());
        m.mirrored[0].status = "waiting".into();
        m.mirrored[0].attention_kind = Some("question".into());
        let list = rows(&m);
        assert_eq!(remote_collapsed_summary(true, &list, &DoneMarks::new(), "test"), "작업 1 · 확인 1");
        assert_eq!(remote_collapsed_summary(false, &list, &DoneMarks::new(), "test"), "연결 끊김");
        m.mirrored[0].attention_kind = Some("idle".into());
        m.remote[0].closed = true;
        m.remote[1].closed = true;
        assert_eq!(remote_collapsed_summary(true, &rows(&m), &DoneMarks::new(), "test"), "작업 0 · 확인 0");
    }

    fn machine() -> state::MachinesColMachine {
        let row = |pane: &str, remote: &str, room: &str| state::MachinesColRow {
            background: false, done_until_ms: None,
            pane: pane.into(), remote_id: remote.into(), room: room.into(), remote_cwd: String::new(),
            name: String::new(), title: String::new(), status: String::new(), closed: false, rect: None,
            window: None, tab_of: None, attention_kind: None, error: None, program: None, surface_key: None,
        };
        state::MachinesColMachine {
            label: "test".into(), online: true, ago_secs: None, outdated: false,
            closed: 2, web_shells: Vec::new(), link: Default::default(),
            remote: vec![row("", "%12", "A"), row("", "%2", "A"), row("", "%8", "B")],
            mirrored: vec![row("%99", "%7", "A")],
        }
    }

    #[test]
    fn web_shell_block_height_and_names() {
        let shell = |id: &str, cwd: &str| state::WebShell { id: id.into(), cwd: cwd.into(), job: None };
        let shells = vec![shell("web-2e6442f1-aaaa", ""), shell("web-x", "/Users/kasa/Desktop/")];
        assert_eq!(web_block_h(&[], true, SIDEBAR_W), 0.0, "셸이 없으면 줄도 없다");
        assert_eq!(web_block_h(&shells, false, SIDEBAR_W), PANE_H);
        assert_eq!(web_block_h(&shells, true, SIDEBAR_W), PANE_H + 2.0 * SIDEBAR_ROW_H + SIDEBAR_ROW_PAD);
        assert_eq!(web_shell_name(&shells[0]), "2e6442f1");
        assert_eq!(web_shell_name(&shells[1]), "Desktop");
    }

    #[test]
    fn device_collapse_removes_whole_bodies_without_changing_room_preferences() {
        let mut info = state::InfoState::default();
        info.machines_col.machines = vec![machine()];
        info.navigation.collapsed_rooms.insert(room_key("test", None, "A"));
        let expanded = devices::sections(&info, 240.0, 200.0);
        info.navigation.collapsed_devices.extend([String::new(), "test".into()]);
        let collapsed = devices::sections(&info, 240.0, 200.0);
        assert_eq!((collapsed[0].height, collapsed[1].height), (HEADER_H, SECTION_H));
        assert!(expanded[0].height > collapsed[0].height && expanded[1].height > collapsed[1].height);
        info.navigation.collapsed_devices.clear();
        assert_eq!(devices::sections(&info, 240.0, 200.0), expanded);
        assert_eq!(rooms(&info.machines_col.machines[0]).len(), 2);
    }

    #[test]
    fn saved_device_preferences_restore_and_do_not_reorder_room_shortcuts() {
        let mut info = state::InfoState::default();
        info.machines_col.machines = vec![machine()];
        info.navigation = NavigationState::from_settings(&serde_json::json!({
            "sidebar_device_order": ["test", "", "test", 7],
            "sidebar_collapsed_devices": ["test", "", false],
        }));
        let layout = devices::sections(&info, 240.0, 200.0);
        assert_eq!(layout.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["test", ""]);
        assert_eq!(layout[0].top, info.navigation.shared.height());
        assert_eq!(layout[1].top, info.navigation.shared.height() + SECTION_H);
        assert_eq!(section_labels(&info), ["test"]);
        assert_eq!(info.navigation.collapsed_devices.len(), 2);
        assert_eq!(info.navigation.device_order.keys, ["test", ""]);
        info.navigation.shared.rows.push(("shared".into(), "Shared".into(), true, 1));
        let with_room = devices::sections(&info, 240.0, 200.0);
        assert_eq!(with_room.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["test", ""]);
        for (before, after) in layout.iter().zip(&with_room) { assert_eq!(after.top - before.top, 44.0); }
    }

    /// 기다림 낱말은 하나인데 뜻은 셋이다. 주황(숨쉬는 점)은 사람을 부르는 둘에만
    /// 준다 — 방치는 쉬는 것과 다르지 않다(2026-09-18 「선택하는 거 아닌데 왜 주황색
    /// 깜빡임」, 원격 목록에서 되살아났던 것).
    #[test]
    fn only_permission_and_question_blink_orange() {
        let row = |status: &str, kind: Option<&str>| state::MachinesColRow {
            background: false, done_until_ms: None,
            pane: String::new(), remote_id: "%1".into(), room: "A".into(), remote_cwd: String::new(),
            name: String::new(), title: String::new(), status: status.into(), closed: false,
            rect: None, window: None, tab_of: None, attention_kind: kind.map(str::to_string), error: None, program: None, surface_key: None,
        };
        assert!(row("waiting", Some("permission")).needs_you());
        assert!(row("waiting", Some("question")).needs_you());
        assert!(!row("waiting", Some("idle")).needs_you(), "방치는 주황으로 부르지 않는다");
        assert!(!row("waiting", None).needs_you());
        assert!(!row("waiting", Some("unknown")).needs_you());
        assert!(!row("unknown", Some("permission")).needs_you());
        let mut closed = row("waiting", Some("permission"));
        closed.closed = true;
        assert!(!closed.needs_you());
        assert!(!row("working", None).needs_you());
        assert!(!row("idle", None).needs_you());
    }

    #[test]
    fn remote_scroll_height_uses_the_current_sidebar_width() {
        let m = machine();
        let listed = RoomViews { default_list: true, ..Default::default() };
        let n: usize = rooms(&m).iter().map(|(_, rows)| decks(rows).len()).sum();
        let compact = content_height(&m, &Default::default(), &listed, 140.0);
        let wide = content_height(&m, &Default::default(), &listed, 520.0);
        assert_eq!(wide - compact, n as f32 * (56.0 - 28.0));
        let collapsed = rooms(&m).iter().map(|(room, rows)| room_key(&m.label, rows[0].window, room)).collect();
        assert_eq!(content_height(&m, &collapsed, &listed, 140.0), content_height(&m, &collapsed, &listed, 520.0));
    }

    #[test]
    fn list_body_is_a_row_per_deck_like_the_local_card() {
        let m = machine();
        let (room, list) = rooms(&m).into_iter().next().unwrap();
        let key = room_key(&m.label, list[0].window, &room);
        let listed: RoomViews = [key.clone()].into_iter().collect();
        let map = content_height(&m, &Default::default(), &Default::default(), SIDEBAR_W);
        let as_list = content_height(&m, &Default::default(), &listed, SIDEBAR_W);
        let n = decks(&list).len();
        assert_eq!(as_list - map, crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(n, true) - crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(n, false));
        assert_eq!(crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(n, true), n as f32 * crate::sidebar_pulse::LIST_ROW_H + crate::sidebar_pulse::LIST_TOP_GAP);
        let every_key: RoomViews = rooms(&m).iter().map(|(room, list)| room_key(&m.label, list[0].window, room)).collect();
        let everywhere = RoomViews { default_list: true, ..Default::default() };
        assert_eq!(content_height(&m, &Default::default(), &everywhere, SIDEBAR_W), content_height(&m, &Default::default(), &every_key, SIDEBAR_W),
            "전체 기본이 목록이면 고른 적 없는 방도 목록");
        let mut one_map = RoomViews { default_list: true, ..Default::default() };
        one_map.chosen.insert(key.clone(), false);
        assert!(content_height(&m, &Default::default(), &one_map, SIDEBAR_W) < content_height(&m, &Default::default(), &everywhere, SIDEBAR_W), "방마다 고른 배치도가 전체 기본을 이긴다");
    }

    #[test]
    fn remote_navigation_keeps_source_order_and_mirror_destination() {
        let m = machine();
        let rows = rows(&m);
        assert_eq!(rows.iter().map(|r| r.remote_id.as_str()).collect::<Vec<_>>(), ["%2", "%7", "%12", "%8"]);
        assert_eq!(rows[1].pane, "%99");
    }

    #[test]
    fn remote_room_collapse_changes_scroll_height_without_losing_other_rooms() {
        let m = machine();
        let mut collapsed = std::collections::HashSet::new();
        let full = content_height(&m, &collapsed, &Default::default(), SIDEBAR_W);
        collapsed.insert(room_key("test", None, "A"));
        assert_eq!(full - content_height(&m, &collapsed, &Default::default(), SIDEBAR_W), crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(3, false));
        assert_eq!(rows(&m).len(), 4);
        assert_eq!(rooms(&m).iter().map(|(r, l)| (r.as_str(), l.len())).collect::<Vec<_>>(), [("A", 3), ("B", 1)]);
    }

    #[test]
    fn rooms_group_by_source_window_and_tabs_fold_into_one_cell() {
        let mut m = machine();
        for (row, (w, tab)) in m.remote.iter_mut().zip([(Some(3u64), None), (Some(3), Some("%12".to_string())), (Some(3), None)]) {
            row.window = w;
            row.room = if tab.is_some() { "다른 폴더".into() } else { "같은 방".into() };
            row.tab_of = tab;
        }
        let grouped = rooms(&m);
        assert_eq!(grouped.iter().map(|(r, l)| (r.as_str(), l.len())).collect::<Vec<_>>(), [("같은 방", 3), ("A", 1)]);
        let stacks = decks(&grouped[0].1);
        assert_eq!(stacks.len(), 2);
        assert_eq!(stacks[0].iter().map(|r| r.remote_id.as_str()).collect::<Vec<_>>(), ["%8"]);
        assert_eq!(stacks[1].iter().map(|r| r.remote_id.as_str()).collect::<Vec<_>>(), ["%12", "%2"]);
        assert_eq!(content_height(&m, &Default::default(), &Default::default(), SIDEBAR_W),
            2.0 * (SIDEBAR_TAB_H + SIDEBAR_TAB_GAP) + crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(2, false) + crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(1, false) + PANE_H + 8.0);
    }

    #[test]
    fn cells_follow_source_layout_and_split_evenly_without_one() {
        let m = machine();
        let list = rooms(&m).remove(0).1;
        let ma = (10.0, 20.0, 100.0, 50.0);
        let even = cell_rects(&list, ma);
        assert_eq!(even.len(), 3);
        assert!((even[1].0 - (10.0 + 100.0 / 3.0)).abs() < 0.01);
        assert!((even[2].3 - 49.0).abs() < 0.01);
        let mut placed: Vec<state::MachinesColRow> = list.iter().map(|r| (*r).clone()).collect();
        placed[0].rect = Some([0.0, 0.0, 0.5, 1.0]);
        placed[1].rect = Some([0.5, 0.0, 0.5, 0.5]);
        placed[2].rect = Some([0.5, 0.5, 0.5, 0.5]);
        let refs: Vec<&state::MachinesColRow> = placed.iter().collect();
        let cells = cell_rects(&refs, ma);
        assert_eq!(cells[0], (10.0, 20.0, 49.0, 49.0));
        assert_eq!(cells[2], (60.0, 45.0, 49.0, 24.0));
    }

    #[test]
    fn offscreen_remote_rows_cannot_receive_clicks() {
        let viewport = (0.0, 100.0, 200.0, 200.0);
        assert_eq!(clipped((10.0, 80.0, 180.0, 44.0), viewport), Some((10.0, 100.0, 180.0, 24.0)));
        assert!(clipped((10.0, 50.0, 180.0, 44.0), viewport).is_none());
        assert!(!hit((20.0, 99.0), clipped((10.0, 80.0, 180.0, 44.0), viewport).unwrap()));
    }

    #[test]
    fn devices_follow_canonical_order_and_keep_offline_headers_without_prior_render() {
        let mut info = state::InfoState::default();
        let mut offline = machine();
        offline.label = "offline".into();
        offline.online = false;
        info.machines_col.machines = vec![offline, machine()];
        assert_eq!(section_labels(&info), ["offline", "test"]);
        assert!(rooms(&info.machines_col.machines[0]).is_empty());
        let expected: f32 = info.machines_col.machines.iter()
            .map(|m| SECTION_H + content_height(m, &Default::default(), &Default::default(), SIDEBAR_W)).sum();
        let sections = devices::sections(&info, SIDEBAR_W, 0.0);
        assert_eq!(sections.iter().map(|section| section.height).sum::<f32>(),
            HEADER_H + devices::LOCAL_GAP + expected);
        info.machines_col.machines.reverse();
        assert_eq!(section_labels(&info), ["test", "offline"]);
        info.machines_col.machines[0].label = "renamed".into();
        assert_eq!(section_labels(&info), ["renamed", "offline"]);
        info.machines_col.machines.remove(1);
        assert_eq!(section_labels(&info), ["renamed"]);
    }

    #[test]
    fn same_named_rooms_keep_distinct_source_windows_in_numeric_order() {
        let mut m = machine();
        m.mirrored.clear();
        for (row, window) in m.remote.iter_mut().zip([8, 2, 8]) {
            row.room = "same".into();
            row.window = Some(window);
        }
        let groups = rooms(&m);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups.iter().map(|(_, rows)| rows[0].window).collect::<Vec<_>>(), [Some(2), Some(8)]);
        assert_eq!(groups[1].1.len(), 2);
        let key = room_key(&m.label, Some(8), "same");
        assert_ne!(key, room_key(&m.label, Some(2), "same"));
        assert_eq!(key, room_key(&m.label, Some(8), "renamed"));
        assert_ne!(key, room_key(&m.label, None, "window:8"));
        assert_ne!(room_key("test", None, "same"), room_key("other", None, "same"));
        let collapsed = [key.clone()].into_iter().collect();
        let full = content_height(&m, &Default::default(), &Default::default(), SIDEBAR_W);
        assert_eq!(full - content_height(&m, &collapsed, &Default::default(), SIDEBAR_W), crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(2, false));
        let listed = [key].into_iter().collect();
        assert_eq!(content_height(&m, &Default::default(), &listed, SIDEBAR_W) - full,
            crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(2, true) - crate::chrome::SidebarMetrics::new(SIDEBAR_W).body_h(2, false));
    }

    #[test]
    fn room_title_splits_name_and_folder_like_the_local_card() {
        assert_eq!(room_title("mission-control · …mo/sionic/mission-control"), ("mission-control", "…mo/sionic/mission-control"));
        assert_eq!(room_title("방 3"), ("방 3", ""));
        assert_eq!(room_title(""), ("방 이름 없음", ""));
    }

    #[test]
    fn offline_devices_do_not_offer_stale_panes() {
        let mut m = machine();
        m.online = false;
        assert!(rows(&m).is_empty());
    }
}

impl App {
    /// 그 기기의 그 방에 앉은 줄들 — 카드가 묶는 규칙(`rooms`)과 같다: 방 번호가 있으면
    /// 번호로, 없으면 이름으로.
    pub(crate) fn remote_room_panes(&self, label: &str, window: Option<u64>, room: &str) -> Vec<&state::MachinesColRow> {
        self.info.machines_col.machines.iter().find(|m| m.label == label)
            .map(|m| m.remote.iter().chain(m.mirrored.iter())
                .filter(|r| !r.closed && match (window, r.window) {
                    (Some(a), Some(b)) => a == b,
                    (None, None) => r.room == room,
                    _ => false,
                })
                .collect())
            .unwrap_or_default()
    }

    /// 방 카드 메뉴가 떠 있을 때의 클릭 — 항목이면 실행하고, 어디를 눌렀든 메뉴는 닫힌다.
    pub(crate) fn sidebar_navigation_menu_click(&mut self, cursor: (f32, f32)) {
        let Some(menu) = self.info.navigation.room_menu.take() else { return };
        let action = self.info.navigation.room_menu_rects.iter().find(|(_, r)| hit(cursor, *r)).map(|(a, _)| *a);
        self.info.navigation.room_menu_rects.clear();
        self.chrome_dirty = true;
        self.run_room_menu_action(menu, action);
    }

    /// 맥: 그리는 방·칸 메뉴의 열림 상태를 거둬 같은 항목의 NSMenu 로 연다.
    #[cfg(target_os = "macos")]
    pub(crate) fn promote_room_menu(&mut self) {
        let Some(menu) = self.info.navigation.room_menu.take() else { return };
        self.info.navigation.room_menu_rects.clear();
        let pulse_label = crate::sidebar_pulse::menu_label(self.pulse.hidden);
        let mut native = crate::macos_ui::menus::NativeMenu::new();
        for (action, label) in room_menu_items(&self.info.navigation, &menu, pulse_label) {
            let menu = menu.clone();
            native.item(crate::macos_ui::menu::Item::new("", label), move |app, _| app.run_room_menu_action(menu, Some(action)));
        }
        self.open_native_menu(native, (menu.x, menu.y));
    }

    fn run_room_menu_action(&mut self, menu: RoomMenu, action: Option<RoomMenuAction>) {
        self.chrome_dirty = true;
        match action {
            Some(RoomMenuAction::ListBody) => { self.info.navigation.list_rooms.chosen.insert(menu.key, true); }
            Some(RoomMenuAction::MapBody) => { self.info.navigation.list_rooms.chosen.insert(menu.key, false); }
            Some(RoomMenuAction::Rename) => match menu.window {
                Some(window) => {
                    let name = room_title(&menu.room).0.to_string();
                    self.begin_remote_room_rename(&menu.label, window, &menu.key, &name);
                }
                None => self.set_toast("옛 판 기기의 방은 이름을 바꿀 수 없어요".to_string()),
            },
            Some(RoomMenuAction::Close) => self.confirm_or_close_remote_room(&menu.label, menu.window, &menu.room),
            Some(RoomMenuAction::Hide) => self.hide_sidebar_room(RoomId::Remote(menu.key)),
            Some(RoomMenuAction::ResetSize) => self.reset_sidebar_room_height(RoomId::Remote(menu.key)),
            Some(RoomMenuAction::ClosePane) => {
                if let Some(pane) = menu.pane { self.confirm_or_close_remote_cell(&menu.label, &pane); }
            }
            Some(RoomMenuAction::HidePane) => {
                if let Some(cell) = menu.cell { self.set_remote_cell_hidden(cell, true); }
            }
            Some(RoomMenuAction::ShowPane) => {
                if let Some(cell) = menu.cell { self.set_remote_cell_hidden(cell, false); }
            }
            Some(RoomMenuAction::SplitBeside) => {
                if let Some(pane) = menu.pane { self.spawn_beside_remote_cell(&menu.label, &pane, false); }
            }
            Some(RoomMenuAction::NewTab) => {
                if let Some(pane) = menu.pane { self.spawn_beside_remote_cell(&menu.label, &pane, true); }
            }
            Some(RoomMenuAction::TogglePulse) => self.toggle_sidebar_pulse(),
            None => {}
        }
    }

    pub(crate) fn confirm_or_close_remote_room(&mut self, label: &str, window: Option<u64>, room: &str) {
        let action = PendingClose::RemoteRoom { label: label.to_string(), window, room: room.to_string() };
        if !self.guard_mirror_close(&action) {
            self.set_toast("닫을 원본 세션 정보를 아직 받지 못했어요".to_string());
        }
    }

    pub(crate) fn confirm_or_close_remote_cell(&mut self, label: &str, pane: &str) {
        let action = PendingClose::RemotePane { label: label.to_string(), pane: pane.to_string() };
        if !self.guard_mirror_close(&action) {
            self.set_toast("닫을 원본 세션 정보를 아직 받지 못했어요".to_string());
        }
    }

    /// 편집칸의 이름을 그 기계의 `window.rename` 으로 보낸다 — 그쪽은 pane 으로 방을 짚으므로
    /// 그 방의 첫 pane 을 함께 준다.
    pub(crate) fn rename_remote_room(&mut self, label: &str, window: u64, name: &str) {
        let Some(m) = kasa_device::machines::find(label) else {
            self.set_toast(format!("{label} 가 명부(machines.json)에 없어요"));
            return;
        };
        let Some(pane) = self.remote_room_panes(label, Some(window), "").first().map(|r| r.remote_id.clone()) else {
            self.set_toast("그 방의 pane 을 못 찾아 이름을 못 바꿨어요".to_string());
            return;
        };
        let (base, name) = (m.base.clone(), name.to_string());
        std::thread::spawn(move || {
            let params = serde_json::json!({ "surface_id": pane, "title": name });
            if let Err(e) = kasa_remote::remote::remote_cmd(&base, "window.rename", params) {
                eprintln!("[remote] room rename failed: {e:#}");
            }
            kasa_device::machines::poke();
        });
    }

    /// 그 칸 **옆에**(`as_tab` 이면 그 칸의 탭으로) 새 셸을 세운다. 자리는 저쪽이 정한다 —
    /// 우리 배치도는 그 기계 배치의 사본이라, 여기서 자리를 지어 보내면 어긋난다.
    pub(crate) fn spawn_beside_remote_cell(&mut self, label: &str, pane: &str, as_tab: bool) {
        let Some(m) = kasa_device::machines::find(label) else {
            self.set_toast(format!("{label} 가 명부(machines.json)에 없어요"));
            return;
        };
        let at = kasa_socket::backend::SpawnShellAt {
            beside: (!as_tab).then(|| pane.to_string()),
            tab_of: as_tab.then(|| pane.to_string()),
            ..Default::default()
        };
        let (base, label) = (m.base.clone(), label.to_string());
        self.set_toast(format!("{} 에 {} 세우는 중…", crate::render::pane_identity::device_name(&label), if as_tab { "탭을" } else { "옆자리를" }));
        std::thread::spawn(move || {
            if let Err(e) = kasa_remote::remote::spawn_shell_pane_at(&base, &at, None) {
                eprintln!("[remote] spawn beside failed: {e:#}");
            }
            kasa_device::machines::poke();
        });
    }

    /// 커서 아래가 어느 기기의 카드·칸·절 머리인가 — 이 기기 pane 을 끌어다 놓을 때
    /// 「그 기기로 이사」의 과녁이다(2026-09-18 지시).
    pub(crate) fn navigation_machine_at(&self, cursor: (f32, f32)) -> Option<String> {
        let nav = &self.info.navigation;
        let by_hit = nav.hits.iter().find(|(_, r)| hit(cursor, *r)).and_then(|(a, _)| match a {
            Action::Open { label, .. } | Action::Menu(label) | Action::Section(label)
            | Action::NewRoom(label) | Action::CloseRoom { label, .. } => Some(label.clone()),
            _ => None,
        });
        by_hit.filter(|label| !label.is_empty())
            .or_else(|| nav.device_views.iter().find(|(_, view)| hit(cursor, *view)).map(|(label, _)| label.clone()))
    }

    pub(crate) fn navigation_head_rect(&self, label: &str) -> Option<Rect> {
        self.info.navigation.hits.iter().find_map(|(action, r)| matches!(action, Action::Section(l) if l == label).then_some(*r))
    }

    pub(crate) fn navigation_home_at(&self, cursor: (f32, f32)) -> bool {
        !self.tabs_on_top && self.tab_strip_w() > 0.0
            && self.info.navigation.home.is_some_and(|r| hit(cursor, r))
    }

    pub(crate) fn navigation_drop_target(&self, cursor: (f32, f32)) -> Option<(crate::drag_transfer::DragEndpoint, DropZone)> {
        let nav = &self.info.navigation;
        // Minimap cells take precedence over their enclosing room card.
        let pick = nav.hits.iter().rev().find_map(|(action, rect)| match action {
            Action::Open { label, window, room, focus: Some(pane) } if hit(cursor, *rect) =>
                Some((label, window, room, Some(pane.clone()), *rect)),
            _ => None,
        }).or_else(|| nav.hits.iter().rev().find_map(|(action, rect)| match action {
            Action::Open { label, window, room, focus: None } if hit(cursor, *rect) =>
                Some((label, window, room, None, *rect)),
            _ => None,
        }))?;
        let (label, window, room, focused, rect) = pick;
        let machine = self.info.machines_col.machines.iter().find(|m| m.label == *label && m.online)?;
        let anchor = focused.clone().or_else(|| machine.remote.iter().chain(&machine.mirrored)
            .find(|row| window.map_or(row.room == *room, |id| row.window == Some(id)))
            .map(|row| row.remote_id.clone()))?;
        let peer = kasa_device::machines::find(label)?;
        let zone = if focused.is_some() {
            crate::layout::drop_edge_for_offsets(
                (cursor.0 - rect.0 - rect.2 / 2.0) / (rect.2 / 2.0).max(1.0),
                (cursor.1 - rect.1 - rect.3 / 2.0) / (rect.3 / 2.0).max(1.0),
            )
        } else { DropZone::Right };
        Some((crate::drag_transfer::DragEndpoint::RemotePane { label: label.clone(), base: peer.base, pane: anchor }, zone))
    }

    fn drop_remote_cell(&mut self, cell: &CellDrag, cursor: (f32, f32)) {
        let Some(machine) = kasa_device::machines::find(&cell.label) else {
            self.set_toast("출발 기기의 연결을 확인할 수 없어요".into());
            return;
        };
        let source = crate::drag_transfer::DragEndpoint::RemotePane {
            label: cell.label.clone(), base: machine.base, pane: cell.pane.clone(),
        };
        let target = self.sidebar_pane_drop_target(cursor.0, cursor.1)
            .or_else(|| self.drop_target_at(cursor.0, cursor.1).map(|(pane, zone)| (self.drag_endpoint(&pane), zone)));
        let Some((destination, mut zone)) = target else {
            if self.navigation_home_at(cursor) {
                self.route_drag_home(source);
            } else if let Some(label) = self.navigation_machine_at(cursor) {
                self.route_drag_to_machine(source, &label);
            } else {
                self.set_toast("이사할 방이나 칸, 기기 머리 위에 놓아 주세요".into());
            }
            self.info.machines_col.last_refresh = None;
            return;
        };
        let same_room_cell = self.info.navigation.hits.iter().any(|(action, rect)| match action {
            Action::Open { label, window, room, focus: Some(pane) } =>
                hit(cursor, *rect) && *label == cell.label && *pane != cell.pane
                    && match (cell.window, *window) {
                        (Some(a), Some(b)) => a == b,
                        (None, None) => *room == cell.room,
                        _ => false,
                    },
            _ => false,
        });
        if same_room_cell { zone = DropZone::Center; }
        self.route_drag_move(source, destination, zone);
        self.info.machines_col.last_refresh = None;
    }
    pub(crate) fn remote_rename_overlay(&self) -> Option<(String, crate::lineedit::SingleLine)> {
        let (_, _, key) = self.room_rename.remote.as_ref()?;
        Some((key.clone(), self.room_rename_view()?))
    }
}
