//! 활동 보기 — 사이드바 아래 줄의 눈 단추(⌘.)를 켜면 방 카드 대신 손이 갈 칸만 모아 보인다. 이 기기와 다른 기기의
//! 칸을 한 목록에 급한 순(확인 필요 → 오류 → 끝남 → 하는 중)이나 방별로 묶는다. 치수는 `docs/design.md` 「활동 보기」.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    Yours,
    Trouble,
    Done,
    Working,
    Resting,
}

impl Stage {
    fn title(self) -> &'static str {
        match self {
            Self::Yours => "확인 필요",
            Self::Trouble => "오류",
            Self::Done => "끝남",
            Self::Working => "하는 중",
            Self::Resting => "쉬는 중",
        }
    }

    fn tone(self) -> [u8; 4] {
        match self {
            Self::Yours => theme::attention(),
            Self::Trouble => theme::danger(),
            Self::Done => theme::success(),
            Self::Working => theme::accent(),
            Self::Resting => theme::text_mute(),
        }
    }
}

/// 하는 중이 「못 본 끝남」보다 먼저다 — 새 일을 시작한 칸의 지난 보고는 지금 활동이 아니다.
pub(crate) fn stage(yours: bool, busy: bool, trouble: bool, done: bool) -> Stage {
    if yours {
        Stage::Yours
    } else if busy {
        Stage::Working
    } else if trouble {
        Stage::Trouble
    } else if done {
        Stage::Done
    } else {
        Stage::Resting
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Goto {
    Local(String),
    Remote { label: String, pane: String },
}

/// 어떤 칸까지 모을까 — 손이 갈 것만, 쉬는 에이전트까지, 셸까지 전부.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep { Active, Agents, All }

impl Keep {
    fn takes(self, stage: Stage, agent: bool) -> bool {
        stage != Stage::Resting || self == Self::All || (self == Self::Agents && agent)
    }
}

/// 갈 수 있는 칸 하나 — 명령 팔레트의 줄.
pub(crate) struct Place {
    pub(crate) student: crate::sidebar_pulse::RowStudent,
    pub(crate) icon: &'static str,
    room: String,
    device: String,
    busy: bool,
    pub(crate) goto: Goto,
}

impl Place {
    pub(crate) fn place(&self) -> String {
        if self.device.is_empty() { self.room.clone() } else { format!("{} · {}", self.room, self.device) }
    }

    /// 얼굴이나 하네스 로고. 둘 다 없으면 `false`.
    pub(crate) fn paint_face(&self, g: &mut gpu::GpuRenderer, x: f32, y: f32, size: f32, phase: f32) -> bool {
        let s = &self.student;
        crate::sprites::draw_student_face_anim(g, &s.who, x, y, size, phase)
            || crate::sprites::draw_harness_logo(g, &s.agent, &s.pane, crate::sprites::LogoMotion::of(self.busy), x + 2.0, y + 2.0, size - 4.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    stage: Stage,
    student: crate::sidebar_pulse::RowStudent,
    icon: &'static str,
    room: String,
    /// 이 기기면 비어 있다.
    device: String,
    /// 막힌 까닭이나 오류 문구.
    note: Option<String>,
    secs: Option<u64>,
    cur: bool,
    goto: Goto,
}

#[derive(Default)]
pub(crate) struct Activity {
    pub(crate) on: bool,
    entries: Vec<Entry>,
    /// 이 장의 줄 — 그리기·누름·스크롤 높이가 같은 값을 본다. `y` 는 목록 맨 위에서.
    lines: Vec<(Line, f32, f32)>,
    height: f32,
    hits: Vec<(Goto, Rect)>,
    /// 다른 보기의 스크롤 자리. 켜고 끌 때 맞바꾼다.
    other_scroll: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Head(String, usize),
    Row(usize),
    Empty,
}

const HEAD_H: f32 = 28.0;
const ROW_H: f32 = 44.0;
const NOTE_H: f32 = 24.0;
const FACE: f32 = 26.0;

/// 두 줄 글과 까닭 상자가 안 들어가는 폭.
fn is_narrow(width: f32) -> bool {
    matches!(Density::sidebar(width), Density::Icon | Density::Compact)
}

fn lay_out(entries: &[Entry], by_room: bool, notes: bool) -> (Vec<(Line, f32, f32)>, f32) {
    let mut lines = Vec::new();
    let mut y = 4.0;
    let mut push = |line: Line, h: f32| {
        lines.push((line, y, h));
        y += h;
    };
    let group = |e: &Entry| {
        if !by_room { return e.stage.title().to_string(); }
        if e.device.is_empty() { e.room.clone() } else { format!("{} · {}", e.room, e.device) }
    };
    let mut i = 0;
    while i < entries.len() {
        let title = group(&entries[i]);
        let count = entries[i..].iter().take_while(|e| group(e) == title).count();
        push(Line::Head(title, count), HEAD_H);
        for (k, entry) in entries.iter().enumerate().skip(i).take(count) {
            push(Line::Row(k), ROW_H + if notes && entry.note.is_some() { NOTE_H } else { 0.0 });
        }
        i += count;
    }
    if entries.is_empty() {
        push(Line::Empty, 72.0);
    }
    (lines, y + 8.0)
}

/// 급한 순이면 단계가, 방별이면 방이 먼저다. 같은 것끼리는 모은 차례(방 번호·배치 순서)를 지킨다.
fn arrange(entries: &mut [Entry], by_room: bool) {
    if !by_room {
        entries.sort_by_key(|e| e.stage);
        return;
    }
    let mut rooms: Vec<(String, String)> = Vec::new();
    for e in entries.iter() {
        let key = (e.device.clone(), e.room.clone());
        if !rooms.contains(&key) { rooms.push(key); }
    }
    entries.sort_by_key(|e| (rooms.iter().position(|r| r.0 == e.device && r.1 == e.room), e.stage));
}

fn remote_entries(info: &state::InfoState, keep: Keep) -> Vec<Entry> {
    let mut out = Vec::new();
    for machine in info.machines_col.machines.iter().filter(|m| m.online) {
        for (room, list) in rooms(machine) {
            for deck in decks(&list) {
                let head = deck.iter().find(|r| !r.name.is_empty()).copied().unwrap_or(deck[0]);
                if head.closed { continue; }
                let ask = deck.iter().find(|r| r.needs_you());
                let trouble = deck.iter().find_map(|r| r.error.clone());
                let stage = stage(ask.is_some(), deck_busy(&deck), trouble.is_some(),
                    deck_done(&info.machines_col.done_marks, &machine.label, &deck).is_some());
                if !keep.takes(stage, !head.name.is_empty()) { continue; }
                let asked = ask.and_then(|r| r.attention_kind.as_deref()).and_then(crate::agent_state::WaitKind::parse);
                out.push(Entry {
                    stage,
                    student: remote_student(machine, &deck, &info.machines_col.done_marks),
                    icon: crate::pane_program::program_icon(deck[0].program),
                    room: room_title(&room).0.to_string(),
                    device: crate::render::pane_identity::device_name(&machine.label).to_string(),
                    note: match stage {
                        Stage::Yours => asked.map(|kind| kind.default_reason().to_string()),
                        Stage::Trouble => trouble,
                        _ => None,
                    },
                    secs: None,
                    cur: false,
                    goto: Goto::Remote { label: machine.label.clone(), pane: head.remote_id.clone() },
                });
            }
        }
    }
    out
}

pub(crate) fn draw(g: &mut gpu::GpuRenderer, activity: &mut Activity, cursor: (f32, f32), view: Rect, scroll: f32) {
    activity.hits.clear();
    let (left, top, width, height) = view;
    if !activity.on || width <= 0.0 { return; }
    let narrow = is_narrow(width);
    g.push_clip(left, top, width, height);
    let phase = crate::sprites::anim_phase_secs();
    for (line, y, h) in &activity.lines {
        let y = top + y - scroll;
        if y + h < top || y > top + height { continue; }
        match line {
            Line::Head(title, count) => {
                let title = crate::native_strings::text(title).into_owned();
                let shown = crate::info::fit_text(g, &title, width - 48.0, 11.0, true);
                text(g, &shown, left + 14.0, y + 11.0, width - 48.0, 11.0, theme::text_dim(), true);
                let count = count.to_string();
                let w = g.measure_chrome_text(&count, 10.5, false);
                g.draw_text(left + width - 16.0 - w, y + 11.5, &count, gpu::DrawOpts { font_size: 10.5, color: theme::text_dim(), bold: false, italic: false });
            }
            Line::Empty => {
                let words = crate::native_strings::text("지금 손이 갈 칸이 없어요").into_owned();
                let w = g.measure_chrome_text(&words, 11.0, false).min(width - 24.0);
                text(g, &words, left + (width - w) / 2.0, y + 28.0, w + 2.0, 11.0, theme::text_mute(), false);
            }
            Line::Row(k) => {
                let e = &activity.entries[*k];
                let row = (left + 6.0, y, width - 12.0, h - 2.0);
                let Some(visible) = clipped(row, view) else { continue };
                let hover = hit(cursor, visible);
                g.hover_pointer |= hover;
                if e.cur || hover {
                    round_rect(g, row.0, row.1, row.2, row.3, theme::radius_sm(), if e.cur { theme::surface_active() } else { theme::surface_hover() });
                }
                paint_entry(g, e, row, narrow, phase, hover);
                activity.hits.push((e.goto.clone(), visible));
            }
        }
    }
    g.pop_clip();
}

fn paint_entry(g: &mut gpu::GpuRenderer, e: &Entry, (x, y, w, _): Rect, narrow: bool, phase: f32, hover: bool) {
    let s = &e.student;
    let busy = e.stage == Stage::Working;
    let (fx, fy) = (x + 8.0, y + 8.0);
    let walked = busy && crate::sprites::draw_student_walk(g, &s.who, fx - 5.0, fy - 4.0, FACE + 10.0, phase);
    if !walked
        && !crate::sprites::draw_student_face_anim(g, &s.who, fx, fy, FACE, phase)
        && !crate::sprites::draw_harness_logo(g, &s.agent, &s.pane, crate::sprites::LogoMotion::of(busy), fx + 3.0, fy + 3.0, FACE - 6.0)
    {
        g.queue_icon(e.icon, fx + 5.0, fy + 5.0, 16.0, theme::text_dim());
    }
    crate::sprites::draw_pane_number(g, &s.pane, fx + 3.0, fy + 3.0, FACE - 6.0);
    // 바탕색 테를 둘러 얼굴에서 오려 낸 듯 앉힌다 — 같은 색 머리카락 위에서도 상태가 읽히게.
    let ring = if e.cur { theme::surface_active() } else if hover { theme::surface_hover() } else { theme::rooms_bg() };
    circle_rect(g, fx + FACE - 8.0, fy - 3.0, 11.0, ring);
    circle_rect(g, fx + FACE - 6.0, fy - 1.0, 7.0, e.stage.tone());

    let tx = fx + FACE + 8.0;
    let right = x + w - 8.0;
    let size = crate::pane_options::sidebar_title(12.0);
    let title = crate::info::fit_text(g, &s.title, (right - tx).max(0.0), size, false);
    g.draw_text(tx, y + 7.0 + (12.0 - size) / 2.0, &title, gpu::DrawOpts { font_size: size, color: theme::text(), bold: false, italic: false });
    let mut end = right;
    if let Some((words, color, bold)) = crate::render::elapsed_mark(e.secs, busy) {
        let lw = g.measure_chrome_text(&words, 10.5, bold);
        if !narrow && lw < (right - tx) * 0.6 {
            g.draw_text(right - lw, y + 24.0, &words, gpu::DrawOpts { font_size: 10.5, color, bold, italic: false });
            end -= lw + 6.0;
        }
    }
    let place = if e.device.is_empty() { e.room.clone() } else { format!("{} · {}", e.room, e.device) };
    let place = crate::info::fit_text(g, &place, (end - tx).max(0.0), 10.5, false);
    g.draw_text(tx, y + 24.0, &place, gpu::DrawOpts { font_size: 10.5, color: theme::text_dim(), bold: false, italic: false });
    if let Some(note) = e.note.as_ref().filter(|_| !narrow) {
        let boxed = (tx, y + ROW_H - 4.0, right - tx, NOTE_H - 4.0);
        round_rect(g, boxed.0, boxed.1, boxed.2, boxed.3, theme::radius_sm(), theme::with_alpha(e.stage.tone(), 0x22));
        let note = crate::info::fit_text(g, note, boxed.2 - 14.0, 10.5, false);
        g.draw_text(boxed.0 + 7.0, boxed.1 + 4.5, &note, gpu::DrawOpts { font_size: 10.5, color: e.stage.tone(), bold: false, italic: false });
    }
}

impl App {
    /// 활동 보기를 켜고 끈다. 접힌 사이드바에서 켜면 사이드바부터 편다.
    pub(crate) fn toggle_activity(&mut self) {
        if self.tabs_on_top {
            self.set_toast("활동 보기는 옆 사이드바에서 볼 수 있어요".into());
            return;
        }
        if self.activity.on && !self.sidebar_visible {
            self.toggle_sidebar();
            return;
        }
        self.activity.on = !self.activity.on;
        std::mem::swap(&mut self.sidebar_scroll_px, &mut self.activity.other_scroll);
        if self.activity.on {
            self.sidebar_menu = None;
            self.refresh_activity();
            if !self.sidebar_visible {
                self.toggle_sidebar();
            }
        }
        self.chrome_dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    pub(crate) fn activity_height(&self) -> Option<f32> {
        self.activity.on.then_some(self.activity.height)
    }

    /// 그리기 직전에 이 장의 목록을 짠다.
    pub(crate) fn refresh_activity(&mut self) {
        if !self.activity.on { return; }
        let by_room = self.pane_options.activity_by_room;
        let keep = if self.pane_options.activity_idle { Keep::Agents } else { Keep::Active };
        let mut entries = self.local_entries(keep);
        entries.extend(remote_entries(&self.info, keep));
        arrange(&mut entries, by_room);
        let notes = !is_narrow(self.tab_strip_w());
        (self.activity.lines, self.activity.height) = lay_out(&entries, by_room, notes);
        self.activity.entries = entries;
    }

    /// 모든 기기의 칸 — 손이 급한 것부터.
    pub(crate) fn places(&self) -> Vec<Place> {
        let mut entries = self.local_entries(Keep::All);
        entries.extend(remote_entries(&self.info, Keep::All));
        entries.sort_by_key(|e| e.stage);
        entries.into_iter().map(|e| Place { busy: e.stage == Stage::Working, student: e.student, icon: e.icon, room: e.room, device: e.device, goto: e.goto }).collect()
    }

    pub(crate) fn go_to(&mut self, goto: &Goto) {
        let found = match goto {
            Goto::Local(pane) => self.focus_pane(pane),
            Goto::Remote { label, pane } => self.open_remote_note_pane(label, pane),
        };
        if !found {
            self.set_toast("그 칸은 이제 없어요".into());
        }
        self.chrome_dirty = true;
    }

    fn local_entries(&self, keep: Keep) -> Vec<Entry> {
        let here = self.target_pane();
        let mut out = Vec::new();
        for i in 0..self.windows.len() {
            let room = self.window_labels.get(i).map(|label| label.0.clone()).unwrap_or_default();
            let mut panes = self.window_leaves(i);
            panes.extend(self.room_undocked(i));
            for id in panes {
                // 거울 칸은 원본 기기 줄로 한 번만 선다.
                if kasa_remote::remote::remote_info(&id).is_some() { continue; }
                let student = self.row_student(&id);
                let state = self.agent_state(&id);
                let (asked, busy) = self.activity_flags(&id, student.turn);
                let trouble = match &state {
                    crate::agent_state::AgentState::Error { label } => Some(label.clone()),
                    _ => None,
                };
                let stage = stage(asked, busy, trouble.is_some(), self.unread_panes.contains(&id));
                let agent = !student.who.is_empty() || !student.agent.is_empty();
                if !keep.takes(stage, agent) { continue; }
                let note = match state {
                    crate::agent_state::AgentState::Waiting { kind, reason } if stage == Stage::Yours => {
                        Some(if reason.trim().is_empty() { kind.default_reason().to_string() } else { reason })
                    }
                    _ => trouble.filter(|_| stage == Stage::Trouble),
                };
                let secs = crate::sidebar_pulse::fixture_busy_secs(&id)
                    .or_else(|| self.pane_activity.get(&id).and_then(|a| a.busy_since).map(|at| at.elapsed().as_secs()));
                let cur = here.as_deref() == Some(id.as_str());
                let icon = crate::pane_program::program_icon(self.pane_programs.get(&student.pane).copied());
                out.push(Entry { stage, student, icon, room: room.clone(), device: String::new(), note, secs, cur, goto: Goto::Local(id) });
            }
        }
        out
    }

    /// (사람이 답해야 함, 하는 중) — 뒤에 깔린 탭도 센다.
    fn activity_flags(&self, id: &str, turn: crate::sidebar_pulse::RowTurn) -> (bool, bool) {
        use crate::sidebar_pulse::{RowTurn, fixture_on};
        if fixture_on() {
            return (turn == RowTurn::Yours, turn == RowTurn::Working);
        }
        let mut pids: Vec<String> = self.ws.lock().unwrap().panes.get(id).into_iter()
            .flat_map(|pane| &pane.tabs).filter_map(|tab| tab.pid.clone()).collect();
        if !pids.iter().any(|pid| pid == id) { pids.push(id.to_string()); }
        pids.iter().fold((false, false), |(asked, busy), pid| {
            let now = self.collab.hub.resolved(pid);
            (asked || self.pane_needs_you(pid) || now.as_ref().is_some_and(|s| s.state.needs_you() || !s.questions.is_empty()),
             busy || self.pane_is_busy(pid) || now.as_ref().is_some_and(|s| s.state.is_busy()))
        })
    }

    /// 활동 목록이 사이드바를 채운 동안의 누름. 줄이면 그 칸으로 가고 빈자리는 삼킨다.
    pub(crate) fn activity_press(&mut self, cursor: (f32, f32)) -> bool {
        if !self.activity.on || cursor.1 < title_h() || !self.over_tab_strip(cursor.0) { return false; }
        let Some(goto) = self.activity.hits.iter().find(|(_, r)| hit(cursor, *r)).map(|(goto, _)| goto.clone()) else { return false };
        self.go_to(&goto);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(stage: Stage, room: &str, device: &str, note: bool) -> Entry {
        Entry { stage, student: Default::default(), icon: "terminal", room: room.into(), device: device.into(),
            note: note.then(|| "승인 대기".into()), secs: None, cur: false, goto: Goto::Local(format!("%{room}")) }
    }

    fn heads(lines: &[(Line, f32, f32)]) -> Vec<(String, usize)> {
        lines.iter().filter_map(|(line, ..)| match line { Line::Head(t, n) => Some((t.clone(), *n)), _ => None }).collect()
    }

    #[test]
    fn asking_beats_everything_and_new_work_hides_an_old_report() {
        assert_eq!(stage(true, true, true, true), Stage::Yours);
        assert_eq!(stage(false, true, true, true), Stage::Working);
        assert_eq!(stage(false, false, true, true), Stage::Trouble);
        assert_eq!(stage(false, false, false, true), Stage::Done);
        assert_eq!(stage(false, false, false, false), Stage::Resting);
    }

    #[test]
    fn urgent_order_and_room_order_group_the_same_panes() {
        let mut all = vec![entry(Stage::Working, "가", "", false), entry(Stage::Yours, "나", "", true),
            entry(Stage::Done, "가", "미니", false), entry(Stage::Yours, "가", "", true)];
        arrange(&mut all, false);
        let (lines, _) = lay_out(&all, false, true);
        assert_eq!(heads(&lines), [("확인 필요".into(), 2), ("끝남".into(), 1), ("하는 중".into(), 1)]);
        arrange(&mut all, true);
        let (lines, height) = lay_out(&all, true, true);
        assert_eq!(heads(&lines).iter().map(|(_, n)| n).sum::<usize>(), 4);
        assert!(heads(&lines).contains(&("가 · 미니".into(), 1)), "다른 기기의 같은 이름 방은 따로 선다");
        assert!(lines.windows(2).all(|p| (p[0].1 + p[0].2 - p[1].1).abs() < 0.01), "줄이 겹치거나 뜨지 않는다");
        let last = lines.last().unwrap();
        assert!((last.1 + last.2 + 8.0 - height).abs() < 0.01);
        assert_eq!(lay_out(&[], false, true).0.len(), 1);
    }
}
