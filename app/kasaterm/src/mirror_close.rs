//! A mirror must remain visible until its source accepts the same close action.
use super::*;
use crate::confirm_card::{Face, Fill};
use std::time::Duration;
mod source;
mod reopen;
mod scope;
pub(crate) use scope::{LocalScope, TabIdentity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseMode { IdleShells, Confirmed }

pub(crate) fn confirmation_text(dialog: &ConfirmClose) -> (String, String) {
    let what = match dialog.action {
        PendingClose::Window => "앱을 종료할까요?",
        PendingClose::Session(_) | PendingClose::RemoteRoom { .. } => "이 방을 닫을까요?",
        PendingClose::Tab { .. } => "이 탭을 닫을까요?",
        PendingClose::Pane { .. } | PendingClose::RemotePane { .. } => "이 칸을 닫을까요?",
        PendingClose::AuxEditor(_) => "이 문서 창을 닫을까요?",
    };
    match &dialog.why {
        CloseWhy::Busy(reasons) => {
            let (_, more) = crate::close_reason::visible(reasons);
            (what.into(), if more > 0 { format!("외 {more}개") } else { String::new() })
        }
        CloseWhy::LastPane => (what.into(), "마지막 칸을 닫으면 이 방도 닫혀요.".into()),
        CloseWhy::Mirror { targets, closing, error, reasons, .. } => {
            let mut machines: Vec<String> = targets.iter().map(|target| crate::render::pane_identity::device_name(&target.label)).collect();
            machines.dedup();
            let machines = machines.join(", ");
            if *closing { ("닫는 중이에요".into(), machines) }
            else if let Some(error) = error { ("닫지 못했어요".into(), error.clone()) }
            else {
                let (_, more) = crate::close_reason::visible(reasons);
                let folded = if more > 0 { format!("외 {more}개 · ") } else { String::new() };
                (what.into(), format!("{folded}{machines}에서도 닫혀요"))
            }
        }
        CloseWhy::Dirty(docs) => {
            let names = docs.iter().take(3).map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ");
            ("저장하지 않은 변경이 있어요".into(), format!("{names} — {what}"))
        }
    }
}

pub(crate) type ConfirmationHits = Vec<(ConfirmBtn, (f32, f32, f32, f32))>;

/// 접힌 방 카드의 높이 — 펼친 방도 머리는 이만큼이라 말풍선은 여기 밑에 붙는다.
const ROOM_HEAD: f32 = 54.0;

impl App {
    /// 닫기 확인 말풍선이 붙을 자리 — 칸에서 시작한 닫기는 그 칸, 방이면 사이드바 방 머리, 탭·칸이면 그 칸
    /// (없으면 사이드바의 그 칸 줄, 방이 접혔으면 방 머리). 앱 종료처럼 가리킬 것이 없거나 아무것도 안 보이면 가운데 카드다.
    pub(crate) fn close_anchor(&self, dialog: &ConfirmClose) -> Option<(f32, f32, f32, f32)> {
        let room = |i: usize| {
            self.window_tab_rects.iter().find(|(w, _)| *w == i).map(|&(_, (x, y, w, h))| (x, y, w, h.min(ROOM_HEAD)))
        };
        if let Some(at) = dialog.origin.as_ref().and_then(|(pane, idx)| self.pane_anchor(pane, Some(*idx))) {
            return Some(at);
        }
        let (pane, tab) = match &dialog.action {
            PendingClose::Session(i) => return room(*i),
            PendingClose::Tab { pane, idx } => (pane, Some(*idx)),
            PendingClose::Pane { pane } => (pane, None),
            PendingClose::RemotePane { label, pane } => return self.remote_cell_rect(label, pane),
            PendingClose::RemoteRoom { label, window, room } => return self.remote_room_rect(label, *window, room),
            _ => return None,
        };
        self.pane_anchor(pane, tab)
            .or_else(|| self.sidebar_row_rects.iter().find(|(_, id, _)| id == pane).map(|(_, _, r)| *r))
            .or_else(|| self.window_of_pane(pane).and_then(room))
    }

    /// 화면에 세울 닫기 확인. 원본의 답은 대개 눈 깜짝할 새 와서, 그동안 「닫는 중」을 띄우면 물음이 두 번 뜨는 것처럼 번쩍였다.
    pub(crate) fn shown_confirm(&self) -> Option<&ConfirmClose> {
        self.confirm_close.as_ref().filter(|dialog| {
            self.mirror_close_quiet.is_none() || !matches!(dialog.why, CloseWhy::Mirror { closing: true, .. })
        })
    }

    /// 답이 늦으면 그제야 「닫는 중」을 세운다.
    pub(crate) fn poll_mirror_close_notice(&mut self) {
        if self.mirror_close_quiet.is_none_or(|until| Instant::now() < until) { return; }
        self.mirror_close_quiet = None;
        self.chrome_dirty = true;
        if let Some(index) = self.close_confirmation_terminal() { self.show_aux_close_confirmation(index); }
        if let Some(w) = &self.window { w.request_redraw(); }
    }

    /// 확인 창의 줄 하나를 눌렀다 — 닫지 않고 그 탭으로 간다. 거울이 없는 원본 칸이면 그 방을 연다.
    pub(crate) fn show_close_reason(&mut self, dialog: &ConfirmClose, index: usize) {
        let Some(reason) = dialog_reasons(&dialog.why).get(index) else { return };
        match &reason.far {
            Some((label, pane)) => self.open_remote_cell(label, pane),
            None => { self.focus_surface(&reason.mark.tab); }
        }
    }

    /// 원본이 멈춘다고 한 줄들을 거울 쪽 얼굴·탭으로 옮긴다. 옛 버전 원본이나 여러 기기에 걸친 방은 줄이 안 오니 거울이 아는
    /// 상태로 세운다.
    fn mirror_close_reasons(&self, targets: &[MirrorTarget], rows: &serde_json::Value) -> Vec<crate::close_reason::CloseReason> {
        let told: Vec<_> = rows.as_array().into_iter().flatten().filter_map(|row| {
            let target = targets.iter().find(|target| row["surface_id"] == target.source.as_str())?;
            let reason = crate::close_reason::CloseReason::from_json(row, self.mirror_mark(target))?;
            Some(crate::close_reason::CloseReason { far: target.far(), ..reason })
        }).collect();
        if !told.is_empty() { return told; }
        let mut known: Vec<_> = targets.iter().filter_map(|target| {
            let row = kasa_device::machines::cached_pane(&target.label, &target.source)?;
            if row["harness"].is_null() && row["program"].is_null() { return None; }
            let name = ["name", "harness", "program"].iter().find_map(|key| row[*key].as_str().filter(|v| !v.is_empty()))?;
            let agent = if target.local.is_empty() { None } else { Some(self.agent_state(&target.local)) };
            let state = match agent {
                Some(agent) if agent.needs_you() => crate::close_reason::CloseState::Waiting,
                Some(agent) if agent.is_busy() => crate::close_reason::CloseState::Working,
                _ => crate::close_reason::CloseState::Running,
            };
            Some(crate::close_reason::CloseReason { mark: self.mirror_mark(target), name: name.to_string(), state, far: target.far() })
        }).collect();
        known.sort_by_key(|reason| reason.state);
        known
    }

    /// 원본 칸의 표. 거울이 있으면 그 탭의 표라 누르면 그리로 가고, 없으면 원본이 알린 얼굴·하네스·프로그램이다.
    fn mirror_mark(&self, target: &MirrorTarget) -> crate::pane_program::TabMark {
        if !target.local.is_empty() {
            let who = { let ws = self.ws.lock().unwrap(); self.display_tab_char(&ws, &target.local) };
            return crate::pane_program::TabMark {
                icon: self.tab_program_icon(&target.local), who, harness: self.tab_harness(&target.local),
                tab: target.local.clone(), busy: self.pane_is_busy(&target.local), loading: false,
            };
        }
        let row = kasa_device::machines::cached_pane(&target.label, &target.source).unwrap_or_default();
        let word = |key: &str| row[key].as_str().filter(|v| !v.is_empty()).map(str::to_string);
        crate::pane_program::TabMark {
            icon: crate::pane_program::program_icon(crate::pane_program::row_program(&row)),
            who: word("harness").and_then(|_| word("name")), harness: word("harness").unwrap_or_default(),
            ..Default::default()
        }
    }

    /// 칸 머리의 그 탭. 탭이 하나라 칸 머리가 없으면 그 칸 윗변 — 말풍선이 칸 위쪽 가운데에서 내려온다.
    fn pane_anchor(&self, pane: &str, tab: Option<usize>) -> Option<(f32, f32, f32, f32)> {
        tab_at(&self.pane_tab_rects, pane, tab).or_else(|| {
            let ws = self.ws.lock().unwrap();
            self.effective_leaf_rects(&ws).into_iter().find(|(id, _)| id == pane).map(|(_, card)| (card.x, card.y, card.w, 0.0))
        })
    }
}

/// 칸 머리에서 그 탭(`tab` 이 없거나 안 보이면 그 칸의 첫 탭)의 자리.
fn tab_at(tabs: &[(String, usize, (f32, f32, f32, f32))], pane: &str, tab: Option<usize>) -> Option<(f32, f32, f32, f32)> {
    let mut of_pane = tabs.iter().filter(|(id, _, _)| id == pane);
    let first = of_pane.clone().next();
    tab.and_then(|idx| of_pane.find(|(_, i, _)| *i == idx)).or(first).map(|(_, _, r)| *r)
}

/// 별도 터미널 창의 말풍선 자리 — 그 창 탭 띠의 탭. 탭 띠가 없으면 가운데 카드다.
pub(crate) fn aux_close_anchor(dialog: &ConfirmClose, tabs: &[(usize, (f32, f32, f32, f32))]) -> Option<(f32, f32, f32, f32)> {
    let idx = match &dialog.action {
        PendingClose::Tab { idx, .. } => Some(*idx),
        _ => dialog.origin.as_ref().map(|(_, idx)| *idx),
    };
    idx.and_then(|idx| tabs.iter().find(|(i, _)| *i == idx)).or(tabs.first()).map(|(_, r)| *r)
}

/// 확인 창에 한 줄씩 서는 멈추는 것.
pub(crate) fn dialog_reasons(why: &CloseWhy) -> &[crate::close_reason::CloseReason] {
    match why {
        CloseWhy::Busy(reasons) | CloseWhy::Mirror { reasons, closing: false, error: None, .. } => reasons,
        _ => &[],
    }
}

/// 왼쪽부터 놓인 단추. 그릴 때는 오른쪽부터 놓으니 뒤집어 넘긴다.
pub(crate) fn button_list(dialog: &ConfirmClose) -> Vec<(&'static str, ConfirmBtn)> {
    let cancel = ("취소", ConfirmBtn::Cancel);
    match &dialog.why {
        CloseWhy::Mirror { closing: true, .. } => Vec::new(),
        CloseWhy::Mirror { error: Some(_), .. } => vec![cancel, ("다시 시도", ConfirmBtn::Close)],
        CloseWhy::Dirty(_) => vec![cancel, ("저장 안 함", ConfirmBtn::Close), ("저장", ConfirmBtn::Save)],
        _ => vec![cancel, (close_label(&dialog.action), ConfirmBtn::Close)],
    }
}

/// Enter 가 누를 단추 — 방향키로 옮겼으면 그것, 아니면 기본.
pub(crate) fn focused_button(dialog: &ConfirmClose) -> ConfirmBtn {
    dialog.focus.unwrap_or_else(|| default_button(&dialog.why))
}

/// 단추 포커스를 `step` 칸 옮긴다. ←→ 는 끝에서 멈추고 Tab 은 돈다.
pub(crate) fn step_focus(dialog: &mut ConfirmClose, step: isize, wrap: bool) {
    let order: Vec<ConfirmBtn> = button_list(dialog).into_iter().map(|(_, button)| button).collect();
    let Some(at) = order.iter().position(|button| *button == focused_button(dialog)) else { return };
    let n = order.len() as isize;
    let next = if wrap { (at as isize + step).rem_euclid(n) } else { (at as isize + step).clamp(0, n - 1) };
    dialog.focus = Some(order[next as usize]);
}

pub(crate) fn paint_confirmation(
    g: &mut gpu::GpuRenderer,
    dlg: &ConfirmClose,
    win: (f32, f32),
    cursor: (f32, f32),
    anchor: Option<(f32, f32, f32, f32)>,
) -> ConfirmationHits {
    let dirty = matches!(dlg.why, crate::CloseWhy::Dirty(_));
    let (title, subtitle) = confirmation_text(dlg);
    let buttons: Vec<crate::confirm_card::Button<ConfirmBtn>> = button_list(dlg)
        .into_iter()
        .rev()
        .map(|(label, action)| crate::confirm_card::Button { label, action, face: button_face(dlg, action) })
        .collect();
    let shown = crate::close_reason::visible(dialog_reasons(&dlg.why)).0;
    let rows: Vec<crate::confirm_card::Row<ConfirmBtn>> = shown
        .iter()
        .enumerate()
        .map(|(i, reason)| crate::confirm_card::Row {
            mark: &reason.mark,
            name: &reason.name,
            status: reason.status(),
            busy: reason.state == crate::close_reason::CloseState::Working,
            action: Some(ConfirmBtn::Show(i)),
        })
        .collect();
    let lines = if subtitle.is_empty() { Vec::new() } else { vec![(subtitle, theme::text_dim())] };
    // 부제에 파일 이름이 들어와 길이가 변하니 카드 폭은 글에 맞춰 잰다 — 고정 폭이던
    // 시절엔 이름 셋이 그대로 카드 밖으로 나갔다.
    let card = crate::confirm_card::Card {
        title: &title,
        rows: &rows,
        lines: &lines,
        buttons: &buttons,
        focus: Some(focused_button(dlg)),
        min_w: if dirty { 420.0 } else { 360.0 },
    };
    match anchor {
        Some(anchor) => crate::confirm_card::paint_bubble(g, win, cursor, &card, anchor),
        None => crate::confirm_card::paint(g, win, cursor, &card),
    }
}

/// 닫기 단추는 무엇을 닫는지 말한다 — 「닫기」만으로는 칸인지 방인지 카드 제목을 다시 읽어야 했다.
fn close_label(action: &PendingClose) -> &'static str {
    match action {
        PendingClose::Window => "앱 종료",
        PendingClose::Session(_) | PendingClose::RemoteRoom { .. } => "방 닫기",
        PendingClose::Tab { .. } => "탭 닫기",
        PendingClose::Pane { .. } | PendingClose::RemotePane { .. } => "칸 닫기",
        PendingClose::AuxEditor(_) => "닫기",
    }
}

/// 단추에 글 대신 서는 아이콘과 바탕. 이름(`button_list`)은 툴팁과 VoiceOver 에 남는다.
pub(crate) fn button_face(dialog: &ConfirmClose, button: ConfirmBtn) -> Face {
    match (button, &dialog.why) {
        (ConfirmBtn::Cancel, _) => Face::CANCEL,
        (ConfirmBtn::Save, _) => Face::SAVE,
        (ConfirmBtn::Close, CloseWhy::Dirty(_)) => Face::DISCARD,
        (ConfirmBtn::Close, CloseWhy::Mirror { error: Some(_), .. }) => Face::plain("rotate-cw"),
        (ConfirmBtn::Close, _) if matches!(dialog.action, PendingClose::Window) => Face::filled("power", Fill::Red),
        _ => Face::filled("x", Fill::Red),
    }
}

pub(crate) fn default_button(why: &CloseWhy) -> ConfirmBtn {
    match why {
        CloseWhy::Mirror { .. } => ConfirmBtn::Cancel,
        CloseWhy::Dirty(_) => ConfirmBtn::Save,
        _ => ConfirmBtn::Cancel,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MirrorTarget {
    pub local: String,
    pub base: String,
    pub source: String,
    pub label: String,
    local_key: Option<String>,
    local_pty: Option<usize>,
    source_key: Option<String>,
    address: Option<serde_json::Value>,
    window: Option<u64>,
    outer: String,
    pane_members: Vec<String>,
    room_members: Vec<String>,
    room_scope: bool,
}

impl MirrorTarget {
    /// 이쪽에 거울이 없는 원본 칸.
    fn far(&self) -> Option<(String, String)> {
        self.local.is_empty().then(|| (self.label.clone(), self.source.clone()))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum CloseEffect {
    Cancel,
    Local,
    Source,
    Stale,
    Error(String),
}

fn choice_effect(button: ConfirmBtn, unchanged: bool) -> CloseEffect {
    if button == ConfirmBtn::Cancel { return CloseEffect::Cancel; }
    if !unchanged { return CloseEffect::Stale; }
    match button {
        ConfirmBtn::Close => CloseEffect::Source,
        _ => CloseEffect::Cancel,
    }
}

fn completion_effect(result: Result<(), String>, unchanged: bool) -> CloseEffect {
    match result {
        Err(error) => CloseEffect::Error(error),
        Ok(()) if unchanged => CloseEffect::Local,
        Ok(()) => CloseEffect::Stale,
    }
}

fn reply_completion(result: &Result<serde_json::Value, String>) -> Result<(), String> {
    match result {
        Ok(reply) => reply["error"].as_str().map(|e| Err(e.to_string())).unwrap_or(Ok(())),
        Err(error) => Err(error.clone()),
    }
}

fn same_members(actual: &[String], expected: &[String]) -> bool {
    let a: std::collections::BTreeSet<_> = actual.iter().collect();
    let b: std::collections::BTreeSet<_> = expected.iter().collect();
    !b.is_empty() && a == b
}

pub(crate) fn same_room_addresses(actual: &[serde_json::Value], expected: &[serde_json::Value]) -> bool {
    let keys = |rows: &[serde_json::Value]| rows.iter().filter_map(|row|
        row["surface_key"].as_str().map(str::to_owned)).collect::<Vec<_>>();
    same_members(&keys(actual), &keys(expected)) && actual.iter().all(|row| expected.contains(row))
}

fn source_address(board: &serde_json::Value, source: &str, key: Option<&str>) -> Option<serde_json::Value> {
    let key = key?;
    let mut matches = board["panes"].as_array()?.iter().map(|row| &row["address"])
        .filter(|address| address["surface_id"] == source && address["surface_key"] == key);
    let address = matches.next()?.clone();
    matches.next().is_none().then_some(address)
}

fn close_request(action: &PendingClose, targets: &[&MirrorTarget]) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let first = targets.first().ok_or_else(|| "닫을 세션이 없어요".to_string())?;
    let addresses: Option<Vec<_>> = targets.iter().map(|t| t.address.clone()).collect();
    let addresses = addresses.ok_or_else(|| "원본 세션 정보를 아직 받지 못했어요".to_string())?;
    let ids: Vec<_> = targets.iter().map(|t| t.source.clone()).collect();
    let room = targets.iter().all(|t| t.room_scope && t.window == first.window)
        && same_members(&ids, &first.room_members);
    if matches!(action, PendingClose::RemoteRoom { .. }) && !room {
        return Err("원본 방 정보를 아직 받지 못했어요. 다시 확인해 주세요".into());
    }
    let pane = !matches!(action, PendingClose::Tab { .. })
        && targets.iter().all(|t| t.outer == first.outer)
        && same_members(&ids, &first.pane_members);
    let kind = if room { "room" } else if pane { "pane" } else if ids.len() == 1 { "tab" } else { "tabs" };
    Ok(json!({"kind": kind, "window": first.window, "addresses": addresses}))
}

fn request_source_close(action: &PendingClose, targets: &[MirrorTarget], mode: CloseMode) -> Result<serde_json::Value, String> {
    let mut groups: std::collections::BTreeMap<&str, Vec<&MirrorTarget>> = Default::default();
    for target in targets {
        let group = groups.entry(&target.base).or_default();
        if !group.iter().any(|old| old.source == target.source && old.address == target.address) { group.push(target); }
    }
    let requests = groups.into_iter().map(|(base, group)| {
        close_request(action, &group).map(|request| (base, group[0], request))
    }).collect::<Result<Vec<_>, _>>()?;
    let mut records = Vec::new();
    let method = match mode {
        CloseMode::IdleShells => "surface.close_idle_checked",
        CloseMode::Confirmed => "surface.close_checked",
    };
    for (base, first, request) in requests {
        match kasa_remote::remote::remote_cmd(base, method, request) {
            Ok(reply) => {
                if mode == CloseMode::IdleShells && reply["result"]["requires_confirmation"] == true {
                    return Ok(serde_json::json!({"records": records, "requires_confirmation": true,
                        "reasons": reply["result"]["reasons"]}));
                }
                if let Some(rows) = reply["result"]["records"].as_array() {
                    for row in rows {
                        records.push(serde_json::json!({"base": base, "label": first.label, "receipt": row}));
                    }
                }
                if reply["result"]["closed"] != true {
                    return Ok(serde_json::json!({"records": records,
                        "error": reply["result"]["error"].as_str().unwrap_or("원본이 닫기를 완료하지 못했어요")}));
                }
            }
            result => {
                let error = result.err().map(|error| format!("{error:#}"))
                    .unwrap_or_else(|| "원본이 닫기를 완료하지 못했어요".into());
                if mode == CloseMode::IdleShells && error.contains("surface.close_idle_checked")
                    && (error.contains("unknown method") || error.contains("unsupported") || error.contains("이 창구로 못 부른다")) {
                    return Ok(serde_json::json!({"records": records, "requires_confirmation": true}));
                }
                let error = if error.contains("surface.close_checked") {
                    "원본 기기도 업데이트한 뒤 닫아 주세요".to_string()
                } else { format!("{}: {error}", first.label) };
                return Ok(serde_json::json!({"records": records, "error": error}));
            }
        }
    }
    Ok(serde_json::json!({"records": records}))
}

fn target_metadata(target: &mut MirrorTarget) {
    let snapshot = kasa_device::machines::snapshot();
    let Some(rows) = snapshot.iter().find(|m| m["label"] == target.label)
        .and_then(|m| m["panes"].as_array()) else { return };
    let Some(row) = rows.iter().find(|r| r["id"] == target.source) else { return };
    target.window = row["window"].as_u64();
    target.outer = row["tab_of"].as_str().unwrap_or(&target.source).to_string();
    for row in rows.iter().filter(|r| !crate::machinescol::remote_pane_closed(r) && r["mirror_of"].is_null()) {
        let Some(id) = row["id"].as_str() else { continue };
        if id == target.outer || row["tab_of"] == target.outer { target.pane_members.push(id.to_string()); }
        if target.window.is_some() && row["window"].as_u64() == target.window { target.room_members.push(id.to_string()); }
    }
    target.pane_members.sort();
    target.room_members.sort();
}

pub(crate) fn close_surface_ids(ws: &Workspace, action: &PendingClose) -> Vec<String> {
    let mut ids = match action {
        // A document tab has no PTY; falling back to its container closes a different tab.
        PendingClose::Tab { pane, idx } => match ws.panes.get(pane) {
            Some(p) => p.tabs.get(*idx).and_then(|tab| tab.pid.clone()).into_iter().collect(),
            None if *idx == 0 => vec![pane.clone()],
            None => Vec::new(),
        },
        PendingClose::Pane { pane } => {
            let mut ids = vec![pane.clone()];
            if let Some(p) = ws.panes.get(pane) {
                ids.extend(p.tabs.iter().filter_map(|tab| tab.pid.clone()));
            }
            ids
        }
        _ => Vec::new(),
    };
    ids.sort();
    ids.dedup();
    ids
}

impl App {
    /// Closing a source is a layout event even while its PTY is kept for undo.
    /// Do not use EOF or the socket disconnect as a proxy for this decision.
    pub(crate) fn notify_source_closed(&self, target: &str) {
        let ws = self.ws.lock().unwrap();
        let mut ids = vec![target.to_string()];
        if let Some(pane) = ws.panes.get(target) {
            ids.extend(pane.tabs.iter().filter_map(|tab| tab.pid.clone()));
        }
        ids.sort();
        ids.dedup();
        for id in ids { kasa_http::push_viewer_control(&id, r#"{"t":"source-closed"}"#); }
    }

    pub(crate) fn room_close_addresses(&self, idx: usize) -> Vec<serde_json::Value> {
        use kasa_socket::backend::Backend;
        let Some(backend) = self.socket_backend.as_ref() else { return vec![]; };
        let layout = if idx == self.active_window { self.pty_layout.as_ref() }
            else { self.windows.get(idx).and_then(|window| window.as_ref()) };
        let ws = self.ws.lock().unwrap();
        let mut ids: Vec<_> = layout.into_iter().flat_map(|layout| layout.leaves()).flat_map(|pane| {
            close_surface_ids(&ws, &PendingClose::Pane { pane: pane.to_string() })
        }).collect();
        drop(ws);
        ids.sort();
        ids.dedup();
        ids.iter().map(|id| backend.collab_pane_identity(id)).collect::<Result<Vec<_>>>().unwrap_or_default()
    }

    pub(crate) fn mirror_close_targets(&self, action: &PendingClose) -> Vec<MirrorTarget> {
        let board = kasa_collab::board_service::snapshot(&serde_json::json!({"scope": "all"})).unwrap_or_default();
        let remote = match action {
            PendingClose::RemoteRoom { label, window, room } => Some((label, self.remote_room_panes(label, *window, room)
                .into_iter().map(|row| row.remote_id.clone()).collect::<Vec<_>>())),
            PendingClose::RemotePane { label, pane } => Some((label, vec![pane.clone()])),
            _ => None,
        };
        if let Some((label, mut ids)) = remote {
            let Some(machine) = kasa_device::machines::find(label) else { return vec![]; };
            if let PendingClose::RemotePane { pane, .. } = action {
                if let Some(rows) = kasa_device::machines::snapshot().iter()
                    .find(|m| m["label"] == *label).and_then(|m| m["panes"].as_array()) {
                    ids.extend(rows.iter().filter(|r| r["tab_of"] == *pane && !crate::machinescol::remote_pane_closed(r))
                        .filter_map(|r| r["id"].as_str().map(str::to_string)));
                }
            }
            ids.sort();
            ids.dedup();
            return ids.into_iter().map(|source| {
                let source_key = kasa_device::machines::cached_pane(label, &source)
                    .and_then(|row| row["surface_key"].as_str().map(str::to_owned));
                let address = source_address(&board, &source, source_key.as_deref());
                let mut target = MirrorTarget { base: machine.base.clone(), source,
                    label: label.clone(), source_key, address,
                    room_scope: matches!(action, PendingClose::RemoteRoom { .. }), ..Default::default() };
                target_metadata(&mut target);
                target
            }).collect();
        }
        let ws = self.ws.lock().unwrap();
        let ids = if let PendingClose::Session(idx) = action {
            let layout = if *idx == self.active_window {
                self.pty_layout.as_ref()
            } else {
                self.windows.get(*idx).and_then(|window| window.as_ref())
            };
            layout.into_iter().flat_map(|layout| layout.leaves()).flat_map(|pane| {
                close_surface_ids(&ws, &PendingClose::Pane { pane: pane.to_string() })
            }).collect()
        } else {
            close_surface_ids(&ws, action)
        };
        drop(ws);
        let room_scope = matches!(action, PendingClose::Session(idx) if self.remote_view_of_window(*idx).is_some());
        ids.into_iter().filter_map(|local| {
            let info = kasa_remote::remote::remote_info(&local)?;
            let source_key = kasa_remote::remote::remote_surface_key(&local);
            let address = source_address(&board, &info.remote_id, source_key.as_deref());
            let mut target = MirrorTarget {
                local_key: Some(kasa_collab::surface_keys::ensure(&local)),
                local_pty: self.pty.get(&local).map(|pty| Arc::as_ptr(pty) as usize),
                source_key, address, local, base: info.base, source: info.remote_id, label: info.label,
                room_scope, ..Default::default()
            };
            target_metadata(&mut target);
            info.view.then_some(target)
        }).collect()
    }

    pub(crate) fn guard_mirror_close(&mut self, action: &PendingClose) -> bool {
        if matches!(self.confirm_close.as_ref().map(|dialog| &dialog.why), Some(CloseWhy::Mirror { closing: true, .. })) {
            return true;
        }
        let targets = self.mirror_close_targets(action);
        if targets.is_empty() { return false; }
        let scope = self.local_close_scope(action, &targets);
        self.mirror_close_scope = Some(scope.clone());
        // One source can check the whole action before mutating any of its panes.
        if targets.iter().all(|target| target.base == targets[0].base) {
            self.start_mirror_close(action.clone(), targets, scope, CloseMode::IdleShells);
        } else {
            let reasons = self.mirror_close_reasons(&targets, &serde_json::Value::Null);
            self.raise_confirm(ConfirmClose {
                why: CloseWhy::Mirror { targets, mode: CloseMode::Confirmed, closing: false, error: None, reasons },
                action: action.clone(),
                origin: None,
                focus: None,
            });
        }
        true
    }

    pub(crate) fn choose_mirror_close(
        &mut self, action: PendingClose, targets: Vec<MirrorTarget>, mode: CloseMode, button: ConfirmBtn,
    ) {
        let scope = self.local_close_scope(&action, &targets);
        let unchanged = self.mirror_close_targets(&action) == targets
            && self.mirror_close_scope.as_ref() == Some(&scope);
        match choice_effect(button, unchanged) {
            CloseEffect::Source => {}
            CloseEffect::Stale => {
                self.set_toast("거울이 바뀌었어. 닫을 창을 다시 골라줘".into());
                return;
            }
            _ => return,
        }
        self.start_mirror_close(action, targets, scope, mode);
    }

    fn start_mirror_close(&mut self, action: PendingClose, targets: Vec<MirrorTarget>, scope: LocalScope, mode: CloseMode) {
        const QUIET: Duration = Duration::from_millis(400);
        self.mirror_close_quiet = Some(Instant::now() + QUIET);
        let wake = self.proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(QUIET + Duration::from_millis(5));
            let _ = wake.send_event(UserEvent::Redraw);
        });
        self.raise_confirm(ConfirmClose {
            why: CloseWhy::Mirror { targets: targets.clone(), mode, closing: true, error: None, reasons: Vec::new() },
            action: action.clone(),
            origin: None,
            focus: None,
        });
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = request_source_close(&action, &targets, mode);
            let _ = proxy.send_event(UserEvent::MirrorCloseDone { action, targets, scope, mode, result });
        });
    }

    pub(crate) fn finish_mirror_close(
        &mut self, action: PendingClose, targets: Vec<MirrorTarget>, scope: LocalScope, mode: CloseMode, result: Result<serde_json::Value, String>,
    ) {
        let confirming_terminal = self.close_confirmation_terminal();
        self.mirror_close_quiet = None;
        if mode == CloseMode::IdleShells && result.as_ref().is_ok_and(|reply| reply["requires_confirmation"] == true) {
            if self.mirror_close_targets(&action) == targets && self.local_close_scope(&action, &targets) == scope {
                let reasons = self.mirror_close_reasons(&targets, &result.as_ref().map_or(serde_json::Value::Null, |reply| reply["reasons"].clone()));
                self.raise_confirm(ConfirmClose {
                    why: CloseWhy::Mirror { targets, mode: CloseMode::Confirmed, closing: false, error: None, reasons }, action,
                    origin: None,
                    focus: None,
                });
            } else {
                self.confirm_close = None;
                if let Some(index) = confirming_terminal {
                    self.show_aux_close_confirmation(index);
                }
                self.set_toast("거울이 바뀌었어요. 닫을 창을 다시 골라 주세요".into());
            }
            self.chrome_dirty = true;
            if let Some(w) = &self.window { w.request_redraw(); }
            return;
        }
        let completion = reply_completion(&result);
        let effect = completion_effect(completion, true);
        if let Ok(reply) = &result { self.remember_mirror_close(&targets, reply); }
        match effect {
            CloseEffect::Error(error) => {
                self.raise_confirm(ConfirmClose {
                    why: CloseWhy::Mirror { targets, mode, closing: false, error: Some(error), reasons: Vec::new() },
                    action,
                    origin: None,
                    focus: None,
                });
            }
            CloseEffect::Local => {
                for target in targets.iter().filter(|_| scope.matches_workspace(self)).cloned().collect::<Vec<_>>() {
                    if !target.local.is_empty() && target.local_key.is_some()
                        && self.pty.get(&target.local).map(|pty| Arc::as_ptr(pty) as usize) == target.local_pty
                        && kasa_collab::surface_keys::get(&target.local) == target.local_key
                        && kasa_remote::remote::remote_info(&target.local).is_none_or(|info|
                            info.view && info.base == target.base && info.remote_id == target.source
                            && kasa_remote::remote::remote_surface_key(&target.local) == target.source_key) {
                        self.remove_finished_surface(&target.local);
                    }
                }
                if let Err(error) = self.finish_local_close_scope(&action, &scope) { self.set_toast(error.to_string()); }
                self.confirm_close = None;
            }
            _ => { self.confirm_close = None; }
        }
        if let Some(index) = confirming_terminal {
            self.show_aux_close_confirmation(index);
        }
        kasa_device::machines::poke();
        self.info.machines_col.last_refresh = None;
        self.chrome_dirty = true;
        if let Some(w) = &self.window { w.request_redraw(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn arrows_walk_the_buttons_and_stop_at_the_ends() {
        let mut busy = ConfirmClose {
            why: CloseWhy::Busy(vec![crate::close_reason::CloseReason::running("job")]),
            action: PendingClose::Pane { pane: "%0".into() },
            origin: None,
            focus: None,
        };
        let walk = |dialog: &mut ConfirmClose, step, wrap| {
            step_focus(dialog, step, wrap);
            focused_button(dialog)
        };
        assert!(focused_button(&busy) == ConfirmBtn::Cancel);
        assert!(walk(&mut busy, 1, false) == ConfirmBtn::Close);
        assert!(walk(&mut busy, 1, false) == ConfirmBtn::Close, "arrows stop at the last button");
        assert!(walk(&mut busy, 1, true) == ConfirmBtn::Cancel, "tab wraps around");
        let mut dirty = ConfirmClose { why: CloseWhy::Dirty(vec![]), focus: None, ..busy.clone() };
        assert!(focused_button(&dirty) == ConfirmBtn::Save);
        assert!(walk(&mut dirty, -1, false) == ConfirmBtn::Close);
        assert!(walk(&mut dirty, -1, false) == ConfirmBtn::Cancel);
        assert!(walk(&mut dirty, -1, false) == ConfirmBtn::Cancel);
    }

    #[test]
    fn a_close_points_at_its_own_tab_or_the_pane_s_first() {
        let tabs = vec![
            ("%1".to_string(), 0, (300.0, 40.0, 90.0, 26.0)),
            ("%1".to_string(), 1, (392.0, 40.0, 90.0, 26.0)),
            ("%2".to_string(), 0, (600.0, 40.0, 90.0, 26.0)),
        ];
        assert_eq!(tab_at(&tabs, "%1", Some(1)), Some((392.0, 40.0, 90.0, 26.0)));
        assert_eq!(tab_at(&tabs, "%1", Some(7)), Some((300.0, 40.0, 90.0, 26.0)), "a scrolled-off tab falls back to the pane's first");
        assert_eq!(tab_at(&tabs, "%3", None), None);
        let last = ConfirmClose {
            why: CloseWhy::LastPane,
            action: PendingClose::Session(2),
            origin: Some(("%9".into(), 1)),
            focus: None,
        };
        let strip = [(0, (10.0, 30.0, 80.0, 26.0)), (1, (92.0, 30.0, 80.0, 26.0))];
        assert_eq!(aux_close_anchor(&last, &strip), Some((92.0, 30.0, 80.0, 26.0)));
        assert_eq!(aux_close_anchor(&last, &[]), None, "no tab strip keeps the centred card");
    }

    #[test]
    fn tab_pane_and_complete_room_have_distinct_close_scopes() {
        let a = MirrorTarget { source: "%0".into(), outer: "%0".into(), window: Some(2), room_scope: true,
            pane_members: vec!["%0".into(), "%1".into()], room_members: vec!["%0".into(), "%1".into()],
            address: Some(serde_json::json!({"surface_id":"%0"})), ..Default::default() };
        let b = MirrorTarget { source: "%1".into(), address: Some(serde_json::json!({"surface_id":"%1"})), ..a.clone() };
        let tab = PendingClose::Tab { pane: "%local".into(), idx: 0 };
        assert_eq!(close_request(&tab, &[&a]).unwrap()["kind"], "tab");
        let pane = PendingClose::Pane { pane: "%local".into() };
        let mut plain_a = a.clone(); plain_a.room_scope = false;
        let mut plain_b = b.clone(); plain_b.room_scope = false;
        assert_eq!(close_request(&pane, &[&plain_a]).unwrap()["kind"], "tab", "a single mirrored tab never closes its siblings");
        assert_eq!(close_request(&pane, &[&plain_a, &plain_b]).unwrap()["kind"], "pane");
        assert_eq!(close_request(&PendingClose::Session(8), &[&a, &b]).unwrap()["kind"], "room");
        assert_eq!(close_request(&PendingClose::Session(8), &[&plain_a, &plain_b]).unwrap()["kind"], "pane", "a mixed local room never closes a source room");
        let remote = PendingClose::RemoteRoom { label: "source".into(), window: Some(2), room: "room".into() };
        assert!(close_request(&remote, &[&a]).is_err(), "a partial room list cannot degrade to closing individual panes");
    }

    #[test]
    fn a_pending_room_close_rejects_reused_indices_and_changed_members() {
        let expected = vec!["old-primary".into(), "old-tab".into()];
        assert!(same_members(&["old-tab".into(), "old-primary".into()], &expected));
        assert!(!same_members(&["replacement-room".into()], &expected));
        assert!(!same_members(&["old-primary".into(), "new-tab".into()], &expected));
        assert!(!same_members(&expected, &[]));
        assert!(!same_members(&[], &expected));
    }

    #[test]
    fn room_close_rejects_a_new_conversation_or_restarted_app_with_the_same_surface() {
        let address = serde_json::json!({"machine_id":"source", "surface_id":"%4",
            "surface_key":"original", "session_id":"conversation", "instance_id":"process"});
        assert!(same_room_addresses(&[address.clone()], &[address.clone()]));
        for field in ["session_id", "instance_id", "machine_id"] {
            let mut replacement = address.clone();
            replacement[field] = serde_json::json!("replacement");
            assert!(!same_room_addresses(&[replacement], &[address.clone()]));
        }
    }

    #[test]
    fn source_addresses_keep_the_session_and_instance_and_reject_ambiguity() {
        let address = serde_json::json!({"machine_id":"source", "surface_id":"%4",
            "surface_key":"original", "session_id":"conversation", "instance_id":"process"});
        let board = serde_json::json!({"panes":[{"address":address}]});
        assert_eq!(source_address(&board, "%4", Some("original")), Some(address.clone()));
        assert_eq!(source_address(&board, "%4", Some("reused")), None);
        assert_eq!(source_address(&board, "%4", None), None);
        let ambiguous = serde_json::json!({"panes":[{"address":address}, {"address":address}]});
        assert_eq!(source_address(&ambiguous, "%4", Some("original")), None);
    }

    #[test]
    fn return_cannot_confirm_a_remote_close_or_retry() {
        for (closing, error) in [(false, None), (true, None), (false, Some("offline".into()))] {
            let why = CloseWhy::Mirror { targets: vec![], mode: CloseMode::Confirmed, closing, error, reasons: vec![] };
            assert!(default_button(&why) == ConfirmBtn::Cancel);
        }
        assert!(default_button(&CloseWhy::Dirty(vec![])) == ConfirmBtn::Save);
        assert!(default_button(&CloseWhy::Busy(vec![crate::close_reason::CloseReason::running("local task")])) == ConfirmBtn::Cancel);
    }

    #[test]
    fn a_mirror_asks_with_the_same_rows_and_buttons_as_its_own_pane() {
        let rows = || vec![crate::close_reason::CloseReason::running("job")];
        let target = MirrorTarget { label: "studio".into(), ..Default::default() };
        let ask = |why| ConfirmClose { why, action: PendingClose::Pane { pane: "%0".into() }, origin: None, focus: None };
        let own = ask(CloseWhy::Busy(rows()));
        let mirror = |closing, error| ask(CloseWhy::Mirror { targets: vec![target.clone(), target.clone()], mode: CloseMode::Confirmed, closing, error, reasons: rows() });
        let asked = mirror(false, None);
        assert_eq!(dialog_reasons(&asked.why).len(), dialog_reasons(&own.why).len());
        assert!(button_list(&asked) == button_list(&own));
        assert_eq!(confirmation_text(&asked).0, confirmation_text(&own).0);
        assert_eq!(confirmation_text(&asked).1, "studio에서도 닫혀요", "기기는 한 번만 적는다");
        assert!(dialog_reasons(&mirror(true, None).why).is_empty() && dialog_reasons(&mirror(false, Some("offline".into())).why).is_empty());
    }

    #[test]
    fn cancel_never_calls_the_source_and_close_always_targets_it() {
        let source = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        source.set_nonblocking(true).unwrap();
        assert_eq!(choice_effect(ConfirmBtn::Cancel, true), CloseEffect::Cancel);
        assert_eq!(choice_effect(ConfirmBtn::Close, true), CloseEffect::Source);
        assert_eq!(choice_effect(ConfirmBtn::Save, true), CloseEffect::Cancel);
        assert_eq!(source.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }

    fn source_case(ok: bool) -> (CloseEffect, usize) {
        let source = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", source.local_addr().unwrap());
        let (seen, received) = std::sync::mpsc::channel();
        let (approve, approval) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = source.accept().unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut request = [0u8; 4096];
            let count = socket.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..count]);
            assert!(request.starts_with("POST /cmd HTTP/1.1\r\n"));
            assert!(request.contains("surface.close_checked"));
            assert!(!request.contains("kill=1"));
            seen.send(()).unwrap();
            approval.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            let body = if ok { r#"{"ok":true,"result":{"closed":true,"records":[]}}"# } else { r#"{"ok":false,"error":"source unavailable"}"# };
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            1
        });
        let target = MirrorTarget { local: "%2".into(), base, source: "%16".into(), label: "fake source".into(), source_key: None, address: Some(serde_json::json!({"surface_id":"%16","surface_key":"fixture-key"})), ..Default::default() };
        assert_eq!(choice_effect(ConfirmBtn::Close, true), CloseEffect::Source);
        let worker = std::thread::spawn(move || request_source_close(&PendingClose::Pane { pane: "%2".into() }, &[target.clone(), target], CloseMode::Confirmed));
        received.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(!worker.is_finished(), "local close cannot be approved before the source replies");
        approve.send(()).unwrap();
        let effect = completion_effect(reply_completion(&worker.join().unwrap()), true);
        (effect, server.join().unwrap())
    }

    #[test]
    fn source_success_closes_local_only_after_ack_and_deduplicates_source() {
        let (effect, requests) = source_case(true);
        assert_eq!(effect, CloseEffect::Local);
        assert_eq!(requests, 1);
    }

    #[test]
    fn source_failure_preserves_local_mirror_and_reports_reason() {
        let (effect, requests) = source_case(false);
        assert!(matches!(effect, CloseEffect::Error(error) if error.contains("source unavailable")));
        assert_eq!(requests, 1);
    }

    #[test]
    fn idle_close_uses_a_distinct_method_and_preserves_confirmation_and_error_replies() {
        for (body, confirm, error) in [
            (r#"{"ok":true,"result":{"closed":true,"records":[]}}"#, false, false),
            (r#"{"ok":true,"result":{"closed":false,"requires_confirmation":true,"reasons":[{"surface_id":"%4","name":"vim","state":"running"}]}}"#, true, false),
            (r#"{"ok":false,"error":"unknown method: surface.close_idle_checked"}"#, true, false),
            (r#"{"ok":false,"error":"cmd: `surface.close_idle_checked` 는 이 창구로 못 부른다"}"#, true, false),
            (r#"{"ok":false,"error":"source unavailable"}"#, false, true),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
                let mut bytes = [0u8; 4096];
                let count = socket.read(&mut bytes).unwrap();
                let request = String::from_utf8_lossy(&bytes[..count]);
                assert!(request.contains("surface.close_idle_checked"));
                assert!(!request.contains("surface.close_checked"));
                write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            });
            let target = MirrorTarget { base, source: "%4".into(), label: "fixture".into(),
                address: Some(serde_json::json!({"surface_id":"%4","surface_key":"key"})), ..Default::default() };
            let reply = request_source_close(&PendingClose::Pane { pane: "%view".into() }, &[target], CloseMode::IdleShells).unwrap();
            assert_eq!(reply["requires_confirmation"] == true, confirm);
            assert_eq!(reply["reasons"][0]["name"] == "vim", body.contains("vim"), "원본이 보낸 줄을 버리지 않는다");
            assert_eq!(reply["error"].is_string(), error);
            server.join().unwrap();
        }
    }

    #[test]
    fn changed_target_is_never_closed_by_an_old_confirmation() {
        assert_eq!(choice_effect(ConfirmBtn::Close, false), CloseEffect::Stale);
        assert_eq!(completion_effect(Ok(()), false), CloseEffect::Stale);
        assert_eq!(choice_effect(ConfirmBtn::Cancel, false), CloseEffect::Cancel);
    }

    #[test]
    fn a_document_tab_never_closes_its_container_surface() {
        let mut ws = Workspace::default();
        ws.pane_mut("%1").tabs = vec![
            PaneTab { pid: Some("%1".into()), ..Default::default() },
            PaneTab::default(),
            PaneTab { pid: Some("%2".into()), ..Default::default() },
        ];
        let tab = |idx| PendingClose::Tab { pane: "%1".into(), idx };
        assert_eq!(close_surface_ids(&ws, &tab(0)), vec!["%1"]);
        assert!(close_surface_ids(&ws, &tab(1)).is_empty());
        assert_eq!(close_surface_ids(&ws, &tab(2)), vec!["%2"]);
        assert!(close_surface_ids(&ws, &tab(9)).is_empty());
        assert_eq!(close_surface_ids(&ws, &PendingClose::Pane { pane: "%1".into() }), vec!["%1", "%2"]);
        assert!(close_surface_ids(&ws, &PendingClose::Window).is_empty());
    }

    #[test]
    fn a_finished_mirror_is_removed_from_its_actual_tab_not_a_stale_container() {
        let mut ws = Workspace::default();
        ws.pane_mut("%1").tabs = vec![
            PaneTab { pid: Some("%1".into()), ..Default::default() },
            PaneTab::default(),
            PaneTab { pid: Some("%2".into()), ..Default::default() },
        ];
        ws.pane_mut("%9");
        ws.pid_to_pane.insert("%2".into(), "%9".into());
        assert_eq!(ws.secondary_tab_slot("%2"), Some(("%1".into(), 2)));
        assert_eq!(ws.secondary_tab_slot("%1"), None);
        assert_eq!(ws.secondary_tab_slot("%9"), None);
        assert_eq!(ws.secondary_tab_slot("%99"), None);
        ws.pane_mut("%1").tabs.remove(2);
        assert_eq!(ws.secondary_tab_slot("%2"), None);
    }

    #[test]
    fn a_reused_source_number_does_not_match_a_pending_close() {
        let old = MirrorTarget { local: "%2".into(), base: "http://127.0.0.1:1".into(),
            source: "%16".into(), label: "fixture".into(), source_key: Some("old-source".into()), address: None, ..Default::default() };
        let new = MirrorTarget { source_key: Some("new-source".into()), ..old.clone() };
        assert_eq!(choice_effect(ConfirmBtn::Close, old == new), CloseEffect::Stale);
        assert_eq!(completion_effect(Ok(()), old == new), CloseEffect::Stale);
    }
}
