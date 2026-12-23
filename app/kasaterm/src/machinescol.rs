//! 이사 — Info 탭 「다른 기계」 절의 재료와 동작.
//!
//! 처음엔 제 탭(「원격」)이었다. Info 에 이미 기계별 요약 줄이 있고 그 줄을 누르면
//! 이 탭으로 넘어오는 구조라 같은 것을 두 자리에서 말했다. 2026-09-07 지시로 탭을
//! 걷었다 — 「목록이 두 개니까」 본문을 절 안에 펼치지 않고, 요약 줄은 그대로 두고
//! 학생 목록·거울·방 펼치기·화면 보기는 그 줄을 누르면 뜨는 메뉴에, 보내기·데려오기는
//! 학생 줄 우클릭 메뉴에 넣었다(그리기는 info.rs). 여기엔 데이터 조립과 동작만 남는다.
//!
//! 처음엔 Persona 식 자식 웹뷰(`/workspace-ui/machines.html`)였는데 같은 날 네이티브로
//! 뒤집었다(2026-08-29 지적 「타우리 말고 wgpu로 해야되지않나」). 우측 패널의 다른
//! 탭이 전부 셀 렌더인데 이 탭만 OS 뷰라 테마·z순서·캡처가 다 갈렸고, 무엇보다
//! 데이터(기계 캐시·pane 상태)가 **같은 프로세스**에 있어 HTTP 왕복이 낭비였다.
//!
//! 데이터 조립(`refresh_machines_col`)은 페인트 루프 밖(handler 프레임 끝)에서 한다
//! — 페인트는 gpu 를 빌린 상태라 `&self` 메서드를 못 부른다(사이드바 스냅샷과 같은
//! 이유). 메뉴 항목이 눌리면 `machines_col_click` → `machines_col_act` 가 움직인다.

use super::*;

pub(crate) fn remote_pane_closed(row: &serde_json::Value) -> bool {
    row.get("closed").and_then(serde_json::Value::as_bool) == Some(true)
        || row.get("detached").and_then(serde_json::Value::as_bool) == Some(true)
}

/// 그 기기 목록에서 창 없는 웹 셸만 추린다. 도는 명령이 있는 것을 앞에 세운다 —
/// 빈 셸은 한꺼번에 닫는 대상이라 뒤로 모인다.
pub(crate) fn web_shells_of(panes: &[serde_json::Value]) -> Vec<state::WebShell> {
    let text = |p: &serde_json::Value, k: &str| p.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let mut out: Vec<state::WebShell> = panes
        .iter()
        .filter(|p| p.get("mirror_of").and_then(|v| v.as_str()).is_none())
        .filter_map(|p| {
            let id = text(p, "id").filter(|id| id.starts_with("web-"))?;
            Some(state::WebShell { id, cwd: text(p, "cwd").unwrap_or_default(), job: text(p, "job") })
        })
        .collect();
    out.sort_by(|a, b| a.job.is_none().cmp(&b.job.is_none()).then_with(|| a.id.cmp(&b.id)));
    out
}

/// 이 기기가 붙들고 있는 웹 셸 — `/term/panes` 가 남에게 주는 것과 같은 재료로 만든다.
fn local_web_shells() -> Vec<state::WebShell> {
    let rows: Vec<serde_json::Value> = kasa_pty::kept_sessions()
        .into_iter()
        .filter(|id| id.starts_with("web-"))
        .filter_map(|id| {
            let s = kasa_pty::lookup_session(&id)?;
            let cwd = s.reported_cwd().map(|p| p.display().to_string());
            Some(serde_json::json!({ "id": id, "cwd": cwd, "job": s.running_job() }))
        })
        .collect();
    web_shells_of(&rows)
}

#[cfg(test)]
mod visibility_tests {
    use super::*;

    #[test]
    fn the_device_header_names_what_is_off_and_colors_the_dot() {
        let row = |link: serde_json::Value| machine_link(&serde_json::json!({ "link": link }));
        let off = row(serde_json::json!({ "state": "down", "reason": "연결 거부", "verdict": "기기 꺼짐",
            "verdict_note": "꺼졌거나 잠들었거나 망이 끊겼어요", "host": "off", "last_ok_ms": null }));
        assert!(offline_status(&off, None).starts_with("기기 꺼짐 · "), "the verdict replaces the route reason");
        assert_eq!(off.host_on, Some(false));
        assert_eq!(presence_color(false, &off), crate::theme::text_mute(), "an off machine is quiet, not alarming");

        let app_off = row(serde_json::json!({ "state": "down", "reason": "연결 거부", "verdict": "카사텀 꺼짐", "host": "on" }));
        assert_eq!(app_off.host_on, Some(true));
        assert_eq!(presence_color(false, &app_off), crate::theme::attention());

        let desk_up = row(serde_json::json!({ "state": "down", "reason": "연결 거부", "verdict": "카사텀 꺼짐", "desk": "up" }));
        assert_eq!(desk_up.host_on, Some(true), "a live screen service proves the machine is on");

        let unknown = row(serde_json::json!({ "state": "down", "reason": "연결 거부" }));
        assert!(offline_status(&unknown, None).starts_with("끊김 · 연결 거부 · "));
        assert_eq!(presence_color(true, &row(serde_json::json!({ "state": "up" }))), crate::theme::success());
        assert_eq!(presence_color(true, &row(serde_json::json!({ "state": "up", "verdict": "카사데스크 꺼짐" }))),
            crate::theme::attention());
    }

    #[test]
    fn web_shells_keep_only_windowless_shells_with_busy_first() {
        let rows = vec![
            serde_json::json!({ "id": "%3", "name": "나기" }),
            serde_json::json!({ "id": "web-b", "cwd": null, "job": null }),
            serde_json::json!({ "id": "web-a", "cwd": "/tmp", "job": "cargo" }),
            serde_json::json!({ "id": "web-c", "mirror_of": "맥미니" }),
        ];
        let shells = web_shells_of(&rows);
        assert_eq!(shells.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["web-a", "web-b"]);
        assert_eq!(shells[0].job.as_deref(), Some("cargo"));
        assert_eq!(shells[1].cwd, "");
    }

    #[test]
    fn closed_and_legacy_detached_sources_are_not_active() {
        for row in [serde_json::json!({"closed":true}), serde_json::json!({"detached":true})] {
            assert!(remote_pane_closed(&row));
        }
        assert!(!remote_pane_closed(&serde_json::json!({"closed":false, "undocked":true})));
        assert!(!remote_pane_closed(&serde_json::json!({"window":0})));
    }
}

/// `/term/panes` 행의 칸(백분율) → 0..1. 없거나 모양이 다르면 None.
pub(crate) fn row_rect(p: &serde_json::Value) -> Option<[f32; 4]> {
    let a = p.get("rect")?.as_array()?;
    if a.len() != 4 {
        return None;
    }
    let mut out = [0.0f32; 4];
    for (slot, v) in out.iter_mut().zip(a) {
        *slot = v.as_f64()? as f32 / 100.0;
    }
    Some(out)
}

fn row_tab_of(p: &serde_json::Value) -> Option<String> {
    p.get("tab_of").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Room identity comes from the source device, including for an existing mirror.
/// 이름은 원본 기기가 준 방 이름(`room_label`)이 먼저다 — pane 마다 폴더 꼬리로 지으면
/// 한 방의 탭들이 폴더가 달라 방 셋으로 갈라진다(2026-09-16 지적). 이전 버전 기기는 그 필드가
/// 없어 폴더 꼬리로 남되, 묶는 것은 `window` 번호가 한다.
pub(crate) fn remote_room(p: &serde_json::Value) -> String {
    let window = p.get("window").and_then(|v| v.as_u64());
    // 원본의 방 이름은 그쪽 사이드바 카드의 「이름 · 폴더」 그대로다 — 그 앞에 「방 N ·」을
    // 붙이면 본기기 카드와 모양이 갈린다(2026-09-16 지적 「똑같이 안 떠」).
    if let Some(label) = p.get("room_label").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return label.to_string();
    }
    let label = p.get("window_name").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
        .or_else(|| p.get("cwd").and_then(|v| v.as_str())
            .and_then(|s| s.rsplit('/').find(|s| !s.is_empty())));
    match (window, label) {
        (Some(w), Some(label)) => format!("방 {} · {label}", w + 1),
        (Some(w), None) => format!("방 {}", w + 1),
        (None, Some(label)) => label.to_string(),
        _ => String::new(),
    }
}

/// 스냅샷 행의 `link` — 없으면(아직 판정 전) 빈 기록.
pub(crate) fn machine_link(row: &serde_json::Value) -> state::MachineLink {
    let link = &row["link"];
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    state::MachineLink {
        reason: text(&link["reason"]),
        detail: text(&link["detail"]),
        last_ok_ms: link["last_ok_ms"].as_u64(),
        rooms: link["rooms"].as_u64().unwrap_or(0) as usize,
        gone: row["gone"].as_bool() == Some(true),
        views: 0,
        events: link["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| Some((e["at_ms"].as_u64()?, e["up"].as_bool()?, text(&e["reason"]))))
            .collect(),
        verdict: text(&link["verdict"]),
        verdict_note: text(&link["verdict_note"]),
        host_on: match (link["host"].as_str(), link["desk"].as_str()) {
            (Some("on"), _) | (_, Some("up")) => Some(true),
            (Some("off"), _) => Some(false),
            _ => None,
        },
    }
}

/// 기기 머리 아이콘의 점 — 다 켜짐(초록), 일부만 꺼짐·기기는 켜짐(노랑), 기기 꺼짐·모름(흐림). 늘 꺼져 있는 기기가
/// 빨간 점으로 남지 않게 꺼짐은 흐린 색이다.
pub(crate) fn presence_color(online: bool, link: &state::MachineLink) -> [u8; 4] {
    match (online, link.verdict.is_empty(), link.host_on) {
        (true, true, _) => crate::theme::success(),
        (true, false, _) | (false, _, Some(true)) => crate::theme::attention(),
        _ => crate::theme::text_mute(),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// epoch ms → 사람이 읽는 때. 하루 안이면 「15:32」, 그 전이면 「2일 전 15:32」.
pub(crate) fn clock_label(ms: u64) -> String {
    let hm = kasa_socket::tell::clock_hm(ms).unwrap_or_default();
    match now_ms().saturating_sub(ms) / (24 * 3600 * 1000) {
        0 => hm,
        days => format!("{days}일 전 {hm}"),
    }
}

/// 끊긴 기기의 한 줄 — 「끊김 · 이유 · 15:32」. 닿은 적이 없으면 시각 대신 그렇게 말한다.
pub(crate) fn offline_status(link: &state::MachineLink, ago_secs: Option<u64>) -> String {
    let reason = if link.reason.is_empty() { "이유 확인 중" } else { link.reason.as_str() };
    let when = match (link.last_ok_ms, ago_secs) {
        (Some(ms), _) => clock_label(ms),
        (None, Some(secs)) => clock_label(now_ms().saturating_sub(secs * 1000)),
        (None, None) => "닿은 적 없음".into(),
    };
    // 무엇이 꺼졌는지 알면 그것이 머리 줄이다 — 길의 이유는 본문과 기록 툴팁에 남는다.
    if !link.verdict.is_empty() {
        return format!("{} · {when}", link.verdict);
    }
    format!("끊김 · {reason} · {when}")
}

/// 끊긴 기기 본문 둘째 줄 — 마지막으로 닿은 때와, 그때 있던 방은 다시 붙으면 돌아온다는 것.
/// 기본 폭 240 에서 안 잘리게 짧게 쓴다.
pub(crate) fn offline_note(link: &state::MachineLink) -> String {
    if link.views > 0 {
        return format!("보기 방 {}개는 붙으면 다시 열려요", link.views);
    }
    let Some(ms) = link.last_ok_ms else { return "닿은 적 없음".into() };
    match link.rooms {
        n if n > 0 && !link.gone => format!("{}까지 · 방 {n}개는 붙으면 돌아와요", clock_label(ms)),
        _ => format!("{}까지 닿음", clock_label(ms)),
    }
}

/// 머리 줄에 올리면 뜨는 연결 기록 — 새 것이 위.
pub(crate) fn link_history(name: &str, link: &state::MachineLink) -> String {
    let mut out = format!("{name} 연결 기록");
    if !link.verdict.is_empty() {
        out.push_str(&format!("\n지금 {} · {}", link.verdict, link.verdict_note));
    }
    if link.events.is_empty() {
        out.push_str("\n아직 바뀐 적 없어요");
    }
    for (at, up, reason) in link.events.iter().take(8) {
        let what = if *up { reason.clone() } else { format!("끊김 · {reason}") };
        out.push_str(&format!("\n{} {what}", clock_label(*at)));
    }
    if !link.detail.is_empty() {
        out.push_str(&format!("\n원문: {}", link.detail));
    }
    out
}

/// `#RRGGBB` → RGBA. 원격 창구가 주는 학생색(header_color)과 같은 표기만 받는다.
/// 원격 거울 pane 의 **저쪽 사실** — (기계 라벨, 폴링 캐시의 그 pane 행). 이름·제목·
/// 상태가 로컬엔 없어(프로세스가 저쪽에서 돈다) 여기서 온다. 링크가 없거나 캐시에
/// 그 pane 이 없으면 None.
/// 하단바에 세울 기기 연결 한 줄. 명부 순서 그대로 — 끊긴 기기도 빼지 않고 센다.
#[derive(Clone)]
pub(crate) struct StatusLink {
    label: String,
    online: bool,
    /// 직통(그 기계에 바로) 인가 — 아니면 공용 관문을 거치는 중계다.
    direct: bool,
    rtt_ms: Option<u64>,
}

impl StatusLink {
    pub(crate) fn online(&self) -> bool {
        self.online
    }

    /// 좁을 때 — 이름 없이 경로와 숫자만.
    pub(crate) fn short(&self) -> String {
        if !self.online {
            return "끊김".into();
        }
        match self.rtt_ms {
            Some(ms) => format!("{} {ms}ms", if self.direct { "직통" } else { "중계" }),
            None => if self.direct { "직통".into() } else { "중계".into() },
        }
    }

    pub(crate) fn long(&self) -> String {
        match self.rtt_ms {
            Some(ms) => format!("{} {} {ms}ms", self.label, if self.direct { "직통" } else { "중계" }, ms = ms),
            None => format!("{} {}", self.label, if self.direct { "직통" } else { "중계" }),
        }
    }

    /// 0=나쁨(중계거나 느림) · 1=보통 · 2=좋음. 가장 나쁜 것이 위젯 색을 정한다.
    pub(crate) fn tone(&self) -> u8 {
        match self.rtt_ms {
            Some(ms) if !self.direct || ms >= 150 => 0,
            Some(ms) if ms >= 60 => 1,
            _ => if self.direct { 2 } else { 0 },
        }
    }
}

/// 하단바 한 칸에 들어갈 요약 — 기기 하나면 「직통 10ms」, 여럿이면 「직통 2·중계 1」, 끊긴 기기가
/// 있으면 「·끊김 1」. 이름은 팝오버가 말한다. 이름까지 쓰면 옆 위젯이 다 잘렸다(2026-09-17).
pub(crate) fn status_links_summary(links: &[StatusLink]) -> String {
    let up: Vec<&StatusLink> = links.iter().filter(|l| l.online).collect();
    let down = links.len() - up.len();
    let base = match up.as_slice() {
        [] => String::new(),
        [one] => one.short(),
        many => {
            let direct = many.iter().filter(|l| l.direct).count();
            let relayed = many.len() - direct;
            match (direct, relayed) {
                (d, 0) => format!("직통 {d}"),
                (0, r) => format!("중계 {r}"),
                (d, r) => format!("직통 {d}·중계 {r}"),
            }
        }
    };
    match (base.is_empty(), down) {
        (_, 0) => base,
        (true, n) => format!("끊김 {n}"),
        (false, n) => format!("{base}·끊김 {n}"),
    }
}

/// 다른 기기들의 연결 상태 — 끊긴 기기와 명부에서 빠져 이유만 남은 기기까지.
///
/// 하단바가 그림마다 부른다. 명부 스냅샷은 기기마다 칸 목록까지 JSON 으로 다시 짓는 일이라 공짜가 아니다
/// (창이 많은 앱에서 그리기 시간의 한 몫이었다, 2026-10-21) — 폴링 박자보다 잦을 까닭이 없어 잠깐 들고 있는다.
pub(crate) fn status_links() -> Vec<StatusLink> {
    const KEEP: std::time::Duration = std::time::Duration::from_millis(500);
    thread_local! {
        static LAST: std::cell::RefCell<Option<(std::time::Instant, Vec<StatusLink>)>> = const { std::cell::RefCell::new(None) };
    }
    if let Some(links) = LAST.with(|l| l.borrow().as_ref().filter(|(at, _)| at.elapsed() < KEEP).map(|(_, v)| v.clone())) {
        return links;
    }
    let links: Vec<StatusLink> = kasa_device::machines::snapshot_shared().iter()
        .map(|m| StatusLink {
            label: m["label"].as_str().unwrap_or("기기").to_string(),
            online: m["online"].as_bool() == Some(true),
            direct: m["online_via"].as_str() == Some("direct"),
            rtt_ms: m["rtt_ms"].as_u64(),
        })
        .collect();
    LAST.with(|l| *l.borrow_mut() = Some((std::time::Instant::now(), links.clone())));
    links
}

pub(crate) fn remote_pane_facts(id: &str) -> Option<(String, serde_json::Value)> {
    let info = kasa_remote::remote::remote_info(id)?;
    let label = kasa_device::machines::label_for_base(&info.base).unwrap_or_else(|| {
        if info.label.is_empty() { info.base.clone() } else { info.label.clone() }
    });
    let snap = kasa_device::machines::snapshot_shared();
    let m = snap
        .iter()
        .find(|v| v.get("label").and_then(|l| l.as_str()) == Some(label.as_str()))?;
    let mut row = m
        .get("panes")?
        .as_array()?
        .iter()
        .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(info.remote_id.as_str()))?
        .clone();
    // pane 번호는 그 기계가 재시작하면 재사용된다 — 거울이 아는 surface_key 와 다르면 지금
    // 그 번호에 앉은 건 남이다(2026-09-17: 죽은 셸의 거울이 니지로 둔갑해 「탭」이 됐다).
    // `legacy:%N` 은 열쇠가 아니라 「옛 기록이라 열쇠를 모른다」는 자리표시다 — 대조하면 멀쩡한
    // 자기 pane 을 남으로 본다(2026-09-17: 재시작 뒤 옛 `to` 링크가 정리 후보에서 빠졌다).
    if let (Some(mine), Some(theirs)) = (
        kasa_remote::remote::remote_surface_key(id).filter(|k| !k.starts_with("legacy:")),
        row.get("surface_key").and_then(|v| v.as_str()),
    ) {
        if mine != theirs {
            return None;
        }
    }
    if m.get("online").and_then(|v| v.as_bool()) != Some(true) {
        row["status"] = serde_json::json!("unknown");
        row["attention_kind"] = serde_json::Value::Null;
        row["kind"] = serde_json::Value::Null;
        row["status_reason"] = serde_json::Value::Null;
    }
    Some((label, row))
}

impl App {
    /// 이사 칼럼 데이터를 다시 조립한다. 탭이 보일 때만, 1초 스로틀 —
    /// 기계 쪽은 폴링 캐시(`machines::snapshot`)라 읽기 자체는 공짜다.
    pub(crate) fn refresh_machines_col(&mut self) {
        // Source layout changes never add viewers automatically. Each device
        // keeps its own layout; existing mirrors reconnect independently.
        // 다시 열 보기 방이 남았으면 칸이 접혀 있어도 기기 목록을 읽는다 — 그 목록에서 방을 찾는다.
        if !self.machines_section_active() && !self.has_pending_view_rooms() {
            return;
        }
        let generation = kasa_device::machines::generation();
        if generation == self.info.machines_col.last_generation
            && self
                .info
                .machines_col
                .last_refresh
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1))
        {
            return;
        }
        self.info.machines_col.last_refresh = Some(std::time::Instant::now());
        self.info.machines_col.last_generation = generation;

        // 로컬 pane 들 — claude 가 붙어 학생이 앉은 자리만(사이드바와 같은 기준).
        let mut pane_ids: Vec<String> = self.pty.keys().cloned().collect();
        pane_ids.sort_by_key(|s| s.trim_start_matches('%').parse::<u64>().unwrap_or(u64::MAX));
        // 방(윈도우) 매핑 스냅샷 — 같은 방 학생을 이어 앉히고 머리줄을 그리는 재료.
        let pane_window: std::collections::HashMap<String, usize> =
            self.ws.lock().unwrap().pane_window.clone();
        let room_of = |w: usize| -> String {
            self.window_name_override
                .get(&w)
                .cloned()
                .or_else(|| {
                    // `window_labels.0`(OSC 타이틀)은 안 쓴다 — 사이드바와 같은 규칙:
                    // 셸만 떠 있으면 방마다 똑같이 `zsh` 가 된다. 손수 붙인 이름,
                    // 없으면 작업 폴더 꼬리가 방을 실제로 가른다.
                    let (_, cwd) = self.window_labels.get(w)?;
                    let tail = cwd.rsplit('/').next().unwrap_or(cwd);
                    (!tail.is_empty()).then(|| tail.to_string())
                })
                .unwrap_or_else(|| format!("방 {}", w + 1))
        };
        // (방 인덱스, 행) 으로 모아 방 순서로 이어 앉힌다 — pane 번호 순서만으로는
        // 방이 섞여, 머리줄 하나 아래 남의 방 학생이 선다.
        let mut locals: Vec<(usize, state::MachinesColRow)> = Vec::new();
        // 라벨 → (원격 surface id 집합, 이사 간 학생 행들). 원격 목록에서 미러와
        // 같은 pane 을 두 번 세우지 않기 위한 대조표다.
        let mut mirrored: std::collections::HashMap<
            String,
            (
                std::collections::HashSet<String>,
                Vec<state::MachinesColRow>,
            ),
        > = std::collections::HashMap::new();
        for id in &pane_ids {
            // Hidden PTYs keep running for revival, including mirror parsers.
            // They are not open local rows or representatives of source rows.
            if !pane_window.contains_key(id) {
                continue;
            }
            // 원격 거울은 claude 가 저쪽에서 돌아 로컬 관문(pane_claude_ready·에이전트
            // 감지)에 걸린다 — 링크가 있으면 그 자체로 학생 자리다. 이름·상태는 폴링
            // 캐시의 저쪽 행에서(2026-09-07 지적 「맥미니에서 여기로 옮기는 것도 없어」
            // — 이 관문 탓에 거울이 데려오기 목록에 안 섰다).
            let facts = remote_pane_facts(id);
            let remote = kasa_remote::remote::remote_info(id);
            if remote.is_none() && !self.pane_claude_ready(id) {
                continue;
            }
            // 저쪽 pane 이 그 자체로 거울(우리 pane 을 비추는 창)이면 거울의 거울이다 — 그 기계
            // 절에 「맥북」 방이 서서 우리 자신을 되비추던 것(2026-09-16 지적).
            if facts.as_ref().is_some_and(|(_, row)| row.get("mirror_of").and_then(|v| v.as_str()).is_some()) {
                continue;
            }
            let remote_str = |k: &str| {
                facts
                    .as_ref()
                    .and_then(|(_, r)| r.get(k).and_then(|v| v.as_str()))
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            let Some(name) = remote_str("name").or_else(|| self.pane_character_if_known(id))
                .or_else(|| remote.as_ref().map(|_| String::new())) else {
                continue;
            };
            let win = pane_window.get(id).copied().unwrap_or(self.active_window);
            let closed = facts.as_ref().is_some_and(|(_, row)| remote_pane_closed(row));
            let row = state::MachinesColRow {
                background: facts.as_ref().is_some_and(|(_, row)| crate::agent_state::row_background(row)),
                behind: facts.as_ref().and_then(|(_, row)| crate::agent_state::Behind::of_row(row)),
                done_until_ms: facts.as_ref().and_then(|(_, row)| row["response_end"]["done_until_ms"].as_u64()),
                pane: id.clone(),
                remote_id: remote.as_ref().map(|i| i.remote_id.clone()).unwrap_or_default(),
                remote_cwd: remote_str("cwd").unwrap_or_default(),
                name,
                // 거울이면 저쪽이 하던 일 제목 — 로컬 라벨은 이쪽 폴더라 「무엇을 하나」를
                // 못 말한다(Info 「다른 기계」 pane 목록이 이 값을 그대로 쓴다).
                title: remote_str("title").unwrap_or_else(|| self.pane_row_label(id)),
                status: remote_str("status").or_else(|| self
                    .pane_activity
                    .get(id)
                    .map(|v| v.status.clone()))
                    .unwrap_or_default(),
                room: if closed { "닫힌 pane · 되살리기 대기".into() }
                    else { facts.as_ref().map(|(_, p)| remote_room(p)).unwrap_or_else(|| room_of(win)) },
                closed,
                rect: facts.as_ref().and_then(|(_, p)| row_rect(p)),
                window: facts.as_ref().and_then(|(_, p)| p.get("window").and_then(|v| v.as_u64())),
                tab_of: facts.as_ref().and_then(|(_, p)| row_tab_of(p)),
                // 칸이 없는 이전 버전 기계는 판정 이유로 가른다 — 거울 판정과 같은 창구
                // (`wait_kind_of_row`)를 써야 목록과 헤더가 같은 답을 낸다.
                error: remote_str("error").or_else(|| self
                    .pane_activity
                    .get(id)
                    .filter(|_| remote.is_none())
                    .and_then(|v| v.stalled.clone())),
                attention_kind: facts
                    .as_ref()
                    .and_then(|(_, r)| crate::agent_state::wait_kind_of_row(r))
                    .map(|k| k.as_str().to_string())
                    .or_else(|| match self.pane_activity.get(id).filter(|_| remote.is_none()).map(|v| &v.state) {
                        Some(crate::agent_state::AgentState::Waiting { kind, .. }) => {
                            Some(kind.as_str().to_string())
                        }
                        _ => None,
                    }),
                program: facts.as_ref().and_then(|(_, r)| crate::pane_program::row_program(r)),
                surface_key: facts.as_ref().and_then(|(_, r)| r["surface_key"].as_str()).map(str::to_string),
            };
            match remote {
                Some(info) => {
                    let label = if let Some(label) = kasa_device::machines::label_for_base(&info.base) {
                        label
                    } else if info.label.is_empty() {
                        info.base.clone()
                    } else {
                        info.label.clone()
                    };
                    let slot = mirrored.entry(label).or_default();
                    slot.0.insert(info.remote_id.clone());
                    slot.1.push(row);
                }
                None => locals.push((win, row)),
            }
        }
        locals.sort_by_key(|(w, _)| *w);
        let locals: Vec<state::MachinesColRow> = locals.into_iter().map(|(_, r)| r).collect();

        // 기계 섹션 — 폴링 캐시 스냅샷을 그대로 편다.
        let mut machines: Vec<state::MachinesColMachine> = kasa_device::machines::snapshot_shared()
            .iter()
            .filter_map(|m| {
                let label = m.get("label")?.as_str()?.to_string();
                let (mirror_ids, mirror_rows) = mirrored.remove(&label).unwrap_or_default();
                // 같은 원본 pane 을 비추는 거울이 둘이면(보기 창 둘·재시작 뒤 번호 재사용) 한 줄만
                // 세운다 — 둘 다 세우면 카드가 같은 사람을 탭으로 접는다. 원본을 아는 쪽이 대표.
                let mirror_rows = {
                    let mut kept: Vec<state::MachinesColRow> = Vec::new();
                    for row in mirror_rows {
                        match kept.iter_mut().find(|k| !k.remote_id.is_empty() && k.remote_id == row.remote_id) {
                            Some(k) => {
                                if k.window.is_none() && row.window.is_some() { *k = row; }
                            }
                            None => kept.push(row),
                        }
                    }
                    kept
                };
                let panes = m.get("panes").and_then(|p| p.as_array());
                // 그 기계에서 닫힌 pane(되살리기 대열) — 화면에 없는 학생을 목록에 세우면
                // 「하나도 없는데 왜 뜨나」가 된다(2026-09-07 지적). 개수만 남긴다.
                let closed = panes
                    .map(|arr| arr.iter().filter(|p| remote_pane_closed(p)).count())
                    .unwrap_or(0);
                let web_shells = panes.map(|arr| web_shells_of(arr)).unwrap_or_default();
                let remote = panes
                    .map(|arr| {
                        // (원격 방 인덱스, 행) — 로컬과 같은 이유로 방 순서로 이어 앉힌다.
                        // 거울 자리와 그 탭들은 그 기계의 「보기 창」이다 — 원본 기기 절에서 이미
                        // 보이므로 여기엔 안 세운다(방째 빠진다).
                        let mirror_outers: std::collections::HashSet<&str> = arr
                            .iter()
                            .filter(|p| p.get("mirror_of").and_then(|v| v.as_str()).is_some())
                            .filter_map(|p| p.get("id").and_then(|v| v.as_str()))
                            .collect();
                        let mut rows: Vec<(u64, state::MachinesColRow)> = arr
                            .iter()
                            .filter_map(|p| {
                                if p.get("mirror_of").and_then(|v| v.as_str()).is_some() {
                                    return None; // A viewer is listed under its source device.
                                }
                                if row_tab_of(p).is_some_and(|outer| mirror_outers.contains(outer.as_str())) {
                                    return None;
                                }
                                let rid = p.get("id").and_then(|v| v.as_str()).unwrap_or("");
                                if mirror_ids.contains(rid) {
                                    return None; // 이사 간 학생의 원격 반쪽 — 미러 행이 대표한다.
                                }
                                if remote_pane_closed(p) {
                                    return None;
                                }
                                // 헤드리스 웹 셸(`web-…`)은 그 기계 화면의 방이 아니다 —
                                // 「이름 없는 캐릭터」로 서서 누를 것도 없던 줄.
                                if !rid.starts_with('%') {
                                    return None;
                                }
                                let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
                                let win = p.get("window").and_then(|v| v.as_u64());
                                let cwd = p
                                    .get("cwd")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                // 방 이름은 폴더 꼬리(사이드바 규칙과 같은 원천) — cwd 를
                                // 안 주는 옛 창구에서는 방 번호로 물러선다.
                                let room = remote_room(p);
                                Some((
                                    win.unwrap_or(u64::MAX),
                                    state::MachinesColRow {
                                        background: crate::agent_state::row_background(p),
                                        behind: crate::agent_state::Behind::of_row(p),
                                        done_until_ms: p["response_end"]["done_until_ms"].as_u64(),
                                        pane: String::new(), // 로컬 자리가 없다 — 데려오기 대상이 못 된다.
                                        // GUI pane(`%…`)만 거울 대상이다 — 헤드리스 웹 셸은
                                        // 그 기계 화면의 방이 아니다.
                                        remote_id: rid.starts_with('%').then(|| rid.to_string()).unwrap_or_default(),
                                        remote_cwd: cwd,
                                        name: name.to_string(),
                                        title: p
                                            .get("title")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string(),
                                        status: p
                                            .get("status")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string(),
                                        room,
                                        closed: false,
                                        rect: row_rect(p),
                                        window: win,
                                        tab_of: row_tab_of(p),
                                        attention_kind: crate::agent_state::wait_kind_of_row(p)
                                            .map(|k| k.as_str().to_string()),
                                        error: p.get("error").and_then(|v| v.as_str())
                                            .filter(|s| !s.is_empty()).map(str::to_string),
                                        program: crate::pane_program::row_program(p),
                                        surface_key: p["surface_key"].as_str().map(str::to_string),
                                    },
                                ))
                            })
                            .collect();
                        rows.sort_by_key(|(w, _)| *w);
                        rows.into_iter().map(|(_, r)| r).collect()
                    })
                    .unwrap_or_default();
                Some(state::MachinesColMachine {
                    label,
                    online: m.get("online").and_then(|v| v.as_bool()).unwrap_or(false),
                    ago_secs: m.get("ago_secs").and_then(|v| v.as_u64()),
                    outdated: m.get("sync_capable").and_then(|v| v.as_bool()) == Some(false),
                    mirrored: mirror_rows,
                    remote,
                    closed,
                    web_shells,
                    link: machine_link(&m),
                })
            })
            .collect();
        self.info.machines_col.locals = locals;
        self.info.machines_col.local_web_shells = local_web_shells();
        for machine in &mut machines {
            machine.link.views = self.pending_view_count(&machine.label);
        }
        self.info.machines_col.machines = machines;
    }

    /// 데려오기(migrate_pane_back)의 진행 한 줄 — 그쪽은 아직 GUI 스레드 동기라
    /// 이걸 안 부르면 끝날 때까지 화면이 얼어붙은 채 무소식이다. 보내기는 워커로
    /// 넘어가 `migrate_stage` 가 대신한다(2026-09-07).
    pub(crate) fn migrate_progress(&mut self, pane: &str, msg: String) {
        self.set_toast(format!("이사 — {msg}"));
        self.info.machines_col.busy = Some((pane.to_string(), msg));
        self.chrome_dirty = true;
        self.render_frame();
    }

    /// 이사 칼럼 클릭 — 버튼에 맞으면 이사를 실행하고 true.
    ///
    /// 이사는 이 자리(GUI 스레드)에서 동기로 돈다 — CLI·쿠모 경로도 결국 GUI
    /// 이벤트로 위임돼 같은 스레드에서 돌므로, 어는 정도는 기존과 같다. 대신
    /// 시작 전에 「이사 중」 상태를 한 프레임 그려 둔다.
    pub(crate) fn machines_col_click(&mut self, cx: f32, cy: f32) -> bool {
        let hit = self
            .info
            .machines_col
            .btn_rects
            .iter()
            .find(|(_, (x, y, w, h))| cx >= *x && cx <= *x + *w && cy >= *y && cy <= *y + *h)
            .map(|(b, _)| b.clone());
        let Some(btn) = hit else { return false };
        self.machines_col_act(btn)
    }

    /// 카사텀 창이 지금 떠 있는 화면의 논리 사각형 `(x, y, w, h)`. 다른 앱 창을
    /// 「보이는 자리」로 옮길 때 쓴다 — 사람이 보고 있는 화면은 이 창이 있는 화면이다.
    ///
    /// 논리 좌표로 돌려준다(Accessibility 가 그 단위로 말한다). 화면마다 배율이 다르면
    /// 원점이 조금 어긋날 수 있지만, 「어느 화면인가」를 가리는 데는 넉넉하다.
    pub(crate) fn visible_monitor_rect(&self) -> Option<(f64, f64, f64, f64)> {
        let mon = self.window.as_ref()?.current_monitor()?;
        let sf = mon.scale_factor();
        let pos = mon.position().to_logical::<f64>(sf);
        let size = mon.size().to_logical::<f64>(sf);
        Some((pos.x, pos.y, size.width, size.height))
    }

    /// 그 기기 화면을 따로 띄우는 보기 앱(KasaDesk)으로 연다 — 이 앱이 다시 떠도 화면이 이어진다(docs/screen-service-split.md
    /// 「보기 앱」). 보기 앱이 안 깔렸으면 공식 피드에서 받아 깔고 연다. 깔 수 없는 실행(검증·리그)이나 깔기·띄우기가 실패하면
    /// 이 창의 화면 칸으로 연다(`screen_stream`, docs/screen-stream.md).
    fn open_screen_mirror(&mut self, label: &str) {
        self.info.machine_menu = None;
        if kasa_device::machines::find(label).is_none() {
            self.set_toast(format!("{label} 을(를) 기기 명부에서 못 찾았어요"));
            return;
        }
        if crate::screen_stream::desk_path().is_none() && crate::screen_stream::can_install_desk() {
            let (proxy, target) = (self.proxy.clone(), label.to_string());
            let spawned = std::thread::Builder::new().name("kasadesk-install".into()).spawn(move || {
                let result = crate::screen_stream::install_desk();
                let _ = proxy.send_event(UserEvent::DeskInstalled { label: target, result });
            });
            if spawned.is_ok() {
                self.set_toast(format!("화면 보기 앱 KasaDesk 를 받아 깔고 있어요 — 다 깔리면 {label} 화면을 열어요"));
                return;
            }
        }
        match crate::screen_stream::open_in_desk(label) {
            Ok(()) => return,
            Err(e) => eprintln!("[screen-stream] 보기 앱으로 못 열어 화면 칸으로: {e}"),
        }
        self.open_screen_tab(label);
    }

    fn open_screen_tab(&mut self, label: &str) {
        let Some(machine) = kasa_device::machines::find(label) else { return };
        if !self.open_screen_pane(label, &machine.base) {
            self.set_toast("화면 칸을 못 열었어요".to_string());
        }
    }

    /// 보기 앱 깔기가 끝났다 — 그 기기를 보기 앱으로 열고, 못 깔았거나 못 띄우면 화면 칸으로.
    pub(crate) fn desk_installed(&mut self, label: &str, result: Result<String, String>) {
        match result.and_then(|version| crate::screen_stream::open_in_desk(label).map(|()| version)) {
            Ok(version) => self.set_toast(format!("KasaDesk {version} 를 깔았어요 — 화면 보기는 이제 KasaDesk 로 떠요")),
            Err(e) => {
                eprintln!("[screen-stream] 보기 앱 깔기·띄우기 실패 — 화면 칸으로: {e}");
                self.set_toast(format!("KasaDesk 를 못 열었어요 — {e}. 이번엔 화면 칸으로 열어요"));
                self.open_screen_tab(label);
            }
        }
        self.chrome_dirty = true;
        self.render_frame();
    }

    /// 메뉴 항목 하나를 실행한다. 학생 줄 우클릭 메뉴(보내기·데려오기)도 여기로
    /// 온다 — 이사의 busy·note·토스트 규칙이 한 곳에 있어야 두 메뉴가 같이 논다.
    pub(crate) fn machines_col_act(&mut self, btn: state::MachinesColBtn) -> bool {
        if let state::MachinesColBtn::ScreenMirror { label } = &btn {
            self.open_screen_mirror(label);
            return true;
        }
        if let state::MachinesColBtn::HideDevice { label } = &btn {
            self.hide_sidebar_device(label);
            return true;
        }
        if self.info.machines_col.busy.is_some() {
            return true; // 한 번에 하나 — 이사 중 클릭은 삼킨다.
        }
        if let state::MachinesColBtn::Unfold { label } = &btn {
            // 이사(pane 단위)와 달리 기계 단위라 busy(pane 키) 대열엔 안 태운다 —
            // GUI 스레드 동기 실행이라 도는 동안 다른 클릭이 끼어들 수도 없다.
            // 진행 토스트·최종 토스트는 엔진(unfold_machine)이 직접 띄운다.
            let label = label.clone();
            if let Err(e) = self.unfold_machine(&label) {
                self.set_toast(format!("펼치기 실패 — {e:#}"));
            }
            self.info.machines_col.last_refresh = None; // 새 거울들을 바로 읽게.
            self.chrome_dirty = true;
            self.render_frame();
            return true;
        }
        if let state::MachinesColBtn::Mirror {
            label,
            remote_id,
            name,
            cwd,
        } = &btn
        {
            let (label, rid, name, cwd) = (label.clone(), remote_id.clone(), name.clone(), cwd.clone());
            self.set_toast(format!("{name} 거울 여는 중 — {}, 이 pane 의 탭으로", crate::render::pane_identity::device_name(&label)));
            self.render_frame();
            match self.mirror_remote_pane(&label, &rid, &name, &cwd) {
                Ok(_) => self.set_toast(format!("{name} 거울 — {} 의 화면을 이 pane 의 탭으로 열었다", crate::render::pane_identity::device_name(&label))),
                Err(e) => self.set_toast(format!("거울 실패 — {e:#}")),
            }
            self.info.machines_col.last_refresh = None; // 새 거울을 바로 읽게.
            self.chrome_dirty = true;
            self.render_frame();
            return true;
        }
        let (pane, going) = match &btn {
            state::MachinesColBtn::Send { pane, label } => {
                (pane.clone(), format!("{label}(으)로 보내는 중…"))
            }
            state::MachinesColBtn::Bring { pane } => (pane.clone(), "데려오는 중…".to_string()),
            state::MachinesColBtn::ScreenMirror { .. }
            | state::MachinesColBtn::HideDevice { .. }
            | state::MachinesColBtn::Unfold { .. }
            | state::MachinesColBtn::Mirror { .. } => {
                unreachable!("위에서 return")
            }
        };
        self.info.machines_col.busy = Some((pane.clone(), going.clone()));
        self.info.machines_col.note = None;
        self.set_toast(format!("이사 — {going}"));
        self.chrome_dirty = true;
        self.render_frame();
        let outcome = match btn {
            state::MachinesColBtn::ScreenMirror { .. }
            | state::MachinesColBtn::HideDevice { .. }
            | state::MachinesColBtn::Unfold { .. }
            | state::MachinesColBtn::Mirror { .. } => {
                unreachable!("위에서 return")
            }
            state::MachinesColBtn::Send { pane, label } => (|| -> anyhow::Result<String> {
                let m = kasa_device::machines::find(&label).ok_or_else(|| {
                    anyhow::anyhow!("기계 {label} 를 명부에서 못 찾았다 — machines.json 확인")
                })?;
                // cwd 는 명부 roots 로 매핑 — 규칙이 없으면 막고 이유를 말한다
                // (HTTP 버전 pane_migrate_handler 와 같은 정책).
                let local = self
                    .pty
                    .get(&pane)
                    .and_then(|s| crate::session::migration_cwd(s, &pane));
                let remote_cwd = match &local {
                    Some(l) => Some(
                        kasa_device::machines::map_local_to_remote(&m, &l.to_string_lossy())
                            .ok_or_else(|| {
                                anyhow::anyhow!(
                                    "{} 를 {label} 경로로 못 옮겼다 — machines.json roots 에 규칙을",
                                    l.display()
                                )
                            })?,
                    ),
                    None => None,
                };
                self.migrate_pane(&pane, &m.base, remote_cwd.as_deref(), false, None)
            })(),
            state::MachinesColBtn::Bring { pane } => self.migrate_pane_back(&pane, None, false),
        };
        // 보내기는 워커로 넘어갔다 — busy·note 는 migrate_finish 가 끝에서 정리한다.
        // 예약·검사 실패·데려오기(아직 동기)만 여기서 마무리한다.
        if outcome.is_ok() && self.migrate_running(&pane) {
            if let Ok(msg) = outcome {
                self.set_toast(msg);
            }
            self.chrome_dirty = true;
            return true;
        }
        self.info.machines_col.busy = None;
        match outcome {
            Ok(msg) => {
                self.info.machines_col.note = Some((pane, true, msg.clone()));
                self.set_toast(msg);
            }
            Err(e) => {
                let why = format!("{e:#}");
                self.info.machines_col.note = Some((pane, false, why.clone()));
                self.set_toast(format!("이사 실패 — {why}"));
            }
        }
        self.info.machines_col.last_refresh = None; // 다음 틱에 바로 새 배치를 읽게.
        true
    }
}
