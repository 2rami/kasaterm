//! Backend impl that bridges agent-socket to this binary's TmuxSession.
//!
//! The single-pane PoC reports a fixed workspace + surface id ("local-0"
//! / "pane-0") because we only own one tmux pane in this binary. Once
//! kasaterm grows multi-pane support the surface ids
//! become real tmux `@N` strings and `list_surfaces` returns one entry
//! per actually-open pane.

use anyhow::Result;
use kasa_bridge::{Layout, TmuxSession};
use kasa_socket::backend::{
    Backend, PaneActivity, PaneBlock, PaneRect, RecentSession, SessionsInfo, SplitDirection,
    SubagentInfo, SurfaceInfo, TranscriptChunk, WorkspaceInfo,
};
use kasa_socket::sessions::{is_uuid, recent_sessions_here, session_jsonl_path};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use crate::transcript::{snapshot_from_tail, CodexRolloutSnapshot};
use crate::{PaneStatus, UserEvent, Workspace};
use winit::event_loop::EventLoopProxy;

/// 폰·웹에서 연 헤드리스 셸(`http.rs` 가 `web-<uuid>` 로 만든다). 창이 없고 `keep` 이 붙든다.
fn is_web_shell(surface_id: &str) -> bool {
    surface_id.starts_with("web-")
}

/// 웹 셸의 `keep` 을 놓고 셸이 실제로 사라질 때까지 본다. 창만 걷고 ok 를 주면 셸은 계속 돌고
/// 부른 쪽(정리 기능)은 끝난 줄 알았다(2026-09-28). 열린 폰·웹 화면처럼 아직 누가 잡고 있으면
/// 실패로 답한다 — 끝나지 않은 것을 끝났다고 하지 않는다. `keep` 은 그때도 놓으므로 마지막
/// 화면이 닫히는 순간 셸이 끝난다.
pub(crate) fn release_web_shell(surface_id: &str, wait: std::time::Duration) -> Result<()> {
    kasa_pty::release_session(surface_id);
    let deadline = std::time::Instant::now() + wait;
    while kasa_pty::lookup_session(surface_id).is_some() {
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "{surface_id} 셸은 아직 살아 있다 — 열린 폰·웹 화면이 붙들고 있다. 붙들어 두기는 풀었으니 그 화면이 닫히면 함께 끝난다"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}

/// 원격 거울 pane 의 보드 판정 이유. 세는 쪽(사이드바 현황 줄)이 이것으로 거울을 빼야
/// 원본 기기 줄과 같은 학생을 두 번 세지 않는다.
pub(crate) const REMOTE_MIRROR_REASON: &str = "remote mirror; observe agent on its source machine";
const FIXED_WORKSPACE_ID: &str = "local-0";
const FIXED_SURFACE_ID: &str = "pane-0";

pub struct TmuxBackend {
    tmux: Arc<TmuxSession>,
}

impl TmuxBackend {
    pub fn new(tmux: Arc<TmuxSession>) -> Self {
        Self { tmux }
    }
}

impl Backend for TmuxBackend {
    fn list_workspaces(&self) -> Result<Vec<WorkspaceInfo>> {
        Ok(vec![WorkspaceInfo {
            id: FIXED_WORKSPACE_ID.into(),
            name: "kasaterm".into(),
        }])
    }

    fn current_workspace(&self) -> Result<Option<WorkspaceInfo>> {
        Ok(Some(WorkspaceInfo {
            id: FIXED_WORKSPACE_ID.into(),
            name: "kasaterm".into(),
        }))
    }

    fn list_surfaces(&self) -> Result<Vec<SurfaceInfo>> {
        Ok(vec![SurfaceInfo {
            id: FIXED_SURFACE_ID.into(),
            workspace_id: FIXED_WORKSPACE_ID.into(),
            title: None,
            cwd: None,
            character: None,
        }])
    }

    fn focus_surface(&self, _surface_id: &str) -> Result<()> {
        // Single pane — no-op. Multi-pane phase will route to tmux's
        // `select-pane -t <id>`.
        Ok(())
    }

    fn split_surface(
        &self,
        direction: SplitDirection,
        focus: bool,
        _from: Option<&str>,
    ) -> Result<SurfaceInfo> {
        // tmux 백엔드는 늘 현재 pane 을 쪼갠다 — 대상 지정은 로컬 PTY 경로만.
        // tmux's split-window takes -h for horizontal split, -v for
        // vertical. cmux's direction terminology is what *cell rows*
        // grow into — right/left are horizontal splits, up/down are
        // vertical. -b prepends the new pane before the current one,
        // which matches cmux's "left" / "up" semantics. `-d` keeps focus
        // on the current pane (no-focus default); omit it to follow.
        let base = match direction {
            SplitDirection::Right => "split-window -h",
            SplitDirection::Left => "split-window -hb",
            SplitDirection::Down => "split-window -v",
            SplitDirection::Up => "split-window -vb",
            // tmux 백엔드는 pane 픽셀 크기를 우리가 모른다(tmux 가 레이아웃 주인).
            // 종횡비 판정은 로컬 PTY 경로 전용이라 여기선 가로로 떨어진다 — 창이
            // 대개 가로로 넓으니 옛 기본과 같은 결과다.
            SplitDirection::Auto => "split-window -h",
        };
        let cmd = if focus {
            base.to_string()
        } else {
            format!("{base} -d")
        };
        self.tmux.send_cmd(&cmd)?;
        // We don't have a way to get the new pane's tmux id back
        // synchronously yet — control-mode reports it via a layout-change
        // event which the host's flusher thread receives. For the PoC
        // return a placeholder that the caller can correlate later.
        Ok(SurfaceInfo {
            id: "pane-new".into(),
            workspace_id: FIXED_WORKSPACE_ID.into(),
            title: None,
            cwd: None,
            character: None,
        })
    }

    fn send_text(&self, _surface_id: Option<&str>, text: &str) -> Result<()> {
        // Single pane — surface_id ignored. Send as a hex-encoded
        // payload so newlines and escape sequences pass through tmux's
        // send-keys without quoting drama.
        let hex: String = text
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        self.tmux.send_keys_hex(None, &hex)
    }

    fn send_key(&self, _surface_id: Option<&str>, key: &str) -> Result<()> {
        // Map cmux's symbolic key names to the byte sequences a terminal
        // emulator emits. Anything unknown gets forwarded as a literal
        // string so clients can send single characters via send_key too.
        let bytes = key_to_bytes(key);
        let hex: String = bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        self.tmux.send_keys_hex(None, &hex)
    }

    fn close_surface(&self, _surface_id: &str) -> Result<()> {
        anyhow::bail!("close_surface not supported on the tmux backend")
    }

    fn rename_surface(&self, _surface_id: &str, _title: &str) -> Result<()> {
        anyhow::bail!("rename_surface not supported on the tmux backend")
    }

    fn set_color(&self, _surface_id: &str, _color: [u8; 4]) -> Result<()> {
        anyhow::bail!("set_color not supported on the tmux backend")
    }

    fn swap_surfaces(&self, _a: &str, _b: &str) -> Result<()> {
        anyhow::bail!("swap_surfaces not supported on the tmux backend")
    }

    fn settings_action(
        &self,
        action: &str,
        id: Option<&str>,
        label: Option<&str>,
    ) -> Result<serde_json::Value> {
        let id = id.unwrap_or_default();
        match action {
            "onboarding-state" => Ok(crate::settings::onboarding_state_json()),
            "skip-onboarding" => {
                crate::onboarding::skip().map_err(anyhow::Error::msg)?;
                Ok(serde_json::json!({ "ok": true, "close": true, "completed": true }))
            }
            "complete-onboarding" => {
                let provider = (!id.is_empty()).then_some(id);
                if let Some(provider) = provider {
                    if crate::settings::onboarding_provider_logged_in(provider) != Some(true) {
                        anyhow::bail!("먼저 로그인해 주세요");
                    }
                }
                crate::onboarding::complete(provider).map_err(anyhow::Error::msg)?;
                Ok(serde_json::json!({ "ok": true, "close": true, "completed": true }))
            }
            "terminal-profile-import" => {
                crate::onboarding::apply_terminal_profile(id).map_err(anyhow::Error::msg)?;
                crate::theme::apply_from_settings();
                Ok(serde_json::json!({
                    "ok": true,
                    "restart_required": crate::onboarding::font_restart_required(),
                }))
            }
            "font-family" => {
                crate::onboarding::apply_font_family(id).map_err(anyhow::Error::msg)?;
                Ok(serde_json::json!({ "ok": true, "restart_required": true }))
            }
            "font-path" => {
                crate::onboarding::apply_font_path(label.unwrap_or_default())
                    .map_err(anyhow::Error::msg)?;
                Ok(serde_json::json!({ "ok": true, "restart_required": true }))
            }
            "default-shell" => {
                let path =
                    crate::onboarding::apply_default_shell(id).map_err(anyhow::Error::msg)?;
                Ok(serde_json::json!({ "ok": true, "path": path }))
            }
            _ => anyhow::bail!("settings_action unsupported on the tmux backend"),
        }
    }
}

/// Local PTY-mode cmux socket backend. The socket server (claude tmux shim,
/// kasaterm-cli, pane collab) runs on its own thread and can't touch
/// `App.pty` (a plain HashMap, not Arc<Mutex>), so every pane write / split /
/// focus is routed to the GUI thread through the EventLoopProxy.
pub struct PtyBackend {
    proxy: EventLoopProxy<UserEvent>,
    ws: Arc<Mutex<Workspace>>,
    /// surface_id → claude transcript path (hook-driven via `bind_transcript`).
    /// The single source of truth for the board: `collab_board` reads each
    /// pane's transcript tail *on demand* (pull) — there is no background
    /// watcher thread filling a cache.
    bound: Arc<Mutex<HashMap<String, PathBuf>>>,
    tell_binding_epochs: Mutex<HashMap<String,u64>>,
    /// Serializes writes of stable pane provenance for the collaboration board.
    spawner_write: Mutex<()>,
    /// surface_id → why it's blocked (the `Notification` hook's message, may be
    /// ""). Set by `attention`, cleared by `notify` (turn done) or when the
    /// pane's transcript grows again (claude resumed). The board's only source
    /// of `waiting`: a blocked claude writes nothing, so the transcript tail
    /// can't tell `collab_board` the pane is stuck — this map can.
    attention: Arc<Mutex<HashMap<String, crate::stream::AttentionFlag>>>,
    /// surface_id → idle 로 들어온 시각. board 가 「방금 끝냈다/한참 쉼」을 가르는
    /// 근거(`idle_secs`). 소켓 쪽에서만 쓴다.
    idle_since: Mutex<HashMap<String, std::time::Instant>>,
    /// surface_id → 그 pane 이 **지금 돌리는** 서브에이전트·백그라운드 셸. `PreToolUse`/
    /// `PostToolUse` 훅이 `agent_status` 로 채운다. `attention` 과 같이 GUI
    /// (`App.collab.hook_activity`)와 Arc 공유 — 쓰는 쪽은 소켓 스레드, 읽는 쪽은
    /// 진행 표시(GUI)다. 이게 있기 전엔 transcript 꼬리에서 런치·회수를 짝지었는데,
    /// 꼬리가 64KB 라 세션이 커지면 런치가 밀려나 **오래 걸리는 작업일수록 안 보였다**.
    hook_activity: Arc<Mutex<HashMap<String, crate::state::HookActivity>>>,
    /// pane 상태의 정본(훅 턴 경계·압축·attention 시각·기록·명부). GUI 와 Arc 공유.
    hub: Arc<crate::agent_state::StateHub>,
    /// hook-free 발견 스로틀 — `discover_unbound` 의 ps/lsof 비용을 board 폴(1/s)
    /// 마다 다 치르지 않도록 2s 에 1회로 제한한 마지막 실행 시각.
    last_discover: Arc<Mutex<Option<std::time::Instant>>>,
    /// surface_id → 마지막으로 결속을 확인한 Codex pid·시각. fresh Codex는 argv에
    /// UUID가 없어 실제 열린 파일을 봐야 한다. pid 교체는 즉시 재결속하고, 같은 TUI
    /// 안에서 thread를 바꾸는 경우도 있어 같은 pid도 10초마다 다시 확인한다.
    codex_bound_pids: Arc<Mutex<HashMap<String, (u32, std::time::Instant)>>>,
    /// 이어진 세션이 없다고 확인한 기록의 (길이, mtime). 2초 발견 주기마다 모든 칸의 꼬리를
    /// 다시 읽지 않도록, 모습이 바뀐 기록만 다시 본다.
    continued_checked: Mutex<HashMap<PathBuf, (u64, Option<std::time::SystemTime>)>>,
    /// pane 셸 pid → (조회시각, 라이브 cwd). collab_board 가 학생 경로(cd 반영)를
    /// transcript 가 아닌 PTY pid_cwd 로 채우되, lsof 비용을 2s 캐시로 제한한다.
    cwd_cache: Arc<Mutex<HashMap<u32, (std::time::Instant, std::path::PathBuf)>>>,
    /// surface_id → statusLine 이 보고한 "현재 보는 경로"(report_cwd). claude 내부 cd 는
    /// lsof(cwd_cache)로 안 보여, 상태줄(`kasaterm-cli statusline`)이 직접 push 한다.
    reported_cwd: Arc<Mutex<HashMap<String, String>>>,
    /// surface_id → statusLine 이 보고한 (컨텍스트 창, 사용 토큰). 하네스가 훅 stdin 으로
    /// 준 값이라 ctx% 분모의 정본이다 — transcript 의 model 엔 `[1m]` 이 안 실려(API 응답
    /// 이 `claude-opus-5`) 모델명 추정으로는 1M 세션이 200k 로 잡혔다(18만 토큰이 92%로
    /// 보이던 원인). 미보고(구버전 statusline·창 미상)면 없음 → 추정 폴백.
    reported_ctx: Arc<Mutex<HashMap<String, (u64, u64)>>>,
    /// surface_id → 마지막 유효 (context_tokens, context_limit). transcript usage 가 tail
    /// 윈도에 없어 0 으로 떨어질 때 직전 값을 유지해 컨텍스트량·인연%가 0 으로 깜빡이지
    /// 않게 한다(사용자: statusline 잘려도 화면파싱 말고 정확 추적 — 정확 소스만 신뢰).
    last_ctx: Arc<Mutex<HashMap<String, (u64, u64)>>>,
    /// surface_id → Codex rollout의 마지막 유효 공개 상태. 화면은 이 값만 읽고,
    /// board 폴링이 실제 rollout에서 갱신한다. 닫힌 pane도 마지막 상태를 잠시 남겨
    /// 계정 메뉴가 최근 Codex 세션을 설명할 수 있다.
    codex_rollouts: Arc<Mutex<HashMap<String, CodexRolloutSnapshot>>>,
    /// surface_id → statusline 이 보고한 (model.id, effort.level). 재시작 뒤 그 pane 을
    /// **끄기 직전 쓰던 모델·effort 로** 되살리는 데 쓴다(세션 저장에 실린다).
    ///
    /// ★ board 의 `model` 과 **일부러 다른 값**이다. 그쪽은 API 응답 표기(`claude-opus-5`)
    /// 나 화면 표시명이라 사람이 읽기엔 낫지만 `[1m]` 이 없어, 복원 명령에 되먹이면 1M
    /// 세션이 200k 로 강등된다. 여기 담기는 `model.id` 만이 CLI 에 그대로 돌려줄 수 있다.
    reported_agent_cfg: Arc<Mutex<HashMap<String, (String, String)>>>,
    /// surface_id → statusline 이 보고한 모델 **표시명**("Opus 4.8 1M"). 보드의 model 칸.
    /// 화면에서 읽던 시절엔 좁은 pane 에서 "(1M context)" 꼬리가 잘렸다.
    reported_model_label: Mutex<HashMap<String, String>>,
    /// surface_id → {cwd, git badge}, filled by the GUI each frame (shared Arc).
    /// `window_layout` reads it to stamp cwd/branch/diff onto each `PaneRect` so
    /// the web workspace can draw a Warp-style bar without this thread shelling out to
    /// lsof/git. Empty until the GUI's `publish_pane_status` runs.
    pane_status_pub: Arc<Mutex<HashMap<String, PaneStatus>>>,
    /// claude sessionId → parentSessionId(background/fork 세션만). `App.bg_agents`
    /// 와 공유 — board lazy 배정이 포크 세션에 부모 학생을 상속하는 데 쓴다.
    bg_agents: Arc<Mutex<HashMap<String, Option<String>>>>,
    /// surface_id → 마지막 지글(NudgePaneResize) 발동 시각 — stale statusline pane 을
    /// 10s 에 1회만 흔들어 재실행 강제가 리사이즈 폭주가 되지 않게 한다.
    nudged: Arc<Mutex<HashMap<String, std::time::Instant>>>,
    /// agents/attach 뷰로 판정된 pane 집합 — rebind_agents_panes(3s 폴러)가 재구축.
    /// 뷰 pane 의 statusline report-cwd 는 뷰어 프로세스 자신의 cwd(pane 스폰 경로)지
    /// 표시 중인 세션의 프로젝트가 아니라, 파일트리 오버라이드로 흘리면 transcript
    /// 유래 진짜 세션 cwd 를 덮는다(사용자: bg 세션 파일트리가 pane cwd 고착) —
    /// report_cwd 가 이 집합을 보고 GUI 이벤트를 생략한다.
    view_panes: Arc<Mutex<HashSet<String>>>,
    /// surface_id → 명시적 완료 보고(`kasaterm-cli done`). transcript 휴리스틱은
    /// "놀고 있다"만 알지 "맡은 일이 성공/실패로 끝났다"는 모른다 — 학생 자기 보고가
    /// board 완료 판정의 정본. 소거 규칙은 board 빌더 참조(idle 을 지나 다시 working
    /// = 새 브리프 → 스테일).
    done_reports: Arc<Mutex<HashMap<String, crate::agent_state::DoneReport>>>,
}

/// `claude agents --json` 의 sessionId→status (2s static 캐시). board(PtyBackend.
/// agents_status)와 터미널 타이틀바(render)가 같은 데이터로 claude 실행/working 판정을
/// 일치시킨다(사용자: gui 동기화). 전역이라 PtyBackend 인스턴스 없이 App 도 호출.
/// `claude agents --json` 의 결과 — 세션 상태·이름→sid·오류 세션. 뒤 스레드가 채운다.
#[derive(Default)]
struct AgentsCache {
    at: Option<std::time::Instant>,
    status: HashMap<String, String>,
    names: HashMap<String, String>,
    errors: HashSet<String>,
    refreshing: bool,
}

static AGENTS_CACHE: LazyLock<Mutex<AgentsCache>> = LazyLock::new(|| Mutex::new(AgentsCache::default()));

/// 캐시를 돌려주고, 낡았으면 **뒤에서** 새로 읽는다. `claude agents --json` 은 node 를
/// 띄우는 일이라 수백 ms 가 걸리는데, GUI 틱(`refresh_pane_activity`)이 2초마다 그걸
/// 제자리에서 기다렸다 — 화면이 주기적으로 멈추던 「뚝뚝」의 한 원인(2026-09-16 샘플:
/// 메인 스레드가 이 poll 에 8%, 부하 걸리면 훨씬). 첫 호출은 빈 값이고 한 바퀴 뒤부터
/// 찬다 — 오류 삼각형·이름 칩이 몇 초 늦는 것이 화면이 멈추는 것보다 낫다.
fn agents_cached() -> (
    HashMap<String, String>,
    HashMap<String, String>,
    HashSet<String>,
) {
    const TTL: std::time::Duration = std::time::Duration::from_secs(5);
    let mut cache = AGENTS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let stale = cache.at.is_none_or(|at| at.elapsed() >= TTL);
    if stale && !cache.refreshing {
        cache.refreshing = true;
        std::thread::spawn(|| {
            // 어떻게 끝나든 다음 새로고침이 막히지 않게.
            struct Done;
            impl Drop for Done {
                fn drop(&mut self) {
                    if let Ok(mut c) = AGENTS_CACHE.lock() {
                        c.refreshing = false;
                    }
                }
            }
            let _done = Done;
            let (status, names, errors) = read_agents();
            let mut cache = AGENTS_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            cache.status = status;
            cache.names = names;
            cache.errors = errors;
            cache.at = Some(std::time::Instant::now());
        });
    }
    (cache.status.clone(), cache.names.clone(), cache.errors.clone())
}

/// 명부 캐시와 배경 에이전트 폴러가 서로의 `claude agents` 결과를 받아 쓰는 나이.
pub(crate) const AGENTS_SHARE_AGE: std::time::Duration = std::time::Duration::from_secs(4);

/// `claude agents --json` 을 실제로 읽는다 — GUI 밖 스레드에서만 부른다.
fn read_agents() -> (
    HashMap<String, String>,
    HashMap<String, String>,
    HashSet<String>,
) {
    // lite 는 명부(`claude agents --json`)를 안 본다 — 헤더 상태는 화면·기록으로 충분하다.
    if crate::lite_mode() {
        return Default::default();
    }
    let mut map: HashMap<String, String> = HashMap::new();
    // 세션 name → sessionId. agents 피커로 attach 한 pane 은 kasaterm 이 어느 세션인지
    // 알 길이 없어(피커는 이벤트도 argv 흔적도 없음), pane OSC 타이틀(=세션 name)로
    // 역추적한다(rebind_agents_panes). 같은 이름 둘이면 모호 — 매핑에서 뺀다.
    let mut names: HashMap<String, String> = HashMap::new();
    let mut dup_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut errors: HashSet<String> = HashSet::new();
    // "claude" 이름 호출 금지 — .app 실행 시 kasaterm PATH 는 시스템 기본
    // (/usr/bin:/bin:…)뿐이라 ~/.local/bin 의 claude 가 안 잡혀, 이 캐시가 조용히
    // 늘 빈 값이었다(status 폴백 항상 mtime 휴리스틱 + agents 뷰 이름 매칭 불발 —
    // 사용자: 이번엔 하스로 떠). GUI 폴러와 같은 claude_bin() 리졸버를 쓴다.
    //
    // 배경 에이전트 폴러와 같은 `--all` 한 벌을 나눠 쓴다. `--all` 은 `--json` 에 끝난 배경
    // 세션만 더하고, 배경 세션에는 `status` 가 없어 아래에서 걸러지므로 결과가 같다.
    if let Some(items) = kasa_agents::claude_agents_all(AGENTS_SHARE_AGE) {
        let rank = |s: &str| match s {
            "busy" => 3,
            "waiting" => 2,
            _ => 1,
        };
        for it in items.iter() {
            let (Some(sid), Some(st)) = (
                it.get("sessionId").and_then(|v| v.as_str()),
                it.get("status").and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            let e = map.entry(sid.to_string()).or_insert_with(|| st.to_string());
            if rank(st) > rank(e) {
                *e = st.to_string();
            }
            if st == "waiting"
                && it
                    .get("waitingFor")
                    .and_then(|v| v.as_str())
                    .is_some_and(|v| v.eq_ignore_ascii_case("error"))
            {
                errors.insert(sid.to_string());
            }
            if let Some(n) = it.get("name").and_then(|v| v.as_str()).map(str::trim) {
                if !n.is_empty() {
                    match names.entry(n.to_string()) {
                        std::collections::hash_map::Entry::Occupied(o) => {
                            if o.get() != sid {
                                dup_names.insert(n.to_string());
                            }
                        }
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(sid.to_string());
                        }
                    }
                }
            }
        }
    }
    for n in &dup_names {
        names.remove(n);
    }
    errors.retain(|sid| map.get(sid).is_some_and(|status| status == "waiting"));
    (map, names, errors)
}

pub(crate) fn agents_status_cached() -> HashMap<String, String> {
    agents_cached().0
}

/// 세션 name → sessionId(모호 이름 제외, 2s 캐시 공유). GUI 렌더의 agents 뷰
/// 세션 행 캐릭터 칩(행 name 을 sid→캐릭터로 역추적)에서도 쓴다.
pub(crate) fn agents_name_sids_cached() -> HashMap<String, String> {
    agents_cached().1
}

/// Claude Code가 복구를 기다리는 오류 상태인 세션. 일반 입력·권한 대기와 달리
/// 미니맵에서만 경고 삼각형으로 가른다.
pub(crate) fn agents_error_sids_cached() -> HashSet<String> {
    agents_cached().2
}

impl PtyBackend {
    /// 이 surface 에 결속된 기록 파일 — GUI 의 턴 판정(`refresh_turn_states`)이 보드와
    /// 같은 파일을 읽게 한다. `Ok(None)` 은 결속 없음(화면 폴백), `Err` 은 **지금 잠겨
    /// 있음** — GUI 스레드는 기다리지 않는다. 소켓 쪽이 이 맵을 쥔 채 pane 마다
    /// 512KB 기록을 읽는 동안 헤더가 초 단위로 멈췄다(2026-09-16 실측 3초 중 1.8초).
    pub(crate) fn bound_transcript(&self, surface: &str) -> Result<Option<PathBuf>, ()> {
        self.bound.try_lock().map(|b| b.get(surface).cloned()).map_err(|_| ())
    }
    pub(crate) fn tell_binding_epoch(&self, surface: &str) -> u64 {
        self.tell_binding_epochs.lock().unwrap().get(surface).copied().unwrap_or(0)
    }
    /// 새 PTY 가 이 번호에 들어왔다 — 앞 주인의 기록 결속을 걷는다. 결속은 파일이 살아 있는 한
    /// 다시 찾지 않으므로, 남겨 두면 다음 칸이 첫 결속을 받기 전까지 옛 대화가 그 칸의 것으로
    /// 보였다(10-13 폰 대화 보기에 어제 같은 번호 칸의 codex 대화).
    pub(crate) fn forget_transcript(&self, surface: &str) {
        // 앞 주인의 done 보고도 — 남겨 두면 새 칸이 일하는 동안 보드에 옛 칸의 「완료」가 붙는다.
        self.done_reports.lock().unwrap().remove(surface);
        if self.bound.lock().unwrap().remove(surface).is_none() {
            return;
        }
        *self.tell_binding_epochs.lock().unwrap().entry(surface.into()).or_default() += 1;
        self.codex_rollouts.lock().unwrap().remove(surface);
        self.codex_bound_pids.lock().unwrap().remove(surface);
    }
    /// 살아 있는 surface 전부 — BSP leaf(`ws.panes`) **와 탭 pid**(`ws.pid_to_pane`).
    ///
    /// `panes` 만 모으면 탭으로 띄운 학생이 transcript 바인딩 후보에서부터 빠지고,
    /// 그러면 board 의 `bound.filter(live.contains)` 에서도 탈락해 **아예 등재되지
    /// 않는다** — 화면에도 board 에도 없는 유령이 된다(사용자 2026-08-07).
    /// 칸이 지금 어느 방에 서 있나 — `/term/panes` 의 `closed` 와 같은 기준. 닫은 칸은 되살리기 유예 동안
    /// `panes` 에 남아 있어 그것만으로는 닫힘을 못 가른다. 탭은 바깥 칸으로, 폰 웹 셸은 세션으로 본다.
    fn pane_open(&self, id: &str) -> bool {
        let ws = self.ws.lock().unwrap();
        let outer = ws.pid_to_pane.get(id).map_or(id, String::as_str);
        ws.pane_window.contains_key(outer) || (id.starts_with("web-") && kasa_pty::lookup_session(id).is_some())
    }

    fn live_surfaces(&self) -> std::collections::HashSet<String> {
        let ws = self.ws.lock().unwrap();
        ws.panes
            .keys()
            .cloned()
            .chain(ws.pid_to_pane.keys().cloned())
            .collect()
    }

    /// surface_id → (model, effort) 스냅샷. 세션 저장이 leaf 에 실으려고 읽는다.
    ///
    /// GUI(`App`)가 `socket_backend` 로 이 백엔드를 들고 있으므로 App 쪽에 같은 맵을
    /// 하나 더 두지 않는다 — `pane_claude_sid` 처럼 이벤트로 넘기면 App struct 에 필드가
    /// 늘고, 그 자리는 워커 여럿이 동시에 못 만지는 병목이다(CLAUDE.md).
    pub(crate) fn agent_cfg_snapshot(&self) -> HashMap<String, (String, String)> {
        self.reported_agent_cfg.lock().unwrap().clone()
    }

    /// surface 하나의 Codex model·effort·협업 mode·구독 한도 snapshot.
    ///
    /// 바인드되었지만 아직 첫 turn을 쓰지 않은 pane은 `None`이다. 값은 `collab_board`
    /// 가 rollout의 최신 유효 줄을 읽을 때 갱신되며, UI는 파일이나 인증 정보를 직접
    /// 열지 않는다.
    pub(crate) fn codex_rollout_snapshot(&self, surface_id: &str) -> Option<CodexRolloutSnapshot> {
        let map = self.codex_rollouts.lock().unwrap();
        let mut mine = map.get(surface_id).cloned()?;
        // 코덱스는 요청마다 한도를 싣지 않는다 — 실측(2026-09-06)에서 최신 세션의
        // `rate_limits` 는 `limit_id: premium` 에 창이 전부 null 이었고, 값이 실린
        // 것은 `limit_id: codex` 인 줄뿐이었다. 그 세션만 보면 화면에 한도가 통째로
        // 안 뜬다.
        //
        // 한도는 **계정 단위**라 어느 세션에서 읽었든 같은 값이다. 그러니 내 세션이
        // 안 실었으면 실은 세션에서 빌린다. 여럿이면 가장 늦게 풀리는 것 — 그게
        // 가장 최근에 받은 값이다.
        if mine.rate_windows.is_empty() && mine.rate_used_pct.is_none() {
            if let Some(donor) = map
                .values()
                .filter(|s| !s.rate_windows.is_empty() || s.rate_used_pct.is_some())
                .max_by_key(|s| s.rate_resets_at.unwrap_or(0))
            {
                mine.rate_used_pct = donor.rate_used_pct;
                mine.rate_window_minutes = donor.rate_window_minutes;
                mine.rate_resets_at = donor.rate_resets_at;
                mine.rate_windows = donor.rate_windows.clone();
                mine.plan_type = mine.plan_type.or_else(|| donor.plan_type.clone());
            }
        }
        Some(mine)
    }

    /// 검증 리그에 코덱스 값을 심는다. 이 수치는 rollout 파일을 읽어야 생기는데
    /// 격리 리그에는 codex 를 돌린 적이 없어, 심지 않으면 코덱스 줄을 **눈으로
    /// 확인할 길이 자체가 없다**.
    pub(crate) fn seed_codex_rollout(&self, surface_id: &str, snapshot: CodexRolloutSnapshot) {
        self.codex_rollouts
            .lock()
            .unwrap()
            .insert(surface_id.to_string(), snapshot);
    }

    /// `attention` is shared with the GUI (`App.collab.attention`): the CLI
    /// hook path (`kasaterm-cli attention`) and the GUI's grid-scan prompt
    /// detection both write it, so the board's `waiting` flag reflects either.
    /// `hook_activity` 도 같은 이유로 공유 — 훅은 이 소켓으로 들어오고, 그걸 그리는
    /// 것은 GUI 다.
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        ws: Arc<Mutex<Workspace>>,
        attention: Arc<Mutex<HashMap<String, crate::stream::AttentionFlag>>>,
        hook_activity: Arc<Mutex<HashMap<String, crate::state::HookActivity>>>,
        pane_status_pub: Arc<Mutex<HashMap<String, PaneStatus>>>,
        bg_agents: Arc<Mutex<HashMap<String, Option<String>>>>,
        hub: Arc<crate::agent_state::StateHub>,
    ) -> Self {
        Self {
            proxy,
            ws,
            // 결속 맵은 허브 것을 함께 쓴다 — 판정이 어느 기록을 읽을지 여기서 안다.
            bound: hub.bound.clone(),
            done_reports: hub.done_reports.clone(),
            hub,
            tell_binding_epochs: Mutex::new(HashMap::new()),
            spawner_write: Mutex::new(()),
            attention,
            idle_since: Mutex::new(HashMap::new()),
            hook_activity,
            last_discover: Arc::new(Mutex::new(None)),
            codex_bound_pids: Arc::new(Mutex::new(HashMap::new())),
            continued_checked: Mutex::new(HashMap::new()),
            cwd_cache: Arc::new(Mutex::new(HashMap::new())),
            reported_cwd: Arc::new(Mutex::new(HashMap::new())),
            reported_ctx: Arc::new(Mutex::new(HashMap::new())),
            last_ctx: Arc::new(Mutex::new(HashMap::new())),
            codex_rollouts: Arc::new(Mutex::new(HashMap::new())),
            reported_agent_cfg: Arc::new(Mutex::new(HashMap::new())),
            reported_model_label: Mutex::new(HashMap::new()),
            pane_status_pub,
            bg_agents,
            nudged: Arc::new(Mutex::new(HashMap::new())),
            view_panes: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// board/CLI 요청이 한 번도 없어도 Codex UUID를 저장할 수 있게 독립 폴러를 둔다.
    /// 파일·프로세스 조회는 이 스레드에서만 하고 GUI에는 SocketSessionBound 이벤트만
    /// 보내므로, 자동 저장 프레임이 lsof/SQLite를 기다리지 않는다.
    pub(crate) fn start_session_discovery(self: &Arc<Self>) {
        let backend = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            let Some(backend) = backend.upgrade() else {
                break;
            };
            let live = backend.live_surfaces();
            backend.discover_unbound(&live);
            drop(backend);
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }

    /// pane 셸 pid 의 라이브 cwd(pid_cwd) — 2s 캐시. cd 하면 곧 반영, lsof 폭주 방지.
    fn pane_cwd_live(&self, pid: u32) -> Option<std::path::PathBuf> {
        const TTL: std::time::Duration = std::time::Duration::from_secs(2);
        let now = std::time::Instant::now();
        if let Some((at, cwd)) = self.cwd_cache.lock().unwrap().get(&pid) {
            if now.duration_since(*at) < TTL {
                return Some(cwd.clone());
            }
        }
        let cwd = pid_cwd(pid)?;
        self.cwd_cache
            .lock()
            .unwrap()
            .insert(pid, (now, cwd.clone()));
        Some(cwd)
    }

    /// 이 pid 가 어느 칸 셸 밑에서 도는지 — 부모를 거슬러 올라가 칸 셸 pid 를 만나면 그 칸.
    fn pane_of_pid(&self, pid: u32) -> Option<String> {
        let shells: HashMap<u32, String> = self.query_pane_pids().into_iter().map(|(sid, shell)| (shell, sid)).collect();
        let parents: HashMap<u32, u32> = kasa_pty::fresh_process_table().into_iter().map(|(pid, ppid, _)| (pid, ppid)).collect();
        let mut at = pid;
        for _ in 0..64 {
            if let Some(sid) = shells.get(&at) {
                return Some(sid.clone());
            }
            at = *parents.get(&at)?;
            if at <= 1 {
                return None;
            }
        }
        None
    }

    /// 모든 pane 의 `(surface_id, shell_pid)`. 정본은 전역 PTY 레지스트리다 — GUI 에 묻던 때는 GUI 가
    /// 멈추면(2026-10-09 맥북, nextDrawable 대기) 300ms 뒤 빈 목록이 와서 board 가 하네스를 못 찾고 이 기기
    /// 학생 줄을 통째로 버렸다(거울 줄만 남았다). 레지스트리가 비었을 때만 GUI 에 묻는다.
    fn query_pane_pids(&self) -> Vec<(String, u32)> {
        let pids = registry_shell_pids(&self.live_surfaces(), &kasa_pty::live_sessions(), |id| {
            kasa_pty::lookup_session(id).and_then(|s| s.shell_pid())
        });
        if !pids.is_empty() {
            return pids;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        if self
            .proxy
            .send_event(UserEvent::SocketQueryPanePids(tx))
            .is_err()
        {
            return Vec::new();
        }
        rx.recv_timeout(std::time::Duration::from_millis(300))
            .unwrap_or_default()
    }

    /// hook-free 발견: open pane의 Claude/Codex 프로세스를 셸 pid로 추적해 transcript를
    /// 자동 bind 한다. Codex는 훅 신뢰를 우회하지 않으므로 이 경로가 UUID의 정본이다.
    /// 락을 잡은 채 ps/lsof 를 호출하지 않는다(GUI 멈춤 lock-bug 회피) — pid 스냅샷·
    /// 발견은 락 밖, insert 만 짧게 락. 2s 스로틀로 폴마다 재스캔 안 함.
    fn discover_unbound(&self, live: &HashSet<String>) {
        {
            let mut last = self.last_discover.lock().unwrap();
            if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
                return;
            }
            *last = Some(std::time::Instant::now());
        }
        self.follow_continued_sessions(live);
        // bound 경로가 사라졌으면(세션 종료·`--resume`/fork 로 jsonl stem 교체) 그
        // stale bind 는 死 경로를 가리켜 transcript 가 영영 안 뜬다 — 한 번 bound 된
        // pane 은 재discover 대상에서 빠지기 때문. 파일이 없으면 unbound 로 취급해
        // 폴백(cmdline·recent jsonl)이 살아있는 실제 대화를 다시 묶게 한다.
        let unbound: HashSet<String> = {
            let bound = self.bound.lock().unwrap();
            live.iter()
                .filter(|id| match bound.get(*id) {
                    None => true,
                    Some(p) => !p.exists(),
                })
                .cloned()
                .collect()
        };
        let table = kasa_pty::process_table_shared();
        let mut live_codex = HashSet::new();
        for (id, shell_pid) in self.query_pane_pids() {
            match kasa_pty::agent_pid_for_shell(&table, shell_pid) {
                Some((kasa_pty::AgentKind::Codex, agent_pid)) => {
                    live_codex.insert(id.clone());
                    let already_bound = self
                        .codex_bound_pids
                        .lock()
                        .unwrap()
                        .get(&id)
                        .is_some_and(|(seen, at)| {
                            *seen == agent_pid
                                && at.elapsed() < std::time::Duration::from_secs(10)
                        })
                        && self
                            .bound
                            .lock()
                            .unwrap()
                            .get(&id)
                            .is_some_and(|path| path.exists());
                    if already_bound {
                        continue;
                    }
                    if let Some(path) = discover_codex_rollout(&id, agent_pid) {
                        let same = self.bound.lock().unwrap().get(&id) == Some(&path);
                        if same {
                            // Launch preparation clears the GUI identity even when resume
                            // reopens this same file; the backend cache is not a GUI receipt.
                            if let Some(sid) = codex_sid_from_rollout(&path) {
                                let _ = self.proxy.send_event(UserEvent::SocketSessionBound(id.clone(), sid));
                            }
                            self.codex_bound_pids
                                .lock()
                                .unwrap()
                                .insert(id, (agent_pid, std::time::Instant::now()));
                            continue;
                        }
                        if self.bind_pane_transcript(&id, &path.to_string_lossy()).is_ok() {
                            self.codex_bound_pids
                                .lock()
                                .unwrap()
                                .insert(id, (agent_pid, std::time::Instant::now()));
                        }
                    }
                }
                Some((kasa_pty::AgentKind::Claude, _)) if unbound.contains(&id) => {
                    if let Some(path) = discover_transcript(&id, shell_pid) {
                        // insert만 하면 board는 보여도 GUI의 pane_claude_sid는 비어
                        // session.json에 UUID가 안 실린다. 두 상태는 이 관문에서 함께 묶는다.
                        let _ = self.bind_pane_transcript(&id, &path.to_string_lossy());
                    }
                }
                _ => {}
            }
        }
        self.codex_bound_pids
            .lock()
            .unwrap()
            .retain(|pane, _| live_codex.contains(pane));
    }

    /// 세션을 백그라운드로 넘긴 칸을 이어진 기록으로 다시 묶는다. 칸의 claude 프로세스는 그대로라
    /// 셸 pid 발견도 bind 훅도 새 기록을 묶지 못했다(실측: 넘긴 뒤 한 시간 반 동안 옛 기록에 묶임).
    /// 옛 기록은 더 자라지 않으니 답한 질문의 대기 표식이 턴 끝까지 안 풀려, 화면 스피너가 끊길
    /// 때마다 승인 알림이 다시 떴다.
    fn follow_continued_sessions(&self, live: &HashSet<String>) {
        let bound: Vec<(String, PathBuf)> = {
            let bound = self.bound.lock().unwrap();
            live.iter().filter_map(|id| Some((id.clone(), bound.get(id)?.clone()))).collect()
        };
        self.continued_checked.lock().unwrap().retain(|path, _| bound.iter().any(|(_, p)| p == path));
        for (id, path) in bound {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let shape = (meta.len(), meta.modified().ok());
            if self.continued_checked.lock().unwrap().get(&path) == Some(&shape) {
                continue;
            }
            match continued_transcript(&path) {
                Some(next) => {
                    let _ = self.bind_pane_transcript(&id, &next.to_string_lossy());
                }
                None => {
                    self.continued_checked.lock().unwrap().insert(path, shape);
                }
            }
        }
    }

    /// bind 된 transcript 의 tail 에서 그 세션의 cwd 를 뽑아 GUI 파일트리 오버라이드로
    /// 위임. bg-attach 뷰 pane 은 statusline report-cwd 가 pane 밖(bg 프로세스)에서
    /// 돌아 안 오므로, 이 경로가 "pane 이 보는 프로젝트"를 아는 유일한 소스다.
    fn publish_transcript_cwd(&self, surface_id: &str, path: &std::path::Path) {
        let (tail, _) = read_tail(path, 64 * 1024);
        let cwd = tail.lines().rev().find_map(|l| {
            let value = serde_json::from_str::<serde_json::Value>(l).ok()?;
            value
                .get("cwd")
                .or_else(|| value.get("payload").and_then(|p| p.get("cwd")))?
                .as_str()
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
        });
        if let Some(cwd) = cwd {
            let _ = self
                .proxy
                .send_event(UserEvent::SocketViewCwd(surface_id.to_string(), cwd));
        }
    }

    /// pump(스크린 diff)가 이미 파싱한 마커 sid8 로 한 pane 을 직접 재바인딩 — 그리드
    /// 재스캔(행 창·타이밍)에 기대지 않는 진입-즉시 경로. 뷰 pane 게이트는 동일.
    pub(crate) fn rebind_pane_marker(&self, pane: &str, sid8: &str) {
        let Some((_, shell_pid)) = self
            .query_pane_pids()
            .into_iter()
            .find(|(id, _)| id == pane)
        else {
            return;
        };
        if claude_view_subcommand(shell_pid).is_none() {
            return;
        }
        let Some(sid) = resolve_sid8(sid8) else {
            return;
        };
        let Some(path) = transcript_path_for_session(&sid) else {
            return;
        };
        let cur = self.bound.lock().unwrap().get(pane).cloned();
        if cur.as_ref() != Some(&path) {
            let _ = self.bind_pane_transcript(pane, &path.to_string_lossy());
        }
    }

    /// agents/attach 뷰 pane 의 pane↔세션 재바인딩 — 매 board 빌드마다 돈다(피커에서
    /// 다른 세션으로 갈아타면 bound 가 낡으므로 unbound 게이트를 못 탄다). 대상 세션은
    /// attach 는 argv 위치 인자, agents 피커는 pane OSC 타이틀(=세션 name)↔`claude
    /// agents --json` name 의 유일 매칭으로 알아낸다 — kasaterm 은 피커 선택을 이벤트로
    /// 못 받아 이 역추적이 유일한 파싱 경로다(사용자: 백그라운드는 터미널이 파싱만).
    /// 바인딩은 bind_transcript 로 — bound(board)+SocketSessionBound(render 캐릭터)가
    /// 한 호출로 정렬된다. 매칭 실패(피커 화면·중복 이름)면 건드리지 않는다.
    pub(crate) fn rebind_agents_panes(&self, live: &HashSet<String>) {
        let mut name_sids: Option<HashMap<String, String>> = None;
        // 이번 패스의 뷰 pane 집합 — 끝에서 통째 교체해 죽은 pane·뷰 종료가
        // 자연히 빠진다(뷰가 아니게 된 pane 의 statusline report 는 다시 흐름).
        let mut views: HashSet<String> = HashSet::new();
        for (id, shell_pid) in self.query_pane_pids() {
            if !live.contains(&id) {
                continue;
            }
            let Some(sub) = claude_view_subcommand(shell_pid) else {
                continue;
            };
            views.insert(id.clone());
            let sid = match sub {
                "attach" => attach_target_from_cmdline(shell_pid),
                _ => {
                    // 1순위: 화면의 statusline 세션 id 마커(진입 즉시·정확). 8행 —
                    // statusline 아래 입력힌트·여백 행이 붙어 3행 창은 마커를 놓친다.
                    // 2순위: OSC 타이틀↔세션 name 매칭(구 statusline·마커 잘림 폴백).
                    let (screen, title) = {
                        let ws = self.ws.lock().unwrap();
                        match ws.panes.get(&id) {
                            Some(p) => (p.visible_text(8), p.title.clone()),
                            None => continue,
                        }
                    };
                    let resolved = screen_marker_sid8(&screen)
                        .and_then(|s8| resolve_sid8(&s8))
                        .or_else(|| {
                            title.and_then(|t| {
                                let t = title_session_name(&t);
                                if t.is_empty() {
                                    return None;
                                }
                                name_sids
                                    .get_or_insert_with(agents_name_sids_cached)
                                    .get(t)
                                    .cloned()
                            })
                        });
                    // stale statusline: 우리 statusline(프사 슬롯 U+FFFC)은 떠 있는데
                    // 마커도 타이틀 매칭도 없다 — 구버전 claude(≤2.1.209 실측)는 attach
                    // 에서 statusline 을 재실행하지 않아, 사용자가 뭔가 치기 전까지
                    // 마커가 영영 안 흐른다(사용자). 1행 지글로 재실행을 강제(10s
                    // rate-limit). 피커/셸 화면은 FFFC 가 없어 안 탄다.
                    if resolved.is_none()
                        && screen.contains('\u{fffc}')
                        && !screen.contains('⟦')
                        && statusline_can_fit_session_marker(&screen)
                    {
                        let mut nudged = self.nudged.lock().unwrap();
                        let due = nudged
                            .get(&id)
                            .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(10));
                        if due {
                            nudged.insert(id.clone(), std::time::Instant::now());
                            let _ = self
                                .proxy
                                .send_event(UserEvent::NudgePaneResize(id.clone()));
                        }
                    }
                    resolved
                }
            };
            let Some(sid) = sid else { continue };
            // attach 는 배경 세션 하나에 고정된 실행이다 — 그 세션의 학생을 이 실행에 앉힌다. 빈 셸에서 친
            // attach 는 학생을 묻지 않고 떠서(셰임이 attach 엔 정체성을 안 싣는다), 앉히지 않으면 아래 묶기가
            // 「끝난 실행의 늦은 소식」으로 버려져 얼굴도 저장할 대화 번호도 비었다.
            if sub == "attach" {
                if let Some(pid) = claude_child_pid(shell_pid) {
                    let _ = self.proxy.send_event(UserEvent::SocketAttachView(id.clone(), sid.clone(), pid));
                }
            }
            let Some(path) = transcript_path_for_session(&sid) else {
                continue;
            };
            let cur = self.bound.lock().unwrap().get(&id).cloned();
            if cur.as_ref() != Some(&path) {
                let _ = self.bind_pane_transcript(&id, &path.to_string_lossy());
            } else {
                // 바인딩이 그대로여도 view_cwd 는 재공표 — 뷰 판정이 3s 폴이라
                // 첫 판정 전에 statusline report 가 오버라이드를 pane cwd 로 덮는
                // 선착 경합이 있다. 매 패스 진실(transcript cwd)로 재수렴시킨다.
                self.publish_transcript_cwd(&id, &path);
            }
        }
        *self.view_panes.lock().unwrap() = views;
    }

    /// 복원이 다시 붙인 attach 칸을 보드 폴링을 기다리지 않고 앉힌다 — 붙은 것이 보이면 true.
    pub(crate) fn seat_attach_view(&self, pane: &str) -> bool {
        self.rebind_agents_panes(&self.live_surfaces());
        self.view_panes.lock().unwrap().contains(pane)
    }

    /// sessionId → official claude status (idle/busy/waiting), cached 2s.
    /// `claude agents --json` is authoritative; the transcript-mtime heuristic
    /// in `read_tail`/`snapshot_from_tail` is only a fallback for sessions
    /// claude doesn't report. One sessionId can span several processes (shells
    /// inherit the parent's session id), so we collapse to the most-active
    /// state (busy > waiting > idle).
    pub(crate) fn agents_status(&self) -> HashMap<String, String> {
        agents_status_cached()
    }

    /// 그림 파일을 바꾼 뒤 화면이 그걸 다시 읽게 한다 — 설정 화면의 "새로고침"
    /// 버튼과 **같은 액션**이라 캐시를 비우는 규칙이 두 벌로 갈리지 않는다.
    ///
    /// 결과를 기다리지 않는다. 파일은 이미 바뀌었으므로 갱신이 늦거나 실패해도
    /// 저장 자체는 성공이고, 여기서 GUI 응답을 물고 있으면 업로드 회신만 그만큼
    /// 늦어진다.
    fn refresh_assets_best_effort(&self) {
        let (tx, _rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketSettingsAction(
            "refresh-assets".to_string(),
            crate::SettingsActionArgs { id: None, label: None },
            tx,
        ));
    }

    /// 칸 묶음 본체. 앱이 스스로 찾은 기록(디스크 발견·뷰 칸)은 그때 소켓에 붙은 요청자와
    /// 무관하니 `bind_transcript` 의 관문을 거치지 않고 여기로 온다.
    fn bind_pane_transcript(&self, surface_id: &str, path: &str) -> Result<()> {
        // Record the pane's transcript path; `collab_board`/`transcript_tail`
        // read it on demand. Re-binding (claude --resume swaps the jsonl)
        // replaces the entry rather than stacking.
        {
            let mut bound = self.bound.lock().unwrap();
            if bound.get(surface_id).is_none_or(|old|old != std::path::Path::new(path)) {
                let mut epochs = self.tell_binding_epochs.lock().unwrap();
                *epochs.entry(surface_id.into()).or_default() += 1;
            }
            bound.insert(surface_id.to_string(),PathBuf::from(path));
        }
        // 같은 pane id가 다른 rollout을 가리키기 시작하면, 앞 세션의 model/한도는
        // 공개하면 안 된다. 새 로그에서 첫 유효 turn을 읽을 때 다시 채운다.
        self.codex_rollouts.lock().unwrap().remove(surface_id);
        self.publish_transcript_cwd(surface_id, std::path::Path::new(path));
        // transcript 파일명(stem) = claude 세션 id — GUI 에 위임해 세션→캐릭터 영속
        // 매핑을 조회/저장한다(사용자 ④: resume 시 캐릭터 재사용). App 상태는 GUI 스레드
        // 소유라 proxy 로 넘긴다(SocketBytes 관례).
        //
        // codex 는 `rollout-<ts>-<uuid>.jsonl` 이라 stem 이 sid 가 아니다 — 그대로 쓰면
        // `rollout-2026-…-019f…` 가 세션 id 로 박혀 캐릭터 조회도 재시작 이어가기도 전부
        // 빗나간다. 파일명이 rollout 꼴이면 거기서 uuid 를 떼어 쓴다.
        let p = std::path::Path::new(path);
        let sid = codex_sid_from_rollout(p)
            .or_else(|| p.file_stem().and_then(|s| s.to_str()).map(str::to_string));
        if let Some(sid) = sid {
            let _ = self
                .proxy
                .send_event(UserEvent::SocketSessionBound(surface_id.to_string(), sid));
        }
        Ok(())
    }
}

impl PtyBackend {
    /// 클립보드에 담고 하단바 목록·토스트에 알린다. `from` 이 없으면 이 기계에서 난
    /// 복사라 다른 기계에도 나눠 주고, 있으면 그 기계가 밀어 준 것이라 담기만 한다.
    fn clipboard_take(&self, text: &str, secret: bool, from: Option<&str>) -> Result<()> {
        if from.is_some() && crate::clipboard::is_repeat_push(text) {
            return Ok(());
        }
        // 클립보드 쓰기 자체는 GUI 상태를 안 쓴다(NSPasteboard 는 스레드 무관) —
        // 소켓 스레드에서 바로 넣고, **보여 주는 일만** GUI 로 넘긴다.
        let mut cb = arboard::Clipboard::new().map_err(|e| anyhow::anyhow!("클립보드 열기 실패: {e}"))?;
        crate::clipboard::mark_seen(text);
        cb.set_text(text.to_string())
            .map_err(|e| anyhow::anyhow!("클립보드 쓰기 실패: {e}"))?;
        // 무엇이 담겼는지 앞머리를 함께 띄운다 — 「복사됨」만 뜨면 맞는 것을 담았는지
        // 붙여넣기 전까지 알 수가 없다. 줄바꿈은 한 줄 토스트에서 자리를 먹으니 눕힌다.
        // 하단바 목록에도 담는다 — 폴링이 어차피 주워 가지만, 그건 다음 틱이라
        // 그 사이에 목록을 펼치면 방금 넣은 것이 빠져 보인다. 비밀은 토스트에도 안 찍는다.
        let item = crate::clipboard::remember_as(text, secret.then_some(true));
        let is_secret = item.as_ref().is_some_and(|i| i.secret);
        let head = if is_secret {
            format!("비밀값 {}", crate::clipboard::masked(text))
        } else {
            let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let head: String = flat.chars().take(36).collect();
            let more = text.chars().count() > head.chars().count();
            format!("{head}{}", if more { "…" } else { "" })
        };
        let toast = match from {
            Some(machine) => format!("{machine}에서 복사됨 · {head}"),
            None => format!("복사됨 · {head}"),
        };
        let _ = self.proxy.send_event(UserEvent::SocketToast(toast));
        if from.is_none() {
            crate::clipboard::share(text, is_secret);
        }
        Ok(())
    }
    /// 받는 PTY 를 소켓 쪽에서 미리 가른다 — GUI 가 같은 규칙(`Workspace::surface_pty`)으로 다시
    /// 고르지만, 탭이 여럿인 칸 번호처럼 못 고르는 주소는 여기서 실패로 돌려줘야 보낸 쪽이 안다.
    fn addressed_pty(&self, sid: &str) -> Result<String> {
        self.ws.lock().unwrap()
            .surface_pty(sid, |p| kasa_pty::lookup_session(p).is_some())
            .map_err(anyhow::Error::msg)
    }
}

impl Backend for PtyBackend {
    fn remember_spawner(&self, child: &str, parent: &str) {
        let pair = (kasa_collab::surface_keys::ensure(child), kasa_collab::surface_keys::ensure(parent));
        let Ok(_write) = self.spawner_write.lock() else { return };
        let path = spawner_file();
        let mut pairs = read_spawner_pairs(&path);
        remember_spawner_pair(&mut pairs, pair);
        write_spawner_pairs(&path, &pairs);
    }

    fn list_workspaces(&self) -> Result<Vec<WorkspaceInfo>> {
        Ok(vec![WorkspaceInfo {
            id: FIXED_WORKSPACE_ID.into(),
            name: "kasaterm".into(),
        }])
    }

    fn current_workspace(&self) -> Result<Option<WorkspaceInfo>> {
        Ok(Some(WorkspaceInfo {
            id: FIXED_WORKSPACE_ID.into(),
            name: "kasaterm".into(),
        }))
    }

    /// 로컬 PTY 모드의 '방' = App 윈도우. GUI 스레드에 질의해(별 스레드라 직접 못 봄)
    /// 윈도우 수·활성 idx·라벨을 받는다. workspace-ui 좌측 방 네비가 폴링한다(사용자).
    fn restart_facts(&self, machine: Option<&str>) -> Result<kasa_socket::app_restart::Facts> {
        match restart_remote(machine)? {
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                self.proxy
                    .send_event(UserEvent::SocketRestartFacts(tx))
                    .map_err(|_| anyhow::anyhow!("app event loop is gone"))?;
                rx.recv_timeout(std::time::Duration::from_secs(2))
                    .map_err(|_| anyhow::anyhow!("app did not answer restart facts in time"))
            }
            Some(base) => Ok(serde_json::from_value(kasa_remote::remote::remote_get_json(&base, "/app/restart/facts")?)?),
        }
    }

    fn restart_approval(&self, approval_id: &str) -> Result<kasa_socket::app_restart::ApprovalView> {
        use kasa_socket::app_restart::Authority;
        crate::app_restart::NachoAuthority::local().get(approval_id).map_err(anyhow::Error::msg)
    }

    fn restart_consume(&self, approval_id: &str, scope: &serde_json::Value, consumer: &str) -> Result<kasa_socket::app_restart::ApprovalView> {
        use kasa_socket::app_restart::Authority;
        crate::app_restart::NachoAuthority::local().consume(approval_id, scope, consumer).map_err(anyhow::Error::msg)
    }

    fn restart_start(&self, machine: Option<&str>, req: &kasa_socket::app_restart::JobRequest) -> Result<serde_json::Value> {
        match restart_remote(machine)? {
            Some(base) => kasa_remote::remote::remote_post_json(&base, "/app/restart/jobs", &serde_json::to_value(req)?),
            None => {
                let facts = self.restart_facts(None)?;
                crate::app_restart::accept_restart(&facts, req, &self.proxy).map_err(anyhow::Error::msg)
            }
        }
    }

    fn update_start(&self, machine: Option<&str>, req: &kasa_socket::app_update::UpdateRequest) -> Result<serde_json::Value> {
        match restart_remote(machine)? {
            Some(base) => kasa_remote::remote::remote_post_json(&base, "/app/update/jobs", &serde_json::to_value(req)?),
            None => {
                let facts = self.restart_facts(None)?;
                crate::app_update::accept_update(&facts, req, &self.proxy).map_err(anyhow::Error::msg)
            }
        }
    }

    fn update_job(&self, machine: Option<&str>, job_id: &str) -> Result<kasa_socket::app_update::Status> {
        anyhow::ensure!(kasa_socket::app_restart::valid_job_id(job_id), "invalid job id");
        match restart_remote(machine)? {
            None => kasa_socket::app_update::status(&kasa_socket::app_update::jobs_dir()?, job_id),
            Some(base) => Ok(serde_json::from_value(kasa_remote::remote::remote_get_json(&base, &format!("/app/update/jobs/{job_id}"))?)?),
        }
    }

    fn restart_job(&self, machine: Option<&str>, job_id: &str) -> Result<kasa_socket::app_restart::JobStatus> {
        anyhow::ensure!(kasa_socket::app_restart::valid_job_id(job_id), "invalid job id");
        match restart_remote(machine)? {
            None => kasa_socket::app_restart::job_status(&kasa_socket::app_restart::jobs_dir()?, job_id),
            Some(base) => Ok(serde_json::from_value(kasa_remote::remote::remote_get_json(&base, &format!("/app/restart/jobs/{job_id}"))?)?),
        }
    }

    fn sessions(&self) -> SessionsInfo {
        let (tx, rx) = std::sync::mpsc::channel();
        if self
            .proxy
            .send_event(UserEvent::SocketQuerySessions(tx))
            .is_err()
        {
            return SessionsInfo::default();
        }
        match rx.recv_timeout(std::time::Duration::from_millis(300)) {
            Ok((count, active, labels)) => SessionsInfo {
                count,
                active,
                saved: Vec::new(),
                // 방 이름 = 윈도우 라벨(name). cwd 가 있으면 부가 표기.
                labels: labels
                    .into_iter()
                    .map(|(name, cwd)| {
                        if cwd.is_empty() {
                            name
                        } else {
                            format!("{name} · {cwd}")
                        }
                    })
                    .collect(),
            },
            Err(_) => SessionsInfo::default(),
        }
    }

    /// pane → 방 인덱스. 정본은 GUI 가 publish_pty_layout 때 ws 로 미러해 둔
    /// `pane_window`(collab_board 가 쓰는 것과 같은 맵) — board 와 달리 claude
    /// 없는 순수 셸 pane 까지 전부 담겨 웹텀 목록의 방별 그룹핑이 빠짐없다.
    fn pane_windows(&self) -> Vec<(String, usize)> {
        let ws = self.ws.lock().unwrap();
        ws.pane_window
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }

    fn undocked_panes(&self) -> Vec<String> {
        let ws = self.ws.lock().unwrap();
        ws.undocked.iter().cloned().collect()
    }

    fn compacting_panes(&self) -> Vec<(String, Option<u8>)> {
        // 압축 중인지는 허브(PreCompact 훅)가 정하고, 퍼센트는 GUI 가 화면에서 읽어
        // `ws.compacting` 에 장식으로 얹어 둔 것이다.
        self.hub.refresh();
        let ws = self.ws.lock().unwrap();
        kasa_pty::live_sessions()
            .into_iter()
            .filter(|id| matches!(self.hub.state(id), crate::agent_state::AgentState::Compacting))
            .map(|id| {
                let pct = ws.compacting.get(&id).copied().flatten();
                (id, pct)
            })
            .collect()
    }

    fn response_ends(&self) -> Vec<kasa_socket::backend::ResponseEnd> {
        self.hub.refresh();
        kasa_pty::live_sessions()
            .into_iter()
            .filter(|id| !kasa_remote::remote::is_remote_pane(id))
            .filter_map(|id| self.hub.resolved(&id).and_then(|r| crate::agent_state::response_end(&id, &r)))
            .collect()
    }

    fn pane_cwds(&self) -> Vec<(String, String)> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketPaneCwds(tx));
        // 폴링 경로(/term/panes)라 오래 못 세운다 — GUI 가 바쁘면 이번 폴은 빈손.
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .unwrap_or_default()
    }

    /// `POST /session-switch?idx=N` — 방=윈도우 전환을 GUI 스레드에 위임.
    fn switch_session(&self, idx: usize) -> Result<()> {
        self.prepare_action()?;
        self.proxy
            .send_event(UserEvent::SocketSwitchSession(idx))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    /// `POST /session-new?character=<name>` — 새 방(윈도우) + 캐릭터 지정 스폰을 GUI 에 위임.
    fn new_room(&self, character: &str) -> Result<()> {
        self.prepare_action()?;
        self.proxy
            .send_event(UserEvent::SocketNewRoom(character.to_string()))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    /// `POST /spawn-student?character=<name>` — 현재 방에 캐릭터 지정 학생 추가.
    /// split 은 GUI 스레드에서 도니 reply 채널로 새 pane id 를 받아 돌려준다
    /// (`split_surface` 와 같은 패턴) — 디스패처가 그 주소로 브리프를 쏜다.
    fn spawn_student(&self, character: &str) -> Result<String> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketSpawnStudent(character.to_string(), tx))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_default())
    }

    /// `POST /spawn-shell?cwd=` — 다른 기계의 `to` 가 비출 맨 셸 pane.
    fn spawn_shell(&self, cwd: Option<&str>) -> Result<String> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketSpawnShell(cwd.map(str::to_string), tx))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_default())
    }

    fn spawn_shell_at(&self, at: &kasa_socket::backend::SpawnShellAt) -> Result<kasa_socket::backend::SpawnShellReply> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketSpawnShellAt(at.clone(), tx))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap_or_else(|_| {
            kasa_socket::backend::SpawnShellReply {
                error: Some("원본 앱이 5초 안에 답하지 않았어요".into()),
                ..Default::default()
            }
        }))
    }

    fn transfer_snapshot(&self) -> Result<kasa_socket::transfer::MachineSnapshot> {
        let machine = crate::transfer_endpoints::machine_context()?.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::TransferSnapshot(machine, tx))
            .map_err(|_| anyhow::anyhow!("앱의 응답을 받을 수 없어요"))?;
        let mut snapshot = rx.recv_timeout(std::time::Duration::from_secs(5))?.map_err(anyhow::Error::msg)?;
        crate::transfer_endpoints::enrich_snapshot(&mut snapshot);
        Ok(snapshot)
    }

    fn transfer_spawn(&self, request: &kasa_socket::transfer::SpawnRequest) -> Result<kasa_socket::transfer::SessionRow> {
        self.prepare_action()?;
        let mut request = request.clone();
        let path = std::path::Path::new(&request.cwd);
        if !path.is_absolute() || !path.is_dir() { anyhow::bail!("도착 기계에 작업 폴더가 없어요"); }
        // Windows canonicalize 의 `\\?\` 꼴로 셸을 띄우면 claude 가 그 글자로 대화 폴더 이름을 지어 옮겨 온 대화를 못 찾는다.
        request.cwd = kasa_socket::shell_line::plain_path(&path.canonicalize()?.to_string_lossy());
        if request.character.as_ref().is_some_and(|name| name.is_empty() || name.chars().count() > 120 || name.chars().any(char::is_control)) {
            anyhow::bail!("캐릭터 이름을 확인해 주세요");
        }
        let machine = crate::transfer_endpoints::machine_context()?.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::TransferPrepareSpawn(request, tx))
            .map_err(|_| anyhow::anyhow!("앱의 응답을 받을 수 없어요"))?;
        let plan = rx.recv_timeout(std::time::Duration::from_secs(5))?.map_err(anyhow::Error::msg)?;
        let spawned = Arc::new(crate::transfer_endpoints::spawn(plan));
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::TransferFinishSpawn(spawned, machine, tx, false))
            .map_err(|_| anyhow::anyhow!("앱의 응답을 받을 수 없어요"))?;
        rx.recv_timeout(std::time::Duration::from_secs(10))?.map_err(anyhow::Error::msg)
    }

    fn transfer_close(&self, identity: &kasa_socket::transfer::SessionIdentity) -> Result<()> {
        self.prepare_action()?;
        if identity.machine_id != crate::transfer_endpoints::machine_context()?.0 {
            anyhow::bail!("이 기계의 세션이 아니에요");
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::TransferClose(identity.clone(), tx))
            .map_err(|_| anyhow::anyhow!("앱의 응답을 받을 수 없어요"))?;
        rx.recv_timeout(std::time::Duration::from_secs(5))?.map_err(anyhow::Error::msg)
    }

    fn transfer_launch(&self, request: &kasa_socket::transfer::LaunchRequest) -> Result<kasa_socket::transfer::SessionRow> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::TransferLaunch(request.clone(), tx, std::time::Instant::now() + std::time::Duration::from_secs(30)))
            .map_err(|_| anyhow::anyhow!("앱의 응답을 받을 수 없어요"))?;
        rx.recv_timeout(std::time::Duration::from_secs(35))?.map_err(anyhow::Error::msg)
    }

    /// `POST /swap-character?surface=<id>&character=<name>` — pane 캐릭터 교체(respawn).
    fn swap_character(&self, surface_id: &str, character: &str) -> Result<()> {
        self.prepare_action()?;
        self.proxy
            .send_event(UserEvent::SocketSwapCharacter(
                surface_id.to_string(),
                character.to_string(),
            ))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    /// `GET /repersona?surface=<id>&character=<name>` — respawn 없는 캐릭터 재배정.
    /// 학생 명령(`시오`)이 claude 실행 직전에 호출한다.
    fn repersona(&self, surface_id: &str, character: &str) -> Result<()> {
        self.proxy
            .send_event(UserEvent::SocketRepersona(
                surface_id.to_string(),
                character.to_string(),
            ))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    fn prepare_agent_identity(&self, surface: &str, sid: &str, requested: &str, pid: u32, launch_id: &str) -> Result<serde_json::Value> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SocketAgentIdentity(surface.into(), sid.into(), requested.into(), pid, launch_id.into(), tx))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        match rx.recv_timeout(std::time::Duration::from_secs(4)) {
            Ok(identity) => identity.map_err(anyhow::Error::msg),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "identity launch timed out").into())
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(anyhow::anyhow!("gui event loop gone")),
        }
    }

    /// 이사가 출발지의 캐릭터 테마 선택을 이 기계에 재현한다 — 설정 화면과 같은
    /// 경로(write_setting + 캐시 무효화)를 앱 프로세스 안에서 태운다. 파일만 밖에서
    /// 고치면 도는 앱의 활성 테마·로스터 캐시가 낡은 채 남는다(character.rs 캐시 주석).
    fn apply_character_theme(&self, theme_id: &str, picks_json: &str) -> Result<()> {
        let picks_json = picks_json.trim();
        // 빈 몸통 = 「명단은 안 바꾼다」. 값이 왔으면 {테마:[이름…]} 꼴만 받는다 —
        // 자유 문자열이 설정 키를 오염하지 않게 파싱 실패는 통째로 세운다.
        if !picks_json.is_empty() {
            let v: serde_json::Value = serde_json::from_str(picks_json)
                .map_err(|e| anyhow::anyhow!("고른 명단 JSON 파싱 실패: {e}"))?;
            let Some(obj) = v.as_object() else {
                anyhow::bail!("고른 명단은 {{테마:[이름…]}} 객체여야 한다");
            };
            let picks: Vec<(String, Vec<String>)> = obj
                .iter()
                .map(|(k, arr)| {
                    let names = arr
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_string))
                                .collect()
                        })
                        .unwrap_or_default();
                    (k.clone(), names)
                })
                .collect();
            write_character_picks(&picks);
        }
        write_setting(
            "character_theme",
            serde_json::Value::String(theme_id.to_string()),
        );
        kasa_characters::character::invalidate_active_theme();
        crate::theme::invalidate_roster();
        // 화면 갱신은 best-effort — 다음 상호작용에서라도 새 테마로 그려진다.
        let _ = self.proxy.send_event(UserEvent::Redraw);
        Ok(())
    }

    /// 이사가 실어 온 테마 팩 zip — 설정 창 드롭과 같은 코드로 푼다(zip slip
    /// 검사·임시 폴더 경유·기존 팩 _trash 보존 전부 거기 있다).
    fn import_theme_pack(&self, zip_path: &std::path::Path) -> Result<String> {
        import_theme(zip_path).map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// 활성 pane(보이는 방)의 방 식별자 — 쪽지 inbox 등을 방별 격리(사용자). ws 공유.
    fn active_room(&self) -> Option<String> {
        let ws = self.ws.lock().unwrap();
        ws.active_pane
            .as_ref()
            .and_then(|p| ws.pane_room.get(p).cloned())
    }

    /// 활성 pane 의 포그라운드 프로세스 이름("zsh"·"node"(=claude)·"vim"…). room_cd 가
    /// **셸일 때만** raw `cd` 를 보내고 claude 등엔 안 보내도록(사용자: web workspace 가 돌아가는
    /// claude 입력칸에 cd 를 박지 않게) 판단 근거로 쓴다.
    fn active_process_name(&self) -> Option<String> {
        let active = self.ws.lock().unwrap().active_pane.clone()?;
        let pid = self
            .query_pane_pids()
            .into_iter()
            .find(|(id, _)| *id == active)
            .map(|(_, p)| p)?;
        foreground_proc_name(pid)
    }

    /// 활성 pane 의 하네스. `active_process_name` 은 직속 자식 이름이라 codex 를 못
    /// 본다(npm shim → `node`) — 판정은 kasa-pty 의 `agent_for_shell` 에 맡긴다.
    fn active_agent(&self) -> Option<String> {
        let active = self.ws.lock().unwrap().active_pane.clone()?;
        let pid = self
            .query_pane_pids()
            .into_iter()
            .find(|(id, _)| *id == active)
            .map(|(_, p)| p)?;
        kasa_pty::agent_pid_for_shell_shared(pid).map(|(kind, _)| kind)
            .map(|k| k.as_str().to_string())
    }

    /// pane → agent session_id(`/pane-tasks` 용). Claude는 파일명 stem, Codex는
    /// `rollout-<ts>-<uuid>` 꼬리 UUID다.
    fn agent_cfg(&self) -> Vec<(String, String, String)> {
        self.reported_agent_cfg
            .lock()
            .unwrap()
            .iter()
            .map(|(p, (m, e))| (p.clone(), m.clone(), e.clone()))
            .collect()
    }

    fn pane_session_ids(&self) -> Result<Vec<(String, String)>> {
        let live = self.live_surfaces();
        self.discover_unbound(&live);
        let bound = self.bound.lock().unwrap();
        let mut out: Vec<(String, String)> = Vec::new();
        for pane in &live {
            if let Some(path) = bound.get(pane) {
                let sid = codex_sid_from_rollout(path).or_else(|| {
                    path.file_stem().and_then(|s| s.to_str()).map(str::to_string)
                });
                if let Some(sid) = sid {
                    out.push((pane.clone(), sid));
                }
            }
        }
        Ok(out)
    }

    /// `POST /session-close?idx=N` — 방(윈도우) 닫기를 GUI 스레드에 위임.
    fn close_session(&self, idx: usize) -> Result<()> {
        self.prepare_action()?;
        self.proxy
            .send_event(UserEvent::SocketCloseRoom(idx))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    /// cwd·학생까지 실어 준다 — board 가 못 싣는 pane 이 있기 때문이다.
    ///
    /// board 는 transcript 가 바인딩된 pane 만 순회하므로 codex pane 이나 셸뿐인 pane 은
    /// 줄이 아예 없다. `dismiss` 는 닫기 전에 그 pane 의 cwd 로 커밋 안 된 변경을 세는데,
    /// board 만 보면 그 pane 들은 cwd 를 모른 채 **보호 없이 닫혔다**(실측: codex pane 이
    /// `closed %5 ? — ` 로 학생도 폴더도 없이 닫혔다).
    ///
    /// cwd 는 GUI 가 공표하는 맵에서 읽는다 — `window_layout` 이 쓰는 그 맵이라 여기서도
    /// lsof 없이 조회로 끝난다.
    fn list_surfaces(&self) -> Result<Vec<SurfaceInfo>> {
        let status = self.pane_status_pub.lock().unwrap().clone();
        let ws = self.ws.lock().unwrap();
        Ok(ws
            .panes
            .keys()
            .map(|id| SurfaceInfo {
                id: id.clone(),
                workspace_id: FIXED_WORKSPACE_ID.into(),
                title: None,
                cwd: status.get(id).map(|s| s.cwd.to_string_lossy().into_owned()),
                character: ws.pane_character.get(id).cloned(),
            })
            .collect())
    }

    /// Geometry of the visible window's panes as window-relative percentages,
    /// for the `kasaterm-cli where`/`windows` ASCII diagrams. The live tree lives in the
    /// GUI thread's `pty_layout`, but `publish_pty_layout` mirrors it into
    /// `ws.layout` (tmux-shape, cell coords) on every split/close/focus — so we
    /// read that here. `ws.layout` is `None` for a single pane (≤1 leaf), so we
    /// synthesize a full-window rect for the lone pane rather than report empty.
    fn window_layout(&self) -> Result<Vec<PaneRect>> {
        // Snapshot the GUI-published cwd/git map once so each pane below is a
        // cheap lookup — no lsof/git on this (per-second polled) path.
        let status = self.pane_status_pub.lock().unwrap().clone();
        let stamp = |mut rect: PaneRect| -> PaneRect {
            if let Some(s) = status.get(&rect.surface_id) {
                rect.cwd = Some(s.cwd.to_string_lossy().into_owned());
                if let Some(b) = &s.badge {
                    rect.branch = Some(b.branch.clone());
                    rect.files = Some(b.files);
                    rect.insertions = Some(b.insertions);
                    rect.deletions = Some(b.deletions);
                }
            }
            rect
        };
        let ws = self.ws.lock().unwrap();
        if let Some(layout) = ws.layout.as_ref() {
            return Ok(rects_of(layout).into_iter().map(stamp).collect());
        }
        // Single pane: one full-window box.
        Ok(ws
            .active_pane
            .clone()
            .or_else(|| ws.panes.keys().next().cloned())
            .map(|surface_id| {
                vec![stamp(PaneRect {
                    surface_id,
                    x: 0,
                    y: 0,
                    w: 100,
                    h: 100,
                    ..Default::default()
                })]
            })
            .unwrap_or_default())
    }

    fn focus_surface(&self, surface_id: &str) -> Result<()> {
        self.prepare_action()?;
        let _ = self
            .proxy
            .send_event(UserEvent::SocketFocus(surface_id.to_string()));
        Ok(())
    }

    fn paste_image(&self, surface: &str, bytes: Vec<u8>) -> Result<()> {
        self.prepare_action()?;
        if let Some(pty) = kasa_pty::lookup_session(surface) { pty.reserve_input_draft(); }
        let (reply, result) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketPasteImage(surface.to_string(), bytes, Some(reply)))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        result.recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| anyhow::anyhow!("이미지 붙여넣기 응답 시간이 지났어"))?
            .map_err(anyhow::Error::msg)
    }

    fn toggle_git_panel(&self) -> Result<()> {
        self.proxy
            .send_event(UserEvent::SocketToggleSideColumn)
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    fn reveal_terminal(&self, show: bool, focus_pane: Option<&str>) -> Result<()> {
        let _ = self.proxy.send_event(UserEvent::SocketRevealTerminal(
            show,
            focus_pane.map(str::to_string),
        ));
        Ok(())
    }

    fn swap_surfaces(&self, a: &str, b: &str) -> Result<()> {
        self.prepare_action()?;
        // 검증은 여기(backend 스레드, ws 조회 가능)서 — GUI 위임은 fire-and-
        // forget 이라 저쪽 실패를 CLI 에 돌려줄 수 없다.
        if a == b {
            anyhow::bail!("swap needs two distinct panes (got {a} twice)");
        }
        {
            let ws = self.ws.lock().unwrap();
            for id in [a, b] {
                if !ws.panes.contains_key(id) {
                    anyhow::bail!("no such pane: {id}");
                }
            }
        }
        let _ = self
            .proxy
            .send_event(UserEvent::SocketSwap(a.to_string(), b.to_string()));
        Ok(())
    }

    fn set_split_ratio(&self, surface_id: &str, ratio: f32) -> Result<()> {
        if !(0.05..=0.95).contains(&ratio) {
            anyhow::bail!("ratio must be within 0.05..0.95 (got {ratio})");
        }
        {
            let ws = self.ws.lock().unwrap();
            if !ws.panes.contains_key(surface_id) {
                anyhow::bail!("no such pane: {surface_id}");
            }
            if ws.panes.len() < 2 {
                anyhow::bail!("no split to resize (single pane)");
            }
        }
        let _ = self
            .proxy
            .send_event(UserEvent::SocketSetRatio(surface_id.to_string(), ratio));
        Ok(())
    }

    /// 활성 pane 의 셸 cwd — GET /mode 등 협업방 판정의 기준. trait 디폴트
    /// (None→호스트 cwd 폴백)는 .app 실행 시 cwd 가 `/` 라 항상 solo 로
    /// 오판했다(사용자 실측: 방 토글 차단). GUI 동기 RPC 로 활성 pane 의
    /// shell pid 만 받고(메모리 즉답), lsof 해석은 이 backend 스레드서 한다 —
    /// 라이브 lsof 가 정확(split 시점 박제 캐시·프로세스 cwd 불신).
    fn active_cwd(&self) -> Option<std::path::PathBuf> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketQueryActivePid(tx))
            .ok()?;
        // GUI 가 라이브 리사이즈 등으로 바쁠 수 있으니 짧게 대기, 실패 시
        // None → 호출부(resolve_cwd)의 기존 폴백 유지.
        let pid = rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .ok()??;
        pid_cwd(pid)
    }

    fn recent_sessions(&self, cwd: Option<&str>) -> Result<Vec<RecentSession>> {
        let base = cwd
            .map(std::path::PathBuf::from)
            .or_else(|| self.active_cwd())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| ".".into()));
        // 60개. 20이면 이 폴더의 목록이 최근 claude 로만 채워져, 같은 폴더에서
        // codex 로 일한 기록이 한 줄도 안 보인다(kasaterm 실측: 20칸 전부 claude,
        // 60칸이면 비-claude 6개가 올라온다). 값은 release 로 재고 정했다.
        Ok(recent_sessions_here(&base, 60))
    }

    fn resume_session(
        &self,
        id: &str,
        cwd: Option<&str>,
        newroom: bool,
        attach: bool,
        harness: &str,
    ) -> Result<()> {
        self.prepare_action()?;
        self.proxy
            .send_event(UserEvent::ResumeSession {
                id: id.to_string(),
                cwd: cwd.map(str::to_string),
                newroom,
                attach,
                harness: harness.to_string(),
                reply: None,
            })
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    fn save_session(&self, surface: Option<&str>) -> Result<()> {
        self.prepare_action()?;
        self.proxy
            .send_event(UserEvent::SaveSession {
                surface: surface.map(str::to_string),
                reply: None,
            })
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        Ok(())
    }

    fn rename_surface(&self, surface_id: &str, title: &str) -> Result<()> {
        self.prepare_action()?;
        // 학생 칸의 이름은 그 하네스의 진짜 세션 이름 하나다. 칸 제목에 따로 핀을 꽂으면 입력칸·`/resume` 의 이름은
        // 그대로인 채 칸 제목만 바뀌고, 그 핀이 뒤에 붙는 진짜 이름까지 가렸다(2026-11-18 「진짜 이름으로만」). 사람이
        // 하듯 `/rename <이름>` 을 안전 전달로 쳐 넣고, 칸 제목은 들어간 뒤 그 이름을 따른다. 둘 다 일하는 중에도 받는다
        // — codex 0.172 도 이름을 한 줄로 받아 곧바로 `threads.name` 에 적는다(2026-12-10 실측, 도는 턴 중 7초).
        match kasa_pty::lookup_session(surface_id).and_then(|live| live.active_agent()) {
            Some(kasa_pty::AgentKind::Claude | kasa_pty::AgentKind::Codex) => {
                let name = kasa_socket::tell::normalize_title(title)?;
                anyhow::ensure!(!name.is_empty(), "세션 이름이 비었어요");
                let params = serde_json::json!({ "message_id": kasa_socket::tell::new_message_id(), "surface_id": surface_id,
                    "body": format!("/rename {name}"), "title": name });
                let receipt = kasa_collab::tell_service::submit(self, &params, || self.proxy.send_event(UserEvent::SafeTellWake)
                    .map_err(|_| anyhow::anyhow!("GUI delivery event loop stopped")))?;
                anyhow::ensure!(receipt["state"] != "failed", "이름 바꾸기를 못 넣었어요: {}", receipt["reason"].as_str().unwrap_or_default());
                return Ok(());
            }
            _ => {}
        }
        let _ = self.proxy.send_event(UserEvent::SocketRename(
            surface_id.to_string(),
            title.to_string(),
        ));
        Ok(())
    }

    fn rename_window(&self, surface_id: &str, title: &str) -> Result<()> {
        self.prepare_action()?;
        let _ = self.proxy.send_event(UserEvent::SocketRenameWindow(
            surface_id.to_string(),
            title.to_string(),
        ));
        Ok(())
    }

    fn set_color(&self, surface_id: &str, color: [u8; 4]) -> Result<()> {
        self.prepare_action()?;
        let _ = self
            .proxy
            .send_event(UserEvent::SocketColor(surface_id.to_string(), color));
        Ok(())
    }

    fn report_cwd(
        &self,
        surface_id: &str,
        cwd: &str,
        session_id: &str,
        ctx_window: u64,
        ctx_tokens: u64,
        model: &str,
        effort: &str,
        model_label: &str,
    ) -> Result<()> {
        self.reported_cwd
            .lock()
            .unwrap()
            .insert(surface_id.to_string(), cwd.to_string());
        if !model_label.is_empty() {
            self.reported_model_label
                .lock()
                .unwrap()
                .insert(surface_id.to_string(), model_label.to_string());
        }
        // 둘 중 **하나라도** 실려 오면 채택한다. 빈 값은 "미보고"라 종전 값을 안 덮는다 —
        // effort 는 아예 안 정한 세션이 흔해서, 빈 effort 때문에 model 까지 버리면 안 된다.
        if !model.is_empty() || !effort.is_empty() {
            let mut cfg = self.reported_agent_cfg.lock().unwrap();
            let e = cfg.entry(surface_id.to_string()).or_default();
            if !model.is_empty() {
                e.0 = model.to_string();
            }
            if !effort.is_empty() {
                e.1 = effort.to_string();
            }
        }
        // 창을 아는 보고만 채택 — 0 은 "미보고"라 옛 정답을 덮지 않는다. 뷰 pane 도
        // 저장한다: cwd 와 달리 컨텍스트는 뷰어 자신의 것이 맞고, 그 pane 의 ctx% 는
        // 뷰어 세션 기준으로 보여야 한다.
        if ctx_window > 0 {
            self.reported_ctx
                .lock()
                .unwrap()
                .insert(surface_id.to_string(), (ctx_window, ctx_tokens));
        }
        // agents/attach 뷰 pane: 이 보고는 뷰어 claude 프로세스 자신의 cwd(pane
        // 스폰 경로)지 표시 중인 세션의 프로젝트가 아니다 — GUI 로 흘리면
        // publish_transcript_cwd 가 넣은 진짜 세션 cwd 를 매 렌더 덮는다(사용자:
        // bg 세션 파일트리가 pane cwd 고착). 오버라이드는 transcript bind 에 맡긴다.
        // (session_id 바인딩도 뷰 pane 은 뷰어 세션이라 오염되므로 함께 스킵.)
        if self.view_panes.lock().unwrap().contains(surface_id) {
            return Ok(());
        }
        // pane 활성 세션의 real sid 로 pane_claude_sid 를 보강(SocketSessionBound 재사용).
        // bg job(bind-transcript hook 을 CLAUDE_JOB_DIR 로 스킵)·포크(SessionStart 가
        // 못 온 pane)는 pane_claude_sid 가 비어 display_pane_char 가 None → statusline
        // 프사·이름이 빈다(사용자: bg 세션 얼굴 없고 그 자리 배경만 = F/H). statusline 은
        // 이 세션에서도 매 렌더 real sid 를 report 하므로, 이 경로가 pane→세션 바인딩의
        // 최후 보루가 된다(handler arm 이 같은 sid 면 no-op → 매 report 부하 없음).
        if !session_id.is_empty() {
            let _ = self.proxy.send_event(UserEvent::SocketSessionBound(
                surface_id.to_string(),
                session_id.to_string(),
            ));
        }
        // GUI 파일트리가 "pane 이 보는 경로"를 셸 cwd 보다 우선하도록 위임.
        let _ = self.proxy.send_event(UserEvent::SocketViewCwd(
            surface_id.to_string(),
            std::path::PathBuf::from(cwd),
        ));
        Ok(())
    }

    fn split_surface(
        &self,
        direction: SplitDirection,
        focus: bool,
        from: Option<&str>,
    ) -> Result<SurfaceInfo> {
        self.prepare_action()?;
        let dir = match direction {
            SplitDirection::Right | SplitDirection::Left => Some(kasa_pty::SplitDir::Horizontal),
            SplitDirection::Up | SplitDirection::Down => Some(kasa_pty::SplitDir::Vertical),
            // 여기선 못 정한다 — pane 픽셀 크기는 GUI 스레드만 안다.
            SplitDirection::Auto => None,
        };
        // Split runs on the GUI thread; block on a reply channel so we can hand
        // the new pane's real id back to the caller. The teammate launcher uses
        // it as the `-t` target for every follow-up send-keys — returning the
        // old "pane-new" placeholder dropped the `claude …` launch silently.
        // `focus` rides along so the GUI thread keeps focus on the current pane
        // unless the caller opted in (CLI `--focus`).
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketSplit(
            dir,
            focus,
            from.map(str::to_string),
            tx,
        ));
        // 타임아웃이 넉넉한 이유: GUI 스레드가 답하는 데 걸리는 시간은 머신 부하에
        // 좌우된다. 로드 400 에서 5초를 넘겨 자리표시자로 떨어졌고, 그게 곧 "성공했다"로
        // 읽혀 학생 스폰이 통째로 샜다(사용자 실사고 2026-08-05). 한가할 때 실측 0.06초라
        // 정상 경로에서 이 값이 체감되는 일은 없다.
        let id = match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(Ok(id)) if !id.is_empty() => id,
            // **성공 봉투에 자리표시자를 싣지 않는다.** 못 만들었으면 못 만들었다고
            // 답해야 호출자가 재시도·중단을 고를 수 있다.
            Ok(Ok(_)) => anyhow::bail!("split 이 빈 pane id 를 돌려줬다"),
            Ok(Err(why)) => anyhow::bail!("split 실패: {why}"),
            Err(_) => anyhow::bail!(
                "split 응답 없음(20초) — GUI 스레드가 막혀 있다. 머신 부하를 확인해라"
            ),
        };
        // Record provenance so a coordinator can identify the panes it created.
        if let Some(parent) = from.filter(|p| *p != id) {
            self.remember_spawner(&id, parent);
        }
        Ok(SurfaceInfo {
            id,
            workspace_id: FIXED_WORKSPACE_ID.into(),
            title: None,
            cwd: None,
            character: None,
        })
    }

    fn remote_pane(
        &self,
        base: &str,
        cwd: Option<&str>,
        pane: Option<&str>,
        from: Option<&str>,
        here: bool,
        run: Option<&str>,
    ) -> Result<SurfaceInfo> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketRemotePane(
            base.to_string(),
            cwd.map(str::to_string),
            pane.map(str::to_string),
            from.map(str::to_string),
            here,
            run.map(str::to_string),
            tx,
        ));
        // connect 자체가 원격 핸드셰이크를 15초까지 기다린다 — 그보다 길게 잡아야
        // 「GUI 가 막혔다」와 「원격이 늦다」가 안 섞인다.
        let id = match rx.recv_timeout(std::time::Duration::from_secs(30)) {
            Ok(Ok(id)) if !id.is_empty() => id,
            Ok(Ok(_)) => anyhow::bail!("remote 가 빈 pane id 를 돌려줬다"),
            Ok(Err(why)) => anyhow::bail!("remote 실패: {why}"),
            Err(_) => anyhow::bail!("remote 응답 없음(30초) — GUI 스레드나 원격 호스트를 확인해라"),
        };
        if let Some(parent) = from.filter(|p| *p != id) {
            self.remember_spawner(&id, parent);
        }
        Ok(SurfaceInfo {
            id,
            workspace_id: FIXED_WORKSPACE_ID.into(),
            title: None,
            cwd: None,
            character: None,
        })
    }

    fn migrate_pane(
        &self,
        pane: &str,
        base: &str,
        cwd: Option<&str>,
        force: bool,
        run: Option<&str>,
        resume: Option<&str>,
    ) -> Result<String> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketMigrate(
            pane.to_string(),
            base.to_string(),
            cwd.map(str::to_string),
            force,
            run.map(str::to_string),
            resume.map(str::to_string),
            tx,
        ));
        // 대화 jsonl 업로드(수백 MB 가능)+원격 접속이 들어 있다 — 넉넉히.
        match rx.recv_timeout(std::time::Duration::from_secs(240)) {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(why)) => anyhow::bail!("migrate 실패: {why}"),
            Err(_) => anyhow::bail!("migrate 응답 없음(240초) — GUI 스레드를 확인해라"),
        }
    }

    fn migrate_pane_back(&self, pane: &str, cwd: Option<&str>, force: bool) -> Result<String> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketMigrateBack(
            pane.to_string(),
            cwd.map(str::to_string),
            force,
            tx,
        ));
        // 내려받기도 수백 MB 일 수 있다 — 순방향과 같은 한도.
        match rx.recv_timeout(std::time::Duration::from_secs(240)) {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(why)) => anyhow::bail!("migrate back 실패: {why}"),
            Err(_) => anyhow::bail!("migrate back 응답 없음(240초) — GUI 스레드를 확인해라"),
        }
    }

    fn transfer_migrate(&self, request: &kasa_socket::transfer::MigrateRequest) -> Result<String> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SocketMigrateToRoom(request.clone(), tx))
            .map_err(|_| anyhow::anyhow!("이사 창에 연결할 수 없어요"))?;
        rx.recv_timeout(std::time::Duration::from_secs(240))
            .map_err(|_| anyhow::anyhow!("이사 응답 시간이 지났어요. 완료 여부를 확인해야 해요"))?
            .map_err(anyhow::Error::msg)
    }

    /// `remote.spawn_shell` — 다른 기계에 셸 pane. 새 방은 GUI 스레드가 보기 창까지 열고,
    /// 옆·탭은 여기서 바로 HTTP 로 세운다(이쪽 보기 창엔 mirror_sync 가 곧 거울을 붙인다).
    fn remote_spawn_shell(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        self.prepare_action()?;
        use kasa_socket::backend::{SpawnShellAt, SpawnWindow};
        let label = params["machine"].as_str().filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("machine(기계 라벨)이 필요해요"))?;
        let m = kasa_device::machines::find(label)
            .ok_or_else(|| anyhow::anyhow!("기계 {label} 가 명부(machines.json)에 없다"))?;
        let text = |k: &str| params[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
        let window = match &params["window"] {
            serde_json::Value::String(s) if s == "new" => Some(SpawnWindow::New),
            serde_json::Value::Number(n) => n.as_u64().map(|n| SpawnWindow::Index(n as usize)),
            serde_json::Value::String(s) => s.parse().ok().map(SpawnWindow::Index),
            _ => None,
        };
        if window == Some(SpawnWindow::New) {
            let (tx, rx) = std::sync::mpsc::channel();
            self.proxy
                .send_event(UserEvent::RemoteNewRoom(m.label.clone(), tx))
                .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
            return match rx.recv_timeout(std::time::Duration::from_secs(60)) {
                Ok(Ok((surface, room))) => Ok(serde_json::json!({
                    "machine": m.label, "surface": surface, "window": room.window,
                    "room_number": room.shown(), "viewed": true,
                    "summary": format!("{} 에 새 방 — {surface}{} · 여기 보기 창으로 열었어요", m.label,
                        room.shown().map(|n| format!(" (방 {n})")).unwrap_or_default()),
                })),
                Ok(Err(why)) => anyhow::bail!("{why}"),
                Err(_) => anyhow::bail!("새 방 응답 없음(60초)"),
            };
        }
        let at = SpawnShellAt { cwd: text("cwd"), window, beside: text("beside"), tab_of: text("tab_of"), ..Default::default() };
        let (surface, room) = kasa_remote::remote::spawn_shell_pane_at(&m.base, &at, None)?;
        let how = if at.tab_of.is_some() { "탭으로" } else if at.beside.is_some() { "옆에" } else { "활성 방에" };
        Ok(serde_json::json!({
            "machine": m.label, "surface": surface, "window": room.window,
            "room_number": room.shown(), "viewed": false,
            "summary": format!("{} 에 {how} 세움 — {surface}{}", m.label,
                room.shown().map(|n| format!(" (방 {n})")).unwrap_or_default()),
        }))
    }

    fn unfold_machine(&self, label: &str) -> Result<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self
            .proxy
            .send_event(UserEvent::SocketUnfold(label.to_string(), tx));
        // 거울 접속은 jsonl 운반이 없어 pane 당 수 초 — 다만 수가 많을 수 있다.
        match rx.recv_timeout(std::time::Duration::from_secs(120)) {
            Ok(Ok(summary)) => Ok(summary),
            Ok(Err(why)) => anyhow::bail!("unfold 실패: {why}"),
            Err(_) => anyhow::bail!("unfold 응답 없음(120초) — GUI 스레드를 확인해라"),
        }
    }

    fn register_ssh_machine(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        let text = |k: &str| params.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let ssh = kasa_socket::ssh_host::SshAddress::parse(text("ssh")).map_err(anyhow::Error::msg)?.uri();
        let label = kasa_device::machines::register_ssh(text("label"), &ssh, text("serve_socket"))
            .map_err(anyhow::Error::msg)?;
        Ok(serde_json::json!({ "label": label }))
    }

    fn list_machines(&self, from: Option<&str>) -> Result<serde_json::Value> {
        // 명부·폴링 캐시·원격 링크 표만 읽는다 — GUI 소유물이 없어 스레드 위임이
        // 필요 없다(home_machine 과 같은 이유).
        let here = from
            .and_then(kasa_remote::remote::remote_info)
            .map(|i| if i.label.is_empty() { i.base } else { i.label });
        let mut mirrors: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for id in kasa_pty::live_sessions() {
            if let Some(i) = kasa_remote::remote::remote_info(&id) {
                let key = if i.label.is_empty() { i.base } else { i.label };
                *mirrors.entry(key).or_default() += 1;
            }
        }
        // 스냅샷을 돈다 — 명부에서 빠져 이유만 남은 기기도 CLI 에 선다.
        let snap = kasa_device::machines::snapshot();
        let machines: Vec<serde_json::Value> = snap
            .iter()
            .map(|row| {
                let label = row.get("label").and_then(|l| l.as_str()).unwrap_or("");
                let online = row.get("online").and_then(|o| o.as_bool()).unwrap_or(false);
                let panes: Vec<&serde_json::Value> = row
                    .get("panes")
                    .and_then(|p| p.as_array())
                    .map(|a| {
                        a.iter()
                            .filter(|p| {
                                p.get("id").and_then(|v| v.as_str()).is_some_and(|s| s.starts_with('%'))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // 방치(`attention_kind: idle`)는 세지 않는다 — 기다림 수는 「사람 손이
                // 필요한 칸」을 말하고, 그게 주황과 같은 근거여야 화면과 숫자가 안 어긋난다.
                let waiting = panes
                    .iter()
                    .filter(|p| {
                        online && p.get("status")
                            .and_then(|v| v.as_str())
                            .is_some_and(|st| st.contains("wait"))
                            && crate::agent_state::wait_kind_of_row(p)
                                .is_some_and(crate::agent_state::WaitKind::needs_you)
                    })
                    .count();
                serde_json::json!({
                    "label": label,
                    "ssh": row.get("ssh").cloned(),
                    "guest": row.get("guest").and_then(|v| v.as_bool()).unwrap_or(false),
                    "gone": row.get("gone").and_then(|v| v.as_bool()).unwrap_or(false),
                    "link": row.get("link").cloned(),
                    "online": online,
                    "ago_secs": row.get("ago_secs").and_then(|a| a.as_u64()),
                    "build": row.get("build").cloned(),
                    "build_match": row.get("build_match").and_then(|b| b.as_bool()).unwrap_or(true),
                    "students": panes.len(),
                    "waiting": waiting,
                    "mirrored": mirrors.get(label).copied().unwrap_or(0),
                })
            })
            .collect();
        Ok(serde_json::json!({ "here": here, "machines": machines }))
    }

    fn home_machine(&self) -> Result<Option<(String, bool)>> {
        // 명부·폴링 캐시만 읽는다 — GUI 소유물이 없어 스레드 위임이 필요 없다.
        let Some(m) = kasa_device::machines::home_machine() else {
            return Ok(None);
        };
        let online = kasa_device::machines::snapshot()
            .iter()
            .find(|v| v.get("label").and_then(|l| l.as_str()) == Some(m.label.as_str()))
            .and_then(|v| v.get("online").and_then(|o| o.as_bool()))
            .unwrap_or(false);
        Ok(Some((m.label, online)))
    }

    fn split_fleet(
        &self,
        count: usize,
        from: Option<&str>,
        host_ratio: Option<f32>,
    ) -> Result<Vec<SurfaceInfo>> {
        self.prepare_action()?;
        // 기본 0.6 — 부른 쪽(오케스트레이터)이 대화를 읽는 자리라 학생 칸보다 넓어야
        // 한다. 사용자가 그려서 고른 비율이다(2026-08-13).
        let ratio = host_ratio.unwrap_or(0.6);
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketSplitFleet(
            count,
            from.map(str::to_string),
            ratio,
            tx,
        ));
        // 타임아웃이 split 과 같은 20초인 이유도 같다 — 부하가 걸리면 GUI 응답이
        // 밀리고, 그때 자리표시자로 떨어지면 「성공했다」로 읽혀 스폰이 통째로 샌다
        // (사용자 실사고 2026-08-05). 셸 N 개를 낳으므로 한 번 호출이 split 보다
        // 오래 걸리지만, 실측은 그래도 밀리초 단위다.
        let ids = match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(Ok(ids)) if !ids.is_empty() => ids,
            // 빈 목록을 성공으로 실어 보내지 않는다 — 부른 쪽이 실패를 감지할
            // 방법이 없어진다.
            Ok(Ok(_)) => anyhow::bail!("배치가 pane 을 하나도 안 만들었다"),
            Ok(Err(why)) => anyhow::bail!("배치 실패: {why}"),
            Err(_) => {
                anyhow::bail!("배치 응답 없음(20초) — GUI 스레드가 막혀 있다. 머신 부하를 확인해라")
            }
        };
        Ok(ids
            .into_iter()
            .map(|id| SurfaceInfo {
                id,
                workspace_id: FIXED_WORKSPACE_ID.into(),
                title: None,
                cwd: None,
                character: None,
            })
            .collect())
    }

    /// 셰임(`teammate_case_arms`/`install_claude_hook_shim`)이 조립하는 것과 **같은
    /// 규칙**으로 이름을 미리 짓는다: `<학생 슬러그>-p<pane 번호>` + cwd 기준 팀.
    /// 규칙이 갈리면 부른 쪽이 닿지 않는 인박스에 브리프를 넣고도 성공으로 읽으므로,
    /// 셰임 쪽을 고칠 땐 여기도 같이 고쳐야 한다.
    fn closed_panes(&self, discard: Option<&str>) -> anyhow::Result<serde_json::Value> {
        // `closed_panes` 는 App 필드라 이 스레드에서 직접 못 읽는다 — split 과 같은
        // 회신 채널 패턴으로 GUI 스레드에 물어본다.
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketClosedPanes(
            discard.map(str::to_string),
            tx,
        ));
        match rx.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(why)) => anyhow::bail!("{why}"),
            Err(_) => anyhow::bail!("되살리기 목록 응답 없음(10초) — GUI 스레드가 막혀 있다"),
        }
    }
    fn pane_shell(&self, surface_id: &str) -> Option<String> {
        kasa_pty::lookup_session(&self.addressed_pty(surface_id).ok()?)?.input_shell_name()
    }
    fn pane_agent(&self, surface_id: &str) -> Option<(String, String)> {
        let name = self
            .ws
            .lock()
            .unwrap()
            .pane_character
            .get(surface_id)
            .cloned()?;
        let slug = crate::theme::agent_slug(&name);
        let cwd = self
            .query_pane_pids()
            .into_iter()
            .find(|(p, _)| p == surface_id)
            .and_then(|(_, pid)| self.pane_cwd_live(pid))?;
        let team = kasa_students::team::team_name_for(&kasa_characters::character::mode_slug(&cwd));
        // 셰임은 팀명이 비면 트리플을 통째로 생략한다 — 그때는 이름도 안 생긴다.
        if team.is_empty() {
            return None;
        }
        Some((
            format!(
                "{slug}-p{}{}",
                surface_id.trim_start_matches('%'),
                crate::agent_name_suffix()
            ),
            team,
        ))
    }

    fn agent_prompt_idle(&self, surface_id: &str) -> Option<bool> {
        let session = kasa_pty::lookup_session(surface_id)?;
        // 끊긴 부모 사슬 아래의 하네스도 판정한다 — 끄는 쪽이 그 하네스를 찾은 길과 같아야 한다.
        let (agent, _) = kasa_pty::agent_pid_for_pane_shared(session.shell_pid()?, surface_id)?;
        self.hub.refresh();
        let turn_free = !self.hub.is_working(surface_id) && !self.hub.state(surface_id).needs_you();
        Some(turn_free && crate::tell_delivery::resumed_input_ready(&session, agent))
    }

    /// 모든 창 + 그 창의 pane 들. `move`(창 간 이동)를 쓰려면 **어느 창에 뭐가 있는지**
    /// 보여야 하는데, 이게 미구현이라 창 목록(`kasaterm-cli where`)이 늘 "(윈도우 없음)"을
    /// 냈다 — 이동 기능을 붙여 놓고 목적지를 못 찾는 상태였다.
    ///
    /// GUI RPC 없이 `ws.pane_window`(pane → 창 인덱스)로 짓는다. 그건 `publish_pty_layout`
    /// 이 **전 윈도우** leaf 를 채워 두는 미러라 socket 스레드에서 그대로 읽힌다
    /// (App 의 `windows`/`pty_layout` 은 GUI 스레드 소유라 여기서 못 본다).
    ///
    /// rect 는 **활성 창만** 채운다 — ws 에 실리는 layout 트리가 활성 창 하나뿐이다.
    /// 비활성 창은 pane 목록만 준다(이동 대상을 고르는 데는 그걸로 충분하다).
    fn set_ratio_between(&self, pairs: &[(String, String)], ratio: f32, axis: Option<kasa_socket::backend::SeamAxis>) -> Result<()> {
        let dir = axis.map(|a| match a {
            kasa_socket::backend::SeamAxis::Horizontal => kasa_pty::SplitDir::Horizontal,
            kasa_socket::backend::SeamAxis::Vertical => kasa_pty::SplitDir::Vertical,
        });
        let _ = self.proxy.send_event(UserEvent::SocketSetRatioBetween(pairs.to_vec(), ratio, dir));
        Ok(())
    }

    fn layout_barrier(&self, client: u64, seq: u64) -> Result<()> {
        self.proxy
            .send_event(UserEvent::LayoutBarrier(client, seq))
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))
    }

    fn device_colors(&self) -> Result<serde_json::Value> {
        Ok(crate::render::pane_identity::device_color_sync_table())
    }

    /// 이 앱에는 Git 열이 없지만, 옛 판 기기의 Git 열은 아직 이 창구로 이 기기 레포를 읽는다.
    fn git_col_view(&self, path: &str, commits: usize) -> Result<serde_json::Value> {
        let commits = if commits == 0 { 5 } else { commits };
        kasa_git::git_panel::panel_view(std::path::Path::new(path), None, &[], commits, kasa_git::git::PANEL_READ_TIMEOUT, None)
            .map_err(|_| anyhow::anyhow!("여기는 git 레포가 아니에요"))
    }

    fn prepare_action(&self) -> Result<()> {
        crate::app_control::prepare_action(&self.proxy)
    }

    fn app_control(&self, request: &kasa_socket::app_control::Request) -> Result<serde_json::Value> {
        request.validate()?;
        if let Some(base) = restart_remote(request.machine_id.as_deref())? {
            let result = kasa_remote::remote::remote_post_json(&base, "/app/control", &serde_json::to_value(request)?)?;
            anyhow::ensure!(result["machine_id"].as_str() == request.machine_id.as_deref(), "target identity changed");
            anyhow::ensure!(result["ok"] != false, "{}", result["error"].as_str().unwrap_or("app action failed"));
            return Ok(result);
        }
        crate::app_control::request(&self.proxy, request)
    }

    fn where_map(&self) -> Result<serde_json::Value> {
        use serde_json::json;
        // ws 를 잠그기 전에 — 안에서 다시 잠근다.
        let app = crate::app_control::request(&self.proxy, &kasa_socket::app_control::Request {
            action:kasa_socket::app_control::Action::Inspect, machine_id:None, expect:None, interrupt:false, display:None,
        }).map(|view|json!({"ready":view["ready"],"restore":view["restore"],"restoring":view["restoring"],
            "restore_progress":view["restore_progress"],"restore_complete":view["restore_complete"],"restore_error":view["restore_error"],"instance_id":view["instance_id"]}))
            .unwrap_or_else(|_|json!({"ready":false,"error":"app state unavailable; inspect before acting"}));
        let windows = self.windows_overview()?;
        let labels = self.sessions().labels;
        let ws = self.ws.lock().unwrap();
        let rooms: Vec<_> = windows.iter().map(|room| {
            let cells: Vec<_> = where_cells(&room.panes).into_iter().map(|(rect, row, col)| {
                let tabs: Vec<_> = ws.panes.get(&rect.surface_id).map(|pane| pane.tabs.iter().enumerate().map(|(i, tab)| {
                    let mut out = json!({"n": i + 1, "active": i == pane.active_tab,
                        "kind": where_kind(&tab.content), "title": tab.title});
                    if let Some(surface) = tab.pid.clone().or_else(|| (i == 0).then(|| rect.surface_id.clone())) {
                        if let Some(who) = ws.pane_character.get(&surface) { out["character"] = json!(who); }
                        out["surface"] = json!(surface);
                    }
                    if let Some(web) = tab.web() { out["url"] = json!(web.url); }
                    if let Some(path) = &tab.preview_path { out["path"] = json!(path.to_string_lossy()); }
                    out
                }).collect()).unwrap_or_default();
                json!({"cell": rect.surface_id, "row": row, "col": col,
                    "x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h, "tabs": tabs})
            }).collect();
            let number = ws.room_numbers.get(room.idx);
            json!({"window": room.idx, "room_number": number.and_then(|n| n.shown),
                "view_of": number.and_then(|n| n.view_of.clone()),
                "label": labels.get(room.idx), "active": room.active, "cells": cells})
        }).collect();
        Ok(json!({ "rooms": rooms, "app":app }))
    }

    fn windows_overview(&self) -> Result<Vec<kasa_socket::backend::WindowOverview>> {
        // ws 를 잠그기 **전에** 부른다 — std Mutex 는 재진입이 안 돼 안에서 부르면 멈춘다.
        let active_rects = self.window_layout().unwrap_or_default();
        let ws = self.ws.lock().unwrap();
        let mut by_win: std::collections::BTreeMap<usize, Vec<String>> = Default::default();
        for (pane, idx) in &ws.pane_window {
            if crate::internal_room::InternalRoomKind::from_pane(pane).is_some() {
                continue;
            }
            by_win.entry(*idx).or_default().push(pane.clone());
        }
        // 활성 창 = 활성 leaf 집합의 아무 pane 이 속한 창.
        let active_idx = ws
            .active_window_panes
            .iter()
            .find_map(|p| ws.pane_window.get(p))
            .copied();
        // 안 보는 방의 배치는 publish_pty_layout 이 펴 둔 것(`window_layouts`)으로 —
        // 폰 미니맵이 방마다 「누가 어디에 어떤 크기로」를 그린다.
        let others: HashMap<usize, Vec<PaneRect>> = ws
            .window_layouts
            .iter()
            .map(|(i, l)| (*i, rects_of(l)))
            .collect();
        let aspect = ws.grid_aspect;
        let labels = ws.room_labels.clone();
        // 자리마다 탭 줄 — 탭이 둘 이상인 pane 만. 보조 탭의 pid 는 `pid_to_pane` 으로
        // 방에는 실리지만 배치도 칸은 바깥 pane 하나라, 폰에서는 탭 학생이 어디 있는지
        // 알 길이 없었다.
        // 첫 탭의 pid 는 비어 있을 수 있다 — 바깥 pane 의 번호가 곧 첫 탭이라 안
        // 적는 경로가 있다(복원된 pane). 그대로 걸러 내면 탭이 둘이어도 목록엔 하나만
        // 남아 폰이 탭 줄을 안 그린다(2026-09-08 스즈 실측). 그림·마크다운 탭은
        // pid 가 없어 빠지므로, 앞 탭 자리는 남은 목록 기준으로 다시 센다.
        let tabs_of: HashMap<String, (Vec<String>, Option<usize>)> = ws
            .panes
            .iter()
            .filter(|(_, p)| p.tabs.len() > 1)
            .map(|(id, p)| {
                let kept: Vec<(usize, String)> = p
                    .tabs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| {
                        t.pid.clone().or_else(|| (i == 0).then(|| id.clone())).map(|pid| (i, pid))
                    })
                    .collect();
                let active = kept.iter().position(|(i, _)| *i == p.active_tab);
                (id.clone(), (kept.into_iter().map(|(_, pid)| pid).collect(), active))
            })
            .collect();
        drop(ws);
        let stamp_tabs = |mut rects: Vec<PaneRect>| -> Vec<PaneRect> {
            for r in rects.iter_mut() {
                if let Some((pids, active)) = tabs_of.get(&r.surface_id) {
                    r.tabs = pids.clone();
                    r.tab_active = *active;
                }
            }
            rects
        };
        Ok(by_win
            .into_iter()
            .map(|(idx, mut surfaces)| {
                surfaces.sort();
                let active = Some(idx) == active_idx;
                kasa_socket::backend::WindowOverview {
                    idx,
                    active,
                    panes: stamp_tabs(window_member_rects(&surfaces, if active {
                        active_rects.clone()
                    } else {
                        others.get(&idx).cloned().unwrap_or_default()
                    })),
                    surfaces,
                    aspect,
                    name: labels.get(idx).map(|l| l.0.clone()).unwrap_or_default(),
                    cwd: labels.get(idx).map(|l| l.1.clone()).unwrap_or_default(),
                }
            })
            .collect())
    }

    fn new_window(&self) -> Result<()> {
        self.prepare_action()?;
        // 창 생성은 회신할 게 없다(창 인덱스는 `windows` 로 읽는다) — 이벤트만 던진다.
        let _ = self.proxy.send_event(UserEvent::SocketNewWindow);
        Ok(())
    }

    /// 부른 pane **안에 새 탭**. 쪼개지 않으므로 화면이 안 줄어든다 — 학생을 하나 더
    /// 띄울 때마다 split 하면 네 번째쯤에서 다 종잇장이 된다(사용자 2026-08-05).
    ///
    /// `focus=false`(기본)면 새 탭이 활성탭을 뺏지 않는다 — 서브에이전트를 자기
    /// pane 탭에 띄우는 것이 이 경로의 주 용도라, 부모가 보이던 화면이 그대로 남아야
    /// 한다(사용자 2026-08-18).
    fn new_tab(&self, outer: Option<&str>, focus: bool) -> Result<SurfaceInfo> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketNewTab(
            outer.map(str::to_string),
            focus,
            tx,
        ));
        // 타임아웃·자리표시자 정책은 split 과 같다 — 못 만들었으면 못 만들었다고
        // 답해야 호출자가 재시도를 고를 수 있다.
        let id = match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(Ok(id)) if !id.is_empty() => id,
            Ok(Ok(_)) => anyhow::bail!("new_tab 이 빈 pane id 를 돌려줬다"),
            Ok(Err(why)) => anyhow::bail!("탭 생성 실패: {why}"),
            Err(_) => anyhow::bail!(
                "탭 생성 응답 없음(20초) — GUI 스레드가 막혀 있다. 머신 부하를 확인해라"
            ),
        };
        // A tab carries the same provenance as a split pane.
        if let Some(parent) = outer.filter(|p| *p != id) {
            self.remember_spawner(&id, parent);
        }
        Ok(SurfaceInfo {
            id,
            workspace_id: FIXED_WORKSPACE_ID.into(),
            title: None,
            cwd: None,
            character: None,
        })
    }

    /// pane 을 다른 pane 옆으로 — **대상이 다른 창이면 창을 건너뛴다.** PTY 는 안
    /// 죽고 레이아웃 트리만 옮겨 붙는다(GUI 의 사이드바 드롭과 같은 경로).
    fn move_surface(
        &self,
        surface_id: &str,
        target: &str,
        direction: SplitDirection,
        tab: bool,
    ) -> Result<()> {
        self.prepare_action()?;
        let zone = match direction {
            SplitDirection::Left => crate::DropZone::Left,
            SplitDirection::Right => crate::DropZone::Right,
            SplitDirection::Up => crate::DropZone::Up,
            SplitDirection::Down => crate::DropZone::Down,
            // 놓을 방향을 안 정했으면 오른쪽 — 창이 대개 가로로 넓다. split 처럼
            // 종횡비로 고르지 않는 이유: 여기선 "어디에 붙일지"가 사용자 의도라
            // 자동으로 뒤집으면 놓인 자리가 예측이 안 된다.
            SplitDirection::Auto => crate::DropZone::Right,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketMovePane(
            surface_id.to_string(),
            target.to_string(),
            zone,
            tab,
            tx,
        ));
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(why)) => anyhow::bail!("이동 실패: {why}"),
            Err(_) => anyhow::bail!("이동 응답 없음(20초) — GUI 스레드가 막혀 있다"),
        }
    }

    fn place_tab(&self, placement: kasa_socket::backend::TabPlacement) -> Result<()> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SocketPlaceTab(placement, tx))?;
        rx.recv_timeout(std::time::Duration::from_secs(8))?
            .map_err(anyhow::Error::msg)
    }

    fn close_window(&self, idx: usize) -> Result<()> {
        self.prepare_action()?;
        // 방(창) 닫기 — 폰 허브의 「방 닫기」가 `/cmd` 로 부른다(2026-09-07). 결과를
        // 기다리는 이유는 close_surface 와 달리 거절이 있어서다(마지막 사용자 방).
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketCloseWindow(idx, None, tx));
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(why)) => anyhow::bail!("{why}"),
            Err(_) => anyhow::bail!("방 닫기 응답 없음(20초) — GUI 스레드가 막혀 있다"),
        }
    }

    fn close_window_checked(&self, idx: usize, addresses: Vec<serde_json::Value>) -> Result<()> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = self.proxy.send_event(UserEvent::SocketCloseWindow(idx, Some(addresses), tx));
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|_| anyhow::anyhow!("방 닫기 응답 없음(20초)"))?
            .map_err(anyhow::Error::msg)
    }

    fn close_checked(&self, request: &serde_json::Value) -> Result<serde_json::Value> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SocketCloseChecked(false, request.clone(), tx))
            .map_err(|_| anyhow::anyhow!("GUI event loop closed"))?;
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|_| anyhow::anyhow!("닫기 응답을 아직 받지 못했어요"))?
            .map_err(anyhow::Error::msg)
    }

    fn reopen_checked(&self, request: &serde_json::Value) -> Result<serde_json::Value> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SocketCloseChecked(true, request.clone(), tx))
            .map_err(|_| anyhow::anyhow!("GUI event loop closed"))?;
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|_| anyhow::anyhow!("되살리기 응답을 아직 받지 못했어요"))?
            .map_err(anyhow::Error::msg)
    }

    fn close_surface(&self, surface_id: &str) -> Result<()> {
        self.prepare_action()?;
        let web_existed = is_web_shell(surface_id)
            && (kasa_pty::lookup_session(surface_id).is_some() || kasa_pty::kept_sessions().iter().any(|id| id == surface_id));
        // 로컬 PTY 모드: close 도 split/focus 처럼 GUI 스레드에 위임(App.pty 는
        // 별도 스레드서 못 만짐). layout.rs close_pane 이 leaf 제거 + 다음 pane
        // 으로 포커스 이동까지 한다.
        let _ = self
            .proxy
            .send_event(UserEvent::SocketClose(surface_id.to_string()));
        if is_web_shell(surface_id) {
            anyhow::ensure!(web_existed, "{surface_id} 셸이 이 기기에 없다");
            return release_web_shell(surface_id, std::time::Duration::from_secs(2));
        }
        Ok(())
    }

    fn capture_surface(
        &self,
        surface_id: &str,
        path: Option<&str>,
        max_width: u32,
    ) -> Result<serde_json::Value> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketCapture(
                surface_id.to_string(),
                path.map(|s| s.to_string()),
                max_width,
                tx,
            ))
            .map_err(|_| anyhow::anyhow!("gui event loop is gone"))?;
        // GUI 가 이벤트를 받아 한 프레임을 그리고 리드백까지 마쳐야 답이 온다. 창이
        // 다른 창 뒤에 있거나 리사이즈 중이면 그 프레임이 늦으므로 넉넉히 준다 —
        // 무한 대기는 안 된다(소켓 워커가 물려 다른 명령까지 멈춘다).
        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => anyhow::bail!("{e}"),
            Err(_) => anyhow::bail!("capture timed out (window may be minimized)"),
        }
    }

    fn send_text(&self, surface_id: Option<&str>, text: &str) -> Result<()> {
        self.prepare_action()?;
        // 대상 surface 가 지정됐는데 현재 없는 pane 이면 거부 — 재시작·종료로 사라진 학생에게
        // tell 이 검증 없이 ok 만 받고 조용히 사라지던 오발송을 막는다(사용자). 보낸 쪽이 ok:false
        // 로 즉시 알아 떠맡기/--resume 을 결정한다. None(focused)은 항상 통과.
        if let Some(sid) = surface_id {
            // pane 뿐 아니라 **탭 pid** 도 유효한 대상이다(`surface.new_tab` 이 주는 id).
            // 탭은 `ws.panes` 가 아니라 `pid_to_pane` 에 등록되므로 panes 만 보면 방금
            // 만든 탭이 "없는 pane" 으로 거절된다 — 만들어 놓고 아무것도 못 보내니
            // 기능이 통째로 무의미했다. 배달 경로(`pty_for_pane`)는 원래 탭을 찾는다.
            let ws = self.ws.lock().unwrap();
            let known = ws.panes.contains_key(sid) || ws.pid_to_pane.contains_key(sid);
            drop(ws);
            if !known {
                anyhow::bail!("surface {sid} 없음 — 재시작·종료로 사라진 pane (오발송 방지)");
            }
            let pid = self.addressed_pty(sid)?;
            if kasa_pty::lookup_session(&pid).is_some_and(|p| p.input_closed()) {
                anyhow::bail!("surface {sid} is closed — reopen it before assigning work");
            }
            // 막 나눈 칸에 띄우는 줄(launch·학생 부팅)은 셸이 첫 프롬프트를 그린 뒤에 친다 — `shell_starting` 머리말.
            if let Some(session) = kasa_pty::lookup_session(&pid) {
                while session.shell_starting() {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
        let _ = self.proxy.send_event(UserEvent::SocketBytes(
            surface_id.map(|s| s.to_string()),
            text.as_bytes().to_vec(),
        ));
        Ok(())
    }

    fn server(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SocketServer(params.clone(), tx))
            .map_err(|_| anyhow::anyhow!("GUI event loop is gone"))?;
        rx.recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|_| anyhow::anyhow!("server registration timed out"))?
            .map_err(anyhow::Error::msg)
    }

    fn send_key(&self, surface_id: Option<&str>, key: &str) -> Result<()> {
        self.prepare_action()?;
        if let Some(sid) = surface_id {
            let pid = self.addressed_pty(sid)?;
            if kasa_pty::lookup_session(&pid).is_some_and(|p| p.input_closed()) {
                anyhow::bail!("surface {sid} is closed — reopen it before sending keys");
            }
        }
        let _ = self.proxy.send_event(UserEvent::SocketBytes(
            surface_id.map(|s| s.to_string()),
            key_to_bytes(key),
        ));
        Ok(())
    }

    fn browser_sync_ask(&self, id: &str) -> Result<String> {
        let ask = crate::native_settings::device_account::vault::Ask::parse(id).ok_or_else(|| anyhow::anyhow!("모르는 확인이에요: {id}"))?;
        self.proxy.send_event(UserEvent::BrowserSyncAsk(ask)).map_err(|_| anyhow::anyhow!("카사텀 창이 닫혀 있어요"))?;
        Ok(ask.reply().to_string())
    }

    fn open_url(&self, url: &str, target: Option<&str>) -> Result<()> {
        let _ = self.proxy.send_event(UserEvent::SocketOpenUrl(
            url.to_string(),
            target.map(|s| s.to_string()),
        ));
        Ok(())
    }

    fn open_preview(&self, kind: &str, path: &str, target: Option<&str>) -> Result<()> {
        // kind=web 은 파일이 아니라 URL — open_file 확장자 분기로 못 가고,
        // winit 창 생성이 필요해 별도 이벤트로 GUI 에 위임한다.
        if kind == "web" {
            let _ = self.proxy.send_event(UserEvent::SocketOpenWeb(
                path.to_string(),
                target.map(|s| s.to_string()),
            ));
            return Ok(());
        }
        // imgopen/mdopen 셰임·SendUserFile 훅 → 미리보기를 요청 pane 의 보조 탭으로
        // (크롬 탭처럼). `target` = 요청자의 $KASATERM_PANE_ID(=pid) — GUI 가
        // outer_for_pty 로 그 pane 을 찾아 거기 탭으로 붙인다. 별도 split 으로 띄우면
        // web view 멀티뷰가 터미널 pane 만 미러해 빈 pane 으로 보였던 문제 해소. 로컬 PTY
        // 모드는 App.pty 를 별도 스레드서 못 만져 GUI 에 위임(open_file 이 확장자 분기·
        // 디코드·탭 push 까지). 데몬 제거로 빠졌던 것.
        let _ = self.proxy.send_event(UserEvent::SocketOpenPreview(
            path.to_string(),
            target.map(|s| s.to_string()),
        ));
        Ok(())
    }

    fn surface_cd(&self, surface: &str, path: &str) -> Result<()> {
        self.prepare_action()?;
        crate::shell_cd::surface_cd(surface, path)
    }

    fn open_document(&self, path: &str) -> Result<()> {
        // 상대 경로는 보낸 쪽 폴더 기준이라 여기서 풀면 엉뚱한 파일이 열린다.
        let file = std::path::Path::new(path);
        if !file.is_absolute() || !file.is_file() {
            anyhow::bail!("열 파일이 없어요: {path}");
        }
        let _ = self.proxy.send_event(UserEvent::OpenMarkdownWindow(path.to_string()));
        Ok(())
    }

    /// 웹 pane 조종 — 웹뷰가 GUI 스레드 소유(!Send)라 위임하고 reply 채널로
    /// 결과를 기다린다(`spawn_student` 패턴). 10초 상한: eval 은 페이지 JS 가
    /// 안 돌아오면(무한루프·탭 죽음) 영영 안 오는데, 소켓 스레드를 그보다 오래
    /// 세워 두면 다른 CLI 호출까지 밀린다.
    fn web_drive(&self, op: &str, arg: &str, surface: Option<&str>) -> Result<String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketWebDrive {
                op: op.to_string(),
                arg: arg.to_string(),
                surface: surface.map(|s| s.to_string()),
                reply: tx,
            })
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        match rx.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => anyhow::bail!(e),
            Err(_) => anyhow::bail!(
                "웹 pane 이 10초 안에 답하지 않았다 — 페이지가 멈췄거나 pane 이 닫혔을 수 있다"
            ),
        }
    }

    /// 폰은 데스크톱 쪽 줄에서 명령을 가져간다(GUI 스레드와 무관). 화면은 여기서 파일로 쓴다.
    fn phone_browser(&self, op: &str, arg: &str, timeout_ms: u64) -> Result<serde_json::Value> {
        if op == "shot" && !std::path::Path::new(arg).is_absolute() {
            anyhow::bail!("shot 은 저장할 절대경로가 필요하다");
        }
        let outcome = kasa_browser::phone::call(op, if op == "shot" { "" } else { arg }, std::time::Duration::from_millis(timeout_ms))
            .map_err(|e| anyhow::anyhow!(e))?;
        match outcome {
            kasa_browser::phone::Outcome::Png(png) => {
                std::fs::write(arg, &png)?;
                Ok(serde_json::json!({ "path": arg, "bytes": png.len() }))
            }
            kasa_browser::phone::Outcome::Json(v) => Ok(v),
        }
    }

    /// 살아 있는 토큰을 그대로 읽는다 — atomic 슬롯 로드뿐이라 GUI 스레드에
    /// 위임(`EventLoopProxy`)할 필요가 없다. `App` 상태를 안 만지는 몇 안 되는
    /// 창구다.
    fn design_tokens(&self) -> serde_json::Value {
        crate::theme::tokens_json()
    }

    /// 테마 카드 목록은 `theme_rows()` 를 그대로 쓴다 — **캐시된 함수**라서 매
    /// 요청에 79명치 theme.json 을 다시 파싱하지 않는다(네이티브 화면이 이미
    /// 같은 이유로 이걸 쓴다). 미리보기 얼굴은 경로가 아니라 slug 만 넘긴다:
    /// 파일 경로를 웹에 흘리면 그게 곧 임의 파일 읽기 창구가 된다.
    fn settings_characters(&self) -> serde_json::Value {
        let themes: Vec<serde_json::Value> = theme_rows()
            .into_iter()
            .map(|r| {
                // 고른 이름은 **그 테마 것만** 싣는다. 명단 전체(11테마 300명)를
                // 실으면 설정 화면을 열 때마다 그만큼이 오가는데, 화면은 접힌
                // 상태에서 「n/m」만 있으면 되고 펼칠 때 `/theme-roster` 로 받는다.
                let picked = kasa_characters::character::picks_of_theme(if r.id.is_empty() {
                    kasa_characters::character::BASE_THEME_KEY
                } else {
                    &r.id
                });
                serde_json::json!({
                    "id": r.id,
                    "label": r.label,
                    "count": r.count,
                    "faces": r.faces.into_iter().map(|(slug, _)| slug).collect::<Vec<_>>(),
                    "picked": picked,
                })
            })
            .collect();
        // characters_json 은 활성 테마의 theme.json 을 최우선으로 본다 — 그래서
        // 테마를 고르면 이 목록도 함께 바뀐다.
        let roster = kasa_characters::character::characters_json()
            .as_ref()
            .map(roster_entries)
            .unwrap_or_default();
        serde_json::json!({
            "active_theme": kasa_characters::character::active_theme_id(),
            "user_name": kasa_characters::character::user_name().unwrap_or_default(),
            // persona 토글은 로스터와 같은 화면에 있다 — 상태를 안 실으면 웹이
            // 토글을 항상 켜진 모양으로 그려 화면이 거짓말을 한다.
            "persona_enabled": read_claude_persona(),
            "themes": themes,
            "roster": roster,
            // 모델 후보 — 로스터 파일의 `models` 에서 온다. 화면이 하드코딩하지
            // 않는 이유는 커스텀 모델을 원본에 적어 늘릴 수 있어야 해서다.
            "models": kasa_characters::character::characters_json()
                .as_ref()
                .map(kasa_characters::character::model_choices)
                .unwrap_or_default()
                .into_iter()
                .map(|c| serde_json::json!({
                    "label": c.label, "model": c.model, "backend": c.backend,
                }))
                .collect::<Vec<_>>(),
        })
    }

    fn character_face(&self, slug: &str, theme: Option<&str>) -> Option<Vec<u8>> {
        if !safe_path_component(slug) {
            return None;
        }
        // 새 폴더 구조(`profile/<slug>.png`) 먼저, 옛 평면 이름이 폴백 — 상대 경로
        // 규약은 render.rs 가 정본이라 여기서 다시 조립하지 않는다.
        let rels = [
            crate::render::profile_rel(slug, true),
            crate::render::profile_rel(slug, false),
        ];
        // 테마를 지정했으면 그 폴더 안에서만 찾는다. 없으면 404 로 두고 번들로
        // 떨어지지 않는다 — 카드는 "이 테마의 얼굴"을 보이는 자리라, 폴백하면
        // 그 테마에 없는 그림이 그 테마 것처럼 보인다.
        if let Some(id) = theme.filter(|s| !s.is_empty()) {
            if !safe_path_component(id) {
                return None;
            }
            let root = kasa_characters::character::themes_root()?;
            let dir = root.join(id);
            let sprites = dir.join("sprites");
            return rels
                .iter()
                .find_map(|r| read_file_under(&root, &sprites.join(r)));
        }
        // 활성 스프라이트 폴더(테마의 sprites/ 또는 ~/.config/kasaterm/students/)가
        // 번들을 덮어쓴다 — 네이티브 로더와 같은 순서다(render.rs `user_asset_rgba`
        // 우선). 순서가 뒤집히면 사용자가 넣은 그림이 무시된다.
        if let Some(dir) = students_dir() {
            if let Some(b) = rels
                .iter()
                .find_map(|r| read_file_under(&dir, &dir.join(r)))
            {
                return Some(b);
            }
        }
        // 번들 PNG 는 **이미 바이너리에 있는 것을 재사용**한다. 여기서 다시
        // include_bytes! 하면 79장이 두 번 들어가 바이너리가 그만큼 커진다.
        crate::render::student_profile_png(slug).map(|b| b.to_vec())
    }

    fn character_sprite(&self, slug: &str, motion: &str, frame: usize) -> Option<Vec<u8>> {
        character_sprite_bytes(slug, motion, frame)
    }

    fn student_walk_sheet(&self, slug: &str) -> Option<(Vec<u8>, usize, u32)> {
        safe_path_component(slug).then(|| crate::sprites::student_walk_sheet(slug)).flatten()
    }

    fn claude_mod_face(&self, name: &str) -> Option<serde_json::Value> {
        if !crate::theme::character_appearance() {
            return None;
        }
        let color = kasa_characters::character::header_color_any(name);
        let face = kasa_characters::character::slug_for_any(name)
            .filter(|slug| safe_path_component(slug))
            .and_then(|slug| write_mod_face(&slug));
        let mut body = serde_json::json!({ "name": name, "color": color });
        if let Some((file, generation)) = face {
            body["file"] = serde_json::json!(file.display().to_string());
            body["generation"] = serde_json::json!(generation);
        }
        Some(body)
    }

    fn character_sprite_status(&self, slug: &str) -> serde_json::Value {
        if !safe_path_component(slug) {
            return serde_json::Value::Null;
        }
        let motions: Vec<serde_json::Value> = SPRITE_MOTIONS
            .iter()
            .map(|m| {
                let (n, ext) = sprite_spec(m).unwrap_or((0, "png"));
                let user = user_sprite_layout(slug, m).is_some();
                let bundled = match *m {
                    "profile" => crate::render::student_profile_png(slug).is_some(),
                    "gif" => kasa_characters::bundled::idle_gif(slug).is_some(),
                    _ => crate::render::student_sprite_png(slug, m).is_some(),
                };
                // `none` 은 오류가 아니다 — 번들에 gif 가 없는 캐릭터가 대부분이라,
                // 화면이 "기본 그림 없음"을 그려야 사용자가 넣을 자리임을 안다.
                let source = if user {
                    "user"
                } else if bundled {
                    "bundled"
                } else {
                    "none"
                };
                serde_json::json!({ "motion": m, "frames": n, "ext": ext, "source": source })
            })
            .collect();
        serde_json::json!({ "slug": slug, "motions": motions })
    }

    fn save_character_sprite(
        &self,
        slug: &str,
        motion: &str,
        frames: &[Vec<u8>],
    ) -> Result<serde_json::Value> {
        let n = save_character_sprite_files(slug, motion, frames)?;
        self.refresh_assets_best_effort();
        Ok(serde_json::json!({ "ok": true, "motion": motion, "frames": n }))
    }

    fn clear_character_sprite(&self, slug: &str, motion: &str) -> Result<serde_json::Value> {
        let removed = clear_character_sprite_files(slug, motion)?;
        self.refresh_assets_best_effort();
        Ok(serde_json::json!({ "ok": true, "motion": motion, "removed": removed }))
    }

    fn save_character(
        &self,
        req: kasa_socket::backend::CharacterSave,
    ) -> Result<serde_json::Value> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketSaveCharacter(req, tx))
            .map_err(|_| anyhow::anyhow!("gui event loop is gone"))?;
        // 파일 두 번 쓰기(성격·이름)와 shim 재생성이 끝나야 답이 온다 — 밀리초
        // 단위지만 GUI 가 프레임을 그리는 중이면 그 뒤로 밀린다. 무한 대기는 안
        // 된다(소켓 워커가 물려 다른 명령까지 멈춘다).
        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => anyhow::bail!("{e}"),
            Err(_) => anyhow::bail!("저장이 시간 안에 안 끝났어요"),
        }
    }

    fn lua(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value> {
        crate::lua_config::socket(method, params)
    }

    fn settings_action(
        &self,
        action: &str,
        id: Option<&str>,
        label: Option<&str>,
    ) -> Result<serde_json::Value> {
        if action == "onboarding-state" {
            return Ok(crate::settings::onboarding_state_json());
        }
        // 폰이 「Face ID 로 연결」 뒤 부른다 — 화면의 1분 주기를 기다리지 않고 자동 믿기 규칙을 지금 돌린다.
        // 믿는 것은 `op_approval::auto_pick` 규칙이 고른 열쇠뿐이고 토큰은 이 길로 안 다닌다.
        if action == "op-link" {
            return Ok(match kasa_device::op_approval::sync() {
                Ok((status, rest)) => serde_json::json!({"ok": true, "op": status, "waiting": rest.len()}),
                Err(error) => serde_json::json!({"ok": true, "op": kasa_device::op_approval::status(), "error": error.to_string()}),
            });
        }
        if action == "set-browser-target" {
            let wanted = label.unwrap_or("");
            let own_id = kasa_device::mobile::machine_identity();
            let local = browser_target_is_local(wanted, id,
                &kasa_device::machines::self_label(), own_id.as_deref());
            let chosen = if local {
                String::new()
            } else {
                match id {
                    Some(id) => kasa_device::machines::find_route(&format!("~{id}"))
                        .map(|machine| machine.label)
                        .ok_or_else(|| anyhow::anyhow!("선택한 기기 ID를 이 기기의 명부에서 찾지 못했어요"))?,
                    None => wanted.to_string(),
                }
            };
            anyhow::ensure!(local || !chosen.is_empty(), "브라우저 기기가 지정되지 않았어요");
            save_browser_target(&chosen)?;
            return Ok(serde_json::json!({"ok": true, "machine": chosen}));
        }
        // 폰이 「이 폰」을 고르면 — 학생 도구의 크롬은 그대로, `open` 의 도착지만 폰.
        if action == "set-open-target" {
            let phone = id == Some(kasa_device::machines::OPEN_TARGET_PHONE);
            anyhow::ensure!(phone || id.unwrap_or("").is_empty(), "모르는 도착지예요");
            write_setting("open_url_target",
                serde_json::json!(if phone { kasa_device::machines::OPEN_TARGET_PHONE } else { "" }));
            return Ok(serde_json::json!({"ok": true, "phone": phone}));
        }
        // 언어는 파일 한 줄이고 GUI 상태가 아니다 — 비울 캐시도, 다시 그릴 네이티브
        // 화면도 없다(설정 화면 문구는 웹이 쥔다). 그래서 GUI 왕복을 타지 않는다.
        if action == "set-language" {
            let lang = match id {
                Some("ko") | Some("en") => id.unwrap_or("ko"),
                // 모르는 값을 파일에 박으면 다음 부팅에 조회가 조용히 한국어로
                // 떨어져, 사용자는 자기 선택이 씹혔다고 읽는다. 거부하고 알린다.
                _ => anyhow::bail!("모르는 언어예요"),
            };
            write_setting("language", serde_json::json!(lang));
            return Ok(serde_json::json!({ "ok": true, "language": lang }));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketSettingsAction(
                action.to_string(),
                crate::SettingsActionArgs { id: id.map(str::to_string), label: label.map(str::to_string) },
                tx,
            ))
            .map_err(|_| anyhow::anyhow!("gui event loop is gone"))?;
        // 테마 복제는 80명치 로스터와 그림 폴더를 통째로 복사한다 — 저장보다 훨씬
        // 오래 걸릴 수 있어 여유를 더 준다. 무한 대기는 여전히 안 된다(소켓 워커가
        // 물리면 다른 명령까지 함께 멈춘다).
        let mut value = match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            // Login capabilities belong to this reply, never the shared settings metadata cell.
            Ok(Ok(v)) if action.starts_with("claude-phone-login-") => v,
            Ok(Ok(v)) => crate::settings::merge_web_codes(v),
            // 거부도 **JSON 으로** 돌려준다. `Err` 로 올려보내면 문자열 하나만 남아
            // 문구 코드를 실을 자리가 없다(웹은 그 코드로 자기 말로 옮긴다) — 회신
            // 형식은 HTTP 쪽이 만들던 `{ok:false, error}` 와 같다.
            Ok(Err(_)) if action.starts_with("claude-phone-login-") => serde_json::json!({"ok": false, "error_code": "phone_login_unavailable"}),
            Ok(Err(e)) => crate::settings::reject_json(e),
            Err(_) => anyhow::bail!("시간 안에 안 끝났어요"),
        };
        if value.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            if matches!(action, "complete-onboarding" | "skip-onboarding") {
                let mut state = crate::settings::onboarding_state_json();
                if let Some(obj) = state.as_object_mut() {
                    obj.insert("ok".to_string(), serde_json::Value::Bool(true));
                    obj.insert("close".to_string(), serde_json::Value::Bool(true));
                }
                return Ok(state);
            }
            if matches!(
                action,
                "terminal-profile-import" | "font-family" | "font-path"
            ) {
                if let Some(obj) = value.as_object_mut() {
                    obj.insert(
                        "restart_required".to_string(),
                        serde_json::json!(crate::onboarding::font_restart_required()),
                    );
                }
            }
        }
        Ok(value)
    }

    fn agent_choice(&self, machine: Option<&str>) -> Result<serde_json::Value> {
        let machine = machine.unwrap_or("").trim_start_matches('~');
        if machine.is_empty() || kasa_device::mobile::machine_identity().as_deref() == Some(machine) {
            let (tx, rx) = std::sync::mpsc::channel();
            self.proxy.send_event(UserEvent::AgentChoice(tx)).map_err(|_| anyhow::anyhow!("GUI event loop closed"))?;
            return rx.recv_timeout(std::time::Duration::from_secs(8))
                .map_err(|_| anyhow::anyhow!("사용량 선택 응답 시간 초과"))?.map_err(anyhow::Error::msg);
        }
        let base = kasa_device::machines::find_route(&format!("~{machine}"))
            .ok_or_else(|| anyhow::anyhow!("대상 기기를 명부에서 찾지 못했어요"))?.base;
        let values = kasa_remote::remote::remote_get_json_bounded(&base, "/settings/values", 2 * 1024 * 1024)?;
        let choice = kasa_socket::agent_choice::choose_current(&values).map_err(anyhow::Error::msg)?;
        Ok(serde_json::to_value(choice)?)
    }

    fn agent_plan(&self, machine: Option<&str>, peek: bool) -> Result<serde_json::Value> {
        if let Some(base) = restart_remote(machine)? {
            let path = if peek { "/agents/plan?params=%7B%22peek%22%3Atrue%7D" } else { "/agents/plan" };
            let plan = kasa_remote::remote::remote_get_json_bounded(&base, path, 64*1024)?;
            return crate::account_launch::remote_plan(&plan,machine);
        }
        let (tx,rx)=std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::AgentPlan(peek, tx)).map_err(|_|anyhow::anyhow!("app event loop gone"))?;
        rx.recv_timeout(std::time::Duration::from_secs(8)).map_err(|_|anyhow::anyhow!("account plan timed out"))?.map_err(anyhow::Error::msg)
    }

    fn agent_account_env(&self, surface: &str, pid: u32, selected: &kasa_socket::agent_choice::Selection, resuming: bool) -> Result<serde_json::Value> {
        anyhow::ensure!(kasa_socket::server::peer_pid()==Some(pid),"account launch process identity does not match the socket client");
        selected.validate().map_err(anyhow::Error::msg)?;
        anyhow::ensure!(!kasa_remote::remote::is_remote_pane(surface),"account launch must run on the source machine");
        let pane=kasa_pty::lookup_session(surface).ok_or_else(||anyhow::anyhow!("launch pane disappeared"))?;
        anyhow::ensure!(crate::account_launch::hosts(&pane,pid),"account launcher is not in this pane");
        let (tx,rx)=std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::AgentAccountsSnapshot(tx)).map_err(|_|anyhow::anyhow!("app event loop gone"))?;
        let values=rx.recv_timeout(std::time::Duration::from_secs(8)).map_err(|_|anyhow::anyhow!("account snapshot timed out"))?;
        let (selected,env)=crate::account_launch::resolve_or_substitute(&values,selected,resuming)?;
        let selected=&selected;
        let binding=crate::account_launch::Binding::new(pid,selected.clone())?;
        anyhow::ensure!(crate::account_launch::hosts(&pane,pid),"launch pane changed");
        anyhow::ensure!(kasa_pty::lookup_session(surface).is_some_and(|current|Arc::ptr_eq(&pane,&current)),"launch pane was replaced");
        let mut ws=self.ws.lock().unwrap();
        anyhow::ensure!(ws.outer_for_pty(surface).is_some(),"launch pane closed");
        anyhow::ensure!(binding.live(),"account launch process ended or changed");
        ws.auto_accounts.insert(surface.into(),binding);
        Ok(serde_json::json!({"provider":selected.provider,"account_id":selected.account_id,"env":env}))
    }

    fn watch_account_usage(&self) {
        crate::handler::watch_account_usage();
    }

    /// 값은 GUI 스레드의 `App` 이 정본이라(UI 배율처럼 파일에 없는 값이 있다) 여기서
    /// 파일을 직접 읽지 않는다. `values` 액션이 그 스레드에서 스냅샷을 굽고, 회신이
    /// 돌아온 **뒤에** 그것을 집어 온다 — 액션 왕복이 동기라 이 순서가 보장된다.
    fn settings_values(&self) -> serde_json::Value {
        let mut v = match self.settings_action("values", None, None) {
            Ok(_) => crate::settings::take_web_values().unwrap_or(serde_json::Value::Null),
            Err(_) => serde_json::Value::Null,
        };
        // 언어는 **파일에만 있는 값**이라 GUI 스냅샷을 굽는 쪽을 거칠 이유가 없다.
        // 여기서 얹으면 조회가 한 번으로 유지되고, 스냅샷 코드를 건드리지 않는다.
        if let Some(o) = v.as_object_mut() {
            o.insert(
                "language".to_string(),
                serde_json::json!(read_ui_language()),
            );
            // 브라우저 기기도 파일 값이다 — 폰 허브가 하단바 팝오버와 같은 목록을 받는다.
            o.insert(
                "browser".to_string(),
                serde_json::json!({
                    "machine": kasa_device::machines::kasachrome_machine(),
                    "candidates": kasa_device::machines::kasachrome_candidates(),
                    "local": kasa_device::machines::self_label(),
                    "phone": kasa_device::machines::opens_on_phone(),
                }),
            );
        }
        v
    }

    /// 캐릭터 생성 상태. **GUI 를 안 거친다** — 잡 저장소가 전역이고 나머지(선택된
    /// 엔진·키·활성 테마)는 파일에 있어서다. 2초 폴링이라 왕복을 태우면 굽는 동안
    /// 프레임마다 GUI 를 한 번씩 물게 되는데, 하필 그때가 화면이 가장 바쁘다.
    fn themegen_state(&self) -> serde_json::Value {
        crate::themegen::themegen_state_json()
    }

    fn themegen_ref(&self, slug: &str) -> Option<Vec<u8>> {
        if !safe_path_component(slug) {
            return None;
        }
        crate::themegen::themegen_ref_bytes(slug)
    }

    fn themegen_put_ref(&self, slug: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        let slug = slug.trim();
        if !slug.is_empty() && !safe_path_component(slug) {
            return Err("쓸 수 없는 이름이에요".to_string());
        }
        let placed = crate::themegen::themegen_put_ref(
            (!slug.is_empty()).then_some(slug),
            (!name.trim().is_empty()).then_some(name),
            bytes,
        )?;
        // 새 캐릭터면 로스터가 늘었다 — 화면이 다음에 그릴 때 그 사람이 보이려면
        // 캐시를 걷어야 한다. GUI 프레임을 기다리면 방금 올린 캐릭터가 한동안
        // 목록에 없어서, 사용자는 업로드가 실패했다고 읽는다.
        invalidate_theme_rows();
        crate::theme::invalidate_roster();
        Ok(placed)
    }

    fn bind_transcript(&self, surface_id: &str, path: &str) -> Result<()> {
        // 칸의 claude 가 Bash 로 돌린 `claude -p` 도 칸 env 를 물려받아 SessionStart 에서 여기로
        // 온다. 받아 주면 칸의 대화가 그 자식 세션으로 바뀌어, tell 은 살아 있는 프로세스와
        // 다르다며 거절하고 재시작 복원은 자식 세션을 연다(2026-10-16 kasaframe 판정 칸).
        if let (Some(peer), Some(shell)) = (
            kasa_socket::server::peer_pid(),
            kasa_pty::lookup_session(surface_id).and_then(|s| s.shell_pid()),
        ) {
            anyhow::ensure!(
                !kasa_pty::agent_nested_in_pane(&kasa_pty::fresh_process_table(), shell, peer),
                "a harness started inside the pane cannot rebind its conversation"
            );
        }
        self.bind_pane_transcript(surface_id, path)
    }

    fn peek(&self, surface_id: &str, lines: usize) -> Result<String> {
        let ws = self.ws.lock().unwrap();
        let key = ws
            .outer_for_pty(surface_id)
            .unwrap_or_else(|| surface_id.to_string());
        let pane = ws
            .panes
            .get(&key)
            .ok_or_else(|| anyhow::anyhow!("no such pane: {surface_id}"))?;
        Ok(pane.tab_for_pid(surface_id).peek_text(lines))
    }

    /// pane 을 스크롤백 안에서 움직인다 — 휠과 **같은 경로**(alacritty display_offset).
    ///
    /// 이게 없어서 스크롤 문제를 화면 밖에서 재현할 방법이 아예 없었다(트레이트에는
    /// 정의돼 있는데 GUI 가 구현을 안 해 늘 unsupported 였다). `peek` 은 스크롤 위치와
    /// 무관하게 라이브 화면만 읽으므로 이 둘을 짝지어야 「올려도 안 보인다」를 잰다.
    ///
    /// 부호는 트레이트 약속대로 **음수가 과거**다. `PtySession::scroll` 은 반대 규약
    /// (양수가 과거)이라 여기서 뒤집는다.
    fn scroll_surface(&self, surface_id: &str, lines: i32) -> Result<()> {
        let key = {
            let ws = self.ws.lock().unwrap();
            ws.outer_for_pty(surface_id)
                .unwrap_or_else(|| surface_id.to_string())
        };
        let sess = kasa_pty::lookup_session(surface_id)
            .or_else(|| kasa_pty::lookup_session(&key))
            .ok_or_else(|| anyhow::anyhow!("no live pty for pane: {surface_id}"))?;
        sess.scroll(-lines);
        Ok(())
    }

    fn peek_ansi(&self, surface_id: &str, lines: usize) -> Result<String> {
        let ws = self.ws.lock().unwrap();
        let key = ws
            .outer_for_pty(surface_id)
            .unwrap_or_else(|| surface_id.to_string());
        let pane = ws
            .panes
            .get(&key)
            .ok_or_else(|| anyhow::anyhow!("no such pane: {surface_id}"))?;
        Ok(pane.tab_for_pid(surface_id).visible_text_ansi(lines))
    }

    fn pane_events(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        let ask = kasa_pty::events::Ask {
            pane: params["pane"].as_str().map(str::to_owned),
            since: params["since"].as_u64(),
            wait: std::time::Duration::from_millis(params["wait_ms"].as_u64().unwrap_or(0).min(30_000)),
            text: params["text"].as_str().map(str::to_owned),
        };
        let answer = kasa_pty::events::answer(&ask, &|id| self.pane_open(id))
            .map_err(|why| anyhow::anyhow!(why))?;
        Ok(serde_json::to_value(answer)?)
    }

    fn pane_blocks(&self, surface_id: &str, limit: usize) -> Result<Vec<PaneBlock>> {
        // The GUI shares each PTY's block store through `pane_status_pub`
        // (a cheap Arc), so we read it here without touching App.pty.
        let store = {
            let g = self.pane_status_pub.lock().unwrap();
            g.get(surface_id).and_then(|s| s.blocks.clone())
        };
        let store =
            store.ok_or_else(|| anyhow::anyhow!("no command blocks for pane: {surface_id}"))?;
        let blocks = store.lock().unwrap();
        let start = blocks.len().saturating_sub(limit);
        Ok(blocks
            .iter()
            .skip(start)
            .map(|b| PaneBlock {
                id: b.id,
                command: b.command.clone(),
                output: b.output.clone(),
                exit_code: b.exit_code,
                started_ms: b.started_ms,
                duration_ms: b.duration_ms,
                is_tui: b.is_tui,
            })
            .collect())
    }

    fn transcript_tail(
        &self,
        surface_id: &str,
        turns: usize,
    ) -> Result<Vec<kasa_socket::backend::ConversationTurn>> {
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        // Read the whole jsonl, parse every line to a turn, keep the last N.
        // Transcripts are line-appended and rarely huge; a full read keeps this
        // simple and correct (no offset bookkeeping like the watcher needs).
        let text = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("read transcript {path:?}: {e}"))?;
        let mut all: Vec<kasa_socket::backend::ConversationTurn> = text
            .lines()
            .filter_map(crate::transcript::parse_turn)
            .collect();
        if turns > 0 && all.len() > turns {
            all.drain(0..all.len() - turns);
        }
        Ok(all)
    }

    fn pane_activity_log(
        &self,
        surface_id: &str,
        limit: usize,
    ) -> Result<Vec<kasa_socket::backend::ActivityEvent>> {
        // mod 칸은 엔진이 알린 활동을 그대로 준다 — 기록 꼬리를 읽어 짝짓지 않는다.
        if let Some(events) = kasa_students::claude_mod::activity(surface_id, limit) {
            return Ok(events.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect());
        }
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        // board 와 같은 512KB 꼬리. 활동 기록은 「방금 무엇을 했나」라 전문이 필요
        // 없고, 전체 읽기는 수 MB 짜리 세션에서 물어볼 때마다 값을 치른다. 꼬리
        // 첫 줄은 중간에서 잘려 있는데 파서가 무시한다.
        let (tail, _) = read_tail(&path, 512 * 1024);
        if codex_sid_from_rollout(&path).is_some() {
            return Ok(kasa_socket::board::rollout_activity(&tail,limit));
        }
        Ok(crate::transcript::activity_from_tail(&tail, limit))
    }

    fn transcript_raw(&self, surface_id: &str, offset: u64) -> Result<TranscriptChunk> {
        // Same bound→jsonl mapping as transcript_tail, but hand back raw jsonl
        // incrementally (tail on first load, appended lines after) so the web workspace
        // doesn't re-read & re-parse the whole multi-MB file every 1.5s poll.
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        read_incremental(&path, offset)
            .map_err(|e| anyhow::anyhow!("read transcript {path:?}: {e}"))
    }

    fn transcript_history(&self, surface_id: &str, offset: u64) -> Result<TranscriptChunk> {
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        crate::chat_view::history::read(&path, offset)
            .map_err(|e| anyhow::anyhow!("read transcript {path:?}: {e}"))
    }

    fn transcript_history_page(&self, surface_id: &str, ask: &kasa_socket::backend::HistoryAsk) -> Result<kasa_socket::backend::HistoryPage> {
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        crate::chat_view::history::page(&path, ask).map_err(|e| anyhow::anyhow!("read transcript {path:?}: {e}"))
    }

    /// 공유방 host 창구 — 앱 스레드의 공유방 작업표에 묻는다. 기기·로그인 사실은 앱 스레드를 붙잡지 않게 여기서 더한다.
    fn shared_room_action(&self, action: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        if matches!(action, "fork" | "publish") { self.prepare_action()?; }
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy.send_event(UserEvent::SharedLocal(crate::shared_rooms::service::Event::Host {
            action: action.into(), body: body.clone(), guard: crate::shared_rooms::service::HostGuard::capture(), reply: tx,
        })).map_err(|_| anyhow::anyhow!("앱의 응답을 받을 수 없어요"))?;
        let mut value = rx.recv_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| anyhow::anyhow!("앱이 공유방 요청에 답하지 않았어요"))?
            .map_err(anyhow::Error::msg)?;
        if matches!(action, "status" | "sources") {
            value["machine_id"] = serde_json::json!(kasa_collab::board_service::local_id().ok());
        }
        Ok(value)
    }

    fn transcript_archive(&self, surface_id: &str, offset: u64) -> Result<TranscriptChunk> {
        let path = self.bound.lock().unwrap().get(surface_id).cloned()
            .ok_or_else(|| anyhow::anyhow!("pane has no bound transcript"))?;
        crate::chat_view::history::read_archive(&path, offset).map_err(anyhow::Error::from)
    }

    fn transcript_archive_page(&self, surface_id: &str, ask: &kasa_socket::backend::HistoryAsk) -> Result<kasa_socket::backend::HistoryPage> {
        let path = self.bound.lock().unwrap().get(surface_id).cloned()
            .ok_or_else(|| anyhow::anyhow!("pane has no bound transcript"))?;
        crate::chat_view::history::archive_page(&path, ask).map_err(anyhow::Error::from)
    }

    fn session_transcript_raw(&self, id: &str, cwd: Option<&str>) -> Result<String> {
        // Offline read by uuid — no bound surface. Resolve the jsonl path the
        // same way recent_sessions_for discovers candidates, so the web workspace can
        // preview a past session before deciding to resume it.
        if !is_uuid(id) {
            anyhow::bail!("invalid session id: {id}");
        }
        let base = cwd
            .map(std::path::PathBuf::from)
            .or_else(|| self.active_cwd())
            .ok_or_else(|| anyhow::anyhow!("no cwd for session {id}"))?;
        let path = session_jsonl_path(&base, id)
            .ok_or_else(|| anyhow::anyhow!("no HOME — cannot locate session {id}"))?;
        std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("read session transcript {path:?}: {e}"))
    }

    fn subagents(&self, surface_id: &str) -> Result<Vec<SubagentInfo>> {
        // Claude Code writes subagent dialogues next to the main transcript:
        // <session-dir>/subagents/agent-<id>.jsonl (+ .meta.json). The session
        // dir is the bound jsonl path with its `.jsonl` extension stripped.
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        let dir = path.with_extension("").join("subagents");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut out: Vec<SubagentInfo> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            // Pivot on the transcript file so we only list agents we can open.
            let Some(id) = name
                .strip_prefix("agent-")
                .and_then(|s| s.strip_suffix(".jsonl"))
            else {
                continue;
            };
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let (agent_type, description) =
                std::fs::read_to_string(dir.join(format!("agent-{id}.meta.json")))
                    .ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .map(|v| {
                        let at = v
                            .get("agentType")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string();
                        let de = v
                            .get("description")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string();
                        (at, de)
                    })
                    .unwrap_or_default();
            out.push(SubagentInfo {
                agent_id: id.to_string(),
                agent_type,
                description,
                mtime,
            });
        }
        out.sort_by(|a, b| b.mtime.cmp(&a.mtime));
        Ok(out)
    }

    fn subagent_transcript_raw(&self, surface_id: &str, agent_id: &str) -> Result<String> {
        // agent_id is interpolated into a path — allow only the hex-ish ids Claude
        // emits so a crafted `surface`/`agentId` can't traverse out of subagents/.
        if agent_id.is_empty() || !agent_id.chars().all(|c| c.is_ascii_alphanumeric()) {
            anyhow::bail!("invalid agent id: {agent_id}");
        }
        let path = self
            .bound
            .lock()
            .unwrap()
            .get(surface_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("pane {surface_id} has no bound transcript"))?;
        let file = path
            .with_extension("")
            .join("subagents")
            .join(format!("agent-{agent_id}.jsonl"));
        std::fs::read_to_string(&file)
            .map_err(|e| anyhow::anyhow!("read subagent transcript {file:?}: {e}"))
    }

    fn collab_snapshot(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_collab::board_service::snapshot(params)
    }

    fn collab_changes(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_collab::board_service::changes(params)
    }

    fn collab_inspect(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_collab::board_service::inspect(self,params)
    }

    fn collab_view(&self, op: &str, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_collab::board_service::view(self,op,params)
    }

    fn collab_act(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        self.prepare_action()?;
        kasa_collab::act_service::act(self,params)
    }

    fn collab_reach(&self) -> Result<serde_json::Value> {
        kasa_collab::board_service::reach()
    }

    fn mirror_pane(&self, label: &str, remote_id: &str, name: &str, cwd: &str, anchor: Option<&str>, focus: bool) -> Result<String> {
        self.prepare_action()?;
        let (tx, rx) = std::sync::mpsc::channel();
        self.proxy
            .send_event(UserEvent::SocketMirrorPane {
                label: label.to_owned(), remote_id: remote_id.to_owned(), name: name.to_owned(),
                cwd: cwd.to_owned(), anchor: anchor.map(str::to_owned), focus, reply: tx,
            })
            .map_err(|_| anyhow::anyhow!("gui event loop gone"))?;
        match rx.recv_timeout(std::time::Duration::from_secs(20)) {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(why)) => anyhow::bail!("{why}"),
            Err(_) => anyhow::bail!("거울 탭 응답 없음(20초) — GUI 스레드가 막혀 있다"),
        }
    }

    fn collab_tell(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        self.prepare_action()?;
        // 알릴 창은 이 기기의 창이다 — 받는 기기로 넘기기 전에 뗀다.
        let mut params = params.clone();
        let notify = params.as_object_mut().and_then(|fields|fields.remove("notify"));
        let receipt = kasa_collab::tell_service::submit(self,&params,||self.proxy.send_event(UserEvent::SafeTellWake)
            .map_err(|_|anyhow::anyhow!("GUI delivery event loop stopped")))?;
        if let Some(notify) = notify { crate::tell_delivery::watch_sent(&receipt,&notify,&params); }
        Ok(receipt)
    }

    fn collab_tell_status(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_collab::tell_service::status(params)
    }

    fn relay_account(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_device::device_auth::handle(params)
    }

    fn net_forward(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_remote::netfwd::handle(params)
    }

    fn file_copy(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        kasa_remote::upload::copy_to_machine(params)
    }

    /// 키체인 비밀 읽기(docs/secret-faceid-approval.md). 칸·학생·명령·폴더는 요청 본문이 아니라 소켓 상대
    /// 프로세스에서 찾는다 — 승인 창의 「누가」를 요청한 쪽이 지어내지 못하게. 칸 밖 프로세스는 받지 않는다.
    fn op_secret(&self, params: &serde_json::Value) -> Result<serde_json::Value> {
        match params["op"].as_str() {
            Some("status") => Ok(kasa_device::op_approval::status()),
            Some("read") => {
                let peer = kasa_socket::server::peer_pid().ok_or_else(|| anyhow::anyhow!("requester_unknown"))?;
                let pane = self.pane_of_pid(peer).ok_or_else(|| anyhow::anyhow!("not_in_pane"))?;
                let student = self.ws.lock().unwrap().pane_character.get(&pane).cloned().unwrap_or_default();
                let refs: Vec<String> = params["refs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r.as_str().map(str::to_string))
                    .collect();
                let command = kasa_pty::process_cmdline(peer).unwrap_or_default();
                let cwd = pid_cwd(peer).map(|p| p.display().to_string()).unwrap_or_default();
                let origin = kasa_device::op_approval::Origin {
                    pane,
                    student,
                    alive: Box::new(move || kasa_pty::pid_alive(peer)),
                };
                let values = kasa_device::op_approval::read(&refs, &command, &cwd, &origin)?;
                Ok(serde_json::json!({ "values": values }))
            }
            _ => Err(anyhow::anyhow!("op read|status")),
        }
    }

    fn collab_tell_identity(&self, surface: &str) -> Result<serde_json::Value> {
        let live = kasa_pty::lookup_session(surface).ok_or_else(||anyhow::anyhow!("live PTY unavailable"))?;
        let shell = live.shell_pid().ok_or_else(||anyhow::anyhow!("live process identity unavailable"))?;
        let table = kasa_pty::fresh_process_table();
        let (kind,pid) = kasa_pty::agent_pid_for_shell(&table,shell).ok_or_else(||anyhow::anyhow!("target is a shell or unknown process"))?;
        // 그 claude 에 실린 연결 mod(pid 가 맞는 것만 live)가 지금 대화를 안다. 화면 안 `/resume`·`/clear` 는 같은
        // 프로세스에서 대화만 바꿔 명령줄 `--session-id` 가 옛 값으로 남는다(2026-10-23: 재시작 뒤 새 세션으로
        // 떴다가 /resume 한 칸의 tell 이 「bound conversation differs」로 거절됐다).
        let mod_session = kasa_students::claude_mod::live(surface).map(|state| state.session).filter(|sid| is_uuid(sid));
        let current = match kind {
            kasa_pty::AgentKind::Claude if mod_session.is_some() => mod_session.unwrap_or_default(),
            kasa_pty::AgentKind::Claude => {
                let command = kasa_pty::process_cmdline(pid).ok_or_else(||anyhow::anyhow!("current Claude command unavailable"))?;
                let words: Vec<_> = command.split_whitespace().collect();
                let value = ["--session-id","--resume","-r"].iter().find_map(|flag|words.iter().enumerate().find_map(|(i,word)| {
                    if word == flag { words.get(i+1).filter(|sid|is_uuid(sid)).map(|sid|sid.to_string()) }
                    else { word.strip_prefix(&format!("{flag}=")).filter(|sid|is_uuid(sid)).map(str::to_owned) }
                }));
                match value {
                    Some(sid) => sid,
                    None => {
                        // 새로 뜬 claude 는 argv 에 세션이 없다(`--resume` 없이 시작). 그 세션은 claude
                        // 자신이 SessionStart 훅으로 이 pane 에 결속해 둔 기록 파일이다 — 보드 주소의
                        // session_id 도 같은 자리에서 온다. 그것마저 없으면 보류한다(2026-09-17:
                        // 새로 띄운 니지에게 tell 이 「session unavailable」로 영영 안 닿았다).
                        let cwd = pid_cwd(shell);
                        let declared = cwd.as_deref().and_then(|cwd| roster_transcript(surface, cwd))
                            .or_else(|| self.bound.lock().unwrap().get(surface).cloned())
                            .filter(|path| path.exists());
                        declared.as_ref().and_then(|p| p.file_stem()).and_then(|s| s.to_str())
                            .filter(|s| is_uuid(s)).map(str::to_owned)
                            .ok_or_else(||anyhow::anyhow!("full current Claude session unavailable; tell withheld"))?
                    }
                }
            }
            kasa_pty::AgentKind::Codex => {
                let roots: HashSet<_> = codex_open_rollouts(pid).iter().filter_map(|path| {
                    let sid = codex_sid_from_rollout(path)?;
                    codex_rollout_is_root_for_sid(path,&sid).then_some(sid)
                }).collect();
                anyhow::ensure!(roots.len() == 1,"current Codex conversation is ambiguous or unavailable; tell withheld");
                roots.into_iter().next().unwrap()
            }
            _ => anyhow::bail!("unsupported harness; tell withheld"),
        };
        let mut address = self.collab_pane_identity(surface)?;
        anyhow::ensure!(address["session_id"].as_str() == Some(current.as_str()),"bound conversation differs from the live process; refresh before tell");
        address["agent_pid"] = serde_json::json!(pid);
        address["harness"] = serde_json::json!(kind.as_str());
        Ok(address)
    }

    fn collab_pane_identity(&self, surface: &str) -> Result<serde_json::Value> {
        let bound = self.bound.lock().unwrap();
        let session = bound.get(surface).and_then(|path| codex_sid_from_rollout(path)
            .or_else(||path.file_stem().and_then(|s|s.to_str()).map(str::to_owned)));
        kasa_collab::board_service::address(surface,session.as_deref())
    }

    fn submit_login_code(&self, code: &str) -> bool {
        crate::settings::submit_browser_login_code(code)
    }

    fn collab_board_source(&self) -> Result<serde_json::Value> {
        use serde_json::json;
        let mut live = self.live_surfaces();
        live.extend(kasa_pty::live_sessions());
        // 제어문자가 섞였거나 너무 긴 id 는 판에 못 싣는다(저장소 `identity` 검사). 전에는 그
        // 한 줄이 관측 전체를 실패시켜 이 기계 판이 다른 기계에서 30분 넘게 「관측 불가」였다
        // (2026-09-18 맥북). 여기서 걸러 내고, **어느 id 인지** 한 번 남긴다 — 출처를 잡으려면
        // 그 글자가 보여야 한다.
        live.retain(|id| {
            let ok = id.len() <= 256 && !id.chars().any(char::is_control);
            if !ok {
                static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
                let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
                if !seen.contains(id) {
                    eprintln!("[board] surface skipped: id has control chars or is too long: {id:?}");
                    seen.push(id.clone());
                }
            }
            ok
        });
        // Discovery binds transcripts from owned process trees; it does not
        // query Claude's agent inventory or the cross-session peer registry.
        self.discover_unbound(&live);
        let table = kasa_pty::process_table_shared();
        let (rooms,characters,windows,screens,room_numbers) = {
            let ws = self.ws.lock().unwrap();
            let screens: HashMap<String,Option<String>> = live.iter().filter_map(|id| {
                let outer = ws.outer_for_pty(id).unwrap_or_else(||id.clone());
                let pane = ws.panes.get(&outer)?.tab_for_pid(id);
                Some((id.clone(),pane.title.clone()))
            }).collect();
            (ws.pane_room.clone(),ws.pane_character.clone(),ws.pane_window.clone(),screens,ws.room_numbers.clone())
        };
        let labels = self.sessions().labels;
        // 상태는 허브 판정 하나 — 훅 턴 경계·기록 턴 경계·attention·명부·박동을 모은 것이고,
        // GUI 의 헤더 바·미니맵이 읽는 값과 같다. attention 잠금을 쥔 채 부르면 판정이
        // 그 표식을 못 본다(try_lock) — 여기서는 아무 잠금도 없다.
        self.hub.refresh();
        // 부른 칸(자식 키 → 부모 키). 메모리 짝은 적을 때 파일에도 같이 적히니 파일 하나로 충분하다.
        let spawners: HashMap<String,String> = read_spawner_pairs(&spawner_file()).into_iter().collect();
        // 칸 폴더 — GUI 가 공표한 셸 cwd(lsof 없이 조회), 없으면 claude 상태줄이 알린 폴더.
        let mut cwds: HashMap<String,String> = self.reported_cwd.lock().unwrap().clone();
        cwds.extend(self.pane_status_pub.lock().unwrap().iter()
            .map(|(id,status)| (id.clone(),status.cwd.to_string_lossy().into_owned())));
        let mut panes = Vec::new();
        let mut observed_bindings = Vec::new();
        for id in live {
            let managed = kasa_pty::lookup_session(&id);
            let binding = self.bound.lock().unwrap().get(&id).cloned();
            let session = binding.as_deref().and_then(|path|codex_sid_from_rollout(path)
                .or_else(||path.file_stem().and_then(|s|s.to_str()).map(str::to_owned)));
            let observed_address = kasa_collab::board_service::address(&id,session.as_deref())?;
            let harness = managed.as_ref().and_then(|pty|pty.shell_pid())
                .and_then(|pid|kasa_pty::agent_for_shell(&table,pid)).map(|kind|kind.as_str().to_owned());
            let supported = harness.as_deref().is_some_and(|h|matches!(h,"claude"|"codex"|"agy"));
            let meta = binding.as_ref().filter(|_|supported).map(|path| {
                let mut activity = tail_snapshot(&id, path, TranscriptView::Activity).activity;
                if harness.as_deref() == Some("codex") { activity.subagents = codex_live_children(path); }
                activity
            }).unwrap_or_default();
            // 판정은 **한 번만** 묻는다. 아래 attention 칸이 이것을 다시 물었는데, 그
            // 사이 GUI 틱이 허브를 갱신하면 두 값이 갈렸다 — 낱말은 「기다림」인데 종류
            // 칸만 빠져, 받는 기계가 무슨 기다림인지 모른 채 승인으로 치고 주황을 켰다.
            let resolved = self.hub.resolved(&id);
            let mirrored = kasa_remote::remote::is_remote_pane(&id);
            let (status,reason): (&'static str,&'static str) = if mirrored {
                ("unknown",REMOTE_MIRROR_REASON)
            } else if !supported {
                ("unknown","live place; supported agent activity unavailable")
            } else {
                match &resolved {
                    Some(r) => (r.state.board_word(),r.reason),
                    None => ("unknown","supported agent observed; state not resolved yet"),
                }
            };
            let title = screens.get(&id).and_then(|title|title.as_deref())
                .map(crate::strip_activity_prefix).filter(|s|!s.is_empty()).unwrap_or(&meta.title);
            let window = windows.get(&id).copied();
            let detached = window.is_none();
            let mut row = json!({"address":observed_address,
                "room_id":rooms.get(&id).cloned().or_else(||window.map(|n|n.to_string())),
                "room_label":window.and_then(|n|labels.get(n)).cloned().unwrap_or_else(||"Unplaced".into()),
                "room_number":window.and_then(|n|room_numbers.get(n)).and_then(|n|n.shown),
                "character":characters.get(&id),"harness":harness,"title":title,
                "request":meta.last_prompt,"progress":if meta.last_reply.is_empty() {meta.intent} else {meta.last_reply},
                "status":status,"status_reason":reason,"detached":detached,
                "place_state":if detached {"detached"} else {"visible"}});
            // 기다리는 이유·종류 — 다른 기기의 학생이 「무엇을 기다리나」를 보드만 보고 안다.
            // 거울 줄에는 안 싣는다. 그 줄의 상태는 `unknown` 이고, 거기 종류만 붙으면
            // 읽는 쪽이 이 기계가 그 학생을 관측한 것으로 읽는다 — 정본은 원본 기계 줄이다.
            match resolved.map(|r| r.state).filter(|_| !mirrored) {
                Some(crate::agent_state::AgentState::Waiting { kind, reason }) => {
                    row["attention_kind"] = json!(kind.as_str());
                    if !reason.is_empty() { row["waiting_for"] = json!(reason); }
                }
                Some(crate::agent_state::AgentState::Error { label }) if !label.is_empty() => {
                    row["error"] = json!(label);
                }
                _ => {}
            }
            if !mirrored {
                let (background, subagents) = kasa_students::claude_mod::task_labels(&id)
                    .unwrap_or_else(|| (meta.background.clone(), meta.subagents.clone()));
                if !background.is_empty() { row["background"] = json!(background); }
                if !subagents.is_empty() { row["subagents"] = json!(subagents); }
            }
            let mut done = self.done_reports.lock().unwrap();
            if done.get(&id).is_some_and(|report|report.idle_seen && status == "working") { done.remove(&id); }
            if let Some(report) = done.get_mut(&id) {
                if status == "idle" { report.idle_seen = true; }
                row["done_outcome"] = json!(report.outcome);
                row["done_summary"] = json!(report.summary);
                row["done_at_ms"] = json!(report.at_ms);
            }
            drop(done);
            if let Some(parent) = row["address"]["surface_key"].as_str().and_then(|key| spawners.get(key)).filter(|_| !mirrored) {
                row["spawned_by"] = json!(parent);
            }
            if let Some(cwd) = cwds.get(&id).filter(|c| !c.is_empty() && !mirrored) {
                row["cwd"] = json!(cwd);
            }
            panes.push(row);
            observed_bindings.push((id,binding,managed));
        }
        let mut complete = true;
        // Publishing a new address with an old transcript would attribute a
        // previous agent's work to its replacement. Recheck after all file I/O.
        for (row,(id,binding,managed)) in panes.iter_mut().zip(observed_bindings) {
            let current_binding = self.bound.lock().unwrap().get(&id).cloned();
            let current_managed = kasa_pty::lookup_session(&id);
            let same_pty = match (&managed,&current_managed) {
                (Some(before),Some(after)) => Arc::ptr_eq(before,after), (None,None) => true, _ => false,
            };
            let session = current_binding.as_deref().and_then(|path|codex_sid_from_rollout(path)
                .or_else(||path.file_stem().and_then(|s|s.to_str()).map(str::to_owned)));
            let current_address = kasa_collab::board_service::address(&id,session.as_deref())?;
            complete &= kasa_socket::board::guard_observation(row,&current_address,binding == current_binding,same_pty);
        }
        let mut source = kasa_collab::board_service::local_source(panes,complete)?;
        source["source_kind"] = json!("desktop");
        source["capabilities"] = json!(["live_places","rooms","transcript_summary","bounded_activity","done_reports"]);
        Ok(source)
    }

    fn collab_board(&self) -> Result<Vec<PaneActivity>> {
        // Pull, not push: read each open & bound pane's transcript tail right
        // now and derive its row. No background watcher, no cache — the board
        // is exactly as fresh as the moment it's asked for. Panes with no hook
        // bind (no claude / not started) simply don't appear.
        let live = self.live_surfaces();
        // hook-free 발견 — claude 훅(bind-transcript)이 안 걸린 pane 도 PTY 소유를
        // 이용해 직접 추적·bind(스로틀 2s). 훅은 빠른 보조 경로일 뿐, 이게 안전망.
        self.discover_unbound(&live);
        // agents/attach 뷰 pane 은 discovery 대신 여기서 세션을 역추적해 (재)바인딩 —
        // 피커에서 세션을 갈아타면 bound 가 낡아 unbound 게이트로는 못 잡는다.
        self.rebind_agents_panes(&live);
        // 명부 캐시를 먼저 갱신한다 — 아래 허브 판정이 `agents_status_cached` 로 읽는다.
        let _ = self.agents_status();
        // 상태는 허브 판정 하나 — 훅 턴 경계·기록 턴 경계·attention·명부·박동을 모은 것이고,
        // GUI 의 헤더 바·미니맵·펫이 읽는 값과 같다. attention·bound 잠금을 쥔 채 부르면
        // 판정이 그 재료를 못 본다(try_lock) — 아무 잠금도 없는 여기서 한 번.
        self.hub.refresh();
        // 사본으로 푼다 — 이 아래는 pane 마다 512KB 기록을 읽고 프로세스 환경을 뒤지는
        // 긴 길이라, 잠금을 쥔 채 가면 GUI 의 짧은 조회까지 그만큼 멈춘다(2026-09-16
        // 「뚝뚝 끊김」의 원인).
        let bound: HashMap<String, PathBuf> = self.bound.lock().unwrap().clone();
        // 방별 분리(사용자): 각 pane 의 character 는 *그 pane 의 방(room)* collab dir
        // 에서 읽는다 — 같은 cwd 라도 방마다 캐릭터가 다르다. pane_room
        // 없으면(기본 방) 기존 cwd-slug. ws(공유)에서 복제해 아래 map 클로저서 쓴다.
        // active_window_panes: 보이는 방(윈도우)의 pane — board 를 활성 방으로 한정
        // (사용자: 쿠모 방+키리 방이 한 교실에 같이 뜸). 비었으면(초기) 필터 안 함.
        // 전 윈도우(방) pane → window_idx — board 를 활성 방으로 한정하지 않고 모든 방의 학생을
        // 실어 workspace-ui 좌측이 방별 학생 트리를 영속한다(사용자: 좌측 통합·전 방 영속). 이 맵은
        // GUI(App)의 publish_pty_layout 이 ws 로 미러한다 — PtyBackend 는 App.windows 를 못 본다.
        let (pane_room, pane_character, pane_window, room_numbers) = {
            let ws = self.ws.lock().unwrap();
            (
                ws.pane_room.clone(),
                ws.pane_character.clone(),
                ws.pane_window.clone(),
                ws.room_numbers.clone(),
            )
        };
        // pane 셸 프로세스 env 의 KASATERM_CHARACTER — 데몬이 영속하는 세션 정체성.
        // bg/포크 세션은 re-attach 마다 claude 가 transcript id 를 새로 발급해 세션id 키
        // persistence 가 어긋나고 board 가 랜덤 둔갑한다. 게다가 ws.pane_character 는
        // 세션 저장파일로 복원돼 오염된 랜덤값이 marker 를 덮는다(사용자: 데몬 영속 학생이
        // board 와 따로 논다). env 는 스폰 때 박혀 fork/재접속/재시작 너머 안 바뀌므로
        // 최우선으로 읽어 복원된 ws·marker·랜덤보다 먼저 정체성을 고정한다. 로스터 밖
        // 값은 무시(오염 방지). ps 는 폴당 pane 수만큼(1/s)이라 부담 없음.
        let pane_shell_pid: HashMap<String, u32> = self.query_pane_pids().into_iter().collect();
        // ⚠️ KASATERM_* 은 **pane 셸에 없다** — shim 이 claude 를 띄우며 그 프로세스에만
        // 실어 준다(실측: `/bin/zsh -il` env 엔 하나도 없고 자식 claude 엔 전부 있다).
        // 그래서 셸이 아니라 자식 claude 를 찾아 읽는다. AGENT/TEAM 이 있는 pane 은
        // 인박스를 폴링하므로, 말을 걸 때 입력창이 아니라 인박스를 써야 한다.
        // pane 당 ps 한 번 — 키마다 부르면 폴링마다 pane×키 개의 ps 가 뜬다.
        let ptable = kasa_pty::process_table_shared();
        // cross-session 명부 — 이 pane 에 SendMessage 가 닿는지 판정한다. 보내 보고
        // 아는 수밖에 없던 자리인데, 그 성공 응답이 도달을 증명하지 않아 늘 추측이었다.
        // 살아있는 pid 는 위 ptable 을 그대로 쓴다(명부에 소켓 파일이 남아 있어도
        // 프로세스가 죽었으면 안 닿는다 — 파일만 보면 그걸 못 가른다).
        let peers = kasa_socket::peers::by_session_id();
        let live_pids: HashSet<u32> = ptable.iter().map(|(pid, _, _)| *pid).collect();
        let pane_env: HashMap<String, HashMap<String, String>> = pane_shell_pid
            .iter()
            .filter_map(|(sid, &shell)| {
                let pid = claude_under(&ptable, shell)?;
                let vars = kasa_pty::process_env_vars(
                    pid,
                    &[
                        "KASATERM_SESSION_ID",
                        "KASATERM_CHARACTER",
                        "KASATERM_AGENT",
                        "KASATERM_TEAM",
                    ],
                );
                Some((sid.clone(), vars))
            })
            .collect();
        let valid_members: HashSet<String> = kasa_characters::character::characters_json()
            .map(|c| kasa_characters::character::member_names(&c).into_iter().collect())
            .unwrap_or_default();
        // 세션 → 포크 부모 세션 id(argv --resume). detach 포크로 세션 id 가 갈려도 이 사슬
        // 끝의 원본 바인딩(session_characters.json)이 retained 학생이다(사용자: bg 재진입 둔갑).
        let daemon_parents = daemon_session_parents();
        // board 빌드 한 폴링 안에서 lazy 배정된 캐릭터 — 같은 폴링에 처음 등장한 두 pane 이
        // 둘 다 같은 빈 슬롯(예: 아사히)을 고르는 걸 막는다(pane_character 클론은 빌드 중
        // 안 바뀌므로 별도 누적). 다음 폴링부턴 ws.pane_character 로 잡혀 불필요.
        let mut lazy_assigned: std::collections::HashSet<String> = std::collections::HashSet::new();
        // 훅이 보고한 in-flight — 아래에서 꼬리 판정 위에 얹는다. 루프 밖에서 한 번만
        // 뜬다(pane 마다 잠그면 board 한 번에 락을 pane 수만큼 잡는다).
        let hook_act = self.hook_activity.lock().unwrap().clone();
        let mut board: Vec<PaneActivity> = bound
            .iter()
            // 전 방(윈도우) 학생 — 활성 방 한정 폐기(사용자: 전 방 영속). live = 모든 윈도우 pane.
            .filter(|(sid, _)| live.contains(sid.as_str()))
            .map(|(sid, path)| {
                // 512KB: 64KB 윈도는 background/subagent 런치(run_in_background·Monitor·Task)가
                // 그 뒤 대량 출력에 밀려나 윈도 밖이면 못 잡았다(사용자: 나기 background 빔 —
                // 최근 런치가 파일 끝에서 ~269KB 지점). 작은 transcript 는 전체라 부담 없음.
                let TranscriptSnapshot { activity: mut row, codex } = tail_snapshot(sid, path, TranscriptView::Board);
                // 훅이 본 것을 얹는다. 512KB 도 충분히 큰 세션에선 밀려나는데(24MB 짜리가
                // 실재한다), 훅은 그 순간 오므로 파일 크기와 무관하다. 꼬리를 지우지 않고
                // **합치는** 이유: 훅은 앱이 뜬 뒤에 시작한 것만 알아서, 그 전부터 돌던
                // 작업은 꼬리에만 있다. 둘 중 하나라도 보면 도는 것이다.
                if let Some(h) = hook_act.get(sid.as_str()) {
                    for l in crate::state::HookActivity::labels(&h.subagents) {
                        if !row.subagents.contains(&l) {
                            row.subagents.push(l);
                        }
                    }
                    for l in crate::state::HookActivity::labels(&h.background) {
                        if !row.background.contains(&l) {
                            row.background.push(l);
                        }
                    }
                }
                // mod 칸은 엔진 목록이 정본이다 — 꼬리·훅 짐작을 갈아 끼운다.
                if let Some((background, subagents)) = kasa_students::claude_mod::task_labels(sid) {
                    row.background = background;
                    row.subagents = subagents;
                }
                if codex.is_some() { row.subagents = codex_live_children(path); }
                row.window_idx = pane_window.get(sid.as_str()).copied().unwrap_or(0);
                row.room_number = pane_window.get(sid.as_str()).and_then(|w| room_numbers.get(*w)).and_then(|n| n.shown);
                // pane_window 는 모든 방의 split 트리 leaf 집합이다(publish_pty_layout).
                // 거기 없는 pane = 사용자가 닫았거나 숨겨 화면에 없다 — PTY 는
                // 재부착 대비로 돌지만, 학생들이 그런 pane 에 새 일을 시키면 안
                // 보이는 곳에서 작업이 돈다(사용자 2026-08-15).
                row.detached = !pane_window.contains_key(sid.as_str());
                // 이사 간 학생 — 화면은 이 창(%N)이지만 실제로 도는 곳은 저 기계다.
                // 라벨이 비면(명부 밖 주소) 주소의 host:port 로라도 가른다.
                row.machine = kasa_remote::remote::remote_info(sid).map(|i| {
                    if i.label.is_empty() {
                        i.base
                            .trim_start_matches("http://")
                            .trim_start_matches("https://")
                            .to_string()
                    } else {
                        i.label
                    }
                });
                if let Some(snapshot) = codex {
                    let has_snapshot = !snapshot.model.is_empty()
                        || !snapshot.effort.is_empty()
                        || !snapshot.collaboration_mode.is_empty()
                        || snapshot.rate_used_pct.is_some()
                        || snapshot.plan_type.is_some();
                    if has_snapshot {
                        self.codex_rollouts
                            .lock()
                            .unwrap()
                            .insert(sid.clone(), snapshot.clone());
                    }
                    if !snapshot.model.is_empty() {
                        row.model.clone_from(&snapshot.model);
                        // 저장 경로가 맵 하나만 보게 여기서 합류시킨다 — Claude는
                        // statusline이, Codex는 rollout이 채운다.
                        self.reported_agent_cfg.lock().unwrap().insert(
                            sid.clone(),
                            (snapshot.model.clone(), snapshot.effort.clone()),
                        );
                    }
                    row.rate_used_pct = snapshot.rate_used_pct;
                    row.rate_window_minutes = snapshot.rate_window_minutes;
                    row.rate_resets_at = snapshot.rate_resets_at;
                    row.plan_type = snapshot.plan_type;
                }
                let stem = path.file_stem().and_then(|s| s.to_str());
                // 어느 하네스인지 — codex 는 인박스가 없어 agent/team 칸이 영영 비고,
                // 그것만으론 "트리플 없이 뜬 claude" 와 구별이 안 된다. 종류를 밝혀야
                // 오케스트레이터가 SendMessage 대신 tell 을 고른다. reach 판정이 이
                // 값을 쓰므로 agent/team 대입부보다 앞에서 구한다.
                row.harness = pane_shell_pid
                    .get(sid.as_str())
                    .and_then(|&pid| kasa_pty::agent_for_shell(&ptable, pid))
                    .map(|k| k.as_str().to_string());
                // 같은 stem(=sessionId)으로 명부를 조회한다. **이름으로 잇지 않는 게
                // 핵심이다** — 명부의 name 은 /rename 으로 바뀌고(pane 은
                // kasa_suzu-p116 인데 명부엔 "agy code") 같은 캐릭터가 여러 pane 에 뜨면
                // 겹친다. sessionId 만 안 흔들린다.
                let peer = stem.and_then(|s| peers.get(s));
                let peer_alive = peer.map(|p| live_pids.contains(&p.pid)).unwrap_or(false);
                // 하네스가 죽은 pane 은 명부에서 엔트리째 지워져 peer 가 None 이 된다 —
                // 그걸 tell 로 넘기면 pane 이 이미 셸이라 문장이 명령으로 실행된다.
                row.reach = kasa_socket::peers::reach_of(peer, peer_alive, row.harness.is_some())
                    .as_str()
                    .to_string();
                row.peer_name = peer.map(|p| p.name.clone()).filter(|n| !n.is_empty());
                // 상태·기다리는 이유·종류는 허브 판정에서 — 명부(`official`)·attention 표식의
                // 우선순위와 되살아남 규칙은 전부 `agent_state::resolve` 한 곳에 있다.
                match self.hub.resolved(sid) {
                    Some(r) => {
                        row.status = r.state.board_word().into();
                        row.busy_secs = r.state.is_busy().then(|| r.since.elapsed().as_secs());
                        match &r.state {
                            crate::agent_state::AgentState::Waiting { kind, reason } => {
                                row.waiting_for = (!reason.is_empty()).then(|| reason.clone());
                                row.attention_kind = Some(kind.as_str().to_string());
                            }
                            crate::agent_state::AgentState::Error { label } => {
                                row.error = (!label.is_empty()).then(|| label.clone());
                            }
                            _ => {}
                        }
                    }
                    None => row.status = "idle".into(),
                }
                // idle 로 들어온 지 얼마나 됐나 — 「방금 끝냈다」와 「한참 쉼」을 폰·알림이
                // 가른다. 다른 상태로 나가면 잊는다.
                {
                    let mut since = self.idle_since.lock().unwrap();
                    if row.status == "idle" {
                        let t = *since.entry(sid.clone()).or_insert_with(std::time::Instant::now);
                        row.idle_secs = Some(t.elapsed().as_secs());
                    } else {
                        since.remove(sid.as_str());
                    }
                }
                // 명시적 완료 보고 부착 — idle 을 한 번 지난 보고가 다시 working 이
                // 되면 새 브리프를 받은 것이므로 소거한다(스테일 방지). 그 전까지는
                // working 중에도 싣는다: 보고 시점엔 아직 자기 턴이 안 끝났는데
                // 그때 숨기면 "보고 즉시 표시"라는 명시 보고의 이점이 죽는다.
                {
                    let mut reports = self.done_reports.lock().unwrap();
                    if let Some(rep) = reports.get_mut(sid.as_str()) {
                        if row.status == "working" && rep.idle_seen {
                            reports.remove(sid.as_str());
                        } else {
                            if row.status != "working" {
                                rep.idle_seen = true;
                            }
                            row.done_outcome = Some(rep.outcome.clone());
                            row.done_summary =
                                (!rep.summary.is_empty()).then(|| rep.summary.clone());
                            row.done_ago_secs = Some(rep.at.elapsed().as_secs());
                            row.done_at_ms = Some(rep.at_ms);
                        }
                    }
                }
                // 이 pane 의 방 collab dir = cwd-slug(+ 방이면 __room_<id>). character
                // 마커를 여기서 읽어 방별로 분리(사용자: 키리 방에 시오 뜨던 버그).
                let base_slug = path
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let rslug = match pane_room.get(sid.as_str()) {
                    Some(r) => format!("{base_slug}__room_{r}"),
                    None => base_slug.to_string(),
                };
                // GUI 가 spawn/swap 시 배정한 ws.pane_character 우선 — 터미널 헤더
                // 렌더(render.rs)와 같은 소스라 board·탭 캐릭터가 항상 일치(사용자:
                // board 아사히 둘 / 헤더 니지 불일치). 없으면 방 dir 의 character-<N> 마커.
                // 세션 자신의 바인딩 → 없으면 포크 부모 사슬을 따라 원본 학생을 찾는다.
                // detach 포크로 세션 id 가 갈려도 --resume 부모 끝의 바인딩이 retained 진실
                // (per-세션이라 "다 같은 학생" 아님, 사용자). stem = transcript 파일명 = 세션 id.
                let stem = path.file_stem().and_then(|s| s.to_str());
                let launched = self.ws.lock().unwrap().pane_launch_character.get(sid.as_str()).cloned();
                let retained = launched.or_else(|| stem
                    .and_then(|s| {
                        let mut cur = s.to_string();
                        for _ in 0..8 {
                            if let Some(c) = kasa_characters::character::session_character(&cur) {
                                return Some(c);
                            }
                            match daemon_parents.get(&cur) {
                                Some(p) => cur = p.clone(),
                                None => break,
                            }
                        }
                        None
                    })
                    .filter(|c| valid_members.contains(c)));
                // 셸 env 폴백(foreground 순정 경로) — bg 셸엔 대개 없다. 단 spawn 시
                // 동결된 KASATERM_CHARACTER 는 --resume/재배정 후 stale 하다(사용자: 복원
                // 후 board 가 전부 아사히 — env CHARACTER 는 아사히로 굳었지만 pane env 의
                // SESSION_ID 가 가리키는 실제 세션 bind 는 서로 다른 학생이었다).
                // 그래서 SESSION_ID 의 세션 bind 를 먼저(신선) 조회하고, 없을 때만 동결
                // CHARACTER 로 폴백한다.
                let env = pane_env.get(sid.as_str());
                let env_char = env
                    .and_then(|e| {
                        e.get("KASATERM_SESSION_ID")
                            .and_then(|s| kasa_characters::character::session_character(s))
                            .or_else(|| e.get("KASATERM_CHARACTER").cloned())
                    })
                    .filter(|c| valid_members.contains(c));
                // 둘 다 있을 때만 인박스 경로가 성립한다 — 한쪽만으론 파일 경로가 안 나온다.
                if let (Some(a), Some(t)) = (
                    env.and_then(|e| e.get("KASATERM_AGENT")),
                    env.and_then(|e| e.get("KASATERM_TEAM")),
                ) {
                    row.agent_name = Some(a.clone());
                    row.team = Some(t.clone());
                }
                row.character = retained
                    .clone()
                    .or(env_char)
                    .or_else(|| pane_character.get(sid.as_str()).cloned())
                    .or_else(|| {
                        kasa_characters::character::read_marker(&rslug, sid)
                    });
                // Repair a missing derived marker from the live identity;
                // never reassign a running student just because a file vanished.
                if let Some(name) = row.character.as_deref() {
                    if kasa_characters::character::read_marker(&rslug, sid).as_deref() != Some(name) {
                        let _ = kasa_characters::character::write_marker(&rslug, sid, name);
                    }
                }
                // retained 진실이 ws·marker 와 어긋나면 교정 — render(statusline·테두리·타이틀)는
                // ws.pane_character 를 보므로 복원된 오염 랜덤을 원본으로 되돌린다.
                if let Some(rc) = retained {
                    if pane_character.get(sid.as_str()) != Some(&rc) {
                        let _ = kasa_characters::character::write_marker(&rslug, sid.as_str(), &rc);
                        self.ws
                            .lock()
                            .unwrap()
                            .pane_character
                            .insert(sid.clone(), rc);
                    }
                }
                // 마커 없는 pane(claude --resume 복원·spawn 의 assign_character_env 를 못 탄
                // 경로)도 board 빌드 때 빈 슬롯 캐릭터를 lazy 배정한다 — 안 하면 board
                // char=None → 프사/이름이 안 떴다(사용자: %1 프사 None).
                // write_marker(atomic) 후 다음 폴링부턴 위 read 로 잡혀 1회만 배정된다.
                if row.character.is_none() {
                    // 포크(background/--resume) 세션은 부모 대화의 학생을 상속한다 —
                    // 랜덤 둔갑 방지(사용자: 백그라운드에서 학생이 또 바뀜). claude sid =
                    // transcript stem → bg_agents(claude sessionId→parentSessionId) →
                    // 부모 학생. 부모가 없으면(순수 새 세션) 기존 빈 슬롯 랜덤.
                    let stem = path.file_stem().and_then(|s| s.to_str());
                    let inherited = stem
                        .and_then(|stem| {
                            self.bg_agents
                                .lock()
                                .ok()
                                .and_then(|m| m.get(stem).cloned())
                                .flatten()
                        })
                        .and_then(|parent| kasa_characters::character::session_character(&parent));
                    // 세션 자신이 이미 배정받은 적 있으면(재시작·resume 이 같은 transcript id 로
                    // 복귀) 그 학생을 재사용 — board 첫 폴링부터 랜덤 둔갑 차단(사용자). 부모
                    // 상속 다음, 빈 슬롯 랜덤 앞.
                    let own = stem.and_then(kasa_characters::character::session_character);
                    // respawn/새 세션(claude 가 --resume 없이 새 sid 발급)은 pane 셸 env 의
                    // SESSION_ID(스폰·swap 이 박은 원본 anchor)가 가리키는 학생을 상속한다 —
                    // 안 하면 lazy 빈슬롯 배정이 아사히로 오배정돼 retained 가 오염됐다(사용자:
                    // swap 후 %3 이 매 턴 새 세션을 발급하며 계속 아사히로 뭉침). apply_session_
                    // character 의 anchored 경로와 동일 규칙.
                    let anchored = pane_shell_pid
                        .get(sid.as_str())
                        .and_then(|&pid| kasa_pty::process_env_var(pid, "KASATERM_SESSION_ID"))
                        .and_then(|es| kasa_characters::character::session_character(&es))
                        .filter(|c| valid_members.contains(c));
                    let name = anchored.or(inherited).or(own).or_else(|| {
                        kasa_characters::character::roster_in_use().and_then(|chars| {
                            let members = kasa_characters::character::assignable_names(&chars);
                            // 살아있는 다른 pane 이 쓰는 캐릭터(이번 폴링 누적 스냅샷)는 피한다 —
                            // 죽은 pane 마커는 무시. 빈 슬롯 없으면 첫째로 순환(사용자: 니지 둘).
                            let mut taken: Vec<_> = pane_character.values().cloned().collect();
                            taken.extend(kasa_characters::character::assigned_global());
                            if !crate::verification_run() {
                                taken.extend(kasa_device::machines::cached_character_assignments());
                            }
                            taken.extend(lazy_assigned.iter().cloned());
                            kasa_characters::character::pick_in_order(&members, &taken)
                        })
                    });
                    {
                        if let Some(name) = name {
                            let _ = kasa_characters::character::write_marker(&rslug, sid.as_str(), &name);
                            // claude sid(transcript stem)에도 영속 — 재진입·재시작이 같은
                            // transcript id 로 돌아오면 own(session_character(stem))으로 잡혀
                            // 랜덤 재배정(둔갑) 없이 같은 학생을 유지한다(사용자: 어느새 아사히로
                            // 바뀜). write_marker/pane_character 만으론 session_characters.json 에
                            // 안 남아 다음 폴링·재진입의 stem 조회가 계속 None → 매번 재랜덤이었다.
                            if let Some(stem) = stem {
                                let _ = kasa_characters::character::bind_session_character(stem, &name);
                            }
                            // 단일 진실 ws.pane_character 에도 기록 — 다음 폴링·session 배정이
                            // 이 캐릭터를 중복하지 않게. 같은 폴링 내 다른 lazy 가 또 같은 캐릭터를
                            // 안 고르게 lazy_assigned 에도 누적(클론 스냅샷은 빌드 중 안 바뀜).
                            self.ws
                                .lock()
                                .unwrap()
                                .pane_character
                                .insert(sid.clone(), name.clone());
                            // 말투·모델도 새 학생 것으로. 이걸 빼면 이름과 얼굴만 갈리고
                            // **다음에 claude 가 떠도 옛 학생의 말투로 뜬다** — shim 이
                            // spawn 때 고정된 `KASATERM_PERSONA` 로 `--append-system-prompt`
                            // 를 붙이고, SessionStart 훅은 그 인자가 보이면 자기 주입을
                            // 건너뛰기 때문이다. `repersona_pane` 이 쓰는 것과 같은
                            // override 파일로 그 사슬을 끊는다.
                            crate::session::write_persona_override(sid.as_str(), &name);
                            lazy_assigned.insert(name.clone());
                            row.character = Some(name);
                        }
                    }
                }
                row
            })
            .collect();
        // Drop flags for panes that have closed since they were set. 잠금은 여기 한 줄만 —
        // 위 허브 판정(`refresh`)이 try_lock 으로 이 맵을 보므로 길게 쥐면 표식을 놓친다.
        self.attention.lock().unwrap().retain(|sid, _| live.contains(sid.as_str()));
        self.done_reports
            .lock()
            .unwrap()
            .retain(|sid, _| live.contains(sid.as_str()));
        // 훅 상태도 같이 — pane 이 닫히면 `end` 훅은 영영 안 온다. 안 걷으면 죽은
        // 자리의 작업이 계속 도는 것처럼 남는다.
        self.hook_activity
            .lock()
            .unwrap()
            .retain(|sid, _| live.contains(sid.as_str()));
        // 학생 경로(cwd)를 PTY 셸 pid 의 라이브 cwd 로 덮어쓴다 — transcript 가 stale
        // 하거나(claude 가 jsonl 미기록) cd 직후라도 즉시 반영(2s 캐시). 아래 git
        // 브랜치도 이 라이브 cwd 기준이 되도록 branch 조회 전에 한다.
        let pane_pids: HashMap<String, u32> = self.query_pane_pids().into_iter().collect();
        // 컨텍스트 % — claude TUI 상태바에서 파싱(transcript 토큰이 0 이어도 robust).
        // 화면 스냅샷은 in-memory(visible_text)라 싸다 — 락 짧게.
        // 화면 스냅샷 + OSC title 을 한 락에서. title 은 board row 라벨을 터미널 탭
        // 렌더(render.rs)와 같은 소스(OSC title)로 통일 — 양쪽 "아사히 · 작업명".
        let (osc_titles, pinned): (HashMap<String, String>, std::collections::HashSet<String>) = {
            let ws = self.ws.lock().unwrap();
            let mut osc_titles = HashMap::new();
            let mut pinned = std::collections::HashSet::new();
            for r in &board {
                if let Some(p) = ws.panes.get(&r.surface_id) {
                    if let Some(t) = p.title.clone().filter(|t| !t.is_empty()) {
                        osc_titles.insert(r.surface_id.clone(), t);
                    }
                    if p.title_pinned {
                        pinned.insert(r.surface_id.clone());
                    }
                }
            }
            (osc_titles, pinned)
        };
        // claude saved default effort(settings.json) — resume 직후 effort 카드 폴백(사용자). 작은 파일
        // 1회 읽어 모든 행에 동일 적용(글로벌 설정이라 pane 무관).
        let saved_effort = claude_saved_effort();
        for row in &mut board {
            // OSC title 은 claude 작업 중 "⠂ 제목" 꼴로 스피너 글리프가 붙는다 —
            // board 라벨(웹뷰 "학생 · 작업명")에 새지 않게 벗겨서 싣는다.
            // ⚠️OSC 제목이 **없을 때 빈 값으로 덮지 않는다.** 예전엔
            // `unwrap_or_default()` 라, 터미널 제목을 안 다는 하네스(agy 는 TUI 라
            // 안 단다)는 파서가 전사본에서 뽑아 온 제목까지 통째로 지워져 board 행이
            // 늘 무제목이었다. OSC 가 있으면 그쪽이 여전히 이긴다 — 살아있는 값이라서다.
            // ⚠️**사람이 손으로 붙인 이름도 여기로 온다.** 개명은 pane 이름표를
            // 직접 갈아 끼우고(`SocketRename`), claude 안에서 친 `/rename` 은 꼬리
            // 스캔이 같은 자리에 얹는다 — 그래서 이 값이 언제나 화면에 떠 있는 그
            // 이름이고, board 와 터미널 탭이 같은 이름을 말한다. 한때는 개명 여부를
            // 따로 표시해 가려야 했는데, claude 가 OSC 요약을 한 번 쏘고 `/rename`
            // 에는 다시 쏘지 않아 옛 요약이 계속 이겼기 때문이다(2026-08-27 지적).
            // 이제 두 통로가 한 자리로 모여 그 가름이 필요 없다.
            if let Some(t) = osc_titles.get(&row.surface_id) {
                row.title = crate::strip_activity_prefix(t).to_string();
            }
            row.title_pinned = pinned.contains(&row.surface_id);
            // settings.json effort 와 statusline 보고는 claude 의 것이다. 같은 칸이 codex 로
            // 바뀐 뒤에도 칸 id 로 남아 있어, codex 칸에 옛 claude 모델·창·경로가 떴다.
            let claude_row = statusline_reports_apply(row.harness.as_deref());
            row.effort_default = if claude_row {
                saved_effort.clone()
            } else if row.harness.as_deref() == Some("codex") {
                self.codex_rollouts
                    .lock()
                    .unwrap()
                    .get(&row.surface_id)
                    .map(|s| s.effort.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if !claude_row {
                let cwd = self.reported_cwd.lock().unwrap().remove(&row.surface_id);
                let label = self.reported_model_label.lock().unwrap().remove(&row.surface_id);
                let ctx = self.reported_ctx.lock().unwrap().remove(&row.surface_id);
                // 방금 claude 에서 바뀐 칸 — 깜빡임 막이 캐시도 그 claude 의 토큰·창이다.
                if cwd.is_some() || label.is_some() || ctx.is_some() {
                    self.last_ctx.lock().unwrap().remove(&row.surface_id);
                }
            }
            if let Some(&pid) = pane_pids.get(&row.surface_id) {
                if let Some(cwd) = self.pane_cwd_live(pid) {
                    row.cwd = cwd.to_string_lossy().into_owned();
                }
            }
            let report = StatuslineReport {
                view_cwd: self.reported_cwd.lock().unwrap().get(&row.surface_id).cloned(),
                model_label: self.reported_model_label.lock().unwrap().get(&row.surface_id).cloned(),
                ctx: self.reported_ctx.lock().unwrap().get(&row.surface_id).copied(),
            };
            apply_statusline_report(row, report);
            // 정확 소스(transcript usage)가 tail 윈도에 없어 0 이면 직전 유효값을 유지 — 컨텍스트량·
            // 인연%가 0 으로 깜빡이지 않게(사용자: statusline 잘려도 0 안 됨). 0 이상이면 캐시 갱신.
            {
                let mut cache = self.last_ctx.lock().unwrap();
                if row.context_tokens > 0 {
                    cache.insert(
                        row.surface_id.clone(),
                        (row.context_tokens, row.context_limit),
                    );
                } else if let Some(&(t, l)) = cache.get(&row.surface_id) {
                    row.context_tokens = t;
                    if row.context_limit == 0 {
                        row.context_limit = l;
                    }
                }
            }
            if row.context_tokens > 0 && row.context_limit > 0 {
                row.context_pct = (((row.context_tokens as f64 / row.context_limit as f64) * 100.0)
                    .round() as u64)
                    .min(100) as u8;
            }
        }
        // git 브랜치 — pane cwd(transcript)에서 rev-parse. distinct cwd 1회씩(같은
        // 방 학생들이 cwd 공유)으로 git 호출을 최소화한다.
        let mut branch_cache: HashMap<String, Option<String>> = HashMap::new();
        for row in &mut board {
            if row.cwd.is_empty() {
                continue;
            }
            let cwd = row.cwd.clone();
            row.branch = branch_cache
                .entry(cwd.clone())
                .or_insert_with(|| head_branch(std::path::Path::new(&cwd)))
                .clone();
        }
        // 이사 전 transcript는 대화 보관용이다. 지금 실행 상태는 원격 호스트가
        // 알려 준 행을 써야 종료한 학생과 살아 있는 거울을 모두 정확히 가른다.
        board.retain_mut(|row| {
            if kasa_remote::remote::is_remote_pane(&row.surface_id) {
                if let Some(facts) = kasa_remote::remote::cached_pane(&row.surface_id) {
                    apply_remote_board_facts(row, &facts);
                }
                true
            } else {
                row.harness.is_some()
            }
        });
        board.sort_by(|a, b| a.surface_id.cmp(&b.surface_id));
        Ok(board)
    }

    fn composer_has_draft(&self, surface_id: &str) -> bool {
        kasa_pty::lookup_session(surface_id).is_some_and(|pty| crate::tell_delivery::composer_has_draft(&pty))
    }

    fn pane_runs_agent(&self, surface_id: &str) -> bool {
        kasa_pty::lookup_session(surface_id).is_some_and(|pty| pty.active_agent().is_some())
    }

    fn clipboard_set(&self, text: &str) -> Result<()> {
        self.clipboard_set_opts(text, false)
    }

    fn clipboard_set_opts(&self, text: &str, secret: bool) -> Result<()> {
        self.clipboard_take(text, secret, None)
    }

    fn clipboard_set_from_peer(&self, text: &str, secret: bool, from: &str) -> Result<()> {
        self.clipboard_take(text, secret, Some(from))
    }

    fn paste_text(&self, surface_id: Option<&str>, text: &str) -> Result<()> {
        self.prepare_action()?;
        // 감싸개는 그 pane 의 앱이 DECSET 2004 로 켰을 때만 — GUI 의 Cmd+V 와 같은 규칙
        // (`paste_clipboard`). 안 켠 앱에 두르면 `[200~`·`[201~` 가 글자로 튀어나온다.
        // 안 켠 앱에서는 줄바꿈이 곧 실행이라 실제 터미널처럼 CR 로 보낸다.
        let bracketed = {
            let ws = self.ws.lock().unwrap();
            surface_id
                .map(str::to_string)
                .or_else(|| ws.active_pane.clone())
                .and_then(|outer| ws.panes.get(&outer).map(|p| p.tabs.get(p.active_tab)))
                .flatten()
                .and_then(|tab| tab.term())
                .is_some_and(|t| t.bracketed_paste)
        };
        let payload = if bracketed {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        self.send_text(surface_id, &payload)
    }

    fn clipboard_history(&self) -> Vec<serde_json::Value> {
        crate::clipboard::json_list()
    }

    fn clipboard_item(&self, id: u64) -> Result<String> {
        crate::clipboard::get(id)
            .map(|i| i.text)
            .ok_or_else(|| anyhow::anyhow!("그 칸은 이제 목록에 없어요"))
    }

    fn clipboard_pick(&self, id: u64) -> Result<String> {
        let item = crate::clipboard::pick_id(id)
            .ok_or_else(|| anyhow::anyhow!("그 칸은 이제 목록에 없어요"))?;
        let _ = self.proxy.send_event(UserEvent::SocketToast(format!(
            "복사됨 · {}",
            crate::clipboard::preview_item(&item, 36)
        )));
        Ok(item.text)
    }

    fn clipboard_secret(&self, text: &str) -> bool {
        crate::clipboard::current_is_secret(text)
    }

    fn clipboard_get(&self) -> Result<String> {
        let mut cb = arboard::Clipboard::new().map_err(|e| anyhow::anyhow!("클립보드 열기 실패: {e}"))?;
        // 빈 클립보드·이미지만 있는 클립보드는 오류가 아니라 빈 글이다 — 부른 쪽이
        // 「없다」와 「못 읽었다」를 가릴 필요가 없게 여기서 합친다.
        Ok(cb.get_text().unwrap_or_default())
    }

    fn attention(&self, surface_id: &str, reason: &str) -> Result<()> {
        self.attention_kind(surface_id, "", reason)
    }

    fn attention_kind(&self, surface_id: &str, kind: &str, reason: &str) -> Result<()> {
        // Remember it for the board (socket-side, pull), then hand the GUI-side
        // surfacing (toast / flash / desktop alert) to the GUI thread.
        self.attention.lock().unwrap().insert(
            surface_id.to_string(),
            crate::stream::AttentionFlag {
                reason: reason.to_string(),
                kind: kind.to_string(),
                at: Some(std::time::Instant::now()),
            },
        );
        let _ = self.proxy.send_event(UserEvent::Attention {
            surface_id: surface_id.to_string(),
            reason: reason.to_string(),
        });
        self.hub.invalidate();
        kasa_collab::board_service::poke();
        Ok(())
    }

    fn input_trace(&self, seconds: u64) -> Result<serde_json::Value> {
        let lines = kasa_pty::input_trace::dump(std::time::Duration::from_secs(seconds));
        let summary = if lines.is_empty() { format!("최근 {seconds}초에 받은 키가 없어요") } else { lines.join("\n") };
        Ok(serde_json::json!({ "summary": summary, "lines": lines }))
    }

    fn login_vault(&self, action: &str) -> Result<serde_json::Value> {
        use kasa_device::login_vault as vault;
        match action {
            "status" => Ok(vault::status()),
            "create" => vault::create_vault().map(|fingerprint| serde_json::json!({"fingerprint": fingerprint})).map_err(anyhow::Error::msg),
            other => anyhow::bail!("login_vault.{other} 은 없다"),
        }
    }

    fn pane_done(&self, surface_id: &str, outcome: &str, summary: &str) -> Result<()> {
        // 보고만 기록 — 표시는 board 빌더가, 데스크톱 알림은 어차피 그 턴 끝의
        // Stop 훅(notify)이 한다. notify 가 attention 처럼 이 맵을 지우면 안 된다:
        // done 직후 같은 턴 끝에 notify 가 와서 보고가 보이기도 전에 죽는다.
        self.done_reports.lock().unwrap().insert(
            surface_id.to_string(),
            crate::agent_state::DoneReport {
                outcome: outcome.to_string(),
                summary: summary.to_string(),
                at: std::time::Instant::now(),
                at_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64).unwrap_or_default(),
                idle_seen: false,
            },
        );
        kasa_collab::board_service::poke();
        // A completion is an observation, not a new prompt in the pane
        // that happened to create this one. Coordinators read or wait on the board.
        Ok(())
    }

    fn agent_status(
        &self,
        surface_id: &str,
        phase: &str,
        kind: &str,
        key: &str,
        label: &str,
    ) -> Result<()> {
        let mut map = self.hook_activity.lock().unwrap();
        let entry = map.entry(surface_id.to_string()).or_default();
        entry.apply(phase, kind, key, label);
        if entry.is_empty() {
            map.remove(surface_id);
        }
        drop(map);
        // 도구 훅이 왔다 = 하네스가 살아 움직인다. 열린 턴의 staleness 시계를 되돌린다.
        self.hub.beat(surface_id);
        kasa_collab::board_service::poke();
        Ok(())
    }

    fn turn(&self, surface_id: &str, phase: &str, permission_mode: &str) -> Result<()> {
        self.hub.turn(surface_id, phase, (!permission_mode.is_empty()).then_some(permission_mode));
        if phase == "reset" {
            self.hook_activity.lock().unwrap().remove(surface_id);
            // SessionStart — 새 세션의 입력창은 비어 있다. 부팅 줄이 남긴 초안 표시를 거둬야
            // 첫 tell 이 사람의 Enter 없이 들어간다(`agent_session_started`).
            if let Some(pty) = kasa_pty::lookup_session(surface_id) {
                pty.agent_session_started();
            }
        }
        // 턴 경계가 곧 보드의 status 다 — 관측 주기를 기다리지 않고 바로 긁게 한다.
        kasa_collab::board_service::poke();
        Ok(())
    }

    fn take_session_title(&self, surface_id: &str) -> Option<String> {
        crate::tell_delivery::take_session_title(surface_id)
    }
}

/// 레지스트리의 PTY 중 칸으로 셀 것의 셸 pid. 창 없는 웹 셸(`web-…`)은 GUI 가 칸으로 든 것만 — GUI 의 PTY 표
/// (`App.pty`)와 같은 집합을 GUI 없이 만든다. 거울은 셸이 없어 저절로 빠진다.
fn registry_shell_pids(known: &HashSet<String>, ids: &[String], shell: impl Fn(&str) -> Option<u32>) -> Vec<(String, u32)> {
    ids.iter()
        .filter(|id| known.contains(*id) || !id.starts_with("web-"))
        .filter_map(|id| shell(id).map(|pid| (id.clone(), pid)))
        .collect()
}

/// `kasaterm-cli statusline` 은 claude 만 부르니, 하네스를 아직 못 가린 칸(None)까지만 받는다.
fn statusline_reports_apply(harness: Option<&str>) -> bool {
    harness.is_none_or(|h| h == "claude")
}

/// claude statusline 이 `report-cwd` 로 칸 id 에 남긴 값.
struct StatuslineReport {
    view_cwd: Option<String>,
    model_label: Option<String>,
    ctx: Option<(u64, u64)>,
}

fn apply_statusline_report(row: &mut PaneActivity, report: StatuslineReport) {
    if !statusline_reports_apply(row.harness.as_deref()) {
        return;
    }
    if let Some(view_cwd) = report.view_cwd {
        row.view_cwd = view_cwd;
    }
    // 화면에서 읽던 시절엔 좁은 pane 에서 "(1M context)" 꼬리가 잘려 1M 세션이 200k 로 보였다.
    if let Some(label) = report.model_label.filter(|m| !m.is_empty()) {
        row.model = label;
    }
    // transcript 의 model 엔 `[1m]` 이 안 실려(API 응답이 `claude-opus-5`) 추정이 빗나가면
    // 18만 토큰이 92%(빨강)로 보이다 200k 를 넘는 순간 20% 로 떨어졌다. 하네스가 준 창이 정본이다.
    if let Some((win, tok)) = report.ctx {
        row.context_limit = win;
        // transcript usage 가 tail 윈도 밖이라 0 이면 보고된 토큰으로 메운다.
        if row.context_tokens == 0 {
            row.context_tokens = tok;
        }
    } else if row.model.to_ascii_lowercase().contains("1m") && row.context_limit < 1_000_000 {
        row.context_limit = 1_000_000;
    }
}

fn apply_remote_board_facts(row: &mut PaneActivity, facts: &serde_json::Value) {
    if facts.get("state_fresh").and_then(|v| v.as_bool()) == Some(false) {
        row.status = "unknown".into();
        row.reach = "stale".into();
        row.waiting_for = None;
        row.attention_kind = None;
        row.error = None;
        return;
    }
    // 필드가 없는 옛 호스트·연결 유실은 종료로 단정하지 않는다.
    if facts.get("harness").is_none() {
        return;
    }
    let text = |key: &str| facts.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let strings = |key: &str| facts.get(key).and_then(|v| v.as_array()).map(|a| {
        a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>()
    }).unwrap_or_default();
    let shell = text("harness").is_none();
    let mut current = PaneActivity {
        surface_id: row.surface_id.clone(),
        window_idx: row.window_idx,
        room_number: row.room_number,
        detached: row.detached,
        machine: row.machine.clone(),
        cwd: text("cwd").unwrap_or_else(|| row.cwd.clone()),
        reach: if shell { "stale" } else { "tell" }.into(),
        status: if shell { "idle".into() } else { text("status").unwrap_or_else(|| "idle".into()) },
        ..Default::default()
    };
    if !shell {
        current.character = text("name");
        current.harness = text("harness");
        current.title = text("title").unwrap_or_default();
        current.model = text("model").or_else(|| text("model_label")).unwrap_or_default();
        current.effort_default = text("effort").unwrap_or_default();
        current.intent = text("doing").unwrap_or_default();
        current.background = strings("background");
        current.subagents = strings("subagents");
        current.waiting_for = text("waiting_for");
        current.error = text("error");
        current.attention_kind = crate::agent_state::wait_kind_of_row(facts)
            .map(|kind| kind.as_str().to_string());
        current.idle_secs = facts.get("idle_secs").and_then(|v| v.as_u64());
        current.context_pct = facts.get("context_pct").and_then(|v| v.as_u64()).unwrap_or(0).min(100) as u8;
        current.branch = text("branch");
    }
    *row = current;
}

#[cfg(test)]
mod web_shell_close_tests {
    #[test]
    fn spawner_pairs_keep_the_latest_parent_and_stay_bounded() {
        let mut pairs = Vec::new();
        super::remember_spawner_pair(&mut pairs, ("child".into(), "old".into()));
        super::remember_spawner_pair(&mut pairs, ("child".into(), "new".into()));
        assert_eq!(pairs, vec![("child".to_string(), "new".to_string())], "같은 자식은 새 부모로");
        for n in 0..super::SPAWNER_PAIRS_MAX + 5 {
            super::remember_spawner_pair(&mut pairs, (format!("c{n}"), "p".into()));
        }
        assert_eq!(pairs.len(), super::SPAWNER_PAIRS_MAX);
        assert!(!pairs.iter().any(|(c, _)| c == "child"), "오래된 것부터 버린다");
        let dir = std::env::temp_dir().join(format!("kasa-spawner-{}", std::process::id()));
        let path = dir.join("spawned-by.json");
        super::write_spawner_pairs(&path, &pairs);
        assert_eq!(super::read_spawner_pairs(&path), pairs, "파일로 되읽는다(재시작 뒤)");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_reused_pane_number_does_not_inherit_old_provenance() {
        use kasa_collab::surface_keys;
        let (child, parent) = ("%spawn-test-child", "%spawn-test-parent");
        let mut pairs = Vec::new();
        let child_key = surface_keys::ensure(child);
        let parent_key = surface_keys::ensure(parent);
        super::remember_spawner_pair(&mut pairs, (child_key.clone(), parent_key.clone()));
        surface_keys::remove(child);
        let newcomer = surface_keys::ensure(child);
        assert!(!pairs.iter().any(|(key, _)| key == &newcomer));
        surface_keys::remove(parent);
        assert_ne!(surface_keys::ensure(parent), parent_key);
        assert_eq!(pairs, vec![(child_key, parent_key)]);
        surface_keys::remove(child);
        surface_keys::remove(parent);
    }

    use super::*;

    /// 폰 화면이 열려 있는 동안 close 는 실패로 답하고, 화면이 닫히면 keep 까지 풀려 셸이 사라진다.
    /// 이 확인을 빼고 옛날처럼 ok 만 주면 첫 단언이 깨진다.
    #[test]
    fn close_releases_a_kept_web_shell_and_fails_while_a_screen_holds_it() {
        let id = format!("web-close-{}", uuid::Uuid::new_v4());
        let (_events, receiver) = crossbeam_channel::unbounded();
        let session = kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: id.clone(), cols: 40, rows: 8, ..Default::default() },
            kasa_pty::ExternalIo { events: receiver, writer: Box::new(std::io::sink()), on_resize: Arc::new(|_, _| {}) },
        )
        .unwrap();
        let viewer = Arc::new(session);
        kasa_pty::register_session(&id, &viewer);
        kasa_pty::keep_session(&id, viewer.clone());

        let held = release_web_shell(&id, std::time::Duration::from_millis(120));
        assert!(held.is_err(), "열린 화면이 붙든 셸을 끝났다고 하면 안 된다");
        drop(viewer);
        assert!(release_web_shell(&id, std::time::Duration::from_millis(120)).is_ok());
        assert!(kasa_pty::lookup_session(&id).is_none());
        assert!(!kasa_pty::kept_sessions().contains(&id));
    }
}

#[cfg(test)]
mod remote_board_tests {
    use super::*;

    /// GUI 가 답하지 않아도(이 시험엔 GUI 가 아예 없다) board 가 하네스를 찾을 셸 pid 를 레지스트리에서 얻는다
    /// — 빈 목록이면 이 기기 학생 줄이 통째로 빠졌다(2026-10-09). 창 없는 웹 셸은 칸이 든 것만 센다.
    #[test]
    fn board_shell_pids_come_from_the_registry_without_the_gui() {
        let id = format!("%board-pid-{}", uuid::Uuid::new_v4());
        // 셸 pid 만 보면 되니 어느 OS 에나 있는 셸이면 된다.
        let shell = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
        let sess = Arc::new(kasa_pty::PtySession::start(kasa_pty::PtyOptions {
            shell: Some(shell.into()), cols: 20, rows: 5, pane_id: id.clone(), ..Default::default()
        }).expect("PTY"));
        kasa_pty::register_session(&id, &sess);
        let shell = |p: &str| kasa_pty::lookup_session(p).and_then(|s| s.shell_pid());
        let pids = registry_shell_pids(&HashSet::from([id.clone()]), &kasa_pty::live_sessions(), shell);
        assert_eq!(pids.iter().find(|(p, _)| p == &id).map(|(_, pid)| *pid), sess.shell_pid());
        assert!(sess.shell_pid().is_some());

        let fake = |_: &str| Some(7);
        let ids = ["%3".to_string(), "web-a".to_string(), "web-b".to_string()];
        let known = HashSet::from(["web-b".to_string()]);
        let got: Vec<String> = registry_shell_pids(&known, &ids, fake).into_iter().map(|(p, _)| p).collect();
        assert_eq!(got, ["%3", "web-b"]);
    }

    fn old_claude_report() -> StatuslineReport {
        StatuslineReport {
            view_cwd: Some("/claude/project".into()),
            model_label: Some("Opus 5.5 1M".into()),
            ctx: Some((1_000_000, 120_000)),
        }
    }

    /// claude 로 쓰던 칸에서 codex 를 띄우면 칸 id 로 남은 옛 statusline 보고가
    /// codex 모델·창을 덮어 「Opus 5.5 1M」으로 보였다(2026-11-19 폰 보고).
    #[test]
    fn codex_row_ignores_statusline_reports_left_by_an_earlier_claude() {
        let mut row = PaneActivity {
            harness: Some("codex".into()), model: "gpt-6.2-astra".into(),
            cwd: "/codex/project".into(), context_limit: 828_400, context_tokens: 436_182,
            ..Default::default()
        };
        apply_statusline_report(&mut row, old_claude_report());
        assert_eq!(row.model, "gpt-6.2-astra");
        assert_eq!(row.context_limit, 828_400);
        assert!(row.view_cwd.is_empty());

        let mut unknown = PaneActivity { harness: Some("codex".into()), ..Default::default() };
        apply_statusline_report(&mut unknown, old_claude_report());
        assert!(unknown.model.is_empty(), "모르는 codex 모델은 비워 둔다");
        assert_eq!(unknown.context_limit, 0);
    }

    #[test]
    fn claude_row_takes_its_statusline_report() {
        let mut row = PaneActivity {
            harness: Some("claude".into()), model: "claude-opus-5-5".into(),
            context_limit: 200_000, ..Default::default()
        };
        apply_statusline_report(&mut row, old_claude_report());
        assert_eq!(row.model, "Opus 5.5 1M");
        assert_eq!((row.context_limit, row.context_tokens), (1_000_000, 120_000));
        assert_eq!(row.view_cwd, "/claude/project");
        assert!(statusline_reports_apply(None));
        assert!(!statusline_reports_apply(Some("agy")));
    }

    #[test]
    fn stopped_remote_agent_clears_transcript_identity_but_keeps_its_seat() {
        let mut row = PaneActivity {
            surface_id: "%8".into(), character: Some("previous student".into()),
            model: "old-model".into(), status: "working".into(),
            background: vec!["old job".into()], window_idx: 3,
            machine: Some("mini".into()), ..Default::default()
        };
        apply_remote_board_facts(&mut row, &serde_json::json!({"harness":null,"cwd":"/work"}));
        assert!(row.character.is_none());
        assert!(row.model.is_empty() && row.background.is_empty());
        assert_eq!(row.surface_id, "%8");
        assert_eq!(row.window_idx, 3);
        assert_eq!(row.machine.as_deref(), Some("mini"));
        assert_eq!(row.reach, "stale");
    }

    #[test]
    fn remote_agent_is_live_even_without_a_local_process() {
        let mut row = PaneActivity::default();
        apply_remote_board_facts(&mut row, &serde_json::json!({
            "harness":"claude", "name":"current student", "status":"working", "model":"current-model"
        }));
        assert_eq!(row.harness.as_deref(), Some("claude"));
        assert_eq!(row.character.as_deref(), Some("current student"));
        assert_eq!(row.status, "working");
        assert_eq!(row.model, "current-model");
        let before = row.character.clone();
        apply_remote_board_facts(&mut row, &serde_json::json!({}));
        assert_eq!(row.character, before);
    }

    #[test]
    fn remote_attention_preserves_typed_idle_and_rejects_stale_approval() {
        let mut row = PaneActivity::default();
        for harness in ["claude", "codex"] {
            for kind in [None, Some("idle"), Some("permission"), Some("question"), Some("unknown")] {
                apply_remote_board_facts(&mut row, &serde_json::json!({
                    "harness": harness, "name": "current student", "status": "waiting",
                    "kind": kind, "waiting_for": "Claude is waiting for your input"
                }));
                assert_eq!(crate::info::agent_needs_attention(&row),
                    matches!(kind, Some("permission" | "question")));
            }
        }
        apply_remote_board_facts(&mut row, &serde_json::json!({
            "harness": "codex", "status": "waiting", "attention_kind": "question", "kind": "idle",
            "name": "current student"
        }));
        assert_eq!(row.attention_kind.as_deref(), Some("question"));
        assert!(crate::info::agent_needs_attention(&row));
        apply_remote_board_facts(&mut row, &serde_json::json!({"state_fresh": false}));
        assert_eq!(row.character.as_deref(), Some("current student"));
        assert_eq!(row.status, "unknown");
        assert!(!crate::info::agent_needs_attention(&row));
    }
}

/// Peel any trailing submit bytes (CR/LF) off `bytes`, returning
/// `(body, submit)` so a caller can ship them in two separate PTY writes.
///
/// `kasaterm-cli tell` appends `\r` to the message. When the body ends in a
/// multibyte codepoint (한글·이모지) and that codepoint shares a single write
/// with the trailing `\r`, claude (Ink) can submit on the CR before the
/// last codepoint's bytes finish arriving across the read boundary — the
/// half-delivered character is truncated into a lone UTF-16 high surrogate
/// (`\ud83c` with no low half). That poisons the session's saved transcript
/// and every later API request 400s ("no low surrogate in string"). Writing
/// the body first, then the CR on its own, keeps the codepoint whole.
pub(crate) fn split_trailing_submit(bytes: &[u8]) -> (&[u8], &[u8]) {
    let body_len = bytes
        .iter()
        .rposition(|&b| b != b'\r' && b != b'\n')
        .map_or(0, |i| i + 1);
    bytes.split_at(body_len)
}

/// Shared key-to-bytes table used by both TmuxBackend and PtyBackend so
/// the wire-level interpretation is identical no matter which backend
/// is wired up. Returns a `Vec<u8>` so the literal-fallback path (when
/// the key isn't a recognized symbolic name) can borrow the original
/// `str`'s bytes without lifetime gymnastics.
pub(crate) fn key_to_bytes(key: &str) -> Vec<u8> {
    // 조합키(`ctrl+x`·`alt+b`·`shift+tab`)를 글자로 흘리면 「ctrl+x」 여섯 글자가 입력칸에 들어간다
    // (2026-10-02 Claude Code 의 ctrl+x tab 이 그렇게 막혔다).
    let lower = key.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("ctrl+") {
        let control = match rest.as_bytes() {
            [c @ b'a'..=b'z'] => Some(c - b'a' + 1),
            [c @ (b'@' | b'[' | b'\\' | b']' | b'^' | b'_')] => Some(c & 0x1f),
            b"space" | b" " => Some(0),
            b"?" => Some(0x7f),
            _ => None,
        };
        if let Some(byte) = control {
            return vec![byte];
        }
    }
    if let Some(rest) = lower.strip_prefix("alt+").or_else(|| lower.strip_prefix("meta+")) {
        let mut bytes = vec![0x1b];
        bytes.extend(key_to_bytes(&key[key.len() - rest.len()..]));
        return bytes;
    }
    match lower.as_str() {
        "enter" | "return" => b"\r".to_vec(),
        "tab" => b"\t".to_vec(),
        "shift+tab" => b"\x1b[Z".to_vec(),
        "escape" | "esc" => b"\x1b".to_vec(),
        "backspace" => b"\x7f".to_vec(),
        "delete" => b"\x1b[3~".to_vec(),
        "space" => b" ".to_vec(),
        "up" => b"\x1b[A".to_vec(),
        "down" => b"\x1b[B".to_vec(),
        "right" => b"\x1b[C".to_vec(),
        "left" => b"\x1b[D".to_vec(),
        "home" => b"\x1b[H".to_vec(),
        "end" => b"\x1b[F".to_vec(),
        "pageup" => b"\x1b[5~".to_vec(),
        "pagedown" => b"\x1b[6~".to_vec(),
        _ => key.as_bytes().to_vec(),
    }
}

#[cfg(test)]
mod key_to_bytes_tests {
    use super::key_to_bytes;

    #[test]
    fn chords_become_control_bytes_not_their_spelling() {
        assert_eq!(key_to_bytes("ctrl+x"), b"\x18");
        assert_eq!(key_to_bytes("Ctrl+C"), b"\x03");
        assert_eq!(key_to_bytes("ctrl+["), b"\x1b");
        assert_eq!(key_to_bytes("ctrl+space"), b"\x00");
        assert_eq!(key_to_bytes("alt+b"), b"\x1bb");
        assert_eq!(key_to_bytes("alt+enter"), b"\x1b\r");
        assert_eq!(key_to_bytes("shift+tab"), b"\x1b[Z");
        assert_eq!(key_to_bytes("tab"), b"\t");
        assert_eq!(key_to_bytes("2"), b"2");
        assert_eq!(key_to_bytes("Y"), b"Y");
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum TranscriptView {
    Activity,
    Board,
}

#[derive(Clone)]
struct TranscriptSnapshot {
    activity: PaneActivity,
    codex: Option<CodexRolloutSnapshot>,
}

/// 기록 꼬리의 판정. 보드는 다른 기기의 폴링·학생의 `board`·폰이 수시로 묻는데, 물을 때마다 칸마다 꼬리를 읽어
/// 줄마다 JSON 으로 풀었다(집 PC 0.2.244 덤프에서 tokio 일꾼이 이 자리에 있었다). 판정은 꼬리와 쉼 여부만으로
/// 정해지므로, 파일 길이·수정 시각·쉼이 그대로면 지난 판정을 준다 — 물은 순간만큼 신선한 것은 그대로다.
fn tail_snapshot(sid: &str, path: &std::path::Path, view: TranscriptView) -> TranscriptSnapshot {
    struct Seen {
        len: u64,
        modified: Option<std::time::SystemTime>,
        idle: bool,
        used: std::time::Instant,
        snapshot: TranscriptSnapshot,
    }
    // 닫힌 칸의 판정이 쌓이지 않게, 이만큼 안 물은 것은 새로 넣을 때 걷는다.
    const FORGET: std::time::Duration = std::time::Duration::from_secs(600);
    static SEEN: LazyLock<Mutex<HashMap<(String, PathBuf, TranscriptView), Seen>>> =
        LazyLock::new(Default::default);
    let meta = std::fs::metadata(path).ok();
    let len = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta.as_ref().and_then(|m| m.modified().ok());
    let idle = modified.and_then(|t| t.elapsed().ok()).is_none_or(|d| d.as_secs() >= 60);
    let key = (sid.to_string(), path.to_path_buf(), view);
    let now = std::time::Instant::now();
    if let Some(seen) = SEEN.lock().unwrap().get_mut(&key)
        .filter(|seen| seen.len == len && seen.modified == modified && seen.idle == idle)
    {
        seen.used = seen.used.max(now);
        return seen.snapshot.clone();
    }
    let max_bytes = match view {
        TranscriptView::Activity => 128 * 1024,
        TranscriptView::Board => 512 * 1024,
    };
    let (tail, tail_idle) = read_tail(path, max_bytes);
    let codex = (view == TranscriptView::Board && codex_sid_from_rollout(path).is_some())
        .then(|| crate::transcript::codex_board_snapshot(&tail, || read_head(path, 384 * 1024)));
    let snapshot = TranscriptSnapshot { activity: snapshot_from_tail(sid, &tail, tail_idle), codex };
    let mut seen = SEEN.lock().unwrap();
    seen.retain(|_, s| now.saturating_duration_since(s.used) < FORGET);
    if seen.get(&key).is_none_or(|entry| entry.used <= now) {
        seen.insert(key, Seen { len, modified, idle, used: now, snapshot: snapshot.clone() });
    }
    snapshot
}

#[cfg(test)]
mod tail_snapshot_tests {
    use super::*;

    fn turn(prompt: &str, reply: &str) -> String {
        format!(
            "{}\n{}\n",
            serde_json::json!({"type": "user", "message": {"role": "user", "content": prompt}}),
            serde_json::json!({"type": "assistant", "message": {"role": "assistant", "stop_reason": "end_turn",
                "content": [{"type": "text", "text": reply}]}}),
        )
    }

    #[test]
    fn an_unchanged_transcript_is_not_read_again_and_a_new_line_is_seen() {
        let dir = std::env::temp_dir().join(format!("kt-tail-snapshot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.jsonl");
        std::fs::write(&path, turn("first question", "first answer")).unwrap();
        let sid = format!("%tail-{}", uuid::Uuid::new_v4());
        let first = tail_snapshot(&sid, &path, TranscriptView::Activity).activity;
        assert_eq!(first.last_reply, snapshot_from_tail(&sid, &read_tail(&path, 128 * 1024).0, false).last_reply);

        // 같은 길이로 바꾼 내용은 열쇠가 같아 지난 판정이 나온다 — 다시 읽지 않았다는 증거다.
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let same_length = turn("first question", "FIRST ANSWER");
        std::fs::write(&path, &same_length).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
        assert_eq!(tail_snapshot(&sid, &path, TranscriptView::Activity).activity.last_reply, first.last_reply);

        std::fs::write(&path, same_length + &turn("second question", "second answer")).unwrap();
        assert_eq!(tail_snapshot(&sid, &path, TranscriptView::Activity).activity.last_reply, "second answer");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn board_reuses_codex_metadata_until_the_rollout_changes() {
        let dir = std::env::temp_dir().join(format!("kt-codex-snapshot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-fixture-{}.jsonl", uuid::Uuid::new_v4()));
        let event = |model| format!("{}\n", serde_json::json!({
            "timestamp": "t", "type": "turn_context",
            "payload": { "model": model, "effort": "high", "collaboration_mode": { "mode": "plan" } },
        }));
        let read = || tail_snapshot("%1", &path, TranscriptView::Board).codex.unwrap();
        std::fs::write(&path, event("first")).unwrap();
        assert_eq!(read().model, "first");

        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, event("stale")).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
        assert_eq!(read().model, "first");

        std::fs::write(&path, event("first") + &event("new model")).unwrap();
        let new = read();
        assert_eq!(new.model, "new model");
        assert_eq!(new.effort, "high");
        assert_eq!(new.collaboration_mode, "plan");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The log's mtime supplies the idle hint even when timestamps in the log are unreadable.
pub(crate) fn read_tail(path: &std::path::Path, max_bytes: u64) -> (String, bool) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return (String::new(), true);
    };
    let meta = f.metadata().ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let idle = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok())
        .map(|d| d.as_secs() >= 60)
        .unwrap_or(true);
    if len > max_bytes {
        let _ = f.seek(SeekFrom::Start(len - max_bytes));
    }
    let mut buf = Vec::new();
    let _ = f.take(max_bytes).read_to_end(&mut buf);
    (String::from_utf8_lossy(&buf).into_owned(), idle)
}

/// 이 기록이 다른 세션으로 이어졌으면 그 기록. claude 는 세션을 백그라운드로 넘기면 데몬이
/// `--fork-session` 으로 새 세션 id 에 이어 쓰고, 옛 기록 끝에는 `continued-in` 한 줄만 남긴다
/// (2.1.306 실측). 그 뒤에 대화 줄이 다시 붙었으면 이 기록에서 계속된 것이다.
fn continued_transcript(path: &std::path::Path) -> Option<PathBuf> {
    let (tail, _) = read_tail(path, 16 * 1024);
    for line in tail.lines().rev() {
        let Ok(row) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        match row["type"].as_str() {
            Some("continued-in") => {
                let sid = row["continuedInSessionId"].as_str().filter(|sid| is_uuid(sid))?;
                let next = path.with_file_name(format!("{sid}.jsonl"));
                return next.exists().then_some(next);
            }
            Some("user" | "assistant") => return None,
            _ => {}
        }
    }
    None
}

/// 파일 **머리** `max_bytes`. `read_tail` 의 짝이다 — 알고 싶은 값이 파일 앞에만
/// 있는 로그(codex 의 `turn_context`)를 위해서다. 반환이 `max_bytes` 보다 짧으면
/// 파일을 통째로 본 것이라, 호출부가 "아직 안 쓰였다"와 "우리 창 밖이다"를 가른다.
pub(crate) fn read_head(path: &std::path::Path, max_bytes: u64) -> String {
    use std::io::Read;
    let Ok(f) = std::fs::File::open(path) else {
        return String::new();
    };
    let mut buf = Vec::new();
    let _ = f.take(max_bytes).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

use kasa_git::git::head_branch;

/// 채팅뷰 증분 읽기 — `offset` 이후 append 된 **완전한 줄**만 돌려준다. offset==0
/// (첫 로드)이거나 파일이 줄었으면(세션 교체) 마지막 `TRANSCRIPT_TAIL` 바이트 윈도를
/// `reset` 으로 준다(첫 불완전 줄은 버림). 끝의 쓰다 만 줄은 다음 호출로 미뤄, 반환
/// `offset` 은 항상 마지막 개행 직후 — 멀티바이트/JSON 라인 경계가 안 깨진다. 안 바뀌면
/// raw="" 라 프론트 재파싱·리렌더가 0.
const TRANSCRIPT_TAIL: u64 = 512 * 1024;

/// 꼬리 창이 한 줄 가운데서 시작하면 그 줄 머리까지 이만큼은 물린다. 사진 든 말 한 줄(base64)이
/// 창보다 길어 창이 늘 그 줄 안에서 시작했고, 깨진 첫 줄을 버리니 그 말이 대화에서 통째로 빠졌다.
const TRANSCRIPT_LINE_REACH: u64 = 4 * 1024 * 1024;

/// `start` 가 든 줄의 머리. [`TRANSCRIPT_LINE_REACH`] 안에 개행이 없으면 None.
fn line_start_before(f: &mut std::fs::File, start: u64) -> std::io::Result<Option<u64>> {
    use std::io::{Read, Seek, SeekFrom};
    const STEP: u64 = 64 * 1024;
    let floor = start.saturating_sub(TRANSCRIPT_LINE_REACH);
    let mut end = start;
    let mut buf = Vec::new();
    while end > 0 {
        if end <= floor && floor > 0 {
            return Ok(None);
        }
        let from = end.saturating_sub(STEP).max(floor);
        buf.resize((end - from) as usize, 0);
        f.seek(SeekFrom::Start(from))?;
        f.read_exact(&mut buf)?;
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            return Ok(Some(from + i as u64 + 1));
        }
        end = from;
    }
    Ok(Some(0))
}

pub(crate) fn read_incremental(path: &std::path::Path, offset: u64) -> std::io::Result<TranscriptChunk> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    // offset==0 = 첫 로드, offset>len = 파일이 줄어듦(세션 교체) → 둘 다 tail 재로드.
    let reset = offset == 0 || offset > len;
    let mut whole_first = !reset;
    let start = if reset {
        let tail = len.saturating_sub(TRANSCRIPT_TAIL);
        match line_start_before(&mut f, tail)? {
            Some(head) => {
                whole_first = true;
                head
            }
            None => tail,
        }
    } else {
        offset
    };
    if start >= len {
        // 변화 없음(또는 빈 파일) — 재파싱 0.
        return Ok(TranscriptChunk {
            raw: String::new(),
            offset: len,
            reset: false,
            source: transcript_source(path),
        });
    }
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    f.take(len - start).read_to_end(&mut buf)?;
    // 끝의 쓰다 만 줄(마지막 \n 이후)은 잘라 다음 호출로. next offset = 마지막 \n+1.
    let end = buf.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let next_offset = start + end as u64;
    let mut slice = &buf[..end];
    // tail(reset)이 줄 가운데서 시작했으면(물릴 상한을 넘는 줄) 깨진 앞 첫 줄을 버린다.
    // 줄 머리에서 읽었으면 그 줄은 온전하다 — 버리면 그 말이 대화에서 빠진다.
    if !whole_first {
        if let Some(i) = slice.iter().position(|&b| b == b'\n') {
            slice = &slice[i + 1..];
        }
    }
    let mut raw = String::from_utf8_lossy(slice).into_owned();
    // tail 윈도 밖으로 밀린 미처리 예약(queue-operation)도 채팅에 살린다 — 작업 turn 이
    // 512KB 넘게 쌓이면 오래된 enqueue 가 윈도 밖이라 큐 버블이 안 뜨던 것(사용자). 윈도
    // 시작 때 아직 처리 안 된 enqueue 만 붙인다(`scan_queue_ops_before`).
    if reset && start > 0 {
        let head = scan_queue_ops_before(path, start);
        if !head.is_empty() {
            raw = format!("{head}\n{raw}");
        }
    }
    Ok(TranscriptChunk {
        raw,
        offset: next_offset,
        reset,
        source: transcript_source(path),
    })
}

/// `TranscriptChunk::source` — 파일 이름. claude 는 세션 id, codex 는 `rollout-…-<id>` 라 그 파일을 가린다.
pub(crate) fn transcript_source(path: &std::path::Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `[0, start)` 구간의 예약 중 윈도가 시작하는 순간 아직 처리 안 된 것(enqueue 줄)만 — 프론트와 같은 FIFO(dequeue·remove 는
/// 맨 앞, popAll 은 전부)로 맞춰 본다. 윈도 밖에서 이미 처리된 예약까지 다 붙이면 프론트가 remove(작업 중 흡수)된 것을
/// 말풍선으로 남겨, 긴 기록에선 며칠 치 쪽지가 꼬리 앞에 쌓였다(2026-11-19 폰 대화 「뒤죽박죽」 — 1.1GB 기록, 큐 줄 2천여 개).
fn scan_queue_ops_before(path: &std::path::Path, start: u64) -> String {
    use std::io::{BufRead, BufReader};
    let Ok(f) = std::fs::File::open(path) else {
        return String::new();
    };
    let mut reader = BufReader::new(f);
    let mut pending: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let mut pos: u64 = 0;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(n) => {
                pos += n as u64;
                if pos > start {
                    break; // tail 윈도 진입 — 이후 줄은 tail 이 담당
                }
                if !line.contains("\"type\":\"queue-operation\"") {
                    continue;
                }
                let op = serde_json::from_str::<serde_json::Value>(&line)
                    .ok()
                    .and_then(|v| v.get("operation").and_then(|o| o.as_str()).map(str::to_string));
                match op.as_deref() {
                    Some("enqueue") => pending.push_back(line.trim_end_matches('\n').to_string()),
                    Some("dequeue" | "remove") => {
                        pending.pop_front();
                    }
                    Some("popAll") => pending.clear(),
                    _ => {}
                }
            }
            Err(_) => break,
        }
    }
    Vec::from(pending).join("\n")
}

#[cfg(test)]
mod queue_prefix_tests {
    use super::scan_queue_ops_before;

    #[test]
    fn only_requests_still_queued_at_the_window_start_are_carried() {
        let dir = std::env::temp_dir().join(format!("kasaterm-queue-prefix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.jsonl");
        let op = |o: &str, c: &str| format!("{{\"type\":\"queue-operation\",\"operation\":\"{o}\",\"content\":\"{c}\"}}\n");
        let body = [
            op("enqueue", "absorbed long ago"),
            op("remove", ""),
            "{\"type\":\"assistant\"}\n".to_string(),
            op("enqueue", "became a turn"),
            op("dequeue", ""),
            op("enqueue", "dropped"),
            op("enqueue", "dropped too"),
            op("popAll", ""),
            op("enqueue", "still waiting"),
        ]
        .concat();
        std::fs::write(&path, &body).unwrap();
        let head = scan_queue_ops_before(&path, body.len() as u64);
        assert_eq!(head.lines().count(), 1, "{head}");
        assert!(head.contains("still waiting"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Foreground process name under a pane's shell pid — the youngest direct child
/// (a running `claude`/`vim`/build), else the shell itself at a bare prompt. One
/// process-table scan (Windows names keep `.exe`, and a Git bash launcher's inner
/// shell stands in for the pane shell). Lets `room_cd` send raw `cd` only at a
/// shell, never into a live claude (사용자).
/// ⚠️ 이쪽은 런처(node·npx)를 지나 내려가지 **않는다**. 여기 쓰임은 "셸이냐
/// 아니냐" 하나뿐이라 이름이 `node` 로 나와도 목적을 이루기 때문이다. 사용자에게
/// 보여줄 정확한 프로그램 이름이 필요하면 kasa-pty 의 `active_process_name`
/// (런처를 만나면 자식으로 내려간다)을 써라 — 같은 일을 하는 코드가 둘이라는
/// 사실 자체가 함정이므로, 고칠 일이 생기면 양쪽을 같이 볼 것.
pub(crate) fn foreground_proc_name(shell_pid: u32) -> Option<String> {
    let table = kasa_pty::fresh_process_table();
    if table.is_empty() {
        return None;
    }
    let shell_pid = kasa_pty::input_shell_pid(&table, shell_pid);
    let basename = |comm: &str| -> String {
        std::path::Path::new(comm)
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or(comm)
            .to_string()
    };
    let mut best_child: Option<(u32, String)> = None;
    let mut shell_comm: Option<String> = None;
    for (pid, ppid, comm) in &table {
        if *pid == shell_pid {
            shell_comm = Some(basename(comm));
        } else if *ppid == shell_pid && best_child.as_ref().is_none_or(|(p, _)| p < pid) {
            best_child = Some((*pid, basename(comm)));
        }
    }
    best_child.map(|(_, n)| n).or(shell_comm)
}

/// 프로세스의 현재 작업 디렉터리 — libproc 에 직접 묻는다.
///
/// 오래 `lsof -d cwd` 를 fork 했고 "git 패널이 초당 한 번 부르니 서브프로세스
/// 값은 감당된다"고 적혀 있었는데, 그 전제가 깨진 지 오래다. 지금은 렌더가
/// pane 마다 **매 프레임** 부른다(`smart_pane_label`). fork+exec 한 번이 그
/// 자리에서 수십 ms 라, 마크다운 스크롤 프레임 간격 32ms 중 메인 스레드 샘플의
/// 절반이 이 함수였다(스즈 제보 → sample 로 확인). 같은 답을 syscall 하나로
/// 얻을 수 있다 — Windows 가 PEB 를 직접 읽는 것과 같은 결이다.
#[cfg(target_os = "macos")]
pub(crate) fn pid_cwd(pid: u32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let want = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // 남의 프로세스는 같은 uid 일 때만 답한다(lsof 도 마찬가지였다) — 실패는 None.
    let got = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            want,
        )
    };
    if got < want {
        return None;
    }
    // libc 가 낡은 rustc 호환 때문에 1024바이트 경로를 [[c_char; 32]; 32] 로
    // 쪼개 뒀다 — 실제 메모리는 평면이라 그대로 편다.
    let path = unsafe {
        std::slice::from_raw_parts(info.pvi_cdir.vip_path.as_ptr().cast::<u8>(), 32 * 32)
    };
    let end = path.iter().position(|&b| b == 0).unwrap_or(path.len());
    (end > 0).then(|| std::path::PathBuf::from(std::ffi::OsString::from_vec(path[..end].to_vec())))
}

/// Resolve a process's current working directory via lsof (non-macOS unix).
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn pid_cwd(pid: u32) -> Option<std::path::PathBuf> {
    let out = crate::proc::command("lsof")
        .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
        .output()
        .ok()?;
    out.stdout
        .split(|&b| b == b'\n')
        .find_map(|line| line.strip_prefix(b"n").map(unescape_lsof_path))
}

/// `lsof -F` escapes non-ASCII / non-printable bytes as `\xHH` (and a literal
/// backslash as `\\`) when it runs under a non-UTF-8 locale — exactly what
/// happens when kasaterm is launched from Finder/Dock with no `LANG` set, which
/// otherwise renders a 한글 cwd as `\xec\xa7\x80`. Reverse the escaping on the raw
/// bytes so the path survives; already-plain output passes through untouched.
#[cfg(all(unix, not(target_os = "macos")))]
fn unescape_lsof_path(line: &[u8]) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = Vec::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        if line[i] == b'\\' && i + 1 < line.len() {
            match line[i + 1] {
                b'x' if i + 4 <= line.len() => {
                    if let Some(b) = std::str::from_utf8(&line[i + 2..i + 4])
                        .ok()
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                    {
                        bytes.push(b);
                        i += 4;
                        continue;
                    }
                }
                b'\\' => {
                    bytes.push(b'\\');
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        bytes.push(line[i]);
        i += 1;
    }
    std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

/// Windows has no `lsof`. A process's live cwd lives in its PEB
/// (`ProcessParameters.CurrentDirectory.DosPath`), so we open the target,
/// resolve the PEB base via `NtQueryInformationProcess`, then `ReadProcessMemory`
/// our way down: PEB+0x20 → ProcessParameters pointer, +0x38 → the cwd
/// `UNICODE_STRING`, then its buffer. Offsets are the stable x64 PEB/
/// RTL_USER_PROCESS_PARAMETERS layout (windows-sys doesn't expose the fields).
/// PEB 의 cwd 는 늘 구분자로 끝난다(`C:\Users\x\`). 그대로 흘리면 홈 접기가 `~`
/// 대신 `~\` 를 만들어 빵부스러기·상태바·pane 라벨에 그대로 새고, 저장된 세션
/// 경로도 다른 경로에서 온 같은 위치와 문자열 비교가 어긋난다. 드라이브 루트
/// (`C:\`)만은 구분자를 떼면 "그 드라이브의 현재 폴더"라는 **상대경로**가 되니
/// 남긴다.
#[cfg(windows)]
fn trim_trailing_sep(s: &str) -> &str {
    let t = s.trim_end_matches(['\\', '/']);
    if t.len() < 3 {
        s
    } else {
        t
    }
}

#[cfg(windows)]
pub(crate) fn pid_cwd(pid: u32) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    // windows-sys 0.59 dropped the ntdll process-info bindings, so declare the
    // one call we need. ProcessBasicInformation (class 0) returns the PEB base.
    #[repr(C)]
    struct ProcessBasicInfo {
        exit_status: NTSTATUS,
        peb_base_address: *mut std::ffi::c_void,
        affinity_mask: usize,
        base_priority: i32,
        unique_process_id: usize,
        inherited_from_unique_process_id: usize,
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQueryInformationProcess(
            handle: HANDLE,
            class: i32,
            info: *mut std::ffi::c_void,
            len: u32,
            ret_len: *mut u32,
        ) -> NTSTATUS;
    }

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        if handle.is_null() {
            return None;
        }
        let read_mem = |addr: usize, buf: *mut std::ffi::c_void, len: usize| -> bool {
            let mut got = 0usize;
            ReadProcessMemory(handle, addr as *const _, buf, len, &mut got) != 0 && got == len
        };
        let result = (|| {
            let mut pbi: ProcessBasicInfo = std::mem::zeroed();
            let mut ret_len = 0u32;
            let status = NtQueryInformationProcess(
                handle,
                0, // ProcessBasicInformation
                &mut pbi as *mut _ as *mut _,
                std::mem::size_of::<ProcessBasicInfo>() as u32,
                &mut ret_len,
            );
            if status != 0 {
                return None;
            }
            let peb = pbi.peb_base_address as usize;
            if peb == 0 {
                return None;
            }
            // PEB+0x20 = ProcessParameters pointer (x64).
            let mut params: usize = 0;
            if !read_mem(
                peb + 0x20,
                &mut params as *mut _ as *mut _,
                std::mem::size_of::<usize>(),
            ) || params == 0
            {
                return None;
            }
            // ProcessParameters+0x38 = CurrentDirectory.DosPath UNICODE_STRING
            // { u16 Length, u16 MaximumLength, u32 _pad, u64 Buffer } (x64).
            let mut us: [u8; 16] = [0; 16];
            if !read_mem(params + 0x38, us.as_mut_ptr() as *mut _, 16) {
                return None;
            }
            let length = u16::from_le_bytes([us[0], us[1]]) as usize;
            let buffer =
                u64::from_le_bytes([us[8], us[9], us[10], us[11], us[12], us[13], us[14], us[15]])
                    as usize;
            if length == 0 || buffer == 0 {
                return None;
            }
            // 버퍼 크기만큼만 읽는다 — 홀수 length 를 그대로 읽으면 힙을 한 바이트 넘겨 쓴다(`process_cmdline` 과 같은 병).
            let mut wide = vec![0u16; length / 2];
            if !read_mem(buffer, wide.as_mut_ptr() as *mut _, wide.len() * 2) {
                return None;
            }
            let s = std::ffi::OsString::from_wide(&wide);
            Some(std::path::PathBuf::from(trim_trailing_sep(
                &s.to_string_lossy(),
            )))
        })();
        CloseHandle(handle);
        result
    }
}

/// Build one layout-tree leaf's restore record from a live PtySession: its
/// cwd, **which harness** it was running (`was_agent`: "claude"|"codex"|null),
/// and that claude's session id (for `claude --resume`). `cwd` is null when the
/// shell pid/cwd can't be resolved — restore then falls back to the default cwd.
pub fn pane_record(sess: &kasa_pty::PtySession) -> serde_json::Value {
    let shell_pid = sess.shell_pid();
    let cwd = shell_pid.and_then(pid_cwd);
    // 어떤 하네스로 돌던 pane 인지 **종류**를 남긴다. 예전엔 bool 하나(`was_claude`)
    // 라서 codex pane 은 재시작하면 셸로 돌아왔다 — 무엇이었는지 기록이 없으니
    // 되살릴 수가 없었다. 판정은 state.rs 의 `active_agent`(런처 한 세대 하강 포함).
    let agent = sess.active_agent();
    let was_agent = agent.map(|k| k.as_str());
    // Only record a session id for panes actually running claude, straight off
    // the running claude's argv (exact per-pane). The cwd-mtime fallback that
    // used to fill argv-less `claude` panes is gone — it collapsed every pane
    // sharing a cwd onto one session id (사용자: 재시작 시 여러 pane 이 다 같은 대화+
    // 캐릭터로 뭉침). layout_to_json 이 pane_claude_sid(SocketSessionBound)로 정확한
    // per-pane 세션을 채우므로, pane_record 는 argv id 만 보고하고 없으면 None 을 둔다
    // (restore_leaf 가 fresh claude 로 복원).
    //
    // codex 는 여기서 fresh 세션 id 를 못 집는다 — argv 에 없고 rollout 파일명에만
    // 있다(실측). PID가 실제 연 root rollout을 찾은 값이 `pane_claude_sid`에 들어와
    // `layout_to_json`에서 덮어쓰므로 여기서는 None이 맞다.
    let session_id = if matches!(agent, Some(kasa_pty::AgentKind::Claude)) {
        shell_pid.and_then(claude_session_id_from_cmdline)
    } else {
        None
    };
    // `claude attach` 칸은 배경 세션을 비추는 창이다 — 복원은 대화를 잇지 않고 같은 세션에 다시 붙인다.
    // 번호를 못 풀어도 친 낱말을 남긴다: 없으면 복원이 새 claude 를 띄운다.
    let attach = shell_pid
        .filter(|_| session_id.is_none() && matches!(agent, Some(kasa_pty::AgentKind::Claude)))
        .filter(|&pid| claude_view_subcommand(pid) == Some("attach"))
        .and_then(attach_token_from_cmdline)
        .map(|token| resolve_attach_target(&token).unwrap_or(token));
    let mut record = serde_json::json!({
        "cwd": cwd.as_ref().map(|c| c.to_string_lossy().into_owned()),
        "was_agent": was_agent,
        "session_id": session_id,
    });
    if let Some(target) = attach {
        record["attach_session_id"] = serde_json::json!(target);
    }
    record
}

/// Write the full multi-session restore state (built by the caller from each
/// session's layout tree). Written on exit, read by start_pty. Best-effort;
/// failures are silent.
/// Persist the restore snapshot **atomically** — temp file, flush, rename.
///
/// 이전엔 목적지에 곧바로 `create` + `write_all` 했다. 종료 시 한 번만 쓸 땐
/// 티가 안 났지만, 자동 저장(`autosave_session`)이 붙으면서 쓰는 도중에 강제
/// 종료당할 창이 생겼다 — 그러면 JSON 이 잘려 `read_session_state` 가 None 을
/// 내고 **복원 창이 아예 안 뜬다**(안 하느니만 못한 결과). rename(2) 은 같은
/// 파일시스템 안에서 원자적이라, 어느 순간에 죽어도 디스크엔 완전한 옛 파일
/// 아니면 완전한 새 파일만 남는다. rename 전 `sync_all` 은 정전 대비 —
/// 데이터가 아직 캐시에만 있는 채로 이름만 바뀌면 빈 파일이 정본이 된다.
pub fn write_session_state(state: &serde_json::Value) {
    let _ = write_session_state_checked(state);
}

/// 다른 사용자가 못 읽는 새 파일로 쓴다 — 세션 저장본에는 재시작 때 저절로 돌 명령(`resume`·`server`)이 실린다.
pub(crate) fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

pub(crate) fn write_session_state_checked(state: &serde_json::Value) -> anyhow::Result<()> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = session_file_path().ok_or_else(|| anyhow::anyhow!("session path unavailable"))?;
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
    let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{}.tmp", std::process::id(), seq));
    let result = (|| -> anyhow::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // `write_private_file` 과 같은 까닭 — 다른 사용자가 못 읽게(OSC 7577 명세 MUST).
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(state.to_string().as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &path)?;
        Ok(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(&tmp); }
    result
}

/// Read the restore state written by `write_session_state`. `None` when the
/// file is absent or unparseable — the caller then boots a fresh session with
/// no restore prompt.
pub fn read_session_state() -> Option<serde_json::Value> {
    let path = session_file_path()?;
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn session_file_path() -> Option<std::path::PathBuf> {
    // Override lets a debug instance keep its restore state out of the daily
    // app's shared file (and lets users relocate it).
    if let Ok(p) = std::env::var("KASATERM_SESSION_FILE") {
        if !p.is_empty() {
            return Some(std::path::PathBuf::from(p));
        }
    }
    Some(SESSION_STORAGE.get().map(|storage| storage.dir.clone())
        .unwrap_or(default_session_root()?).join("session.json"))
}

pub(crate) fn default_session_root() -> Option<std::path::PathBuf> {
    Some(kasa_socket::home_dir()?.join(".config/kasaterm"))
}

struct SessionStorage {
    dir: std::path::PathBuf,
    _owner: Option<std::fs::File>,
}
static SESSION_STORAGE: std::sync::OnceLock<SessionStorage> = std::sync::OnceLock::new();

pub(crate) fn prepare_session_storage() {
    if crate::verification_run()
        || std::env::var_os("KASATERM_SESSION_FILE").is_some_and(|v| !v.is_empty()) { return; }
    let Some(root) = default_session_root() else { return; };
    SESSION_STORAGE.get_or_init(|| {
        let owner = sole_session_owner(&root);
        if owner.is_none() {
            eprintln!("[session migration] another or unknown owner; keeping legacy storage");
            let dir = if root.join("session.json").exists() || !root.join("sessions/session.json").exists() {
                root.clone()
            } else { root.join("sessions") };
            return SessionStorage { dir, _owner: None };
        }
        for error in kasa_socket::session_storage::migrate_legacy(&root) {
            eprintln!("[session migration] {error}");
        }
        let dir = kasa_socket::session_storage::read_path(&root, "session.json")
            .parent().unwrap().to_path_buf();
        std::thread::spawn(kasa_characters::character::maintain_session_characters);
        SessionStorage { dir, _owner: owner }
    });
}

#[cfg(unix)]
fn sole_session_owner(root: &std::path::Path) -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    std::fs::create_dir_all(root).ok()?;
    let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false)
        .open(root.join("session-storage.lock")).ok()?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 { return None; }
    let processes = kasa_pty::fresh_process_table();
    let pid = std::process::id();
    if !kasa_socket::session_storage::sole_app_process(pid, &processes) {
        return None;
    }
    // Registry absence alone cannot prove ownership: a legacy app can have a
    // custom socket, while a newly starting app has not registered one yet.
    let mut sockets = vec![root.join("daemon.sock"), std::path::PathBuf::from("/tmp/cmux.sock")];
    for dir in [root.to_path_buf(), std::env::temp_dir()] {
        for entry in std::fs::read_dir(dir).ok()? {
            let path = entry.ok()?.path();
            if path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("kasaterm-"))
                && path.extension().is_some_and(|s| s == "sock") { sockets.push(path); }
        }
    }
    for path in sockets {
        if !path.try_exists().ok()? { continue; }
        match std::os::unix::net::UnixStream::connect(path) {
            Ok(_) => return None,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound) => {},
            Err(_) => return None,
        }
    }
    Some(lock)
}

/// Windows 판: 잠금은 LockFileEx(`File::try_lock`, 프로세스가 죽으면 OS 가 푼다 — flock 과 같다). 소켓은 named
/// pipe 라 파일로 안 남아 파이프 이름공간을 훑는다. 소유를 못 정하면 정리 스레드가 아예 안 돌아 세션↔학생 기록이
/// 쌓이기만 했다.
#[cfg(windows)]
fn sole_session_owner(root: &std::path::Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(root).ok()?;
    let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false)
        .open(root.join("session-storage.lock")).ok()?;
    lock.try_lock().ok()?;
    let processes = kasa_pty::fresh_process_table();
    if !kasa_socket::session_storage::sole_app_process(std::process::id(), &processes) {
        return None;
    }
    for entry in std::fs::read_dir(r"\\.\pipe\").ok()? {
        let name = entry.ok()?.file_name().to_string_lossy().into_owned();
        let app = matches!(name.as_str(), "cmux.sock" | "daemon.sock")
            || (name.starts_with("kasaterm-") && name.ends_with(".sock"));
        if app && kasa_socket::transport::LocalStream::connect(std::path::Path::new(&name)).is_ok() {
            return None;
        }
    }
    Some(lock)
}

#[cfg(not(any(unix, windows)))]
fn sole_session_owner(_root: &std::path::Path) -> Option<std::fs::File> {
    None
}

fn window_size_path() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("KASATERM_WINDOW_FILE") {
        if !p.is_empty() {
            return Some(std::path::PathBuf::from(p));
        }
    }
    Some(kasa_socket::home_dir()?.join(".config/kasaterm/window.json"))
}

pub(crate) fn settings_file_path() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("KASATERM_SETTINGS_FILE") {
        if !p.is_empty() {
            return Some(std::path::PathBuf::from(p));
        }
    }
    Some(kasa_socket::home_dir()?.join(".config/kasaterm/settings.json"))
}

/// 지금 화면이 학생 그림을 찾는 폴더. 모션별 하위 폴더(`idle/<slug>-<i>.png` ·
/// `walk/` · `wave/` · `cheer/` · `profile/<slug>.png`)와 `kasa-logo.png` 를
/// 여기 넣으면 번들 도트를 대체한다(render.rs 로더). 폴더가 나뉘기 전의 평면
/// 이름(`<slug>-walk-<i>.png`)도 계속 읽는다 — 기존 사용자 파일이 구조 변경
/// 하나로 죽으면 안 된다. 파일이 없으면 로더가 `include_bytes!` 번들로
/// 떨어지므로 빈 폴더는 아무것도 바꾸지 않는다.
///
/// **테마를 골랐으면 그 테마의 `sprites/` 가 이 자리다** — 테마 팩에서 로스터와
/// 그림은 한 벌이라, 이름은 새 테마인데 그림은 옛 폴더에서 오면 짝이 어긋난다.
/// 테마를 안 고른 사용자는 종전대로 `~/.config/kasaterm/students/` 를 쓴다.
pub fn students_dir() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("KASATERM_STUDENTS_DIR") {
        if !p.is_empty() {
            return Some(std::path::PathBuf::from(p));
        }
    }
    if let Some(d) = kasa_characters::character::active_theme_dir() {
        return Some(d.join("sprites"));
    }
    Some(kasa_socket::home_dir()?.join(".config/kasaterm/students"))
}

/// User's `default_cwd` preference for where new shells start — mirrors the
/// "working directory" setting every other terminal exposes. Returns the raw
/// string: `"last"` (inherit the spawning pane's cwd, the standard default),
/// `"home"`, or an absolute/`~`-prefixed path. Missing file/key → `"last"`.
pub fn read_default_cwd_mode() -> String {
    let fallback = || "last".to_string();
    let Some(path) = settings_file_path() else {
        return fallback();
    };
    let Ok(txt) = std::fs::read_to_string(&path) else {
        return fallback();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else {
        return fallback();
    };
    v.get("default_cwd")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(fallback)
}

/// 설정 화면이 쓰는 말(`ko`|`en`). 값이 없거나 모르는 값이면 **한국어** — 이 앱을
/// 쓰는 사람이 한국어로 일한다(사용자 지시 2026-08-15 「나는 한글이 기본으로」).
/// 사람이 파일을 손으로 고칠 수 있으므로 아는 값만 통과시킨다.
pub fn read_ui_language() -> String {
    match read_settings().get("language").and_then(|x| x.as_str()) {
        Some("en") => "en".to_string(),
        _ => "ko".to_string(),
    }
}

/// A draft stays local until the user chooses to send it.
pub fn read_feedback_draft() -> String {
    read_settings()
        .get("feedback_draft")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Whole `settings.json` as a JSON object (empty object if missing/invalid).
/// The settings screen reads this once to populate its controls.
pub fn read_settings() -> serde_json::Value {
    let empty = || serde_json::json!({});
    let Some(path) = settings_file_path() else {
        return empty();
    };
    let Ok(txt) = std::fs::read_to_string(&path) else {
        return empty();
    };
    serde_json::from_str::<serde_json::Value>(&txt)
        .ok()
        .filter(|v| v.is_object())
        .unwrap_or_else(empty)
}

/// Set one key in `settings.json`, preserving every other key. Loads the
/// existing object first so writing `default_shell` never clobbers
/// `default_cwd`. Silently no-ops if the path/dir can't be resolved.
pub fn write_setting(key: &str, value: serde_json::Value) {
    let Some(path) = settings_file_path() else {
        return;
    };
    let _ = kasa_device::account_sync::local::edit_json(&path, serde_json::json!({}), |settings| {
        settings.as_object_mut().ok_or("settings is not an object")?.insert(key.into(), value);
        Ok(())
    });
}

/// Replace the whole settings object with one sibling-temp + rename. A terminal
/// profile's palette, ANSI colors, cursor and font must appear as one bundle.
pub(crate) fn write_settings_value_atomic(value: &serde_json::Value) -> std::io::Result<()> {
    let path =
        settings_file_path().ok_or_else(|| std::io::Error::other("settings path missing"))?;
    write_settings_value_atomic_at(&path, value)
}

pub(crate) fn write_settings_value_atomic_at(
    path: &std::path::Path,
    value: &serde_json::Value,
) -> std::io::Result<()> {
    use std::io::Write as _;
    static LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let _guard = LOCK
        .lock()
        .map_err(|_| std::io::Error::other("settings lock poisoned"))?;
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("settings parent missing"))?;
    std::fs::create_dir_all(parent)?;
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), seq));
    let body = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(&body)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub(crate) fn write_settings_patch_atomic(
    entries: &[(&str, serde_json::Value)],
) -> std::io::Result<()> {
    let mut value = read_settings();
    let obj = value
        .as_object_mut()
        .ok_or_else(|| std::io::Error::other("settings is not an object"))?;
    for (key, item) in entries {
        obj.insert((*key).to_string(), item.clone());
    }
    write_settings_value_atomic(&value)
}

/// Keep the target and its bridge address in one snapshot for live MCP readers.
fn browser_target_is_local(label: &str, id: Option<&str>, own_label: &str, own_id: Option<&str>) -> bool {
    match id {
        Some(id) => !id.is_empty() && own_id == Some(id),
        None => !label.is_empty() && label == own_label,
    }
}

#[cfg(test)]
mod browser_target_identity_tests {
    use super::browser_target_is_local;
    #[test]
    fn stable_identity_wins_over_duplicate_or_changed_names() {
        assert!(!browser_target_is_local("Mac", Some("other"), "Mac", Some("this")));
        assert!(browser_target_is_local("Old name", Some("this"), "Mac", Some("this")));
        assert!(!browser_target_is_local("Mac", Some(""), "Mac", Some("this")));
        assert!(browser_target_is_local("Mac", None, "Mac", Some("this")));
        assert!(!browser_target_is_local("", None, "", None));
    }
}

pub(crate) fn save_browser_target(machine: &str) -> std::io::Result<()> {
    let urls = kasa_device::machines::kasachrome_bridge_urls_for(machine);
    if !machine.is_empty() && urls.is_empty() {
        return Err(std::io::Error::other(format!("{machine} 브라우저로 연결할 경로가 없어요")));
    }
    // 크롬을 골랐다는 것은 그 기계 앞에 있다는 뜻 — 폰 도착지는 함께 풀린다.
    write_settings_patch_atomic(&[
        ("kasachrome_machine", serde_json::json!(machine)),
        ("kasachrome_bridge_urls", serde_json::json!(urls.join(","))),
        ("open_url_target", serde_json::json!("")),
    ])
}

/// kasaterm 테마가 바뀌면 Claude Code 도 따라간다 — `~/.claude/settings.json`
/// 의 `theme` 를 새 배경의 밝기에 맞춰 고쳐 쓴다. Claude Code 는 설정 파일을
/// 감시하다 즉시 리로드하므로 **이미 떠 있는 세션도 그 자리에서** 바뀐다.
/// 파일을 안 쓰면 달리는 세션은 따라올 길이 없다: `theme: auto` 조차 배경
/// 질의(OSC 11)를 시작할 때 한 번만 하기 때문이다(2026-08-13 지적 — 라이트로
/// 바꿔도 안쪽 claude 는 어두운 채라 /theme 을 손으로 쳐야 했다).
///
/// - `-daltonized`·`-ansi` 변형은 밝기 절반만 갈아 끼운다 — 색약 배려·ANSI
///   고정은 사용자의 선택이라 지우면 안 된다.
/// - `custom:<슬러그>` 는 건드리지 않는다. 사용자가 직접 고른 전용 팔레트다.
/// - `auto` 는 명시값으로 **대체한다**: auto 의 목적(터미널 배경 따라가기)을
///   우리가 라이브로 대신 이뤄 주는 것이라, 시작 때 한 번 판별로 끝나는
///   원래 auto 보다 의도에 더 충실하다.
/// - 계정 슬롯은 자격증명 저장소만 가르므로(`CLAUDE_SECURESTORAGE_CONFIG_DIR`,
///   `claude_account_export_line` 참고) 설정은 모든 계정이 이 한 파일을 읽는다.
/// - 파일이 JSON 으로 안 읽히면 손대지 않는다 — 테마 하나 맞추자고 env·권한
///   설정이 든 파일을 날리는 것보다 안 바뀌는 쪽이 싸다.
/// - 스크래치 설정(`KASATERM_SETTINGS_FILE`)으로 뜬 헤드리스 리그에서는 아무
///   것도 안 한다: 리그는 HOME 을 공유해서, 리그의 테마 실험이 진짜 Claude
///   설정을 뒤집으면 안 된다. (`KASATERM_SOCKET_PATH` 는 가드로 못 쓴다 —
///   본 앱도 부팅하며 자기 env 에 export 한다.)
/// ~/.claude/settings.json 의 `theme` 현재값. 실행 중 claude 재테마 주입이
/// 피커에서 고를 항목(라벨)을 정할 때 읽는다 — `sync_claude_theme` 이 방금
/// 갱신해 둔 값이라, 주입이 고르는 항목과 새 세션이 읽는 값이 항상 같다.
pub(crate) fn claude_theme_value() -> Option<String> {
    let path = kasa_socket::home_dir()?.join(".claude/settings.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some(v.get("theme")?.as_str()?.to_string())
}

/// 우리가 관리하는 claude 커스텀 테마의 슬러그. 파일명이자 `/config theme=` 에 넣는
/// 값의 꼬리다. **이 이름 밖은 건드리지 않는다** — 그 폴더는 사용자 것이고, 손수 만든
/// 테마를 자동 정리가 덮으면 그게 더 나쁘다.
const CLAUDE_THEME_SLUG: &str = "kasaterm";

/// 지금 팔레트를 claude 커스텀 테마로 굽는다 — `~/.claude/themes/kasaterm.json`.
///
/// 여태 실행 중 claude 에 넘길 수 있던 건 `light`·`dark` 계열뿐이라, 터미널이
/// Catppuccin 을 입고 있어도 claude 에는 「어두운 것」으로만 전해졌다(색이 안 맞는다).
/// claude 2.x 의 커스텀 테마는 `{name, base, overrides}` 꼴이고 색은 `#rrggbb` 를
/// 받으므로, 우리 팔레트를 그대로 실어 보낼 수 있다(2026-08-15 바이너리 실측).
///
/// **덮어쓰는 키는 뜻이 분명한 것만.** 그 테마 시스템은 70개가 넘는 키를 갖고 있고
/// 모르는 키는 조용히 버려진다 — 전부 매핑하려 들면 어긋난 자리가 생기고, 어디서
/// 어긋났는지 화면만 보고는 알 수 없다. 나머지는 `base` 에서 상속받는 편이 낫다.
///
/// 값(`settings.json` 의 `theme`)은 **여기서 안 건드린다.** 사용자가 한 번
/// `custom:kasaterm` 을 고르면 그 뒤로는 팔레트를 바꿀 때마다 이 파일이 갱신돼 따라온다.
/// 우리가 값까지 세우면 사용자가 자기 테마를 고를 자유를 뺏는다.
pub fn write_claude_custom_theme(light: bool) {
    if std::env::var_os("KASATERM_SETTINGS_FILE").is_some() {
        return;
    }
    let Some(dir) = kasa_socket::home_dir().map(|h| h.join(".claude/themes")) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let hex = |c: [u8; 4]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let doc = serde_json::json!({
        "name": "kasaterm",
        // 안 덮은 색은 여기서 상속된다 — 밝기가 어긋나면 그 상속분이 전부 뒤집힌다.
        "base": if light { "light" } else { "dark" },
        // `background` 는 덮지 않는다. 이름과 달리 창 배경이 아니라 의미색이고
        // (기본값이 청록 rgb(0,153,153) — 2026-08-15 바이너리 실측), 거기에
        // 터미널 배경색을 넣으면 그 색을 쓰는 요소가 배경에 묻힌다. claude 는
        // 배경을 칠하지 않고 터미널 것을 그대로 쓰므로 덮을 이유도 없다.
        "overrides": {
            "text": hex(crate::theme::text()),
            "subtle": hex(crate::theme::text_mute()),
            "inactive": hex(crate::theme::text_mute()),
            "selectionBg": hex(crate::theme::surface_active()),
            "promptBorder": hex(crate::theme::border()),
            // claude 자신을 가리키는 색과 승인 프롬프트 색이 우리 강조색을 따른다 —
            // 화면에서 「지금 이게 claude 다」를 말하는 자리라 팔레트가 가장 크게 읽힌다.
            "claude": hex(crate::theme::accent()),
            "permission": hex(crate::theme::accent()),
            "suggestion": hex(crate::theme::accent()),
            "success": hex(crate::theme::success()),
            "error": hex(crate::theme::danger()),
            "warning": hex(crate::theme::attention()),
        },
    });
    if let Ok(txt) = serde_json::to_string_pretty(&doc) {
        let _ = std::fs::write(dir.join(format!("{CLAUDE_THEME_SLUG}.json")), txt + "\n");
    }
}

pub fn sync_claude_theme(light: bool) {
    // 커스텀 테마 파일은 **먼저, 조건 없이** 굽는다. 아래 분기들은 `theme` 값을
    // 만질지 말지를 가르는 것이고, 파일은 그 값과 무관하게 늘 최신이어야 한다 —
    // 사용자가 나중에 `custom:kasaterm` 을 고르는 순간 바로 맞는 색이 나와야 한다.
    write_claude_custom_theme(light);
    if std::env::var_os("KASATERM_SETTINGS_FILE").is_some() {
        return;
    }
    let Some(path) = kasa_socket::home_dir().map(|h| h.join(".claude/settings.json")) else {
        return;
    };
    let mut obj = match std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    {
        Some(serde_json::Value::Object(m)) => m,
        Some(_) => return,
        // 파일이 없으면 새로 만든다 — 키 하나짜리 파일도 Claude 는 잘 읽는다.
        None if !path.exists() => serde_json::Map::new(),
        None => return,
    };
    let cur = obj.get("theme").and_then(|x| x.as_str()).unwrap_or("dark");
    if cur.starts_with("custom:") {
        return;
    }
    // auto 는 claude 가 스스로 터미널을 따라간다 — 새 세션은 부팅 때 OSC 11
    // 질의로(우리가 현재 팔레트로 답한다, kasa-pty ColorRequest), 실행 중
    // 세션은 재테마 주입으로. light/dark 로 덮어쓰면 그 더 나은 경로가 죽는다.
    if cur == "auto" {
        return;
    }
    let suffix = if cur.ends_with("-daltonized") {
        "-daltonized"
    } else if cur.ends_with("-ansi") {
        "-ansi"
    } else {
        ""
    };
    let desired = format!("{}{}", if light { "light" } else { "dark" }, suffix);
    if cur == desired {
        return;
    }
    obj.insert("theme".to_string(), serde_json::Value::String(desired));
    if let Ok(txt) = serde_json::to_string_pretty(&serde_json::Value::Object(obj)) {
        let _ = std::fs::write(&path, txt);
    }
}

/// Where window tabs live: "side" (Warp-style vertical sidebar list, the
/// default) or "top" (Windows Terminal-style horizontal tabs in the title
/// strip). Only an explicit "top" opts into the title-strip tabs; anything
/// else — including a missing key — falls back to the side strip.
pub fn read_tab_position() -> String {
    match read_settings().get("tab_position").and_then(|x| x.as_str()) {
        Some("top") => "top".to_string(),
        _ => "side".to_string(),
    }
}

/// 모르는 값은 block 으로 떨어뜨려 오타가 커서를 없애지 못하게 한다.
pub fn read_cursor_shape() -> crate::cursor::CursorShape {
    cursor_shape_from_settings(&read_settings())
}

fn cursor_shape_from_settings(settings: &serde_json::Value) -> crate::cursor::CursorShape {
    settings
        .get("cursor_shape")
        .and_then(|x| x.as_str())
        .and_then(crate::cursor::CursorShape::from_str)
        .unwrap_or_default()
}

#[cfg(test)]
mod cursor_settings_tests {
    use super::*;

    #[test]
    fn cursor_shape_survives_a_real_settings_file_round_trip() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kasaterm-cursor-settings-{}-{nonce}",
            std::process::id()
        ));
        let path = root.join("settings.json");

        for shape in crate::cursor::CursorShape::ALL {
            let value = serde_json::json!({
                "cursor_shape": shape.as_str(),
                "unrelated": "kept",
            });
            write_settings_value_atomic_at(&path, &value).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(cursor_shape_from_settings(&saved), shape);
            assert_eq!(saved.get("unrelated").and_then(|v| v.as_str()), Some("kept"));
        }

        let _ = std::fs::remove_dir_all(root);
    }
}

/// 터미널 셀 위에서 마우스 포인터 모양 — `"arrow"`(기본) · `"ibeam"`.
///
/// 터미널은 글자를 고르는 자리라 I-beam 이 맞다는 사람과, 화살표여야 클릭 대상이
/// 보인다는 사람이 갈린다. 텍스트 입력칸(파일트리 검색 등) 위 I-beam 은 이 설정과
/// 무관하게 늘 뜬다 — 거긴 정말 글자를 치는 자리다.
/// 기본은 I-beam(Ghostty 와 같다, 2026-09-22) — 화살표는 설정으로 고른다.
pub fn read_mouse_cursor() -> String {
    match read_settings().get("mouse_cursor").and_then(|x| x.as_str()) {
        Some("arrow") => "arrow".to_string(),
        _ => "ibeam".to_string(),
    }
}

pub(crate) const CURSOR_WIDTH_RANGE: std::ops::RangeInclusive<u32> = 1..=6;

/// 1~6 으로 조인다. 0 이면 커서가 보이지 않고, 셀 폭(≈8.5px)을 넘기면 bar 가 block
/// 과 구분이 안 된다 — 어느 쪽도 「고를 수 있는 값」이 아니다.
pub fn read_cursor_thickness() -> f32 {
    read_settings()
        .get("cursor_thickness")
        .and_then(|x| x.as_f64())
        .map(|v| (v as f32).clamp(*CURSOR_WIDTH_RANGE.start() as f32, *CURSOR_WIDTH_RANGE.end() as f32))
        .unwrap_or(2.0)
}

/// Base cell font size (logical px) from settings. Missing/invalid → the
/// built-in default. Clamped to the same sane range the stepper offers.
///
/// 기본값 16 → 13 (2026-07-27). 셀 치수를 주 폰트 metric 에서 뽑는데 주 폰트가
/// D2Coding(advance 0.500em · line 1.160em)에서 JetBrains Mono(0.600em · 1.320em)로
/// 바뀌어, 같은 16 에서 칸이 가로 20%·세로 14% 커졌다(사용자: "전체적으로 폰트가
/// 커졌네"). 13 이면 0.600 × 13 = 7.8px 로 옛 0.500 × 16 = 8px 과 사실상 같다.
/// 폰트 크기 = em 픽셀이라는 의미는 그대로 두고 기본값만 새 폰트에 맞춘 것 —
/// 명시적으로 값을 저장해 둔 사용자는 자기 크기를 그대로 유지한다.
/// 설정을 지웠을 때 돌아오는 셀 폰트 크기. 설정 화면의 "되돌리기"도 같은 값을
/// 써야 해서 상수로 둔다 — 두 곳에 숫자를 적으면 한쪽만 바뀌어 되돌린 결과가
/// 기본값과 다른 자리에 선다.
pub const DEFAULT_FONT_SIZE: f32 = 13.0;

pub fn read_font_size() -> f32 {
    read_settings()
        .get("font_size")
        .and_then(|x| x.as_f64())
        .map(|v| (v as f32).clamp(9.0, 32.0))
        .unwrap_or(DEFAULT_FONT_SIZE)
}

/// Invalid or uninstalled files are ignored so a stale preference cannot stop
/// the renderer from falling back to its bundled/system font.
pub fn read_font_path() -> Option<std::path::PathBuf> {
    let path = read_settings()
        .get("font_path")?
        .as_str()?
        .trim()
        .to_string();
    if path.is_empty() {
        return None;
    }
    let path = std::path::PathBuf::from(path).canonicalize().ok()?;
    let meta = std::fs::metadata(&path).ok()?;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    (meta.is_file()
        && meta.len() > 0
        && meta.len() <= 128 * 1024 * 1024
        && matches!(ext.as_str(), "ttf" | "otf" | "ttc"))
    .then_some(path)
}

/// 저장해 둔 전체 UI 배율(`ui_zoom`). **없으면 `None`** — 그 구분이 중요하다:
/// 값이 없다는 건 "이 사람은 아직 배율을 손대지 않았다"는 뜻이라, 창을 띄운 뒤
/// 모니터를 보고 추정해도 된다는 허락이 된다(`guess_ui_zoom`). 한 번이라도
/// 손대면 여기 값이 생기고, 그 뒤로는 추정이 끼어들지 않는다.
pub fn read_ui_zoom() -> Option<f32> {
    read_settings()
        .get("ui_zoom")
        .and_then(|x| x.as_f64())
        .map(|v| (v as f32).clamp(0.5, 3.0))
}

/// 아직 배율을 고른 적 없는 사람에게 **첫 화면부터** 읽을 만한 크기를 준다.
///
/// 기준은 물리 해상도가 아니라 **논리 폭**(= 물리 폭 ÷ OS DPI 배율)이다. 최종
/// 배율이 `OS DPI × ui_zoom` 이라, OS 쪽에서 이미 키워 둔 화면에 또 곱하면
/// 두 배로 커진다 — 4K 를 150% 로 쓰는 노트북(논리 2560)과 4K 를 100% 로 쓰는
/// 데스크톱 모니터(논리 3840)는 눈에 보이는 글자 크기가 이미 비슷하다.
///
/// 그래서 "OS 가 안 키워 준 넓은 화면"에서만 올린다. 사용자의 3840×1600 을
/// 100% 로 쓰는 경우가 정확히 이 자리다(2026-09-01: "처음 키면 왤케 조그매").
pub fn guess_ui_zoom(logical_width: f64) -> f32 {
    if logical_width >= 3400.0 {
        1.5
    } else if logical_width >= 2400.0 {
        1.25
    } else {
        1.0
    }
}

/// Whether the file-tree sidebar starts open on launch. Default `false`
/// (terminal-only first screen).
pub fn read_file_tree_default() -> bool {
    read_settings()
        .get("file_tree_default")
        .and_then(|x| x.as_bool())
        .unwrap_or(false)
}

/// Editor autosave quiet period in ms (`editor_autosave_ms`). 0 / missing =
/// off. Clamped to 200ms..60s: below that every keystroke is a disk write,
/// above it the setting stops being autosave in any useful sense.
pub fn read_editor_autosave() -> Option<std::time::Duration> {
    let ms = read_settings().get("editor_autosave_ms")?.as_u64()?;
    (ms > 0).then(|| std::time::Duration::from_millis(ms.clamp(200, 60_000)))
}

/// User's preferred shell override (`default_shell` key). Empty/missing → None,
/// letting `$SHELL`/login-shell detection take over.
pub fn read_default_shell() -> Option<String> {
    read_settings()
        .get("default_shell")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// 폴더 이름으로 쓸 수 있게 다듬는다. 한글은 그대로 둔다 — macOS·Windows 모두
/// 유니코드 폴더명을 받고, 사용자가 붙인 이름이 Finder 에서 그대로 보이는 편이
/// `theme-3` 보다 낫다. 걷어내는 건 실제로 깨지는 것들뿐이다: 경로 구분자(하위
/// 폴더를 만들어 버린다) · 제어문자 · 앞뒤 공백과 점(`.` `..` 과 숨김 파일).
fn sanitize_theme_id(label: &str) -> String {
    let cleaned: String = label
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c == ':' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    cleaned.trim().trim_matches('.').trim().to_string()
}

/// 새 테마를 만든다 — 지금 로스터와 그림을 그 폴더로 복제해 채운다.
///
/// 빈 껍데기를 만들지 않는 건 **본보기가 없으면 아무도 테마를 못 만들기**
/// 때문이다: 80명치 JSON 스키마와 파일명 규칙을 맨손으로 맞춰야 한다. 채워
/// 두면 고칠 것만 고치면 된다.
///
/// 만든 테마를 곧바로 활성화하지 않는다 — 내용이 지금 것과 같아서 켜 봤자
/// 아무것도 안 바뀐 것처럼 보이고, 그럼 "만들기가 실패했나" 로 읽힌다.
pub fn create_theme(label: &str) -> std::io::Result<std::path::PathBuf> {
    // 목록을 읽는 곳과 **같은 뿌리**여야 한다 — 여기만 따로 계산하면
    // `KASATERM_THEMES_DIR` 을 쓰는 사용자는 새 테마가 목록에 안 뜬다.
    let root = kasa_characters::character::themes_root()
        .ok_or_else(|| std::io::Error::other("홈 폴더를 못 찾았다"))?;
    let base = match sanitize_theme_id(label) {
        s if s.is_empty() => "my-theme".to_string(),
        s => s,
    };
    // 이름이 겹치면 뒤에 번호를 붙인다 — 이미 만들어 편집 중인 테마를 덮어쓰는 건
    // 되돌릴 수 없다.
    let dir = (1..1000)
        .map(|n| {
            root.join(if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            })
        })
        .find(|p| !p.exists())
        .ok_or_else(|| std::io::Error::other("빈 이름을 못 찾았다"))?;
    std::fs::create_dir_all(&dir)?;

    let mut roster = kasa_characters::character::characters_json()
        .ok_or_else(|| std::io::Error::other("로스터를 못 읽었다"))?;
    if let Some(o) = roster.as_object_mut() {
        // 화면에 보일 이름은 한글로 짓는다 — 폴더 이름(`my-theme-3`)을 그대로
        // 보이면 한국어 화면에 영어 슬러그가 튄다. 그렇다고 폴더까지 한글로
        // 만들지는 않는다: macOS 는 한글 경로를 자모로 분해해 저장하는데 폴더
        // 이름이 곧 테마 id 인 구조라, 조합형으로 들어온 id 와 어긋나는 순간
        // 고른 테마를 못 찾는다.
        let shown = if label.trim().is_empty() {
            match dir
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("my-theme"))
            {
                None | Some("") => "새 테마".to_string(),
                Some(n) => format!("새 테마 {}", n.trim_start_matches('-')),
            }
        } else {
            label.trim().to_string()
        };
        o.insert("label".into(), serde_json::Value::String(shown));
    }
    let body = serde_json::to_string_pretty(&roster).map_err(std::io::Error::other)?;
    std::fs::write(dir.join("theme.json"), body)?;
    crate::render::export_student_sprites(&dir.join("sprites"))?;
    Ok(dir)
}

/// 테마 목록의 한 줄 — 카드 하나가 이걸 그린다.
#[derive(Clone)]
pub struct ThemeRow {
    /// 폴더 이름. 번들은 빈 문자열이다.
    pub id: String,
    pub label: String,
    /// 로스터에 든 캐릭터 수 — "이 테마에 몇 명 있나"가 고르는 기준이 된다.
    pub count: usize,
    /// 미리보기 얼굴 `(slug, png 경로)`. 경로가 `None` 이면 번들 그림.
    pub faces: Vec<(String, Option<std::path::PathBuf>)>,
}

/// 목록에 그릴 테마들. **캐시된다** — 카드 한 장마다 79명치 theme.json 을 파싱하는데
/// 스냅샷은 매 프레임 만들어지므로, 캐시가 없으면 설정 화면을 여는 것만으로 디스크가
/// 계속 돈다. 테마를 만들거나 지우거나 이름을 바꾸면 `invalidate_theme_rows` 로 비운다.
///
/// 손으로 폴더를 넣은 경우는 캐시가 모른다 — 그래서 "새로고침" 버튼이 이것도 함께
/// 비운다(그 버튼의 뜻이 곧 "파일을 다시 봐라"다).
pub fn theme_rows() -> Vec<ThemeRow> {
    if let Some(v) = THEME_ROWS.read().unwrap().as_ref() {
        return v.clone();
    }
    let mut w = THEME_ROWS.write().unwrap();
    if let Some(v) = w.as_ref() {
        return v.clone();
    }
    let v = build_theme_rows();
    *w = Some(v.clone());
    v
}

/// 고른 명단을 통째로 저장한다 — `{테마: [이름…]}`. 빈 배열인 테마는 키째 뺀다
/// (「아무도 안 골랐다」와 「그 테마를 안 건드렸다」가 같은 뜻이라, 남겨 두면 설정
/// 파일에 의미 없는 빈 키가 쌓인다).
///
/// 저장 뒤 캐시 셋을 **짝으로** 비운다 — 한쪽만 비우면 배정은 새 명단인데 화면은
/// 옛 숫자를 보여 준다.
pub fn write_character_picks(picks: &[(String, Vec<String>)]) {
    let mut obj = serde_json::Map::new();
    for (theme, names) in picks {
        if names.is_empty() {
            continue;
        }
        obj.insert(theme.clone(), serde_json::json!(names));
    }
    write_setting("character_picks", serde_json::Value::Object(obj));
    kasa_characters::character::invalidate_character_picks();
    invalidate_theme_rows();
}

pub fn invalidate_theme_rows() {
    *THEME_ROWS.write().unwrap() = None;
}

static THEME_ROWS: std::sync::RwLock<Option<Vec<ThemeRow>>> = std::sync::RwLock::new(None);

/// 미리보기로 몇 명까지 보낼지. 셋이던 것은 카드가 한 줄로 늘어서던 시절의 값인데,
/// 2열 카드(394px)가 되면서 얼굴 셋이 왼쪽에 몰리고 가운데 174px 가 빈 띠로 남았다
/// (2026-09-22). 그리는 쪽이 카드 폭에 맞춰 이 중에서 들어갈 만큼만 쓴다 —
/// 여기서는 넉넉히 보내고 자르는 일은 화면이 한다.
const THEME_PREVIEW_FACES: usize = 6;

fn build_theme_rows() -> Vec<ThemeRow> {
    // 번들이 맨 앞 — 폴더가 없어 `list_themes` 에 안 잡히지만 「지금 무엇을
    // 쓰는가」는 목록에 보여야 되돌아갈 수 있다.
    let bundled = ThemeRow {
        id: String::new(),
        label: "기본 캐릭터".into(),
        count: crate::theme::CHARACTER_SLUGS.len(),
        faces: crate::theme::CHARACTER_SLUGS
            .iter()
            .take(THEME_PREVIEW_FACES)
            .map(|(_, slug)| (slug.to_string(), None))
            .collect(),
    };
    let mut out = vec![bundled];
    for (id, label) in kasa_characters::character::list_themes() {
        let dir = kasa_characters::character::themes_root().map(|r| r.join(&id));
        let roster = dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join("theme.json")).ok())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
        let slugs = roster.as_ref().map(roster_slugs).unwrap_or_default();
        let faces = slugs
            .iter()
            .filter_map(|slug| {
                let sprites = dir.as_ref()?.join("sprites");
                let p = [true, false]
                    .into_iter()
                    .map(|f| sprites.join(crate::render::profile_rel(slug, f)))
                    .find(|p| p.is_file())?;
                Some((slug.clone(), Some(p)))
            })
            .take(THEME_PREVIEW_FACES)
            .collect();
        out.push(ThemeRow {
            id,
            label,
            count: slugs.len(),
            faces,
        });
    }
    out
}

/// 경로 조각으로 써도 안전한가. slug·테마 id 는 HTTP 쿼리에서 오고 그대로
/// `join` 되므로, 구분자와 상위참조를 여기서 끊는다. 아래 canonicalize 검사와
/// 이중 방어다 — 이쪽은 `..` 를 아예 만들지 않고, 저쪽은 심볼릭 링크로 밖을
/// 가리키는 경우를 잡는다.
fn safe_path_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.contains('/')
        && !s.contains('\\')
        && !s.contains('\0')
        && s != "."
        && s != ".."
}

/// 설정 화면이 다루는 그림 갈래 — 모션 넷과 프사·대기 gif. `SPRITE_MOTION_DIRS`
/// (폴더를 미리 만들어 주는 쪽)와 **같은 집합이어야 한다**. 여기 빠진 갈래는
/// 폴더는 생기는데 화면에는 안 보여, 사용자에겐 넣을 자리가 없는 것으로 읽힌다.
const SPRITE_MOTIONS: [&str; 6] = crate::render::SPRITE_MOTION_DIRS;

/// 그림 한 장의 상한. 도트는 10KB 안팎이지만 사용자가 큰 원본을 넣을 수 있어
/// (로더가 512px 로 줄인다) 넉넉히 두되, 무한대는 아니다.
const MAX_SPRITE_BYTES: usize = 4 << 20;

/// 모션 하나의 프레임 수와 확장자. 프사·gif 는 1장이고 gif 는 확장자까지 다르다.
fn sprite_spec(motion: &str) -> Option<(usize, &'static str)> {
    match motion {
        "idle" | "wave" | "cheer" | "walk" => {
            Some((crate::render::motion_frame_count(motion), "png"))
        }
        "profile" => Some((1, "png")),
        "gif" => Some((1, "gif")),
        _ => None,
    }
}

pub(crate) fn character_sprite_spec(motion: &str) -> Option<(usize, &'static str)> {
    sprite_spec(motion)
}

fn sprite_dir_for_theme(theme: &str) -> Option<std::path::PathBuf> {
    if theme.is_empty() || theme == kasa_characters::character::BASE_THEME_KEY {
        return Some(kasa_socket::home_dir()?.join(".config/kasaterm/students"));
    }
    if !safe_path_component(theme) {
        return None;
    }
    let dir = kasa_characters::character::themes_root()?.join(theme);
    Some(dir.join("sprites"))
}

fn validate_sprite_frames(slug: &str, motion: &str, frames: &[Vec<u8>]) -> anyhow::Result<()> {
    if !safe_path_component(slug) {
        anyhow::bail!("쓸 수 없는 이름이에요");
    }
    let (count, ext) = sprite_spec(motion).ok_or_else(|| anyhow::anyhow!("모르는 모션이에요"))?;
    if frames.len() != count {
        anyhow::bail!("{motion} 은 {count}장이 필요한데 {}장을 받았어요", frames.len());
    }
    for (index, frame) in frames.iter().enumerate() {
        if frame.len() > MAX_SPRITE_BYTES {
            anyhow::bail!("{}번째 그림이 너무 커요(최대 {}MB)", index + 1, MAX_SPRITE_BYTES >> 20);
        }
        if !image_magic_ok(frame, ext) {
            anyhow::bail!("{}번째 파일이 {ext} 가 아니에요", index + 1);
        }
    }
    Ok(())
}

/// 얼굴은 답마다 칸 출력에 kitty 그림으로 실려 그 칸을 보는 거울마다 그대로 간다. 96×96 RGBA PNG 가 25KB
/// 안팎인데 256색 팔레트(투명도는 tRNS)로 쓰면 5~6KB 다(2026-11-18, 느린 맥북 길에서 거울 첫 화면의 98% 가 얼굴).
fn palette_png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    if rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    // 다 비친 칸의 RGB 는 쓰레기 값이라 그대로 배우면 옅은 색 테두리가 남는다 — 지우고, 마지막 색 자리를 다 비침에 둔다.
    const CLEAR: usize = 255;
    let cleaned: Vec<u8> = rgba.chunks_exact(4).flat_map(|px| if px[3] == 0 { [0; 4] } else { [px[0], px[1], px[2], px[3]] }).collect();
    let quant = color_quant::NeuQuant::new(10, CLEAR, &cleaned);
    let indices: Vec<u8> = cleaned.chunks_exact(4).map(|px| if px[3] == 0 { CLEAR } else { quant.index_of(px) } as u8).collect();
    let mut map = quant.color_map_rgba();
    map.resize(CLEAR * 4, 0);
    map.extend([0; 4]);
    let palette: Vec<u8> = map.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    let alpha: Vec<u8> = map.chunks_exact(4).map(|c| c[3]).collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(palette);
    encoder.set_trns(alpha);
    encoder.set_compression(png::Compression::High);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&indices).ok()?;
    writer.finish().ok()?;
    Some(out)
}

#[cfg(test)]
mod face_png_tests {
    #[test]
    fn a_face_in_256_colours_keeps_its_shape_and_clear_edges() {
        let (rgba, w, h) = crate::sprites::student_profile_rgba("kasa_tsuyu").expect("얼굴");
        let small = super::palette_png(&rgba, w, h).unwrap();
        assert_eq!(super::palette_png(&rgba, w, h).unwrap(), small, "같은 얼굴이면 같은 바이트 — 텍스처·거울 별칭 묶기가 기댄다");
        if let Ok(path) = std::env::var("KASATERM_FACE_PNG_DUMP") {
            std::fs::write(path, &small).unwrap();
        }
        let mut plain = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_raw(w, h, rgba.clone()).unwrap().write_to(&mut plain, image::ImageFormat::Png).unwrap();
        // Pixel portraits already compress well in RGBA, but the transfer still has a byte budget.
        assert!(small.len() <= 6 * 1024 && small.len() < plain.get_ref().len(),
            "{} vs {}", small.len(), plain.get_ref().len());
        let back = image::load_from_memory(&small).unwrap().to_rgba8();
        assert_eq!((back.width(), back.height()), (w, h));
        let (mut diff, mut opaque) = (0u64, 0u64);
        for (a, b) in rgba.chunks_exact(4).zip(back.as_raw().chunks_exact(4)) {
            if a[3] == 0 {
                assert!(b[3] < 32, "투명한 가장자리는 투명하게");
            } else if a[3] == 255 {
                assert!(b[3] >= 192, "불투명한 칸이 비쳐 보이면 안 된다 ({})", b[3]);
                diff += (0..3).map(|i| (a[i] as i32 - b[i] as i32).unsigned_abs() as u64).sum::<u64>();
                opaque += 1;
            }
        }
        assert!(opaque > 0 && diff / (3 * opaque) < 12, "평균 색 차 {}", diff / (3 * opaque.max(1)));
    }
}

/// 학생 얼굴(화면이 쓰는 얼굴 자르기 그대로)을 임시 폴더의 PNG 로 두고 `(경로, 세대)` 를 준다. 같은
/// 그림이면 파일을 다시 쓰지 않는다 — 터미널은 경로와 세대가 같으면 다시 읽지 않는다.
fn write_mod_face(slug: &str) -> Option<(std::path::PathBuf, u32)> {
    use std::hash::{Hash, Hasher};
    let (rgba, w, h) = crate::sprites::student_profile_rgba(slug)?;
    let png = match palette_png(&rgba, w, h) {
        Some(png) => png,
        None => {
            let image = image::RgbaImage::from_raw(w, h, rgba)?;
            let mut png = std::io::Cursor::new(Vec::new());
            image.write_to(&mut png, image::ImageFormat::Png).ok()?;
            png.into_inner()
        }
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    let generation = hasher.finish() as u32;
    let dir = std::env::temp_dir().join("kasaterm-faces");
    let path = dir.join(format!("{slug}.png"));
    if std::fs::read(&path).ok().as_deref() != Some(png.as_slice()) {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join(format!("{slug}.png.{}", std::process::id()));
        std::fs::write(&tmp, &png).ok()?;
        std::fs::rename(&tmp, &path).ok()?;
    }
    Some((path, generation))
}

pub(crate) fn character_sprite_bytes(
    slug: &str,
    motion: &str,
    frame: usize,
) -> Option<Vec<u8>> {
    if !safe_path_component(slug) {
        return None;
    }
    let (count, _) = sprite_spec(motion)?;
    if frame >= count {
        return None;
    }
    if let Some((dir, foldered)) = user_sprite_layout(slug, motion) {
        let path = dir.join(sprite_rel_for(slug, motion, frame, foldered));
        if let Some(bytes) = read_file_under(&dir, &path) {
            return Some(bytes);
        }
    }
    match motion {
        "profile" => crate::render::student_profile_png(slug).map(<[u8]>::to_vec),
        "gif" => kasa_characters::bundled::idle_gif(slug).map(<[u8]>::to_vec),
        _ => crate::render::student_sprite_png(slug, motion)
            .and_then(|frames| frames.get(frame).copied())
            .map(<[u8]>::to_vec),
    }
}

pub(crate) fn character_sprite_bytes_in_theme(
    theme: &str,
    slug: &str,
    motion: &str,
    frame: usize,
) -> Option<Vec<u8>> {
    if !safe_path_component(slug) {
        return None;
    }
    let (count, _) = sprite_spec(motion)?;
    if frame >= count {
        return None;
    }
    let dir = sprite_dir_for_theme(theme)?;
    for foldered in [true, false] {
        let path = dir.join(sprite_rel_for(slug, motion, frame, foldered));
        if (0..count).all(|index| {
            dir.join(sprite_rel_for(slug, motion, index, foldered))
                .is_file()
        }) {
            if let Some(bytes) = read_file_under(&dir, &path) {
                return Some(bytes);
            }
        }
    }
    match motion {
        "profile" => crate::render::student_profile_png(slug).map(<[u8]>::to_vec),
        "gif" => kasa_characters::bundled::idle_gif(slug).map(<[u8]>::to_vec),
        _ => crate::render::student_sprite_png(slug, motion)
            .and_then(|frames| frames.get(frame).copied())
            .map(<[u8]>::to_vec),
    }
}

pub(crate) fn save_character_sprite_files(
    slug: &str,
    motion: &str,
    frames: &[Vec<u8>],
) -> anyhow::Result<usize> {
    if !safe_path_component(slug) {
        anyhow::bail!("쓸 수 없는 이름이에요");
    }
    let (count, ext) = sprite_spec(motion).ok_or_else(|| anyhow::anyhow!("모르는 모션이에요"))?;
    if frames.len() != count {
        anyhow::bail!("{motion} 은 {count}장이 필요한데 {}장을 받았어요", frames.len());
    }
    for (index, frame) in frames.iter().enumerate() {
        if frame.len() > MAX_SPRITE_BYTES {
            anyhow::bail!("{}번째 그림이 너무 커요(최대 {}MB)", index + 1, MAX_SPRITE_BYTES >> 20);
        }
        if !image_magic_ok(frame, ext) {
            anyhow::bail!("{}번째 파일이 {ext} 가 아니에요", index + 1);
        }
    }
    let dir = students_dir().ok_or_else(|| anyhow::anyhow!("그림 폴더를 못 찾았어요"))?;
    for (index, frame) in frames.iter().enumerate() {
        let path = dir.join(sprite_rel_for(slug, motion, index, true));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, frame)?;
    }
    let _ = crate::render::write_sprite_readme(&dir);
    Ok(count)
}

pub(crate) fn save_character_sprite_files_in_theme(
    theme: &str,
    slug: &str,
    motion: &str,
    frames: &[Vec<u8>],
) -> anyhow::Result<usize> {
    validate_sprite_frames(slug, motion, frames)?;
    let (count, _) = sprite_spec(motion).ok_or_else(|| anyhow::anyhow!("모르는 모션이에요"))?;
    let dir = sprite_dir_for_theme(theme).ok_or_else(|| anyhow::anyhow!("그림 폴더를 못 찾았어요"))?;
    for (index, frame) in frames.iter().enumerate() {
        let path = dir.join(sprite_rel_for(slug, motion, index, true));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, frame)?;
    }
    let _ = crate::render::write_sprite_readme(&dir);
    Ok(count)
}

pub(crate) fn clear_character_sprite_files(slug: &str, motion: &str) -> anyhow::Result<usize> {
    if !safe_path_component(slug) {
        anyhow::bail!("쓸 수 없는 이름이에요");
    }
    let (count, _) = sprite_spec(motion).ok_or_else(|| anyhow::anyhow!("모르는 모션이에요"))?;
    let dir = students_dir().ok_or_else(|| anyhow::anyhow!("그림 폴더를 못 찾았어요"))?;
    let mut removed = 0;
    for index in 0..count {
        for foldered in [true, false] {
            let path = dir.join(sprite_rel_for(slug, motion, index, foldered));
            if read_file_under(&dir, &path).is_some() && std::fs::remove_file(path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

pub(crate) fn clear_character_sprite_files_in_theme(
    theme: &str,
    slug: &str,
    motion: &str,
) -> anyhow::Result<usize> {
    if !safe_path_component(slug) {
        anyhow::bail!("쓸 수 없는 이름이에요");
    }
    let (count, _) = sprite_spec(motion).ok_or_else(|| anyhow::anyhow!("모르는 모션이에요"))?;
    let dir = sprite_dir_for_theme(theme).ok_or_else(|| anyhow::anyhow!("그림 폴더를 못 찾았어요"))?;
    let mut removed = 0;
    for index in 0..count {
        for foldered in [true, false] {
            let path = dir.join(sprite_rel_for(slug, motion, index, foldered));
            if read_file_under(&dir, &path).is_some() && std::fs::remove_file(path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

/// 프레임 하나의 override 상대 경로. 경로 규약의 정본은 render.rs 라 여기서
/// 다시 조립하지 않는다 — 두 벌로 두면 네이티브와 웹이 서로 다른 파일을 보는데,
/// 그건 오류 없이 갈린다.
fn sprite_rel_for(slug: &str, motion: &str, frame: usize, foldered: bool) -> String {
    match motion {
        "profile" => crate::render::profile_rel(slug, foldered),
        // gif 는 폴더가 나뉘기 전에 읽지 않던 갈래라 옛 평면 이름이 없다.
        "gif" => crate::render::gif_rel(slug),
        _ => crate::render::sprite_rel(slug, motion, frame, foldered),
    }
}

/// 이 모션에 **쓸 수 있는** 사용자 그림 한 벌이 있나 — 있으면 그 폴더와 이름 규약.
///
/// 프레임마다 따로 고르지 않는 것이 핵심이다. 로더(`user_sprite_images_in`)가
/// 벌 단위로 판정하므로, 여기서 프레임별로 고르면 "폴더에 3장·평면에 6장" 같은
/// 상태에서 미리보기가 화면에 실제로 뜨는 것과 다른 조합을 보여 준다.
fn user_sprite_layout(slug: &str, motion: &str) -> Option<(std::path::PathBuf, bool)> {
    let dir = students_dir()?;
    let (n, _) = sprite_spec(motion)?;
    [true, false].into_iter().find_map(|foldered| {
        (0..n)
            .all(|i| {
                dir.join(sprite_rel_for(slug, motion, i, foldered))
                    .is_file()
            })
            .then(|| (dir.clone(), foldered))
    })
}

/// 확장자가 말하는 형식이 맞나 — 매직 바이트로 본다. 이름만 믿으면 `.png` 로
/// 바꾼 아무 파일이나 폴더에 들어가고, 그러면 그 모션은 조용히 기본 도트로
/// 돌아가 사용자는 "업로드가 먹지 않는다"고 읽는다.
fn image_magic_ok(bytes: &[u8], ext: &str) -> bool {
    match ext {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        _ => false,
    }
}

/// `root` 아래에 실재하는 파일만 읽는다(`workspace_ui_serve` 와 같은 방어).
fn read_file_under(root: &std::path::Path, path: &std::path::Path) -> Option<Vec<u8>> {
    let (croot, cpath) = (root.canonicalize().ok()?, path.canonicalize().ok()?);
    if !cpath.starts_with(&croot) {
        return None;
    }
    std::fs::read(&cpath).ok()
}

/// characters.json 의 캐릭터들을 **화면에 세울 순서대로** 펼친다. 이름이 키라
/// 중복은 첫 것만 남긴다 — `member_names` 와 같은 규칙이어야 설정 화면의 목록과
/// 실제 배정 대상이 어긋나지 않는다. leader/leaders 는 하위호환 필드다(god 개념은
/// 폐기됐고 전원이 동등한 배정 대상이다).
fn roster_entries(v: &serde_json::Value) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::new();
    let mut push = |e: &serde_json::Value| {
        let Some(name) = e
            .get("name")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if out
            .iter()
            .any(|o| o.get("name").and_then(|x| x.as_str()) == Some(name))
        {
            return;
        }
        let field = |k: &str| {
            e.get(k)
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string()
        };
        out.push(serde_json::json!({
            "name": name,
            "slug": field("slug"),
            "school": field("school"),
            "header_color": field("header_color"),
            "persona": field("persona"),
            // 웹 설정의 모델 칸이 지금 값을 알아야 어느 칸을 켤지 정한다 —
            // 안 실으면 늘 "기본"으로 보여 화면이 거짓말을 한다.
            "model": field("model"),
            "backend": field("backend"),
        }));
    };
    if let Some(l) = v.get("leader") {
        push(l);
    }
    for key in ["leaders", "members"] {
        if let Some(arr) = v.get(key).and_then(|x| x.as_array()) {
            for e in arr {
                push(e);
            }
        }
    }
    out
}

/// 로스터의 슬러그를 등장 순서대로. leader 가 먼저인 건 미리보기에 그 테마의
/// 얼굴마담이 서야 하기 때문 — 알파벳 순으로 자르면 아무 상관 없는 셋이 뽑힌다.
fn roster_slugs(v: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |e: &serde_json::Value| {
        if let Some(s) = e.get("slug").and_then(|x| x.as_str()) {
            if !s.is_empty() && !out.iter().any(|o| o == s) {
                out.push(s.to_string());
            }
        }
    };
    if let Some(l) = v.get("leader") {
        push(l);
    }
    for key in ["leaders", "members"] {
        if let Some(arr) = v.get(key).and_then(|x| x.as_array()) {
            for e in arr {
                push(e);
            }
        }
    }
    out
}

/// 테마 폴더. id 가 비었으면 번들이라 폴더가 없다.
pub fn theme_dir(id: &str) -> Option<std::path::PathBuf> {
    if id.is_empty() {
        return None;
    }
    let d = kasa_characters::character::themes_root()?.join(id);
    d.is_dir().then_some(d)
}

/// 목록에 보이는 이름만 바꾼다 — **폴더는 그대로 둔다.**
///
/// 폴더까지 따라 옮기면 이름 한 번 고치는 데 주소가 바뀐다: 활성 테마 선택이
/// 끊기고, 열어 둔 Finder 창과 사용자가 걸어 둔 심링크가 죽는다. label 은
/// 화면에 보이는 이름이고 폴더명은 파일시스템의 주소라, 이 둘은 갈라 두는 게 맞다.
pub fn rename_theme(id: &str, label: &str) -> std::io::Result<()> {
    let dir = theme_dir(id).ok_or_else(|| std::io::Error::other("그 테마 폴더가 없다"))?;
    let p = dir.join("theme.json");
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&p)?).map_err(std::io::Error::other)?;
    let o = v
        .as_object_mut()
        .ok_or_else(|| std::io::Error::other("theme.json 이 객체가 아니다"))?;
    match label.trim() {
        // 이름을 비우면 폴더명으로 되돌린다 — 빈 이름은 목록에서 고를 수 없는
        // 칸이 되어 그 테마가 사라진 것처럼 보인다.
        "" => {
            o.remove("label");
        }
        s => {
            o.insert("label".into(), serde_json::Value::String(s.to_string()));
        }
    }
    let body = serde_json::to_string_pretty(&v).map_err(std::io::Error::other)?;
    std::fs::write(&p, body)
}

/// 테마를 목록에서 치운다 — 지우지 않고 `themes/_trash/` 로 옮긴다.
///
/// 사용자가 며칠에 걸쳐 그림을 갈아 끼운 폴더를 클릭 한 번에 영영 날리는 건
/// 되돌릴 방법이 없다. `_trash` 안은 `theme.json` 이 한 단계 더 깊어 `list_themes`
/// 에 안 잡히므로, 목록에선 사라지고 파일은 남는다. 옮겨진 자리를 돌려주니
/// 부르는 쪽이 그 경로를 사용자에게 보여 줄 수 있다.
pub fn delete_theme(id: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = theme_dir(id).ok_or_else(|| std::io::Error::other("그 테마 폴더가 없다"))?;
    let trash = kasa_characters::character::themes_root()
        .ok_or_else(|| std::io::Error::other("홈 폴더를 못 찾았다"))?
        .join("_trash");
    std::fs::create_dir_all(&trash)?;
    let dest = (1..1000)
        .map(|n| {
            trash.join(if n == 1 {
                id.to_string()
            } else {
                format!("{id}-{n}")
            })
        })
        .find(|p| !p.exists())
        .ok_or_else(|| std::io::Error::other("빈 이름을 못 찾았다"))?;
    std::fs::rename(&dir, &dest)?;
    Ok(dest)
}

/// macOS Finder 로 압축하면 리소스 포크가 `__MACOSX/` 에 따라붙는다. 테마와 무관한데
/// 최상위 폴더가 둘로 보이게 만들어 껍질 판정을 망가뜨리므로 훑기에서 아예 뺀다.
fn zip_noise(p: &std::path::Path) -> bool {
    p.components()
        .any(|c| matches!(c.as_os_str().to_str(), Some("__MACOSX") | Some(".DS_Store")))
}

/// 테마 zip 하나를 `themes/` 로 푼다 — 성공하면 만들어진 폴더 id 를 돌려준다.
///
/// **받은 zip 을 믿지 않는다.** 항목 이름에 `..` 이나 절대 경로가 섞이면 뿌리 밖에
/// 파일을 쓸 수 있다(zip slip). `enclosed_name` 이 그걸 걸러 주지만, 걸린 항목만
/// 건너뛰지 않고 **통째로 거절**한다 — 반쯤 풀린 테마는 `theme.json` 이 없어 목록에서
/// 조용히 빠지고, 그러면 사용자에게는 원인 없는 「가져오기가 안 된다」로만 보인다.
///
/// 푸는 자리도 임시 폴더다. 다 풀고 `theme.json` 을 확인한 뒤에야 최종 위치로 옮긴다.
/// 같은 뿌리 안이라 그 이동은 rename 한 번이고, 중간에 끊겨도 목록에 반쪽이 안 뜬다.
pub fn import_theme(zip_path: &std::path::Path) -> std::io::Result<String> {
    let root = kasa_characters::character::themes_root()
        .ok_or_else(|| std::io::Error::other("홈 폴더를 못 찾았다"))?;
    import_theme_into(&root, zip_path)
}

// 이사가 테마를 실어 나르던 자리에서 쓰였다 — 세션 파일만 옮기기로 하며(2026-09-14)
// 부르는 곳이 없어졌다. 테마 내보내기 자체는 성립하는 기능이라 남긴다.
#[allow(dead_code)]
/// 테마 팩 하나를 zip 바이트로 싼다 — 이사(migrate)가 도착지에 팩을 실어 나를 때
/// 쓴다(받는 쪽은 import_theme, 같은 검사·같은 형식). 껍질 없이(항목이 `<id>/…`
/// 로 시작하지 않게) 싼다 — import 의 껍질 판정은 어느 형태든 받지만 붙일 이유가
/// 없다.
pub fn export_theme_zip(id: &str) -> std::io::Result<Vec<u8>> {
    if id.is_empty() || id.contains('/') || id.contains("..") {
        return Err(std::io::Error::other("테마 id 가 이상하다"));
    }
    let root = kasa_characters::character::themes_root()
        .ok_or_else(|| std::io::Error::other("홈 폴더를 못 찾았다"))?;
    let dir = root.join(id);
    if !dir.join("theme.json").is_file() {
        return Err(std::io::Error::other(format!(
            "테마 팩 {id} 이 이 기계에 없다"
        )));
    }
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d)? {
                let p = e?.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let rel = p
                    .strip_prefix(&dir)
                    .map_err(|_| std::io::Error::other("경로 계산 실패"))?;
                // zip 항목 구분자는 항상 `/` — Windows 에서 싼 팩도 mac 이 읽는다.
                let name = rel.to_string_lossy().replace('\\', "/");
                zw.start_file(name, opts)
                    .map_err(|e| std::io::Error::other(format!("zip 쓰기 실패: {e}")))?;
                let bytes = std::fs::read(&p)?;
                std::io::Write::write_all(&mut zw, &bytes)?;
            }
        }
        zw.finish()
            .map_err(|e| std::io::Error::other(format!("zip 마감 실패: {e}")))?;
    }
    Ok(buf.into_inner())
}

/// 뿌리를 인자로 받는 본체. 갈라 둔 건 시험 때문이다 — 경로 검사가 이 함수의
/// 핵심인데, 뿌리를 안에서 구하면 시험이 실제 테마 폴더에 풀어 보는 수밖에 없다.
fn import_theme_into(
    root: &std::path::Path,
    zip_path: &std::path::Path,
) -> std::io::Result<String> {
    // 테마 하나는 400장·5MB 안팎이다. 상한을 넉넉히 두되 무한은 아니게 — 압축률이
    // 극단적인 zip 한 장으로 디스크를 채울 수 있다.
    const MAX_FILES: usize = 8_000;
    const MAX_TOTAL: u64 = 512 * 1024 * 1024;

    let f = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f))
        .map_err(|e| std::io::Error::other(format!("zip 을 못 열었어요 — {e}")))?;
    if zip.len() > MAX_FILES {
        return Err(std::io::Error::other("한 테마치고 파일이 너무 많아요"));
    }

    // ── 1) 쓰기 전에 다 훑는다 ──────────────────────────────────────────────
    // 어디에 풀지와 풀어도 되는지를 첫 바이트를 쓰기 전에 정한다.
    let mut items: Vec<(std::path::PathBuf, bool)> = Vec::with_capacity(zip.len());
    let mut total = 0u64;
    for i in 0..zip.len() {
        let e = zip
            .by_index(i)
            .map_err(|e| std::io::Error::other(format!("zip 을 읽다 막혔어요 — {e}")))?;
        let Some(p) = e.enclosed_name() else {
            return Err(std::io::Error::other(format!(
                "경로가 뿌리를 벗어나요 — {}",
                e.name().unwrap_or_else(|_| "읽을 수 없는 파일 이름".into())
            )));
        };
        if zip_noise(&p) {
            continue;
        }
        total += e.size();
        if total > MAX_TOTAL {
            return Err(std::io::Error::other("압축을 풀면 너무 커져요"));
        }
        items.push((p, e.is_dir()));
    }
    if items.is_empty() {
        return Err(std::io::Error::other("빈 zip 이에요"));
    }

    // ── 2) 껍질 한 겹을 벗길지 정한다 ───────────────────────────────────────
    // 「폴더째 압축」(`forest/theme.json`)과 「안에서 압축」(`theme.json`)이 둘 다
    // 흔하다. 전자를 그대로 풀면 `themes/forest/forest/` 가 되어 목록에 안 뜬다.
    let shell = {
        let firsts: std::collections::BTreeSet<_> = items
            .iter()
            .filter_map(|(p, _)| p.components().next().map(|c| c.as_os_str().to_owned()))
            .collect();
        // 최상위가 하나뿐이고 그게 폴더일 때만 껍질로 본다.
        match firsts.len() {
            1 if items.iter().any(|(p, _)| p.components().count() > 1) => firsts.into_iter().next(),
            _ => None,
        }
    };
    let strip = |p: &std::path::Path| -> Option<std::path::PathBuf> {
        match &shell {
            Some(s) => p
                .strip_prefix(s)
                .ok()
                .filter(|r| !r.as_os_str().is_empty())
                .map(|r| r.to_path_buf()),
            None => Some(p.to_path_buf()),
        }
    };
    if !items
        .iter()
        .filter_map(|(p, _)| strip(p))
        .any(|p| p == std::path::Path::new("theme.json"))
    {
        return Err(std::io::Error::other(
            "theme.json 이 없어요 — 테마 zip 이 맞나요?",
        ));
    }

    // id 는 껍질 이름, 껍질이 없으면 zip 파일 이름. 폴더명은 파일시스템 주소라
    // 화면에 보이는 label 과 달리 정화해서 쓴다(`create_theme` 과 같은 규칙).
    let raw = shell
        .as_ref()
        .and_then(|s| s.to_str().map(|s| s.to_string()))
        .or_else(|| {
            zip_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    let id = match sanitize_theme_id(&raw) {
        s if s.is_empty() => "imported".to_string(),
        s => s,
    };

    // ── 3) 임시로 풀고, 다 된 뒤에 옮긴다 ───────────────────────────────────
    // 같은 뿌리에 푸는 건 마지막 rename 이 볼륨을 안 넘게 하려는 것이다. `_` 로
    // 시작하는 이름은 `_trash` 와 같은 이유로 테마 목록에 안 잡힌다.
    // 이름에 시각까지 넣는 건 **같은 프로세스가 둘을 동시에 풀 수 있어서**다.
    // pid 만으로 지으면 둘째 호출이 첫째의 임시 폴더를 지우고 들어앉는다.
    let tmp = root.join(format!(
        "_import-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmp)?;
    let unpack =
        |zip: &mut zip::ZipArchive<std::io::BufReader<std::fs::File>>| -> std::io::Result<()> {
            for i in 0..zip.len() {
                let mut e = zip.by_index(i).map_err(std::io::Error::other)?;
                let Some(p) = e.enclosed_name() else { continue };
                if zip_noise(&p) {
                    continue;
                }
                let Some(rel) = strip(&p) else { continue };
                let dest = tmp.join(&rel);
                if e.is_dir() {
                    std::fs::create_dir_all(&dest)?;
                    continue;
                }
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out = std::fs::File::create(&dest)?;
                std::io::copy(&mut e, &mut out)?;
            }
            Ok(())
        };
    if let Err(e) = unpack(&mut zip) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    if !tmp.join("theme.json").is_file() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(std::io::Error::other(
            "theme.json 이 없어요 — 테마 zip 이 맞나요?",
        ));
    }

    // 같은 id 가 이미 있으면 덮지 않고 `_trash` 로 물린다 — 손수 고쳐 둔 테마를
    // 드롭 한 번으로 잃는 건 되돌릴 수 없다. 옮겨 두면 되살릴 수 있다.
    let dir = root.join(&id);
    if dir.exists() {
        let trash = root.join("_trash");
        std::fs::create_dir_all(&trash)?;
        let dest = (1..1000)
            .map(|n| {
                trash.join(if n == 1 {
                    id.clone()
                } else {
                    format!("{id}-{n}")
                })
            })
            .find(|p| !p.exists())
            .ok_or_else(|| std::io::Error::other("빈 이름을 못 찾았다"))?;
        std::fs::rename(&dir, &dest)?;
    }
    if let Err(e) = std::fs::rename(&tmp, &dir) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    Ok(id)
}

/// 고른 캐릭터 테마 id — 빈 문자열이면 번들. 폴더가 실재하는지는 여기서 안 본다
/// (`character::active_theme_dir` 이 그걸 판정한다). 설정 화면이 「지금 고른 것」을
/// 표시하는 데 쓰므로, 폴더가 사라져도 고른 값 자체는 그대로 보여야 사용자가
/// 무엇이 어긋났는지 안다.
pub fn read_character_theme() -> String {
    kasa_characters::character::active_theme_id()
}

pub fn read_claude_persona() -> bool {
    read_settings()
        .get("claude_persona")
        .and_then(|x| x.as_bool())
        .unwrap_or(true)
}
/// 파일트리에서 파일을 열 때 무엇으로 여는가 — `"builtin"`(내장 편집기 pane,
/// 기본) · `"app"`(VS Code 같은 GUI 편집기) · `"terminal"`(새 pane 에서 CLI
/// 편집기). `"system"` 은 `"app"` 의 옛 이름이라 그대로 받아 준다.
pub fn read_file_open_mode() -> String {
    read_settings()
        .get("file_open_mode")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("builtin")
        .to_string()
}

/// `"app"` 모드가 쓸 앱의 표시 이름(`proc::open_with_apps()` 의 첫 필드).
/// 빈 문자열이면 OS 연결 프로그램으로 연다.
pub fn read_file_open_app() -> String {
    read_settings()
        .get("file_open_app")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// `"terminal"` 모드가 pane 에서 실행할 명령줄. `{}` 가 있으면 파일 경로로
/// 치환하고, 없으면 뒤에 붙인다. 빈 문자열이면 `resolve_terminal_editor()` 가
/// 고른다.
pub fn read_file_open_cmd() -> String {
    read_settings()
        .get("file_open_cmd")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// PATH 에 있는 CLI 편집기를 하나 고른다 — `$VISUAL`/`$EDITOR` 가 먼저고(사용자가
/// 이미 밝힌 취향이다), 없으면 helix→neovim→vim→nano 순. 아무것도 없으면 `None`
/// 이라 호출자가 내장 편집기로 되돌아간다.
pub fn resolve_terminal_editor() -> Option<String> {
    let on_path = |cmd: &str| {
        // `$EDITOR="code -w"` 처럼 인자가 붙어 올 수 있어 첫 토큰만 찾는다.
        let Some(bin) = cmd.split_whitespace().next() else {
            return false;
        };
        if bin.contains('/') {
            return std::path::Path::new(bin).is_file();
        }
        let Some(path) = std::env::var_os("PATH") else {
            return false;
        };
        std::env::split_paths(&path).any(|d| d.join(bin).is_file())
    };
    for key in ["VISUAL", "EDITOR"] {
        if let Ok(v) = std::env::var(key) {
            if !v.trim().is_empty() && on_path(&v) {
                return Some(v);
            }
        }
    }
    ["hx", "helix", "nvim", "vim", "nano"]
        .into_iter()
        .find(|c| on_path(c))
        .map(String::from)
}


/// One switchable Claude login. `id` names a directory under
/// `~/.config/kasaterm/claude-accounts/`; that path — not the label — is what
/// Claude Code hashes into its credential-store key, so **renaming is free but
/// re-`id`-ing would orphan the login**.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClaudeAccount {
    pub id: String,
    #[serde(default)]
    pub label: String,
}

/// Registered Claude logins, in the order people chose to use them. Empty ids are not accounts.
pub fn read_claude_accounts() -> Vec<ClaudeAccount> {
    let accounts = read_settings()
        .get("claude_accounts")
        .and_then(|v| serde_json::from_value::<Vec<ClaudeAccount>>(v.clone()).ok())
        .unwrap_or_default()
        .into_iter().filter(|a| !a.id.is_empty()).collect();
    ordered_claude_accounts(accounts)
}

/// The Claude account order every device of the KASA account shares (`claude_account_order`).
pub fn read_claude_account_order() -> Vec<kasa_device::account_sync::order::Entry> {
    use kasa_device::account_sync::order;
    order::read(read_settings().get(order::KEY))
}

/// A slot's place in the shared order is its proven provider identity: slot ids differ per device.
pub fn claude_account_uuids(id: &str) -> Option<kasa_device::account_sync::order::Entry> {
    crate::settings::account_sync_identity(id).map(|identity| {
        let (account, organization) = identity.uuids();
        (account.to_string(), organization.to_string())
    })
}

pub fn ordered_claude_accounts(accounts: Vec<ClaudeAccount>) -> Vec<ClaudeAccount> {
    in_account_order(accounts, &read_claude_account_order(), |a| claude_account_uuids(&a.id))
}

/// `items` in `order`. One whose identity is not proven yet, or that the order does not name,
/// keeps its place among the rest after the named ones.
pub fn in_account_order<T>(
    mut items: Vec<T>,
    order: &[kasa_device::account_sync::order::Entry],
    identity_of: impl Fn(&T) -> Option<kasa_device::account_sync::order::Entry>,
) -> Vec<T> {
    items.sort_by_cached_key(|item| {
        identity_of(item).and_then(|id| order.iter().position(|named| *named == id)).unwrap_or(usize::MAX)
    });
    items
}

/// An unresolved selection stays empty so it cannot impersonate a registered login.
pub fn read_claude_account() -> String {
    let id = read_settings()
        .get("claude_account")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let accounts = read_claude_accounts();
    if !id.is_empty() && accounts.iter().any(|a| a.id == id) {
        id
    } else {
        crate::claude_auth::workbench_account()
            .filter(|owner| accounts.iter().any(|a| a.id == *owner))
            .unwrap_or_default()
    }
}

/// Credential-store directory for an account id. `""` → None, meaning "add no
/// env at all" — the default login is the *absence* of the override, not a path.
///
/// Hangs off the settings file's directory rather than a hardcoded `~/.config`,
/// so a headless run pointed at a scratch `KASATERM_SETTINGS_FILE` also gets
/// scratch account dirs — a test can never hash its way onto a real login.
pub fn claude_account_dir(id: &str) -> Option<std::path::PathBuf> {
    if id.is_empty() {
        return None;
    }
    let base = settings_file_path()?.parent()?.to_path_buf();
    Some(base.join("claude-accounts").join(id))
}

/// One switchable Codex (ChatGPT) login. 필드는 `ClaudeAccount` 와 같지만 **타입을
/// 일부러 가른다** — 두 목록을 섞어 넣는 실수가 컴파일에서 잡힌다.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CodexAccount {
    pub id: String,
    #[serde(default)]
    pub label: String,
}

/// 등록된 codex 슬롯들. claude 와 같은 규칙 — 기본 로그인(`~/.codex/auth.json`)은
/// 이 목록에 없고 암묵적 첫 행이다.
pub fn read_codex_accounts() -> Vec<CodexAccount> {
    read_settings()
        .get("codex_accounts")
        .and_then(|v| serde_json::from_value::<Vec<CodexAccount>>(v.clone()).ok())
        .unwrap_or_default()
}

/// 활성 codex 슬롯 id, `""` = 기본 로그인. 목록에서 사라진 id 는 `""` 로 읽는다 —
/// 지워진 슬롯을 가리키면 codex 가 아무도 로그인 못 하는 자리를 본다.
pub fn read_codex_account() -> String {
    let id = read_settings()
        .get("codex_account")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if id.is_empty() || read_codex_accounts().iter().any(|a| a.id == id) {
        id
    } else {
        String::new()
    }
}

/// 슬롯의 `auth.json` 이 사는 자리. claude 와 달리 **인증 파일 하나만** 여기 둔다 —
/// codex shim 은 이미 pane 별 `CODEX_HOME` 을 세우고 `~/.codex` 를 심볼릭으로 미러하니
/// 계정마다 갈라야 하는 것은 auth.json 뿐이다. 홈을 통째로 가르면 세션·플러그인·스킬·
/// 캐시까지 계정 수만큼 쪼개져, pane 안 codex 가 pane 밖 codex 와 다른 것을 보게 된다.
pub fn codex_account_dir(id: &str) -> Option<std::path::PathBuf> {
    if id.is_empty() {
        return None;
    }
    let base = settings_file_path()?.parent()?.to_path_buf();
    Some(base.join("codex-accounts").join(id))
}

/// 슬롯별 OAuth 브라우저 프로필 자리. 계정 저장소와 같은 이유로 설정 파일 옆에
/// 매단다 — 스크래치 설정으로 도는 헤드리스 실행이 진짜 프로필을 안 밟는다.
/// 프로필이 슬롯마다 갈려야 두 번째 로그인이 첫 번째 세션을 물려받지 않는다.
pub fn oauth_profile_dir(id: &str) -> Option<std::path::PathBuf> {
    if id.is_empty() {
        return None;
    }
    let base = settings_file_path()?.parent()?.to_path_buf();
    Some(base.join("oauth-profiles").join(id))
}

/// 한도가 차면 다음 계정으로 알아서 넘어갈지(설정 "claude_account_autoswitch").
/// **기본 off** — 켜지 않은 사람의 인증을 마음대로 바꾸는 건 사고다.
pub fn read_account_autoswitch() -> bool {
    read_settings()
        .get("claude_account_autoswitch")
        .and_then(|x| x.as_bool())
        .unwrap_or(false)
}

pub(crate) const ACCOUNT_AUTOSWITCH_RANGE: std::ops::RangeInclusive<u32> = 80..=100;
pub(crate) const WHEEL_SLIDER_RANGE: std::ops::RangeInclusive<u32> = 30..=150;

pub(crate) fn account_has_capacity(percent: f32, threshold: f32) -> bool {
    percent.is_finite() && percent >= 0.0 && percent < threshold && (1.0..=100.0).contains(&threshold)
}

/// 전환을 부르는 사용률(%) — 기본 90. 100 이면 벽에 부딪힌 뒤에나 넘어가니
/// 여유를 두고 미리 넘어가는 게 이 기능의 요점이다.
pub fn read_account_autoswitch_pct() -> f32 {
    read_settings()
        .get("claude_account_autoswitch_pct")
        .and_then(|x| x.as_f64())
        .map(|x| x as f32)
        .filter(|x| (1.0..=100.0).contains(x))
        .unwrap_or(90.0)
}

/// PixelDelta 스크롤 감도 배율 — 기본 0.3(트랙패드 기준). 트랙패드와 고해상도
/// 마우스휠이 winit 에서 같은 델타로 와 구분이 안 되므로, 마우스를 쓰는 사람이
/// 여기서 올린다. 상한은 안전장치다(오타 하나로 한 번에 화면 열 장이 넘어가면
/// 되돌릴 방법을 찾기 어렵다).
pub fn read_wheel_pixel_gain() -> f32 {
    read_settings()
        .get("wheel_pixel_gain")
        .and_then(|x| x.as_f64())
        .map(|x| x as f32)
        .filter(|x| (0.05..=5.0).contains(x))
        .unwrap_or(0.3)
}

/// 창 하단 상태줄 높이의 상·하한(logical px). **설정 화면의 스테퍼도 이걸 쓴다** —
/// 값을 여기 한 군데 두는 이유는, 거르는 쪽(아래 함수)과 올리는 쪽(스테퍼·HTTP
/// 검증)이 각자 숫자를 들고 있으면 한쪽만 고쳐졌을 때 **저장은 되는데 다음 실행에
/// 사라지는** 값이 생기기 때문이다.
pub const STATUS_H_MIN: f32 = 18.0;
pub const STATUS_H_MAX: f32 = 40.0;

/// 창 맨 아래 상태줄 높이(logical px). 상·하한은 안전장치 — 그 밖으로 나가면 안에
/// 얹힌 게이지·칩(18px)이 띠에 눌리거나 띠만 덩그러니 남는다.
pub fn read_status_h() -> f32 {
    read_settings()
        .get("status_bar_h")
        .and_then(|x| x.as_f64())
        .map(|x| x as f32)
        .filter(|x| (STATUS_H_MIN..=STATUS_H_MAX).contains(x))
        .unwrap_or(crate::STATUS_HEIGHT_DEFAULT)
}



/// 한도가 차서 떠나온 계정의 "이때 전까진 돌아가지 마라" 표. id → epoch 초
/// (기본 로그인은 `""` 키). 계정 dir 과 같은 이유로 설정 파일 옆에 둔다 —
/// 스크래치 설정으로 도는 헤드리스 실행이 진짜 쿨다운을 밟지 않게.
fn account_cooldown_path() -> Option<std::path::PathBuf> {
    Some(
        settings_file_path()?
            .parent()?
            .join("account-cooldown.json"),
    )
}

pub fn read_account_cooldowns() -> std::collections::HashMap<String, u64> {
    let Some(p) = account_cooldown_path() else {
        return Default::default();
    };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// 만료 시각을 기록한다. 이미 더 뒤를 가리키고 있으면 그대로 둔다 — 짧은 창
/// (5시간)이 긴 창(주간)의 금지를 덮어 계정을 너무 일찍 되돌리면 안 된다.
/// 슬롯을 지울 때 그 쿨다운 기록도 함께 지운다. 안 지우면 목록에 없는 유령 키가
/// 남고, 같은 번호를 다시 쓰는 슬롯이 **옛 계정의 잠금을 물려받아** 멀쩡한데도
/// 전환 후보에서 빠진다.
pub fn forget_account_cooldown(id: &str) {
    let Some(p) = account_cooldown_path() else {
        return;
    };
    let mut map = read_account_cooldowns();
    if map.remove(id).is_none() {
        return;
    }
    if let Ok(txt) = serde_json::to_string(&map) {
        let _ = std::fs::write(p, txt);
    }
}

pub fn write_account_cooldown(id: &str, until: u64) {
    let Some(p) = account_cooldown_path() else {
        return;
    };
    let mut map = read_account_cooldowns();
    if map.get(id).is_some_and(|&t| t >= until) {
        return;
    }
    map.insert(id.to_string(), until);
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(txt) = serde_json::to_string(&map) {
        let _ = std::fs::write(p, txt);
    }
}

/// 쿨다운 표를 통째로 비운다 — 자동 전환을 켜는 순간에 부른다. 며칠 묵은
/// 소진 기록이 남아 있으면 켜자마자 "갈 곳이 없다"로 조용히 잠들어 버린다.
pub fn clear_account_cooldowns() {
    if let Some(p) = account_cooldown_path() {
        let _ = std::fs::remove_file(p);
    }
}

/// 지금 압박을 주는 한도 — `limits[]` 중 percent 가 가장 높은 것.
///
/// **화면도 이걸 봐야 한다**(사용자 2026-08-05: "info에는 다 0퍼로뜨는데"). 전에는
/// pill·info 가 `five_hour.utilization` 만 봤는데, 실측 세 계정 모두 그 값이 `0.0`
/// 이고 실제 압박은 전부 `weekly_all`(95%/25%)이었다 — 화면은 한도가 코앞인데도
/// 0% 를 보여줬고, 자동 전환만 이 함수로 옳게 판정하고 있었다. 사용자에게 "이 세션이
/// 얼마나 남았나"와 "언제 막히나"를 갈라 보여줄 이유가 없다: 먼저 닫히는 창이 답이다.
#[derive(Debug, Clone, PartialEq)]
pub struct UsagePressure {
    pub pct: f32,
    /// 그 창이 풀리는 시각(epoch 초). 없으면 쿨다운 없이 즉시 후보로 돌아온다.
    pub resets_at: Option<u64>,
    /// 어느 창인가 — 표시용 짧은 라벨. 숫자만 보여주면 5시간 창인지 주간인지 몰라
    /// "0% 인데 왜 막히나"가 된다(그게 정확히 이번 신고였다).
    pub label: String,
}

/// `limits[].group`(`session`/`weekly`) → 화면 라벨. `kind` 가 아니라 `group` 을
/// 보는 것은 `weekly_all`·`weekly_scoped` 가 같은 주간 창의 두 갈래라서다.
///
/// 다만 두 갈래를 **같은 이름으로 두면 안 된다** — 하단바에 「7d 65% · 7d 74%」 가
/// 나란히 떠서 어느 쪽이 전체인지 알 수 없었다(2026-08-15 라이브 확인). scoped 쪽은
/// 특정 모델만 세는 창이고 그 대상은 계정마다 다르므로(실측: 한 계정은 Fable),
/// 이름을 짐작하지 말고 응답의 `scope.model.display_name` 을 그대로 붙인다.
fn usage_window_label(e: &serde_json::Value) -> String {
    match e.get("group").and_then(|g| g.as_str()) {
        Some("session") => "5h".to_string(),
        Some("weekly") => {
            let scoped = e.get("kind").and_then(|kind| kind.as_str()) == Some("weekly_scoped");
            match e
                .pointer("/scope/model/display_name")
                .and_then(|m| m.as_str())
                .filter(|m| !m.is_empty())
            {
                Some(model) => format!("7d {model}"),
                None if scoped => "7d 모델별".to_string(),
                None => "7d".to_string(),
            }
        }
        _ => "한도".to_string(),
    }
}

/// 한도 창을 **전부** 돌려준다 — 5시간이 앞, 그 뒤에 나머지(주간 등).
///
/// `usage_pressure` 와 나란히 두는 이유: 그쪽은 「가장 급한 창 하나」를 골라야 하고
/// (자동 계정 전환이 그 판정을 쓴다), 화면은 두 창을 **나란히** 보여야 한다. 하나로
/// 합치려다 `usage_pressure` 의 「최고 창을 고른다」를 흔들면, 5시간이 0%인데 주간이
/// 95%인 상황에서 하단바가 0% 를 띄운다 — 2026-08-05 에 실제로 그랬고 사용자가
/// 「3계정 다 소진이야? info엔 다 0퍼로뜨는데」로 발견했다.
pub fn usage_windows(v: &serde_json::Value) -> Vec<UsagePressure> {
    let mut out: Vec<UsagePressure> = v
        .get("limits")
        .and_then(|l| l.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    Some(UsagePressure {
                        pct: e.get("percent").and_then(|p| p.as_f64())? as f32,
                        resets_at: e
                            .get("resets_at")
                            .and_then(|s| s.as_str())
                            .and_then(rfc3339_epoch),
                        label: usage_window_label(e),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    // 5시간이 먼저다(2026-08-15 지시). 지금 쓸 수 있느냐를 정하는 건 그쪽이고,
    // 주간은 이번 주를 어떻게 배분할까에 답한다 — 급한 순서가 아니라 **읽는 순서**다.
    // 접두로 가르는 것은 scoped 주간 창의 라벨이 「7d Fable」 처럼 뒤에 모델명을
    // 달기 때문이다 — 같은 접두끼리는 정렬이 안정이라 응답 순서(전체가 먼저)를 지킨다.
    out.sort_by_key(|p| {
        if p.label.starts_with("5h") {
            0
        } else if p.label.starts_with("7d") {
            1
        } else {
            2
        }
    });
    if out.is_empty() {
        if let Some(p) = usage_pressure(v) {
            out.push(p);
        }
    }
    out
}

/// Unknown model or surface constraints must not spend another model's account allowance.
pub fn usage_windows_for_models(v: &serde_json::Value, models: &[String]) -> Vec<UsagePressure> {
    let limits = v.get("limits").and_then(|value| value.as_array());
    let selected: Vec<serde_json::Value> = limits.into_iter().flatten()
        .filter(|window| usage_window_applies_to_models(window, models))
        .cloned().collect();
    let filtered = serde_json::json!({ "limits": selected, "five_hour": v.get("five_hour") });
    usage_windows(&filtered)
}

pub fn usage_pressure_for_models(v: &serde_json::Value, models: &[String]) -> Option<UsagePressure> {
    usage_windows_for_models(v, models).into_iter().max_by(|a, b| a.pct.total_cmp(&b.pct))
}

fn usage_window_applies_to_models(window: &serde_json::Value, models: &[String]) -> bool {
    let kind = window.get("kind").and_then(|value| value.as_str());
    let scope = window.get("scope").filter(|scope| !scope.is_null());
    let Some(scope) = scope else {
        return matches!(kind, Some("session" | "weekly_all"));
    };
    let Some(scope) = scope.as_object() else { return false };
    if scope.iter().any(|(key, value)| key != "model" && !value.is_null()) {
        return false;
    }
    let model = scope.get("model").filter(|model| !model.is_null());
    let Some(model) = model else {
        return matches!(kind, Some("session" | "weekly_all"));
    };
    if kind != Some("weekly_scoped") {
        return false;
    }
    if let Some(id) = model.get("id").and_then(|value| value.as_str()).filter(|id| !id.trim().is_empty()) {
        return models.iter().any(|active| normalized_model_id(active) == normalized_model_id(id));
    }
    let Some(display) = model.get("display_name").and_then(|value| value.as_str()) else { return false };
    let Some(expected) = model_display_parts(display) else { return false };
    models.iter().any(|active| model_display_parts(active).is_some_and(|actual| {
        actual == expected || (expected.len() == 1 && actual.first() == expected.first())
    }))
}

fn normalized_model_id(model: &str) -> String {
    let lower = model.trim().to_ascii_lowercase();
    lower.strip_suffix("[1m]").unwrap_or(&lower).trim().to_string()
}

fn model_display_parts(model: &str) -> Option<Vec<String>> {
    let normalized = normalized_model_id(model);
    let normalized = normalized.strip_suffix(" 1m").unwrap_or(&normalized);
    let model = normalized.strip_prefix("claude-").unwrap_or(normalized);
    let parts: Vec<String> = model.split(|ch: char| ch == '-' || ch == '.' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .filter(|part| !(part.len() == 8 && part.bytes().all(|byte| byte.is_ascii_digit())))
        .map(str::to_string).collect();
    if parts.is_empty() || !parts[0].bytes().all(|byte| byte.is_ascii_alphabetic())
        || parts[1..].iter().any(|part| !part.bytes().all(|byte| byte.is_ascii_digit())) {
        return None;
    }
    Some(parts)
}

pub fn usage_pressure(v: &serde_json::Value) -> Option<UsagePressure> {
    let top = v.get("limits").and_then(|l| l.as_array()).and_then(|arr| {
        arr.iter()
            .filter_map(|e| {
                let pct = e.get("percent").and_then(|p| p.as_f64())? as f32;
                Some((
                    pct,
                    e.get("resets_at")
                        .and_then(|s| s.as_str())
                        .and_then(rfc3339_epoch),
                    usage_window_label(e),
                ))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
    });
    if let Some((pct, resets_at, label)) = top {
        return Some(UsagePressure {
            pct,
            resets_at,
            label,
        });
    }
    // limits[] 가 없는 옛/축약 응답 폴백 — pill 과 같은 소스.
    let five = v.get("five_hour")?;
    Some(UsagePressure {
        pct: five.get("utilization")?.as_f64()? as f32,
        resets_at: five
            .get("resets_at")
            .and_then(|s| s.as_str())
            .and_then(rfc3339_epoch),
        label: "5h".to_string(),
    })
}

/// `2026-07-30T11:49:59.589840+00:00` → epoch 초. chrono 를 끌어오기엔 쓰임이
/// 이거 하나뿐이라 직접 판다. 오프셋(`Z`/`±HH:MM`)까지 반영한다.
pub(crate) fn rfc3339_epoch(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, mi, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let mut secs = days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec;
    // 소수점 이하는 버리고 오프셋만 찾는다.
    let tail = &s[19..];
    if let Some(i) = tail.find(['+', '-']) {
        let off = &tail[i..];
        let sign = if off.starts_with('-') { 1 } else { -1 };
        let oh = off.get(1..3)?.parse::<i64>().ok()?;
        let om = off
            .get(4..6)
            .and_then(|x| x.parse::<i64>().ok())
            .unwrap_or(0);
        secs += sign * (oh * 3600 + om * 60);
    }
    u64::try_from(secs).ok()
}

/// 그레고리력 날짜 → 1970-01-01 기준 일수 (Howard Hinnant, `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// 옮겨 갈 계정은 기준보다 이만큼(%p) 여유가 있어야 한다. 기준 100% 에서 98% 계정으로 옮겼다가 몇 분 만에
/// 한도에 걸렸다(2026-11-16).
pub const SWITCH_ROOM: f32 = 5.0;

/// 현재 계정이 기준에 닿으면 최신 사용량을 아는 로그인 계정 중 차례상 가장 위의
/// 여유 있는 슬롯을 고른다. 계정 차례는 한도가 찬 뒤 다음 슬롯을 정하는 데 쓴다.
pub fn pick_account_by_order(
    current: &str,
    current_pct: f32,
    slots: &[(String, f32)],
    threshold: f32,
    cooldowns: &std::collections::HashMap<String, u64>,
    now: u64,
) -> Option<String> {
    if !current_pct.is_finite() || current_pct < threshold {
        return None;
    }
    slots.iter()
        .find(|(id, pct)| {
            !id.is_empty() && id != current && cooldowns.get(id).is_none_or(|&t| t <= now)
                && account_has_capacity(*pct, threshold) && *pct <= threshold - SWITCH_ROOM
        })
        .map(|(id, _)| id.clone())
}

/// shim 주입 전역 스위치(설정 파일의 "shim_inject"). false 면 install_pane_shims 가 shim dir 를
/// 아예 안 만들어 PATH/ZDOTDIR 무접촉 → 순정 claude(캐릭터·프록시·훅·board 전무 진짜 독립).
/// 설정창에서는 걷었고 검증 리그가 격리하려고 파일에 적는다. 기본 true. install 은 부팅 1회라
/// 바꾸면 재시작 후 적용.
pub fn read_shim_inject() -> bool {
    read_settings()
        .get("shim_inject")
        .and_then(|x| x.as_bool())
        .unwrap_or(true)
}

/// Persist the last logical window size so the next launch restores it instead
/// of the hardcoded default. Logical (DPI-independent) so moving between a
/// Retina and an external display restores the same on-screen size.
/// Persist the window frame: logical size + (optionally) the outer position in
/// physical px. `pos: None` keeps whatever position the file already has — the
/// size-only callers must not erase a previously saved position.
pub fn write_window_frame(w: f64, h: f64, pos: Option<(f64, f64)>) {
    let Some(path) = window_size_path() else {
        return;
    };
    write_window_frame_at(&path, w, h, pos);
}

/// 파일의 다른 키(`ui` 등)는 그대로 두고 크기·위치만 바꾼다 — 통째로 다시 쓰면 마지막에
/// 쓰던 화면 배치가 창을 옮길 때마다 지워진다.
fn write_window_frame_at(path: &std::path::Path, w: f64, h: f64, pos: Option<(f64, f64)>) {
    let mut doc = read_window_doc_at(path);
    doc["w"] = serde_json::json!(w);
    doc["h"] = serde_json::json!(h);
    if let Some((x, y)) = pos {
        doc["x"] = serde_json::json!(x);
        doc["y"] = serde_json::json!(y);
    }
    write_window_doc_at(path, &doc);
}

/// 마지막에 창이 전체 화면이었나 — 새 판으로 다시 켜도 전체 화면으로 돌아온다.
pub(crate) fn write_window_fullscreen(on: bool) {
    let Some(path) = window_size_path() else { return };
    let mut doc = read_window_doc_at(&path);
    if doc["fullscreen"].as_bool() == Some(on) {
        return;
    }
    doc["fullscreen"] = serde_json::json!(on);
    write_window_doc_at(&path, &doc);
}

pub(crate) fn read_window_fullscreen() -> bool {
    window_size_path().is_some_and(|path| read_window_doc_at(&path)["fullscreen"].as_bool() == Some(true))
}

pub(crate) fn read_settings_window_frame() -> (Option<(f64, f64)>, Option<(i32, i32)>) {
    let Some(path) = settings_frame_path() else { return (None, None) };
    let doc = read_window_doc_at(&path);
    let frame = &doc["settings_window"];
    let size = frame["w"].as_f64().zip(frame["h"].as_f64());
    let coord = |key: &str| i32::try_from(frame[key].as_i64()?).ok();
    (size, coord("x").zip(coord("y")))
}

pub(crate) fn write_settings_window_frame(size: (f64, f64), pos: Option<(i32, i32)>) {
    let Some(path) = settings_frame_path() else { return };
    let mut doc = read_window_doc_at(&path);
    let frame = &mut doc["settings_window"];
    if !frame.is_object() {
        *frame = serde_json::json!({});
    }
    frame["w"] = serde_json::json!(size.0);
    frame["h"] = serde_json::json!(size.1);
    if let Some((x, y)) = pos {
        frame["x"] = serde_json::json!(x);
        frame["y"] = serde_json::json!(y);
    }
    write_window_doc_at(&path, &doc);
}

fn settings_frame_path() -> Option<std::path::PathBuf> {
    if crate::verification_run() {
        return std::env::var_os("KASATERM_WINDOW_FILE").filter(|path| !path.is_empty()).map(Into::into);
    }
    window_size_path()
}

fn read_window_doc_at(path: &std::path::Path) -> serde_json::Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}))
}

fn write_window_doc_at(path: &std::path::Path, doc: &serde_json::Value) {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::File::create(path) {
        let _ = f.write_all(doc.to_string().as_bytes());
    }
}

/// 마지막에 쓰던 화면 배치 — 사이드바·파일트리·git 칸의 보임과 너비. 껐다 켜면 그대로
/// 돌아온다(2026-09-17 지시 「재시작하면 마지막에 썼던 UI 유지되게」). 값이 없는 칸은
/// 종전 기본(설정의 file_tree_default 등)을 따른다.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct WindowUi {
    pub(crate) sidebar_visible: Option<bool>,
    pub(crate) sidebar_w: Option<f32>,
    pub(crate) file_tree_visible: Option<bool>,
    pub(crate) file_tree_w: Option<f32>,
    pub(crate) git_col_visible: Option<bool>,
    pub(crate) git_col_w: Option<f32>,
}

/// 칸 너비로 말이 되는 범위. 사람이 파일을 손으로 고쳤거나 옛 판이 이상한 값을 남겼을 때
/// 칸이 화면을 다 먹거나 0 으로 접히지 않게.
fn sane_width(v: f32) -> Option<f32> {
    (v.is_finite() && (100.0..=1600.0).contains(&v)).then_some(v)
}

pub(crate) fn read_window_ui() -> WindowUi {
    window_size_path().map(|p| read_window_ui_at(&p)).unwrap_or_default()
}

fn read_window_ui_at(path: &std::path::Path) -> WindowUi {
    let doc = read_window_doc_at(path);
    let ui = &doc["ui"];
    let flag = |k: &str| ui.get(k).and_then(|v| v.as_bool());
    let width = |k: &str| ui.get(k).and_then(|v| v.as_f64()).and_then(|v| sane_width(v as f32));
    WindowUi {
        sidebar_visible: flag("sidebar_visible"),
        sidebar_w: width("sidebar_w"),
        file_tree_visible: flag("file_tree_visible"),
        file_tree_w: width("file_tree_w"),
        git_col_visible: flag("git_col_visible"),
        git_col_w: width("git_col_w"),
    }
}

pub(crate) fn write_window_ui(ui: &WindowUi) {
    let Some(path) = window_size_path() else {
        return;
    };
    write_window_ui_at(&path, ui);
}

fn write_window_ui_at(path: &std::path::Path, ui: &WindowUi) {
    let mut doc = read_window_doc_at(path);
    let mut block = serde_json::Map::new();
    let mut put = |k: &str, v: Option<serde_json::Value>| {
        if let Some(v) = v {
            block.insert(k.to_string(), v);
        }
    };
    put("sidebar_visible", ui.sidebar_visible.map(serde_json::Value::from));
    put("sidebar_w", ui.sidebar_w.map(|v| serde_json::json!(v)));
    put("file_tree_visible", ui.file_tree_visible.map(serde_json::Value::from));
    put("file_tree_w", ui.file_tree_w.map(|v| serde_json::json!(v)));
    put("git_col_visible", ui.git_col_visible.map(serde_json::Value::from));
    put("git_col_w", ui.git_col_w.map(|v| serde_json::json!(v)));
    doc["ui"] = serde_json::Value::Object(block);
    write_window_doc_at(path, &doc);
}

#[cfg(test)]
mod window_ui_tests {
    use super::*;

    /// 시험이 나란히 돌아 같은 나노초에 이름을 지으면 서로의 파일을 밟는다(실측 한 번 튐) —
    /// 번호를 하나씩 올려 갈라 둔다.
    fn scratch() -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("kasaterm-window-ui-{}-{n}-{nonce}.json", std::process::id()))
    }

    /// 창 크기를 다시 써도 화면 배치는 남고, 배치를 다시 써도 창 크기는 남는다.
    #[test]
    fn frame_and_ui_survive_each_other() {
        let p = scratch();
        write_window_frame_at(&p, 1100.0, 860.0, Some((10.0, 20.0)));
        let ui = WindowUi { sidebar_visible: Some(true), sidebar_w: Some(240.0), file_tree_visible: Some(true), file_tree_w: Some(300.0), git_col_visible: Some(false), git_col_w: Some(420.0) };
        write_window_ui_at(&p, &ui);
        assert_eq!(read_window_ui_at(&p), ui);
        write_window_frame_at(&p, 900.0, 700.0, None);
        let doc = read_window_doc_at(&p);
        assert_eq!((doc["w"].as_f64(), doc["x"].as_f64()), (Some(900.0), Some(10.0)), "위치는 남는다");
        assert_eq!(read_window_ui_at(&p), ui, "배치도 남는다");
        let _ = std::fs::remove_file(&p);
    }

    /// 파일이 없거나 깨졌거나 너비가 말이 안 되면 「모른다」로 — 기본값으로 뜬다.
    #[test]
    fn missing_broken_or_absurd_values_read_as_unknown() {
        let p = scratch();
        assert_eq!(read_window_ui_at(&p), WindowUi::default());
        std::fs::write(&p, "{").unwrap();
        assert_eq!(read_window_ui_at(&p), WindowUi::default());
        std::fs::write(&p, r#"{"w":1100,"h":860,"ui":{"sidebar_visible":"yes","sidebar_w":5,"git_col_w":99999,"file_tree_w":260}}"#).unwrap();
        let ui = read_window_ui_at(&p);
        assert_eq!(ui.sidebar_visible, None);
        assert_eq!(ui.sidebar_w, None);
        assert_eq!(ui.git_col_w, None);
        assert_eq!(ui.file_tree_w, Some(260.0));
        let _ = std::fs::remove_file(&p);
    }
}

/// Read the persisted outer window position (physical px), if one was saved.
/// No range validation here — the caller checks the point against the live
/// monitor set (a saved monitor may be unplugged by now).
pub fn read_window_pos() -> Option<(f64, f64)> {
    let path = window_size_path()?;
    let txt = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&txt).ok()?;
    Some((v.get("x")?.as_f64()?, v.get("y")?.as_f64()?))
}

/// Read the persisted logical window size. Rejects degenerate sizes (a window
/// minimized/zero at exit) so a bad value can't trap the next launch tiny.
pub fn read_window_size() -> Option<(f64, f64)> {
    let path = window_size_path()?;
    let txt = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&txt).ok()?;
    let w = v.get("w")?.as_f64()?;
    let h = v.get("h")?.as_f64()?;
    if w >= 400.0 && h >= 300.0 {
        Some((w, h))
    } else {
        None
    }
}

/// claude 의 saved default effort(~/.claude/settings.json `effortLevel`). resume 직후 GUI effort
/// 카드 폴백값(사용자). 파일/키 없으면 빈 문자열. ultracode 는 session-only 라 여기 안 저장된다.
fn claude_saved_effort() -> String {
    let Some(home) = kasa_socket::home_dir() else {
        return String::new();
    };
    let path = home.join(".claude/settings.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return String::new();
    };
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| {
            v.get("effortLevel")
                .and_then(|e| e.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// 살아있는 claude 프로세스 argv 에서 session_id → 포크 부모 session_id 맵. detach 는 세션을
/// 포크(`--fork-session --resume <부모>.jsonl --session-id <포크>`)해 새 id 를 발급하므로
/// session_characters.json 의 원본 바인딩 키가 어긋나 재진입 시 랜덤 둔갑한다(사용자: bg 재진입
/// 학생 바뀜, foreground 는 원래 유지). 데몬 프로세스 env(KASATERM_CHARACTER)는 세션별이
/// 아니라 데몬 띄운 셸값을 전 세션이 공유해 못 쓴다(사용자: 한 뷰 다 같은 학생). 대신 argv 의
/// `--resume <부모>` 사슬을 따라 원본 세션의 바인딩까지 되짚는다. `ps`(env 불필요) 1회/프로세스,
/// 2s 캐시. parent = --resume 값의 파일명 stem(=uuid) 또는 값 그대로.
/// pane 셸 아래에서 도는 claude 프로세스 pid. shim 이 심는 KASATERM_* env 와 팀원
/// 트리플은 이 프로세스에만 있다(셸엔 없다). 셸 → claude 가 보통 직계지만 래퍼가
/// 끼는 경우가 있어 몇 대 아래까지 훑는다.
fn claude_under(table: &[(u32, u32, String)], shell: u32) -> Option<u32> {
    let mut frontier = vec![shell];
    for _ in 0..3 {
        let mut next = Vec::new();
        for (pid, ppid, cmd) in table {
            if !frontier.contains(ppid) {
                continue;
            }
            // 셸이 낳은 것 중 claude 실행파일만 — `claude` 를 인자로 든 셸 명령이
            // 아니라 실행 경로가 claude 로 끝나는 프로세스.
            if cmd
                .split_whitespace()
                .next()
                .is_some_and(|exe| exe.ends_with("claude"))
            {
                return Some(*pid);
            }
            next.push(*pid);
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    None
}

fn daemon_session_parents() -> HashMap<String, String> {
    static CACHE: std::sync::LazyLock<
        std::sync::Mutex<Option<(std::time::Instant, HashMap<String, String>)>>,
    > = std::sync::LazyLock::new(|| std::sync::Mutex::new(None));
    if let Some((t, m)) = CACHE.lock().unwrap().as_ref() {
        if t.elapsed() < std::time::Duration::from_secs(2) {
            return m.clone();
        }
    }
    let mut map = HashMap::new();
    for (pid, _ppid, name) in kasa_pty::process_table() {
        if !name.contains("claude") {
            continue;
        }
        let Some(cmd) = kasa_pty::process_cmdline(pid) else {
            continue;
        };
        let toks: Vec<&str> = cmd.split_whitespace().collect();
        let val_after = |flag: &str| {
            toks.iter()
                .position(|t| *t == flag)
                .and_then(|i| toks.get(i + 1))
                .copied()
        };
        if let (Some(sid), Some(resume)) = (val_after("--session-id"), val_after("--resume")) {
            let parent = std::path::Path::new(resume)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(resume);
            if !sid.is_empty() && !parent.is_empty() && sid != parent {
                map.entry(sid.to_string())
                    .or_insert_with(|| parent.to_string());
            }
        }
    }
    *CACHE.lock().unwrap() = Some((std::time::Instant::now(), map.clone()));
    map
}

/// Pull the claude session id straight off the running claude process's argv
/// (`--resume <uuid>` / `--session-id <uuid>`, `=`-joined or space-separated).
/// Exact per-pane — unlike the cwd-mtime guess, two claudes in the same cwd
/// keep distinct ids. Returns None for a fresh `claude` with no id on its argv.
fn claude_session_id_from_cmdline(shell_pid: u32) -> Option<String> {
    // Most-recently-spawned claude child of this shell — shared with the
    // transcript watcher's self-map path.
    let pid = claude_child_pid(shell_pid)?;
    let argv = kasa_pty::process_cmdline(pid)?;
    let tokens: Vec<&str> = argv.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        for flag in ["--resume=", "--session-id="] {
            if let Some(v) = tok.strip_prefix(flag) {
                if is_uuid(v) {
                    return Some(v.to_string());
                }
            }
        }
        if matches!(*tok, "--resume" | "-r" | "--session-id") {
            if let Some(v) = tokens.get(i + 1) {
                if is_uuid(v) {
                    return Some((*v).to_string());
                }
            }
        }
    }
    None
}

/// pane 의 claude 가 `agents`/`attach` 뷰인지 — argv 토큰 검사. 값 플래그(persona 텍스트
/// 등)가 argv 에 섞이는 일반 세션을 오탐하지 않게, 세션형 플래그(--session-id/--resume/
/// --append-system-prompt/--plugin-dir)가 하나라도 있으면 뷰가 아니라고 본다(shim 이 일반 부팅엔
/// 항상 kasapane 스킬의 `--plugin-dir` 를 얹고, agents/attach 엔 PERSONA_OK 게이트로 하나도 안 얹는다).
fn claude_view_subcommand(shell_pid: u32) -> Option<&'static str> {
    let pid = claude_child_pid(shell_pid)?;
    let argv = kasa_pty::process_cmdline(pid)?;
    let tokens: Vec<&str> = argv.split_whitespace().collect();
    if tokens.iter().any(|t| {
        matches!(
            *t,
            "--session-id" | "--resume" | "-r" | "--append-system-prompt" | "--plugin-dir"
        )
    }) {
        return None;
    }
    for tok in &tokens {
        if *tok == "agents" {
            return Some("agents");
        }
        if *tok == "attach" {
            return Some("attach");
        }
    }
    None
}

/// 화면 텍스트에서 statusline 이 실어 보낸 세션 id 마커(`⟦sid8⟧`, SGR8 로 은닉)를
/// 찾는다 — 마지막(최하단) 것을 취해 이 pane 이 "지금" 표시 중인 세션을 얻는다.
/// agents 피커 attach 는 이벤트·argv 흔적이 없어 이 채널이 유일한 진입-즉시 신호다.
pub(crate) fn screen_marker_sid8(text: &str) -> Option<String> {
    let mut found = None;
    let mut rest = text;
    while let Some(i) = rest.find('⟦') {
        let after = &rest[i + '⟦'.len_utf8()..];
        let cand: String = after.chars().take(8).collect();
        let close = after.chars().nth(8);
        if cand.len() == 8 && cand.chars().all(|c| c.is_ascii_hexdigit()) && close == Some('⟧') {
            found = Some(cand.to_ascii_lowercase());
        }
        rest = after;
    }
    found
}

fn statusline_can_fit_session_marker(screen: &str) -> bool {
    // The marker is deliberately at the far right of Claude's statusline.
    // Narrow panes clip it by design; resizing those panes cannot reveal it
    // and instead tears the live TUI every ten seconds.
    screen
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0)
        >= 64
}

/// sid 앞 8자 → 풀 세션 id. 라이브 agents 세션에서 프리픽스 유일 매칭, 없으면
/// transcript 파일명(projects 전수)에서 유일 매칭. 모호(2+)하면 None — 오귀속 금지.
fn resolve_sid8(sid8: &str) -> Option<String> {
    let agents = agents_cached().0;
    let mut hits: Vec<&String> = agents.keys().filter(|k| k.starts_with(sid8)).collect();
    if hits.len() == 1 {
        return Some(hits.pop().unwrap().clone());
    }
    if hits.len() > 1 {
        return None;
    }
    let projects = kasa_socket::home_dir()?.join(".claude").join("projects");
    let mut found: Option<String> = None;
    for d in std::fs::read_dir(projects).ok()?.flatten() {
        for f in std::fs::read_dir(d.path()).ok()?.flatten() {
            let name = f.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with(sid8) && name.ends_with(".jsonl") {
                let sid = name.trim_end_matches(".jsonl").to_string();
                if found.as_ref().is_some_and(|p| p != &sid) {
                    return None;
                }
                found = Some(sid);
            }
        }
    }
    found
}

/// agents 뷰 pane 의 OSC 타이틀 → 세션 name. 타이틀은 "<스피너 글리프> <세션 name>"
/// 꼴이라 선행 브라유 스피너(⠐… U+2800 블록)·별표류·공백을 벗겨 name 만 남긴다 —
/// `claude agents --json` 의 name 과 정확 일치해야 rebind_agents_panes 가 매칭한다.
fn title_session_name(t: &str) -> &str {
    crate::strip_activity_prefix(t).trim_end()
}

/// `claude attach <sid>` 의 대상 세션 id — attach 는 위치 인자라 기존
/// claude_session_id_from_cmdline(--resume/--session-id 전용)이 못 잡는다.
fn attach_target_from_cmdline(shell_pid: u32) -> Option<String> {
    resolve_attach_target(&attach_token_from_cmdline(shell_pid)?)
}

/// `claude attach` 뒤에 친 낱말 그대로.
fn attach_token_from_cmdline(shell_pid: u32) -> Option<String> {
    let pid = claude_child_pid(shell_pid)?;
    let argv = kasa_pty::process_cmdline(pid)?;
    let tokens: Vec<&str> = argv.split_whitespace().collect();
    let at = tokens.iter().position(|tok| *tok == "attach")?;
    Some(tokens.get(at + 1)?.trim_matches('"').to_string())
}

/// `claude --bg` 가 찍어 주는 짧은 번호(8자리)로 붙는 게 보통이다 — 그 번호의 세션으로 푼다.
fn resolve_attach_target(target: &str) -> Option<String> {
    match is_uuid(target) {
        true => Some(target.to_string()),
        false => (target.len() == 8 && target.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| resolve_sid8(&target.to_ascii_lowercase()))
            .flatten(),
    }
}

/// `claude attach` 로 다시 붙일 수 있는 살아 있는 배경 세션의 짧은 번호. `claude attach` 는 멈춘 세션도
/// 다시 깨우므로, 끝났거나 지워진 세션은 여기서 걸러 붙이지 않는다. `claude agents` 를 띄우니 GUI 밖에서만.
pub(crate) fn live_background_session(target: &str) -> Option<String> {
    let agents = kasa_agents::claude_agents_all(AGENTS_SHARE_AGE)?;
    live_background_id(&agents, target)
}

fn live_background_id(agents: &[serde_json::Value], target: &str) -> Option<String> {
    let target = target.to_ascii_lowercase();
    agents.iter().find_map(|a| {
        let field = |k: &str| a.get(k).and_then(|v| v.as_str());
        let sid = field("sessionId")?;
        let short = field("id");
        let named = sid == target || short == Some(target.as_str())
            || (target.len() == 8 && sid.starts_with(&target));
        // 끝난 배경 세션은 `--all` 목록에 상태 없이 남는다.
        (named && field("kind") == Some("background") && field("status").is_some())
            .then(|| short.unwrap_or(sid).to_string())
    })
}

/// The pid of the claude process tied to a shell pane, if any. Normal panes run
/// `zsh → claude` (claude is a child). Background sessions (claude daemon) invert
/// it — `claude --session-id … → zsh`, so claude is the shell's *parent*. We try
/// the direct child first; if there's none, walk the shell's parent chain and take
/// the first claude. Returns None only when no claude is involved at all.
fn claude_child_pid(shell_pid: u32) -> Option<u32> {
    // pid -> (ppid, is_claude). One process_table() pass feeds both the child
    // and parent walk. process_table() is cross-platform and returns the bare
    // exe name ("claude.exe" on Windows, "claude" on Unix), so a substring
    // match is enough.
    let mut procs: std::collections::HashMap<u32, (u32, bool)> = std::collections::HashMap::new();
    for (pid, ppid, name) in kasa_pty::process_table() {
        let is_claude = name.contains("claude");
        procs.insert(pid, (ppid, is_claude));
    }
    // 1) Normal pane: most-recent (highest-pid) claude child of the shell.
    if let Some(p) = procs
        .iter()
        .filter(|(_, (ppid, claude))| *ppid == shell_pid && *claude)
        .map(|(pid, _)| *pid)
        .max()
    {
        return Some(p);
    }
    // Windows 칸의 claude 는 손자다(cmd → claude.cmd 의 sh → bash → claude.exe). 직속 자식만 보면 훅 없는
    // 발견이 늘 비어, 훅이 한 번 묶기를 건너뛰면(재시작 뒤 이어 켠 칸) 아무도 다시 묶지 못했다.
    #[cfg(windows)]
    if let Some((kasa_pty::AgentKind::Claude, pid)) =
        kasa_pty::agent_pid_for_shell_shared(shell_pid)
    {
        return Some(pid);
    }
    // 2) Background (claude daemon): claude wraps the shell.
    claude_wrapping_shell(&procs, shell_pid, std::process::id())
}

/// 셸의 부모 사슬에서 처음 만나는 claude(`claude --session-id … → zsh`). 앱 위는 칸 밖이라 앱에서 멈춘다 —
/// 학생 claude 가 앱을 띄웠거나(리그·업데이트 재시작) Windows 가 죽은 앱 부모의 PID 를 claude 에 다시 주면,
/// 모든 칸이 그 claude 의 대화로 묶여 이름표가 한 학생으로 몰렸다(2026-10-23 0.2.160 재시작 뒤 모래·미즈베·여울
/// 칸이 하스로).
fn claude_wrapping_shell(procs: &HashMap<u32, (u32, bool)>, shell_pid: u32, app: u32) -> Option<u32> {
    let mut cur = shell_pid;
    for _ in 0..8 {
        let ppid = procs.get(&cur)?.0;
        if ppid == app || ppid <= 1 {
            return None;
        }
        if procs.get(&ppid).is_some_and(|(_, claude)| *claude) {
            return Some(ppid);
        }
        cur = ppid;
    }
    None
}

/// hook-free transcript 발견 — 우리는 PTY 를 자체 소유하므로, 셸 pid 만으로
/// claude 자식·cwd·session 을 직접 추적해 transcript(.jsonl) 경로를 알아낸다.
/// claude 훅(bind-transcript)이 없어도 board 가 학생을 인지한다(munder 는 claude
/// 를 감싸기만 해 훅 의존; 우리는 터미널을 소유해 프로세스째 들여다본다). claude
/// 미실행이면 None(plain 셸). 같은 cwd 두 claude 는 argv session id 로 구분되고,
/// argv 에 id 없는 fresh claude 는 cwd 의 newest jsonl 로 폴백한다(pane_record 와
/// 동일 규칙). 느린 ps/lsof 호출이라 호출부(`discover_unbound`)에서 스로틀한다.
/// 세션 id → transcript jsonl 경로(`~/.claude/projects/*/<sid>.jsonl` 전수 스캔).
/// ResumeSession(attach/재개)이 세션 id 만 아는 시점에 bind_transcript 로 pane↔세션을
/// 즉석 확정할 때 쓴다 — cwd 로 프로젝트 dir 슬러그를 재현하는 대신 실재 파일을 찾아
/// claude 의 슬러그 규칙 드리프트에 무해하다. 세션 id 는 uuid 라 전역 유일.
///
/// 제목 동기화가 도는 pane 마다 2초에 한 번 부른다 — 프로젝트 폴더를 전부 stat 하면 창 26개에
/// 1천 번이 넘는다(2026-10-07). 찾은 경로는 30초 기억하고 그 사이엔 파일이 아직 있는지만 본다.
/// 같은 sid 가 다른 폴더에 새로 생기는 일(손수 복구)은 30초 안에 따라잡는다.
pub(crate) fn transcript_path_for_session(sid: &str) -> Option<std::path::PathBuf> {
    type Found = std::collections::HashMap<String, (std::time::Instant, std::path::PathBuf)>;
    static FOUND: std::sync::Mutex<Option<Found>> = std::sync::Mutex::new(None);
    const KEEP: std::time::Duration = std::time::Duration::from_secs(30);
    if let Some((at, path)) = FOUND.lock().unwrap().get_or_insert_with(Default::default).get(sid) {
        if at.elapsed() < KEEP && path.is_file() {
            return Some(path.clone());
        }
    }
    let projects = kasa_socket::home_dir()?.join(".claude").join("projects");
    let path = scan_projects_for_session(&projects, sid)?;
    let mut found = FOUND.lock().unwrap();
    let found = found.get_or_insert_with(Default::default);
    found.retain(|_, (at, _)| at.elapsed() < KEEP);
    found.insert(sid.to_string(), (std::time::Instant::now(), path.clone()));
    Some(path)
}

/// `transcript_path_for_session` 의 순수 부분 — projects 루트를 인자로 받아
/// `$HOME` 없이도 테스트할 수 있게 갈라 뒀다.
///
/// 같은 sid 가 여러 폴더에 있을 수 있다 — rename 을 겪은 사람이 옛 폴더의 대화를
/// 새 폴더로 복사해 손수 복구하기 때문이다(아사히 실측). `read_dir` 순서는
/// 파일시스템이 정하므로 첫 히트를 쓰면 어느 쪽을 이어갈지가 실행마다 달라진다.
/// 최근에 쓰인 것이 곧 이어가려던 대화라 mtime 최신을 고르고, 같으면 경로
/// 사전순으로 끊어 답을 하나로 굳힌다.
fn scan_projects_for_session(projects: &std::path::Path, sid: &str) -> Option<std::path::PathBuf> {
    if sid.is_empty() || sid.contains('/') {
        return None;
    }
    let want = format!("{sid}.jsonl");
    let mut hits: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(projects)
        .ok()?
        .flatten()
        .filter_map(|d| {
            let p = d.path().join(&want);
            let mtime = p.metadata().and_then(|m| m.modified()).ok()?;
            Some((mtime, p))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    hits.into_iter().next().map(|(_, p)| p)
}

/// codex rollout 파일명에서 세션 id 를 뽑는다 — `rollout-<ISO ts>-<uuid>.jsonl`.
///
/// claude 는 파일명 자체가 sid 라 `file_stem()` 이 곧 답이지만 codex 는 접두사·타임스탬프가
/// 붙는다. 그대로 stem 을 쓰면 `rollout-2026-08-05T19-46-01-019f…` 가 sid 로 박혀
/// `codex resume` 도 sqlite 조회도 전부 빗나간다.
///
/// uuid 는 `-` 를 품으므로 뒤에서 5토막을 떼어 붙인다(8-4-4-4-12). 타임스탬프도 `-` 를
/// 품어 앞에서 세는 방식은 못 쓴다.
/// 재시작 대상 기기의 HTTP 자리. 이 기기면 `None`, 다른 기기면 명부에 등록된 그 기기의 base —
/// 명부 밖 호스트나 임의 주소는 받지 않는다.
fn restart_remote(machine: Option<&str>) -> Result<Option<String>> {
    let Some(id) = machine.map(str::trim).filter(|id| !id.is_empty()) else { return Ok(None) };
    if kasa_collab::board_service::local_id().ok().as_deref() == Some(id) {
        return Ok(None);
    }
    anyhow::ensure!(id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "machine id must be a registered stable id");
    let machine = kasa_device::machines::find_route(&format!("~{id}"))
        .ok_or_else(|| anyhow::anyhow!("machine {id} is not registered on this device"))?;
    Ok(Some(machine.base))
}

fn codex_live_children(path: &std::path::Path) -> Vec<String> {
    let (children, changed) = kasa_agents::codex_children::running(path);
    if changed { kasa_wire::changes::bump(); }
    children
}

pub(crate) fn codex_sid_from_rollout(path: &std::path::Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let rest = stem.strip_prefix("rollout-")?;
    let parts: Vec<&str> = rest.rsplitn(6, '-').collect();
    if parts.len() < 6 {
        return None;
    }
    // rsplitn 은 역순 — 앞 5개가 uuid 의 뒤 5토막이다(6번째는 타임스탬프 잔여).
    let sid = parts[..5]
        .iter()
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join("-");
    let ok = sid.len() == 36 && sid.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    ok.then_some(sid)
}

/// 세션 id → codex rollout jsonl. `transcript_path_for_session` 의 codex 판.
///
/// sqlite(`state_5.sqlite` 의 `threads`)에도 같은 정보가 있지만, 이미 UUID를 아는
/// 복원·이사 경로는 파일명 탐색으로 간다. DB의 rollout_path는 옛 pane 홈 경로로
/// 남을 수 있어서 이 조회의 정본으로 쓸 수 없다.
///
/// **`~/.codex/sessions` 만 본다.** shim 이 세운 pane 별 CODEX_HOME 은 이 디렉터리를
/// 심볼릭으로 미러하므로 pane 안에서 만든 세션의 실체도 여기 있다(실측). sqlite 에는
/// 그때의 pane 홈 경유 경로가 박히는데 그 홈은 GUI 재시작이면 사라진다 — 그래서 기록된
/// 경로를 믿지 않고 여기서 다시 찾는 편이 재시작 후에도 성립한다.
pub(crate) fn codex_rollout_for_session(sid: &str) -> Option<std::path::PathBuf> {
    let root = kasa_socket::home_dir()?.join(".codex").join("sessions");
    scan_codex_sessions(&root, sid)
}

/// 하네스 표식이 비어 있는 저장본을 Codex로 되살릴 때 쓰는 강한 증거.
///
/// UUID와 같은 이름의 파일만으로는 부족하다. root rollout의 첫 session_meta가
/// 파일명과 같은 id로 자기 자신에게 수렴해야 한다. subagent는 자기 파일명 UUID와
/// 부모 session_id가 달라 여기서 거절된다.
pub(crate) fn codex_root_rollout_for_session(sid: &str) -> Option<std::path::PathBuf> {
    let path = codex_rollout_for_session(sid)?;
    codex_rollout_is_root_for_sid(&path, sid).then_some(path)
}

fn codex_rollout_is_root_for_sid(path: &std::path::Path, sid: &str) -> bool {
    let paths = [path.to_path_buf()];
    codex_root_sid_from_open_rollouts(&paths).as_deref() == Some(sid)
}

/// hook 없이 실행 중인 Codex가 어느 root thread를 보고 있는지 알아낸다.
///
/// `lsof`가 주는 열린 rollout은 그 pane 프로세스에 정확히 귀속되지만, root가 띄운
/// subagent rollout도 함께 온다. 신형 Codex는 각 session_meta의 `session_id`에 부모
/// UUID를 싣기 때문에 그 사슬이 하나의 root로 수렴할 때만 취한다. 구형 로그에는 그 필드가 없어서
/// `source="cli"`이면서 payload.id가 파일명 UUID인 root만 보조로 인정한다.
fn codex_root_sid_from_open_rollouts(paths: &[std::path::PathBuf]) -> Option<String> {
    let mut parents = HashMap::new();
    let mut legacy_roots: Vec<(std::time::SystemTime, String)> = Vec::new();
    for path in paths {
        let Some(path_sid) = codex_sid_from_rollout(path) else {
            continue;
        };
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        let mut line = String::new();
        if std::io::BufRead::read_line(&mut std::io::BufReader::new(file), &mut line).is_err() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if value.get("type").and_then(|v| v.as_str()) != Some("session_meta") {
            continue;
        }
        let Some(payload) = value.get("payload") else {
            continue;
        };
        if payload.get("id").and_then(|v| v.as_str()) != Some(path_sid.as_str()) {
            continue;
        }
        if let Some(sid) = payload
            .get("session_id")
            .and_then(|v| v.as_str())
            .filter(|sid| is_uuid(sid))
        {
            parents.insert(path_sid, sid.to_string());
            continue;
        }
        let root = payload.get("source").and_then(|v| v.as_str()) == Some("cli");
        if root {
            let mtime = path
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            legacy_roots.push((mtime, path_sid));
        }
    }
    if !parents.is_empty() {
        let mut roots = HashSet::new();
        for id in parents.keys() {
            let mut current = id.as_str();
            let mut seen = HashSet::new();
            for _ in 0..=parents.len() {
                if !seen.insert(current.to_string()) {
                    break;
                }
                let Some(parent) = parents.get(current) else {
                    break;
                };
                if parent == current {
                    break;
                }
                current = parent;
            }
            roots.insert(current.to_string());
        }
        return (roots.len() == 1).then(|| roots.into_iter().next()).flatten();
    }
    legacy_roots.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    legacy_roots.into_iter().next().map(|(_, sid)| sid)
}

#[cfg(unix)]
fn codex_open_rollouts(pid: u32) -> Vec<std::path::PathBuf> {
    let Ok(out) = crate::proc::command("lsof")
        .args(["-a", "-p", &pid.to_string(), "-Fn"])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix('n'))
        .map(std::path::PathBuf::from)
        .filter(|path| codex_sid_from_rollout(path).is_some())
        .collect()
}

/// Windows 엔 `lsof` 가 없어 핸들 표로 연 파일을 읽는다(`kasa_pty::open_files`). npm 판 codex 는 node 런처 밑에서
/// 진짜 codex.exe 가 rollout 을 쥐므로 그 자손까지 본다.
#[cfg(windows)]
fn codex_open_rollouts(pid: u32) -> Vec<std::path::PathBuf> {
    let table = kasa_pty::process_table_shared();
    let mut pids = vec![pid];
    let mut at = 0;
    while at < pids.len() && pids.len() < 16 {
        let parent = pids[at];
        pids.extend(table.iter().filter(|(_, pp, _)| *pp == parent).map(|(p, _, _)| *p));
        at += 1;
    }
    kasa_pty::open_files(&pids)
        .into_iter()
        .filter(|path| codex_sid_from_rollout(path).is_some())
        .collect()
}

#[cfg(not(any(unix, windows)))]
fn codex_open_rollouts(_pid: u32) -> Vec<std::path::PathBuf> {
    Vec::new()
}

fn codex_resume_id_from_argv(argv: &str) -> Option<String> {
    let tokens: Vec<&str> = argv.split_whitespace().collect();
    let at = tokens.iter().position(|token| *token == "resume")?;
    tokens[at + 1..]
        .iter()
        .copied()
        .find(|token| is_uuid(token))
        .map(str::to_string)
}

fn normalized_path(path: &std::path::Path) -> String {
    let value = path.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    {
        value.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        value
    }
}

fn path_is_under(path: &std::path::Path, root: &std::path::Path) -> bool {
    let path = normalized_path(path);
    let root = normalized_path(root).trim_end_matches('/').to_string();
    path == root || path.strip_prefix(&root).is_some_and(|tail| tail.starts_with('/'))
}

/// codex 세션 상태 db. 이름표(`threads.name`)와 rollout 경로가 여기 있다.
fn codex_state_db_path() -> Option<std::path::PathBuf> {
    Some(kasa_socket::home_dir()?.join(".codex/state_5.sqlite"))
}

/// codex 상태 db 의 죽은 rollout 경로를 실체 자리로 고친다. 몇 줄을 고쳤는지 돌려준다.
///
/// shim 은 pane 마다 CODEX_HOME 을 GUI pid 이름의 임시 폴더 아래 세우고, codex 는
/// `threads.rollout_path` 에 **그 경로**를 적는다. 앱을 껐다 켜면 pid 가 바뀌어 그
/// 폴더가 없어지고, codex 0.153 부터는 `resume <id>` 가 이 열을 믿어 「no rollout
/// found」로 죽는다(2026-09-08 실측 — 코덱스 pane 여섯이 재시작에 전부 셸로 떨어졌다).
/// 실체는 `sessions` 심볼릭이 가리키는 `~/.codex/sessions/…` 에 그대로 있으니, 사라진
/// shim 경로만 그 자리로 옮겨 적는다. 존재하는 경로·실체가 없는 줄은 손대지 않는다.
pub(crate) fn codex_repair_thread_paths() -> usize {
    let (Some(db), Some(home)) = (codex_state_db_path(), kasa_socket::home_dir()) else {
        return 0;
    };
    codex_repair_thread_paths_at(&db, &home.join(".codex/sessions"))
}

fn codex_repair_thread_paths_at(db: &std::path::Path, sessions: &std::path::Path) -> usize {
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return 0;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(300));
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, rollout_path FROM threads WHERE rollout_path LIKE '%kasaterm-shim-%'",
    ) else {
        return 0;
    };
    let rows: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    drop(stmt);
    let mut fixed = 0;
    for (id, path) in rows {
        if std::path::Path::new(&path).exists() {
            continue;
        }
        let Some(tail) = shim_rollout_tail(&path) else { continue };
        let real = tail.iter().fold(sessions.to_path_buf(), |p, part| p.join(part));
        if !real.exists() {
            continue;
        }
        if conn
            .execute(
                "UPDATE threads SET rollout_path = ?1 WHERE id = ?2",
                rusqlite::params![real.to_string_lossy().as_ref(), id],
            )
            .is_ok()
        {
            fixed += 1;
        }
    }
    fixed
}

/// shim 아래 rollout 경로에서 `sessions` 다음 성분들. codex 는 제 OS 의 구분자로 적으니(Windows 는 `\`)
/// 둘 다 가른다. 꼬리는 실체 자리 아래로만 이어 붙이므로 순수 이름 성분만 받는다 — `..`·`.` 은 밖을 가리키고,
/// 콜론은 Windows 에서 드라이브(`C:` 를 `join` 하면 기준이 통째로 바뀐다)나 대체 스트림(`a.jsonl:x`)이 된다.
fn shim_rollout_tail(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let shim = parts.iter().position(|p| p.starts_with("kasaterm-shim-"))?;
    let at = shim + parts[shim..].iter().position(|p| *p == "sessions")?;
    let tail = &parts[at + 1..];
    let plain = |part: &&str| {
        !part.contains(':')
            && matches!(std::path::Path::new(part).components().collect::<Vec<_>>()[..], [std::path::Component::Normal(_)])
    };
    (!tail.is_empty() && tail.iter().all(plain)).then(|| tail.to_vec())
}

fn newest_time(
    times: impl IntoIterator<Item = Option<std::time::SystemTime>>,
) -> Option<std::time::SystemTime> {
    times.into_iter().flatten().max()
}

fn sqlite_wal_path(db: &std::path::Path) -> std::path::PathBuf {
    let mut wal = db.as_os_str().to_os_string();
    wal.push("-wal");
    std::path::PathBuf::from(wal)
}

/// 그 db 또는 WAL을 마지막으로 건드린 시각. 이름표 스캔이 「아무도 안 바꿨다」를
/// stat 두 번으로 끊는 데 쓴다 — codex pane 전부가 이 파일 한 벌을 함께 쓴다.
///
/// SQLite WAL 모드에서는 새 `threads.name`이 `state_5.sqlite-wal`에 먼저 들어가고
/// 본파일 mtime은 체크포인트 전까지 그대로다. 본파일만 보면 이름은 이미 바뀌었는데도
/// 변화 없음으로 오판해 입력창 우측이 늦게 따라간다.
pub(crate) fn codex_state_db_mtime() -> Option<std::time::SystemTime> {
    let db = codex_state_db_path()?;
    let wal = sqlite_wal_path(&db);
    newest_time([db, wal].map(|path| {
        std::fs::metadata(path).ok().and_then(|meta| meta.modified().ok())
    }))
}

/// 세션 번호 → codex 가 붙인 이름(`/rename`, 그리고 codex 가 스스로 짓는 제목).
///
/// **rollout jsonl 에는 그 이름이 안 적힌다**(2026-09-05 실측 — 대화 본문에 우연히
/// 같은 말이 있을 뿐이다). 그래서 이 칸이 유일한 근거고, 앱이 여기를 안 읽는 동안
/// codex 자리의 헤더는 폴더 이름(OSC)에 머물러 있었다.
///
/// 이름이 비었거나 컬럼 자체가 없는 옛 db 는 빈 표를 낸다 — 그 자리는 종전대로 OSC
/// 제목을 쓴다.
pub(crate) fn codex_thread_names(sids: &[String]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(db) = codex_state_db_path() else {
        return out;
    };
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return out;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(50));
    let Ok(mut stmt) = conn.prepare("SELECT name FROM threads WHERE id = ?1") else {
        return out;
    };
    for sid in sids {
        if let Ok(Some(name)) = stmt.query_row([sid], |row| row.get::<_, Option<String>>(0)) {
            let name = name.trim();
            if !name.is_empty() {
                out.insert(sid.clone(), name.to_string());
            }
        }
    }
    out
}

/// `lsof`가 없는 플랫폼/환경의 보조 경로. fresh thread의 rollout_path에는 현재
/// pane 전용 CODEX_HOME이 남으므로 같은 cwd의 다른 pane을 섞지 않는다. resume 뒤
/// 이 열이 옛 shim 경로로 남는 경우가 있어 Unix에서는 반드시 lsof를 먼저 쓴다.
///
/// app-server 데몬을 거치는 TUI(codex 0.157 무렵부터)는 rollout 을 데몬이 쥐어 TUI
/// pid 의 lsof 에 안 잡히고 thread 출처도 `vscode` 로 적힌다. 그래서 새로 띄운 codex
/// pane 은 이 길로만 묶이는데 `cli` 만 보면 영영 못 묶는다(2026-09-28: 09-27 이후
/// `cli` 행이 0 이라 codex pane 이 보드에 세션 없이 떠 tell 이 거부됐다). 다른 IDE 의
/// `vscode` 행은 pane 홈 밖이라 아래 in_home 검사에서 빠진다.
fn codex_rollout_from_state_db(pane_id: &str) -> Option<std::path::PathBuf> {
    let shim = std::env::var_os("KASATERM_TMUX_SHIM_DIR").map(std::path::PathBuf::from)?;
    codex_rollout_from_state_db_at(&codex_state_db_path()?, &shim, pane_id)
}

fn codex_rollout_from_state_db_at(
    db: &std::path::Path,
    shim: &std::path::Path,
    pane_id: &str,
) -> Option<std::path::PathBuf> {
    let raw_home = shim.join(format!("codex-home-{pane_id}"));
    let canonical_home = std::fs::canonicalize(&raw_home).ok();
    let conn = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(50));
    let mut stmt = conn
        .prepare(
            "SELECT id, rollout_path, updated_at FROM threads \
             WHERE source IN ('cli', 'vscode') AND archived = 0 \
             ORDER BY updated_at DESC, id DESC",
        )
        .ok()?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    for row in rows.flatten() {
        let (id, raw_path, updated_at) = row;
        let path = std::path::PathBuf::from(raw_path);
        let in_home = path_is_under(&path, &raw_home)
            || canonical_home.as_ref().is_some_and(|home| path_is_under(&path, home));
        // 같은 pane에서 직전에 끝난 root도 같은 홈을 가리킨다. 새 프로세스의 row가
        // 생기기 전 그 옛 대화를 바인드하고 pid를 캐시하면 이후 영원히 안 고쳐진다.
        let just_touched = (0..=60).contains(&now.saturating_sub(updated_at));
        if in_home
            && just_touched
            && path.exists()
            && codex_sid_from_rollout(&path).as_deref() == Some(id.as_str())
        {
            return Some(path);
        }
    }
    None
}

fn discover_codex_rollout(pane_id: &str, agent_pid: u32) -> Option<std::path::PathBuf> {
    // resume은 argv 자체가 pane별 정답이라 파일 목록이나 DB를 볼 이유가 없다.
    if let Some(sid) = kasa_pty::process_cmdline(agent_pid)
        .as_deref()
        .and_then(codex_resume_id_from_argv)
    {
        return codex_rollout_for_session(&sid);
    }
    let open = codex_open_rollouts(agent_pid);
    if !open.is_empty() {
        let sid = codex_root_sid_from_open_rollouts(&open)?;
        return open
            .into_iter()
            .find(|path| codex_sid_from_rollout(path).as_deref() == Some(sid.as_str()))
            .or_else(|| codex_rollout_for_session(&sid));
    }
    codex_rollout_from_state_db(pane_id)
}

/// `codex_rollout_for_session` 의 순수 부분 — 루트를 인자로 받아 `$HOME` 없이 테스트한다.
///
/// 레이아웃은 `sessions/<Y>/<M>/<D>/rollout-<ts>-<sid>.jsonl`. 날짜 칸이 셋이라 깊이 3을
/// 그대로 내려간다(전체 walk 은 하지 않는다 — 오래 쓰면 날짜 폴더만 수백 개다).
fn scan_codex_sessions(root: &std::path::Path, sid: &str) -> Option<std::path::PathBuf> {
    if sid.is_empty() || sid.contains('/') {
        return None;
    }
    let suffix = format!("-{sid}.jsonl");
    // 날짜 폴더를 이름 역순으로 — 최신이 먼저라 대개 첫 폴더에서 끝난다.
    let sorted_dirs = |d: &std::path::Path| -> Vec<std::path::PathBuf> {
        let mut v: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        v.sort_by(|a, b| b.cmp(a));
        v
    };
    for y in sorted_dirs(root) {
        for m in sorted_dirs(&y) {
            for d in sorted_dirs(&m) {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let p = e.path();
                    if p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.ends_with(&suffix))
                    {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

fn discover_transcript(pane_id: &str, shell_pid: u32) -> Option<std::path::PathBuf> {
    claude_child_pid(shell_pid)?; // claude 자식 없으면 아직 claude 아님 — bind 안 함
    let cwd = pid_cwd(shell_pid)?;
    // 1순위: bind-transcript 훅이 기록한 agent-roster(pane↔session, 정확). 훅이
    // 자기 transcript_path 를 보고하므로 공유 cwd 추측이 필요 없는 진짜 정답.
    // 소켓 bind 가 (타이밍 등으로) 씹혀도 이 파일은 남아 자가복구된다.
    if let Some(path) = roster_transcript(pane_id, &cwd) {
        return Some(path);
    }
    // 2순위: argv 의 session id(exact) — --resume/--session-id claude.
    if let Some(id) = claude_session_id_from_cmdline(shell_pid) {
        return jsonl_for_session(&cwd, &id);
    }
    // agents/attach 뷰 pane 은 여기서 절대 추측하지 않는다 — 어느 세션을 보는지 cwd 로
    // 알 수 없어, recent-jsonl 폴백이 같은 cwd 의 남의 활성 세션을 훔쳤다(사용자: bg 뷰
    // pane 들이 전부 첫 세션 학생으로 쏠림). 이 pane 의 바인딩은 rebind_agents_panes
    // (attach 인자·타이틀↔세션명 매칭)가 전담한다.
    if claude_view_subcommand(shell_pid).is_some() {
        return None;
    }
    // 폴백: cwd 의 최근(<30분) 활동 jsonl. 단 **정확히 1개일 때만** bind 한다.
    // 0개 = fresh claude 가 자기 세션을 아직 안 씀(부팅 중) → None, 다음 사이클
    // 재시도(곧 쓰면 잡힘). 2+ = 같은 cwd 에 여러 claude(여러 pane 공유) →
    // 어느 게 이 pane 인지 latest-mtime 으로는 모름(남의 세션 훔침) → None, hook
    // (정확 경로 보고)에 맡긴다. 이 모호성 가드가 없을 때 %2 가 남의 세션에 잘못
    // bind 돼 대화가 안 뜨던 버그(사용자 실측).
    let mut recent = recent_jsonls(&cwd, std::time::Duration::from_secs(30 * 60));
    if recent.len() == 1 {
        return recent.pop();
    }
    None
}

/// bind-transcript 훅이 `~/.config/kasaterm/agent-roster/<slug(cwd)>.json` 에
/// 기록한 pane↔session 매핑에서 이 pane 의 transcript 경로를 읽는다(정확·hook
/// authoritative). `archived`(죽은 세션) 는 무시, 파일이 실제 존재할 때만 반환.
fn roster_transcript(pane_id: &str, cwd: &std::path::Path) -> Option<std::path::PathBuf> {
    let slug = cwd.to_string_lossy().replace(['/', '.'], "-");
    // 격리 인스턴스(lite·검증 리그)는 자기 collab root 를 본다. 본판 것을 읽으면 같은
    // cwd 의 같은 pane 번호(`%2`)가 남의 세션에 결합해 글리프가 남의 것을 보고
    // session.json 에 남의 sid 가 실린다.
    let roster = kasa_socket::isolated_collab_root()
        .or_else(|| kasa_socket::home_dir().map(|h| h.join(".config/kasaterm")))?
        .join("agent-roster")
        .join(format!("{slug}.json"));
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&roster).ok()?).ok()?;
    let entry = v.get(pane_id)?;
    if entry
        .get("archived")
        .and_then(|a| a.as_bool())
        .unwrap_or(false)
    {
        return None;
    }
    let session = entry.get("session_id").and_then(|s| s.as_str())?;
    jsonl_for_session(cwd, session)
}

/// `session` 의 transcript 경로. cwd 로 만든 폴더를 먼저 보고, 없으면 projects
/// 전체에서 그 uuid 를 찾는다.
///
/// ⚠️ 폴더명은 **claude 가 시작한 시점의 cwd** 로 굳는다 — 레포 폴더 이름을
/// 바꾸면 대화는 옛 이름 폴더에 남는데 우리는 새 cwd 로만 찾아, 살아 있는
/// 세션의 바인딩이 조용히 끊겼다. 그러면 저장에 sid 가 안 실리고 다음 재시작이
/// 이어가기 대신 빈 세션을 띄운다(아사히 실측: chromeclaude→kasachrome rename
/// 뒤 19MB 대화가 끊김). sid 는 uuid 라 전역에서 유일하니 폴더가 갈려도 안전하다.
pub(crate) fn jsonl_for_session(
    cwd: &std::path::Path,
    session: &str,
) -> Option<std::path::PathBuf> {
    let projects = kasa_socket::home_dir()?.join(".claude/projects");
    jsonl_for_session_in(&projects, cwd, session)
}

/// `jsonl_for_session` 의 순수 부분 — projects 루트를 인자로 받는다.
fn jsonl_for_session_in(
    projects: &std::path::Path,
    cwd: &std::path::Path,
    session: &str,
) -> Option<std::path::PathBuf> {
    let direct = projects
        .join(project_slug(cwd))
        .join(format!("{session}.jsonl"));
    if direct.exists() {
        return Some(direct);
    }
    scan_projects_for_session(projects, session)
}

/// `cwd` 의 claude 프로젝트 디렉터리에서 `within` 안에 수정된 .jsonl 경로들.
fn recent_jsonls(cwd: &std::path::Path, within: std::time::Duration) -> Vec<std::path::PathBuf> {
    let Some(home) = kasa_socket::home_dir() else {
        return Vec::new();
    };
    let dir = home.join(".claude/projects").join(kasa_socket::sessions::claude_project_slug(cwd));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                return None;
            }
            let fresh = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d < within);
            fresh.then_some(p)
        })
        .collect()
}

/// claude 가 cwd 를 projects 폴더 이름으로 굳힐 때 쓰는 규칙.
pub(crate) fn project_slug(cwd: &std::path::Path) -> String {
    kasa_socket::sessions::claude_project_slug(cwd)
}

/// `~/.claude/projects/<encoded-cwd>/<session>.jsonl` 경로 구성.
pub(crate) fn project_jsonl(cwd: &std::path::Path, session: &str) -> Option<std::path::PathBuf> {
    Some(
        kasa_socket::home_dir()?
            .join(".claude/projects")
            .join(project_slug(cwd))
            .join(format!("{session}.jsonl")),
    )
}

#[cfg(test)]
mod codex_session_lookup_tests {
    use super::*;

    #[test]
    fn codex_title_clock_uses_the_newer_wal_write() {
        let base = std::time::UNIX_EPOCH + std::time::Duration::from_secs(10);
        let wal = base + std::time::Duration::from_secs(5);
        assert_eq!(newest_time([Some(base), Some(wal)]), Some(wal));
        assert_eq!(newest_time([Some(base), None]), Some(base));
        assert_eq!(
            sqlite_wal_path(std::path::Path::new("/tmp/state_5.sqlite")),
            std::path::Path::new("/tmp/state_5.sqlite-wal")
        );
    }

    fn temp_root(label: &str) -> std::path::PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("kt-{label}-{}-{nonce}", std::process::id()))
    }

    fn rollout(
        home: &std::path::Path,
        sid: &str,
        root_sid: &str,
        source: serde_json::Value,
    ) -> std::path::PathBuf {
        let day = home.join("sessions/2026/09/03");
        std::fs::create_dir_all(&day).unwrap();
        let path = day.join(format!("rollout-2026-09-03T09-36-28-{sid}.jsonl"));
        let line = serde_json::json!({
            "type": "session_meta",
            "payload": {
                "id": sid,
                "session_id": root_sid,
                "cwd": "/same/repo",
                "source": source,
            }
        });
        std::fs::write(&path, format!("{line}\n")).unwrap();
        path
    }

    /// codex 파일명은 `rollout-<ts>-<uuid>.jsonl` 이라 stem 이 sid 가 아니다.
    /// 타임스탬프도 uuid 도 `-` 를 품어 앞에서 세는 방식은 못 쓴다.
    #[test]
    fn sid_comes_from_the_tail_not_the_stem() {
        let p = std::path::Path::new(
            "/x/sessions/2026/08/05/rollout-2026-08-05T19-46-01-01900000-0000-7000-8000-000000000003.jsonl",
        );
        assert_eq!(
            codex_sid_from_rollout(p).as_deref(),
            Some("01900000-0000-7000-8000-000000000003")
        );
        // claude 파일(파일명 자체가 sid)은 rollout 이 아니라 None — 호출측이 stem 폴백을 쓴다.
        assert_eq!(
            codex_sid_from_rollout(std::path::Path::new("/x/abcd-1234.jsonl")),
            None
        );
        // 토막이 모자라거나 hex 가 아니면 안 받는다 — 엉뚱한 값을 sid 로 박느니 없는 편이 낫다.
        assert_eq!(
            codex_sid_from_rollout(std::path::Path::new("/x/rollout-2026-08-05.jsonl")),
            None
        );
    }

    /// 날짜 3단 아래에서 sid 로 끝나는 파일을 찾는다. **suffix 매칭이라** 다른 세션의
    /// 파일명이 이 sid 를 접두사로 품어도 안 걸린다.
    #[test]
    fn finds_the_rollout_under_the_date_dirs() {
        let root = std::env::temp_dir().join(format!("kt-codexsess-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let day = root.join("2026/08/05");
        std::fs::create_dir_all(&day).unwrap();
        let sid = "01900000-0000-7000-8000-000000000003";
        let want = day.join(format!("rollout-2026-08-05T19-46-01-{sid}.jsonl"));
        std::fs::write(&want, "{}").unwrap();
        // 다른 날 + 다른 세션 — 골라내면 안 되는 것들.
        let other = root.join("2026/08/04");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(
            other.join("rollout-2026-08-04T10-00-00-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl"),
            "{}",
        )
        .unwrap();
        assert_eq!(
            scan_codex_sessions(&root, sid).as_deref(),
            Some(want.as_path())
        );
        assert_eq!(scan_codex_sessions(&root, "no-such-session"), None);
        // 방어: 빈 sid·경로 조각은 디렉터리 전체를 훑게 두지 않는다.
        assert_eq!(scan_codex_sessions(&root, ""), None);
        assert_eq!(scan_codex_sessions(&root, "../x"), None);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Windows 는 lsof 대신 핸들 표로 연 rollout 을 찾는다 — 런처(cmd) 밑 자손이 쥔 파일도 그 칸의 것이다.
    #[cfg(windows)]
    #[test]
    fn a_launcher_child_holding_a_rollout_is_found_without_lsof() {
        let root = temp_root("codex-open-win");
        let sid = "01900000-0000-7000-8000-0000000000aa";
        let path = rollout(&root, sid, sid, serde_json::json!("cli"));
        let hold = format!(
            "$f = [IO.File]::Open('{}', 'Open', 'Read', 'ReadWrite'); Start-Sleep 30",
            path.display()
        );
        let mut launcher = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "powershell.exe", "-NoProfile", "-Command", &hold])
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let found = loop {
            let found = codex_open_rollouts(launcher.id());
            if !found.is_empty() || std::time::Instant::now() > deadline {
                break found;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        };
        let table = kasa_pty::fresh_process_table();
        for (pid, _, _) in table.iter().filter(|(_, parent, _)| *parent == launcher.id()) {
            let _ = kasa_pty::terminate_pid(*pid);
        }
        let _ = launcher.kill();
        let _ = launcher.wait();
        assert_eq!(found.iter().filter_map(|p| codex_sid_from_rollout(p)).collect::<Vec<_>>(), [sid]);
        assert_eq!(codex_root_sid_from_open_rollouts(&found).as_deref(), Some(sid));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn open_rollouts_converge_subagents_on_their_root_thread() {
        let root = temp_root("codex-open-root");
        let root_sid = "01900000-0000-7000-8000-000000000001";
        let child_a = "01900000-0000-7000-8000-000000000101";
        let child_b = "01900000-0000-7000-8000-000000000102";
        let paths = vec![
            rollout(&root, root_sid, root_sid, serde_json::json!("cli")),
            rollout(
                &root,
                child_a,
                root_sid,
                serde_json::json!({"subagent": {"thread_spawn": {"parent_thread_id": root_sid}}}),
            ),
            rollout(
                &root,
                child_b,
                child_a,
                serde_json::json!({"subagent": {"thread_spawn": {"parent_thread_id": child_a}}}),
            ),
        ];
        assert_eq!(codex_root_sid_from_open_rollouts(&paths).as_deref(), Some(root_sid));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn open_rollouts_refuse_two_root_threads_in_one_process() {
        let root = temp_root("codex-open-ambiguous");
        let a = "01900000-0000-7000-8000-000000000001";
        let b = "01900000-0000-7000-8000-000000000002";
        let paths = vec![
            rollout(&root, a, a, serde_json::json!("cli")),
            rollout(&root, b, b, serde_json::json!("cli")),
        ];
        assert_eq!(codex_root_sid_from_open_rollouts(&paths), None);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn exact_root_evidence_rejects_a_subagent_rollout() {
        let root = temp_root("codex-root-evidence");
        let root_sid = "01900000-0000-7000-8000-000000000010";
        let child_sid = "01900000-0000-7000-8000-000000000110";
        let root_path = rollout(&root, root_sid, root_sid, serde_json::json!("cli"));
        let child_path = rollout(
            &root,
            child_sid,
            root_sid,
            serde_json::json!({"subagent": {"thread_spawn": {"parent_thread_id": root_sid}}}),
        );
        assert!(codex_rollout_is_root_for_sid(&root_path, root_sid));
        assert!(!codex_rollout_is_root_for_sid(&child_path, child_sid));
        assert!(!codex_rollout_is_root_for_sid(&root_path, child_sid));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn state_db_fallback_separates_same_cwd_panes_and_ignores_newer_subagent() {
        let root = temp_root("codex-state-bind");
        let shim = root.join("shim");
        let home_a = shim.join("codex-home-%1");
        let home_b = shim.join("codex-home-%2");
        let sid_a = "01900000-0000-7000-8000-000000000001";
        let sid_b = "01900000-0000-7000-8000-000000000002";
        let child = "01900000-0000-7000-8000-000000000101";
        let stale = "01900000-0000-7000-8000-000000000099";
        let path_a = rollout(&home_a, sid_a, sid_a, serde_json::json!("cli"));
        // %2 는 app-server 데몬을 거친 TUI — thread 출처가 `vscode` 로 적힌다.
        let path_b = rollout(&home_b, sid_b, sid_b, serde_json::json!("vscode"));
        let stale_path = rollout(&home_a, stale, stale, serde_json::json!("cli"));
        let child_path = rollout(
            &home_a,
            child,
            sid_a,
            serde_json::json!({"subagent": {"thread_spawn": {"parent_thread_id": sid_a}}}),
        );
        let db = root.join("state_5.sqlite");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                rollout_path TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                source TEXT NOT NULL,
                cwd TEXT NOT NULL,
                archived INTEGER NOT NULL DEFAULT 0
            );",
        )
        .unwrap();
        let insert = |id: &str, path: &std::path::Path, updated: i64, source: &str| {
            conn.execute(
                "INSERT INTO threads(id, rollout_path, updated_at, source, cwd, archived)
                 VALUES (?1, ?2, ?3, ?4, '/same/repo', 0)",
                rusqlite::params![id, path.to_string_lossy(), updated, source],
            )
            .unwrap();
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        insert(sid_a, &path_a, now - 2, "cli");
        insert(sid_b, &path_b, now - 1, "vscode");
        insert(child, &child_path, now, r#"{"subagent":{}}"#);
        insert(stale, &stale_path, now - 120, "cli");
        assert_eq!(
            codex_rollout_from_state_db_at(&db, &shim, "%1"),
            Some(path_a)
        );
        assert_eq!(
            codex_rollout_from_state_db_at(&db, &shim, "%2"),
            Some(path_b)
        );
        conn.execute(
            "DELETE FROM threads WHERE id IN (?1, ?2)",
            rusqlite::params![sid_a, child],
        )
        .unwrap();
        assert_eq!(
            codex_rollout_from_state_db_at(&db, &shim, "%1"),
            None,
            "새 process row가 생기기 전 옛 thread를 현재 대화로 오인하면 안 됨"
        );
        drop(conn);
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn resume_argv_returns_only_a_uuid_after_the_subcommand() {
        let sid = "01900000-0000-7000-8000-000000000002";
        assert_eq!(
            codex_resume_id_from_argv(&format!(
                "/bin/codex --flag resume {sid} -c check_for_update_on_startup=false -m gpt-5.6"
            ))
                .as_deref(),
            Some(sid)
        );
        assert_eq!(codex_resume_id_from_argv("/bin/codex fresh"), None);
    }
}

#[cfg(test)]
mod mod_face_tests {
    use super::*;

    #[test]
    fn the_mod_face_is_the_cropped_profile_written_once() {
        let (path, generation) = write_mod_face("kasa_ame").expect("번들 학생은 얼굴이 있다");
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"), "터미널이 디코딩할 PNG 여야 한다");
        let face = image::load_from_memory(&bytes).unwrap();
        let (_, w, h) = crate::sprites::student_profile_rgba("kasa_ame").unwrap();
        assert_eq!((face.width(), face.height()), (w, h), "화면이 쓰는 자르기 그대로");
        let written = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(write_mod_face("kasa_ame").unwrap().1, generation, "같은 그림은 같은 세대");
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), written, "같은 그림은 다시 안 쓴다");
        assert!(write_mod_face("no-such-student").is_none());
    }
}

#[cfg(test)]
mod agents_view_tests {
    use super::*;

    #[test]
    fn a_backgrounded_session_is_followed_to_the_transcript_that_continues_it() {
        let dir = std::env::temp_dir().join(format!("kt-continued-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let next_sid = "ec4441cd-2e13-4fdc-85b4-ac1ecb482881";
        let old = dir.join("bfa8ce34-c96a-46e0-9ec4-e206a9a2fc66.jsonl");
        let next = dir.join(format!("{next_sid}.jsonl"));
        let rows = [
            r#"{"type":"assistant","message":{"stop_reason":"tool_use"}}"#.to_string(),
            r#"{"type":"system","subtype":"informational","content":"Backgrounding after the current tool finishes…"}"#.into(),
            r#"{"type":"last-prompt","lastPrompt":"다해줘"}"#.into(),
            format!(r#"{{"type":"continued-in","continuedInSessionId":"{next_sid}"}}"#),
        ];
        std::fs::write(&old, rows.join("\n") + "\n").unwrap();
        assert_eq!(continued_transcript(&old), None, "the continuation has not been written yet");
        std::fs::write(&next, "{}\n").unwrap();
        assert_eq!(continued_transcript(&old), Some(next.clone()));
        assert_eq!(continued_transcript(&next), None);

        let resumed = rows.join("\n") + "\n" + r#"{"type":"user","message":{"content":"계속"}}"# + "\n";
        std::fs::write(&old, resumed).unwrap();
        assert_eq!(continued_transcript(&old), None, "a conversation row after the marker keeps this transcript");

        std::fs::write(&old, r#"{"type":"continued-in","continuedInSessionId":"../../x"}"#).unwrap();
        assert_eq!(continued_transcript(&old), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn session_found_after_the_repo_folder_was_renamed() {
        // 폴더명은 claude 가 시작한 시점의 cwd 로 굳는다 — rename 하면 대화는 옛
        // 이름 폴더에 남는다. 새 cwd 로만 찾던 동안엔 살아 있는 세션의 바인딩이
        // 조용히 끊겨 다음 재시작이 빈 세션이 됐다(아사히 실측).
        let root = std::env::temp_dir().join(format!("kt-proj-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let new_cwd = std::path::Path::new("/Users/kasa/Desktop/momewomo/kasachrome");
        let old = root.join("-Users-kasa-Desktop-momewomo-chromeclaude");
        let new = root.join(project_slug(new_cwd));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap(); // rename 직후라 비어 있다
        let sid = "6fbe280f-1111-2222-3333-444455556666";
        let in_old = old.join(format!("{sid}.jsonl"));
        std::fs::write(&in_old, "{}\n").unwrap();

        assert_eq!(
            jsonl_for_session_in(&root, new_cwd, sid),
            Some(in_old.clone())
        );
        assert_eq!(
            jsonl_for_session_in(&root, new_cwd, "no-such-session"),
            None
        );

        // 새 cwd 폴더에 같은 대화가 생기면(사용자가 손수 복구) 그쪽이 이긴다 —
        // 폴백은 cwd 로 못 찾았을 때만 도는 뒷문이다.
        let in_new = new.join(format!("{sid}.jsonl"));
        std::fs::write(&in_new, "{}\n").unwrap();
        assert_eq!(
            jsonl_for_session_in(&root, new_cwd, sid),
            Some(in_new.clone())
        );

        // 폴백이 여러 폴더에서 같은 sid 를 만나도 답은 하나여야 한다 — mtime 최신.
        // (read_dir 순서에 기대면 어느 대화를 이어갈지가 실행마다 갈린다.)
        let now = std::time::SystemTime::now();
        set_mtime(&in_old, now);
        set_mtime(&in_new, now - std::time::Duration::from_secs(60));
        let other_cwd = std::path::Path::new("/nowhere");
        assert_eq!(jsonl_for_session_in(&root, other_cwd, sid), Some(in_old));
        set_mtime(
            &new.join(format!("{sid}.jsonl")),
            now + std::time::Duration::from_secs(60),
        );
        assert_eq!(jsonl_for_session_in(&root, other_cwd, sid), Some(in_new));
        std::fs::remove_dir_all(&root).ok();
    }

    fn set_mtime(p: &std::path::Path, t: std::time::SystemTime) {
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(t).unwrap();
    }

    #[test]
    fn screen_marker_sid8_finds_last_valid_marker() {
        // statusline 끝자락의 은닉 마커 — 8자리 hex 만, 마지막(최하단) 것을 취한다.
        assert_eq!(
            screen_marker_sid8("… xhigh ⟦2535079b⟧\n❯"),
            Some("2535079b".to_string())
        );
        assert_eq!(
            screen_marker_sid8("⟦11111111⟧ 이전 프레임\n새 프레임 ⟦8bed8dfc⟧"),
            Some("8bed8dfc".to_string())
        );
        // 8자 미만·비hex·닫힘 없음은 무시.
        assert_eq!(screen_marker_sid8("⟦abc⟧ ⟦zzzzzzzz⟧ ⟦12345678"), None);
        assert_eq!(screen_marker_sid8("마커 없음"), None);
    }

    #[test]
    fn stale_statusline_nudge_skips_narrow_panes() {
        assert!(!statusline_can_fit_session_marker(
            "\u{fffc}\u{fffc}\u{fffc}\u{fffc}\u{fffc} │ Opus 5 │ kshkj │ high"
        ));
        assert!(statusline_can_fit_session_marker(&format!(
            "{}\u{fffc}\u{fffc}\u{fffc}\u{fffc}\u{fffc} │ Opus 5 │ kshkj │ high",
            " ".repeat(64)
        )));
    }

    #[test]
    fn title_session_name_strips_spinner_glyphs() {
        // 실측 타이틀: 브라유 스피너 + 공백 + 세션 name (agents 뷰 pane).
        assert_eq!(
            title_session_name("⠐ 대시보드 로그인 env 문제 해결"),
            "대시보드 로그인 env 문제 해결"
        );
        assert_eq!(
            title_session_name("✻ 학생 프사 크기와 전신 모션 개선"),
            "학생 프사 크기와 전신 모션 개선"
        );
        // 스피너 없는 생 타이틀·앞뒤 공백도 name 으로 수렴.
        assert_eq!(title_session_name("  kasaterm-58 "), "kasaterm-58");
        // 전부 글리프면 빈 문자열(매칭 스킵 신호).
        assert_eq!(title_session_name("⠐⠑ "), "");
    }
}


/// 한도 자동 계정 전환의 판정부. 전부 순수 함수라 실제 인증 저장소·설정 파일을
/// 건드리지 않고 검증된다 — 이 기능의 실수는 남의 로그인을 갈아치우는 실수라
/// 로직만이라도 파일 IO 밖에서 확인할 수 있게 갈라 뒀다.
#[cfg(test)]
mod account_autoswitch_tests {
    use super::*;

    #[test]
    fn full_use_keeps_partial_accounts_and_excludes_exhausted_or_unknown_usage() {
        let remaining = [81.0, 90.0, 92.0, 100.0, f32::NAN];
        assert_eq!(remaining.into_iter().filter(|pct| account_has_capacity(*pct, 85.0)).collect::<Vec<_>>(), [81.0]);
        assert_eq!(remaining.into_iter().filter(|pct| account_has_capacity(*pct, 100.0)).collect::<Vec<_>>(), [81.0, 90.0, 92.0]);
        assert!(ACCOUNT_AUTOSWITCH_RANGE.contains(&100) && ACCOUNT_AUTOSWITCH_RANGE.contains(&87));
        assert!(!account_has_capacity(-1.0, 100.0));
    }

    #[test]
    fn rfc3339_epoch_reads_offsets_and_fractions() {
        // oauth/usage 가 실제로 주는 모양(마이크로초 + `+00:00`).
        assert_eq!(
            rfc3339_epoch("2026-07-30T11:49:59.589840+00:00"),
            Some(1785412199)
        );
        // 같은 순간을 KST 로 쓴 것 — 오프셋을 안 빼면 9시간이 어긋난다.
        assert_eq!(rfc3339_epoch("2026-07-30T20:49:59+09:00"), Some(1785412199));
        assert_eq!(rfc3339_epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339_epoch("어제"), None);
    }

    #[test]
    fn usage_pressure_takes_the_worst_window_not_the_five_hour_one() {
        // 5시간 창은 한가한데 주간이 차 있는 상태 — pill(12%)만 보면 못 넘어간다.
        let v = serde_json::json!({
            "five_hour": { "utilization": 12.0, "resets_at": "2026-07-30T11:49:59.589840+00:00" },
            "limits": [
                { "kind": "session", "percent": 12, "resets_at": "2026-07-30T11:49:59.589840+00:00" },
                { "kind": "weekly_all", "percent": 94, "resets_at": "2026-08-05T09:59:59+00:00" },
            ]
        });
        let p = usage_pressure(&v).expect("limits 가 있으면 판정된다");
        assert_eq!(p.pct, 94.0);
        assert_eq!(p.resets_at, Some(1785923999));
    }

    #[test]
    fn usage_pressure_falls_back_to_five_hour_without_limits() {
        let v = serde_json::json!({ "five_hour": { "utilization": 91.0 } });
        let p = usage_pressure(&v).expect("five_hour 만 있어도 판정된다");
        assert_eq!(p.pct, 91.0);
        assert_eq!(p.resets_at, None);
        assert_eq!(p.label, "5h");
    }

    /// 사용자 화면에서 그대로 뜬 응답(2026-08-05, 기본 슬롯 토큰으로 직접 조회).
    /// `five_hour.utilization` 이 **0.0** 인데 주간이 95% 다 — 화면이 five_hour 만
    /// 보던 탓에 한도가 코앞인데 「0%」 가 떴다. 라벨까지 재는 것은 숫자만 고치면
    /// 「5h 95%」 가 되어 5시간 창 이야기로 읽히기 때문이다.
    #[test]
    fn real_world_zero_five_hour_with_critical_weekly() {
        let v = serde_json::json!({
            "five_hour": { "utilization": 0.0, "resets_at": null },
            "limits": [
                { "group": "session", "kind": "session", "percent": 0, "resets_at": null },
                { "group": "weekly", "kind": "weekly_all", "percent": 95,
                  "resets_at": "2026-08-05T10:00:00.423760+00:00" },
                { "group": "weekly", "kind": "weekly_scoped", "percent": 11,
                  "resets_at": "2026-08-05T10:00:00.424089+00:00" },
            ]
        });
        let p = usage_pressure(&v).expect("limits 가 있으면 판정된다");
        assert_eq!(p.pct, 95.0, "화면에 뜰 숫자는 주간 95% 여야 한다");
        assert_eq!(p.label, "7d", "그게 어느 창인지도 말해야 한다");
    }

    /// `group` 이 없는(옛/축약) 항목은 창 종류를 단정하지 않는다 — `5h` 로 찍으면
    /// 주간 압박을 5시간 이야기로 오독하게 만든다.
    #[test]
    fn unknown_group_gets_a_neutral_label() {
        let v = serde_json::json!({ "limits": [{ "kind": "mystery", "percent": 42 }] });
        let p = usage_pressure(&v).expect("percent 만 있어도 판정된다");
        assert_eq!(p.pct, 42.0);
        assert_eq!(p.label, "한도");
    }

    /// 라이브에서 그대로 뜬 응답(2026-08-15) — 주간 창이 전체와 모델 스코프 둘이다.
    /// 라벨을 `group` 만으로 찍으면 하단바에 「7d 65% · 7d 74%」 로 같은 이름이 두 번
    /// 떠서 어느 쪽이 전체인지 알 수 없었다. 스코프 창은 응답의 모델명을 달아야 하고,
    /// 그 이름을 짐작하면 안 된다(계정마다 Opus/Fable 로 달랐다).
    #[test]
    fn scoped_weekly_window_carries_its_model_name() {
        let v = serde_json::json!({
            "limits": [
                { "group": "session", "kind": "session", "percent": 6 },
                { "group": "weekly", "kind": "weekly_all", "percent": 65, "scope": null },
                { "group": "weekly", "kind": "weekly_scoped", "percent": 74,
                  "scope": { "model": { "id": null, "display_name": "Fable" }, "surface": null } },
            ]
        });
        let labels: Vec<String> = usage_windows(&v).into_iter().map(|w| w.label).collect();
        assert_eq!(
            labels,
            ["5h", "7d", "7d Fable"],
            "전체 주간이 앞, 스코프 창은 모델명"
        );
        // 모델명이 안 와도 전체 주간과 같은 이름으로 합치지 않는다. 특정 모델의
        // 창이라는 사실만 말하고 모델명은 지어내지 않는다.
        let v2 = serde_json::json!({
            "limits": [{ "group": "weekly", "kind": "weekly_scoped", "percent": 74 }]
        });
        assert_eq!(usage_windows(&v2)[0].label, "7d 모델별");
    }

    fn accts(ids: &[&str]) -> Vec<ClaudeAccount> {
        ids.iter()
            .map(|i| ClaudeAccount {
                id: i.to_string(),
                label: String::new(),
            })
            .collect()
    }

    #[test]
    fn scoped_pressure_never_exhausts_unrelated_models() {
        let value = serde_json::json!({"limits":[
            {"kind":"session","group":"session","percent":12},
            {"kind":"weekly_all","group":"weekly","percent":35,"scope":null},
            {"kind":"weekly_scoped","group":"weekly","percent":100,
             "scope":{"model":{"id":null,"display_name":"Fable"},"surface":null}}
        ]});
        assert_eq!(usage_pressure(&value).unwrap().pct, 100.0);
        for models in [vec![], vec!["claude-opus-5".into()], vec!["unknown".into()]] {
            assert_eq!(usage_pressure_for_models(&value, &models).unwrap().pct, 35.0);
        }
        for model in ["claude-fable-5", "Fable 5.1 1M", "claude-fable-5-1[1m]", "fable"] {
            let pressure = usage_pressure_for_models(&value, &[model.into()]).unwrap();
            assert_eq!(pressure.pct, 100.0, "{model}");
            assert_eq!(pressure.label, "7d Fable");
        }
        assert_eq!(usage_pressure_for_models(&value, &["claude-opus-5".into(), "claude-fable-5".into()]).unwrap().pct, 100.0);
    }

    #[test]
    fn scoped_pressure_requires_explicit_model_and_scope_evidence() {
        for scope in [serde_json::Value::Null, serde_json::json!({}), serde_json::json!({"model":{}}),
            serde_json::json!({"model":{"display_name":"Fable"},"surface":"web"})] {
            let value = serde_json::json!({"limits":[{"kind":"weekly_scoped","percent":99,"scope":scope}]});
            assert_eq!(usage_pressure_for_models(&value, &["claude-fable-5".into()]), None);
        }
        let value = serde_json::json!({"limits":[{"kind":"weekly_scoped","percent":98,
            "scope":{"model":{"id":"claude-fable-5","display_name":"Opus"}}}]});
        assert_eq!(usage_pressure_for_models(&value, &["claude-opus-5".into()]), None);
        assert_eq!(usage_pressure_for_models(&value, &["claude-fable-5-1".into()]), None);
        assert_eq!(usage_pressure_for_models(&value, &["claude-fable-5[1m]".into()]).unwrap().pct, 98.0);
        let unknown = serde_json::json!({"limits":[{"kind":"mystery","percent":100}]});
        assert_eq!(usage_pressure_for_models(&unknown, &[]), None);
        let constrained = serde_json::json!({"limits":[{"kind":"weekly_all","percent":100,"scope":{"surface":"web"}}]});
        assert_eq!(usage_pressure_for_models(&constrained, &[]), None);
        let version = serde_json::json!({"limits":[{"kind":"weekly_scoped","percent":99,"scope":{"model":{"display_name":"Fable 5.1"}}}]});
        assert_eq!(usage_pressure_for_models(&version, &["claude-fable-5".into()]), None);
        assert_eq!(usage_pressure_for_models(&version, &["claude-fable-5-1[1m]".into()]).unwrap().pct, 99.0);
        let legacy = serde_json::json!({"five_hour":{"utilization":91}});
        assert_eq!(usage_pressure_for_models(&legacy, &[]).unwrap().pct, 91.0);
    }

    fn slots(rows: &[(&str, f32)]) -> Vec<(String, f32)> {
        rows.iter().map(|(id, pct)| (id.to_string(), *pct)).collect()
    }

    #[test]
    fn a_full_account_moves_to_the_highest_one_with_room() {
        let none = Default::default();
        let order = slots(&[("team", 100.0), ("icloud", 40.0), ("gmail", 10.0)]);
        assert_eq!(pick_account_by_order("team", 100.0, &order, 100.0, &none, 0), Some("icloud".into()));
        let order = slots(&[("team", 30.0), ("icloud", 100.0), ("gmail", 10.0)]);
        assert_eq!(pick_account_by_order("icloud", 100.0, &order, 100.0, &none, 0), Some("team".into()),
            "the top account with room comes first, not the next one in a rotation");
        assert_eq!(pick_account_by_order("gmail", 95.0, &slots(&[("gmail", 95.0)]), 95.0, &none, 0), None, "one login has nowhere to go");
        let order = slots(&[("team", 100.0), ("personal", 98.0), ("naver", 0.0)]);
        assert_eq!(pick_account_by_order("team", 100.0, &order, 100.0, &none, 0), Some("naver".into()),
            "an account a few points from the line fills up within minutes");
    }

    #[test]
    fn a_higher_account_with_room_waits_until_the_selected_account_reaches_the_limit() {
        let none = Default::default();
        let order = slots(&[("team", 100.0), ("naver", 54.0), ("icloud", 7.0)]);
        for usage in [7.0, 99.9, f32::NAN] {
            assert_eq!(pick_account_by_order("icloud", usage, &order, 100.0, &none, 0), None);
        }
        assert_eq!(pick_account_by_order("icloud", 100.0, &order, 100.0, &none, 0), Some("naver".into()));
        assert_eq!(pick_account_by_order("icloud", 85.0, &order, 85.0, &none, 0), Some("naver".into()));
    }

    #[test]
    fn cooled_down_slots_are_not_candidates() {
        let order = slots(&[("team", 10.0), ("icloud", 100.0), ("gmail", 20.0)]);
        let cool = std::collections::HashMap::from([("team".to_string(), 500u64)]);
        assert_eq!(pick_account_by_order("icloud", 100.0, &order, 100.0, &cool, 100), Some("gmail".into()));
        assert_eq!(pick_account_by_order("icloud", 100.0, &order, 100.0, &cool, 600), Some("team".into()));
        let cool = std::collections::HashMap::from([("team".to_string(), 500u64), ("gmail".to_string(), 500)]);
        assert_eq!(pick_account_by_order("icloud", 100.0, &order, 100.0, &cool, 100), None);
    }

    #[test]
    fn the_shared_order_comes_first_and_unproven_slots_keep_their_places() {
        let order = vec![("a-3".to_string(), "o-3".to_string()), ("a-1".to_string(), "o-1".to_string())];
        let ids = |a: &ClaudeAccount| match a.id.strip_prefix("acct-") {
            Some("4") | None => None,
            Some(n) => Some((format!("a-{n}"), format!("o-{n}"))),
        };
        let got = in_account_order(accts(&["acct-1", "acct-2", "acct-3", "acct-4"]), &order, ids);
        let got: Vec<_> = got.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(got, ["acct-3", "acct-1", "acct-2", "acct-4"]);
    }
}

// macOS(libproc)·Windows(PEB) 두 네이티브 구현만 — 나머지 unix 는 `lsof` 셸아웃이라
// 설치 여부에 결과가 달린다. Windows 를 넣는 이유는 그쪽이 가장 위험해서다: 하드코딩
// 오프셋으로 남의 주소공간을 직접 읽는 코드라, 어긋나도 예외 없이 쓰레기 경로를 낸다.
#[cfg(all(test, any(target_os = "macos", windows)))]
mod pid_cwd_tests {
    /// libproc 경로가 예전 `lsof -d cwd` 와 같은 답을 내는지 — 자기 자신에게
    /// 물어 `current_dir` 과 맞춰본다. FFI(구조체 크기·평면화한 vip_path·NUL
    /// 종료)가 어긋나면 조용히 빈 경로나 쓰레기를 내므로 여기서 잡는다.
    #[test]
    fn pid_cwd_reads_our_own_cwd() {
        let got = super::pid_cwd(std::process::id()).expect("자기 cwd 는 항상 읽힌다");
        let want = std::env::current_dir().unwrap();
        assert_eq!(got.canonicalize().unwrap(), want.canonicalize().unwrap());
    }

    /// 없는 pid 는 None — 실패를 빈 PathBuf 로 흘리면 호출부가 루트를 cwd 로 본다.
    #[test]
    fn pid_cwd_is_none_for_a_dead_pid() {
        assert_eq!(super::pid_cwd(u32::MAX - 1), None);
    }

    #[test]
    fn a_claude_above_the_app_is_not_the_panes_claude() {
        // 30 claude → 20 앱 → 10 칸 셸: 앱을 띄운 claude 는 칸의 것이 아니다.
        let launched_app = [(30, (1, true)), (20, (30, false)), (10, (20, false))].into_iter().collect();
        assert_eq!(super::claude_wrapping_shell(&launched_app, 10, 20), None);
        // 배경 세션: 앱 아래에서 claude 가 셸을 감싼다.
        let daemon = [(20, (1, false)), (30, (20, true)), (10, (30, false))].into_iter().collect();
        assert_eq!(super::claude_wrapping_shell(&daemon, 10, 20), Some(30));
    }

    #[test]
    fn only_a_running_background_session_is_attached_again() {
        let sid = "ec4441cd-2e13-4fdc-85b4-ac1ecb482881";
        let running = serde_json::json!({"id": "ec4441cd", "sessionId": sid, "kind": "background", "status": "idle"});
        for target in [sid, "ec4441cd", "EC4441CD"] {
            assert_eq!(super::live_background_id(&[running.clone()], target).as_deref(), Some("ec4441cd"));
        }
        // `--all` 이 남겨 둔 끝난 세션은 `claude attach` 가 다시 깨우므로 붙이지 않는다.
        let ended = serde_json::json!({"id": "ec4441cd", "sessionId": sid, "kind": "background"});
        assert_eq!(super::live_background_id(&[ended], sid), None);
        let interactive = serde_json::json!({"sessionId": sid, "kind": "interactive", "status": "busy"});
        assert_eq!(super::live_background_id(&[interactive], sid), None);
        assert_eq!(super::live_background_id(&[running], "0aa6c5de"), None);
    }

    #[cfg(windows)]
    #[test]
    fn peb_cwd_loses_its_trailing_separator_but_keeps_the_drive_root() {
        assert_eq!(super::trim_trailing_sep(r"C:\Users\x\"), r"C:\Users\x");
        assert_eq!(super::trim_trailing_sep(r"C:\Users\x"), r"C:\Users\x");
        assert_eq!(super::trim_trailing_sep(r"C:\"), r"C:\");
        assert_eq!(super::trim_trailing_sep(r"\\srv\share\"), r"\\srv\share");
    }

    #[test]
    fn finds_claude_below_the_pane_shell() {
        // 실측 형태: pane 셸(zsh) → claude. claude 의 자식 셸(Bash 툴)도 같이 있다.
        let table = vec![
            (100, 1, "/bin/zsh -il".to_string()),
            (
                200,
                100,
                "/Users/x/.local/bin/claude --model opus".to_string(),
            ),
            (300, 200, "/bin/zsh -c ls".to_string()),
        ];
        assert_eq!(super::claude_under(&table, 100), Some(200));
        // claude 없이 셸만 도는 pane — 인박스로 말을 걸 수 없다.
        assert_eq!(super::claude_under(&table[..1], 100), None);
    }

    #[test]
    fn a_shell_running_the_word_claude_is_not_claude() {
        // `send` 로 부팅 커맨드를 흘려보낸 직후의 셸 — 아직 claude 가 아니다.
        let table = vec![
            (100, 1, "/bin/zsh -il".to_string()),
            (
                200,
                100,
                "/bin/zsh -c cd /repo && claude --model opus".to_string(),
            ),
        ];
        assert_eq!(super::claude_under(&table, 100), None);
    }
}

#[cfg(test)]
mod head_branch_tests {
    use super::head_branch;

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git").args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// 예전 `git rev-parse --abbrev-ref HEAD` 와 같은 답 — 하위 폴더·워크트리·떨어진 HEAD·저장소 밖.
    #[test]
    fn reads_the_same_branch_git_reports() {
        let tmp = std::env::temp_dir().join(format!("kasa-head-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let repo = tmp.join("repo");
        std::fs::create_dir_all(repo.join("a/b")).unwrap();
        git(&repo, &["init", "-q", "-b", "작업/한글"]);
        git(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "x"]);
        assert_eq!(head_branch(&repo.join("a/b")).as_deref(), Some("작업/한글"));
        assert_eq!(git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]), "작업/한글");

        let wt = tmp.join("wt");
        git(&repo, &["worktree", "add", "-q", "-b", "곁가지", wt.to_str().unwrap()]);
        assert_eq!(head_branch(&wt), Some("곁가지".into()));

        git(&repo, &["checkout", "-q", "--detach"]);
        assert_eq!(head_branch(&repo), None);

        let outside = tmp.join("plain");
        std::fs::create_dir_all(&outside).unwrap();
        assert_eq!(head_branch(&outside), None);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod theme_import_tests {
    use super::*;
    use std::io::Write;

    fn tmp_root(tag: &str) -> std::path::PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p =
            std::env::temp_dir().join(format!("kasaterm-import-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// 항목 이름을 **문자열 그대로** 넣는다 — 경로로 정규화해 담으면 `..` 이
    /// 여기서 사라져 정작 시험하려던 공격 zip 을 못 만든다.
    fn make_zip(
        dir: &std::path::Path,
        name: &str,
        entries: &[(&str, &[u8])],
    ) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (n, body) in entries {
            w.start_file(*n, opts).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
        path
    }

    const ROSTER: &[u8] = r#"{"label":"시험","members":[]}"#.as_bytes();

    /// 「폴더째 압축」이 가장 흔한 형태다. 껍질을 안 벗기면
    /// `themes/<id>/<id>/theme.json` 이 되어 목록에 안 뜬다.
    #[test]
    fn folder_shell_is_stripped() {
        let root = tmp_root("shell");
        let z = make_zip(
            &root,
            "pack.zip",
            &[
                ("forest/theme.json", ROSTER),
                ("forest/sprites/idle/a-0.png", b"x"),
            ],
        );
        let id = import_theme_into(&root, &z).unwrap();
        assert_eq!(id, "forest");
        assert!(root.join("forest/theme.json").is_file());
        assert!(root.join("forest/sprites/idle/a-0.png").is_file());
        // 껍질이 한 겹 더 남지 않았는지.
        assert!(!root.join("forest/forest").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 폴더 안에서 압축한 zip 은 껍질이 없다 — 그때는 파일 이름이 id 가 된다.
    #[test]
    fn bare_zip_takes_its_filename() {
        let root = tmp_root("bare");
        let z = make_zip(
            &root,
            "music-pack.zip",
            &[("theme.json", ROSTER), ("sprites/profile/a.png", b"x")],
        );
        let id = import_theme_into(&root, &z).unwrap();
        assert_eq!(id, "music-pack");
        assert!(root.join("music-pack/theme.json").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// ★ zip slip — `..` 이 든 항목 하나로 뿌리 밖에 쓸 수 있다. 그 항목만
    /// 건너뛰지 말고 **통째로 거절**해야 반쪽 테마가 안 남는다.
    #[test]
    fn escaping_entry_rejects_the_whole_zip() {
        let root = tmp_root("slip");
        let z = make_zip(
            &root,
            "evil.zip",
            &[("theme.json", ROSTER), ("../escaped.txt", b"pwned")],
        );
        assert!(import_theme_into(&root, &z).is_err());
        // 뿌리 밖에도, 안에도 아무것도 안 남아야 한다.
        assert!(!root.parent().unwrap().join("escaped.txt").exists());
        assert!(!root.join("evil").exists());
        assert!(std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .all(|e| e.file_name() == "evil.zip"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `theme.json` 이 없는 폴더는 테마로 안 잡힌다(`active_theme_dir_in`). 그걸
    /// 그냥 풀어 두면 목록에 안 뜨는 폴더만 생기고, 사용자에겐 원인이 안 보인다.
    #[test]
    fn zip_without_roster_is_refused() {
        let root = tmp_root("noroster");
        let z = make_zip(&root, "sprites-only.zip", &[("sprites/idle/a-0.png", b"x")]);
        assert!(import_theme_into(&root, &z).is_err());
        assert!(!root.join("sprites-only").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// macOS Finder 로 압축하면 `__MACOSX/` 가 따라붙는다. 그걸 항목으로 세면
    /// 최상위가 둘이 되어 껍질 판정이 깨진다.
    #[test]
    fn macos_resource_fork_does_not_break_shell_detection() {
        let root = tmp_root("macosx");
        let z = make_zip(
            &root,
            "pack.zip",
            &[
                ("lakeside/theme.json", ROSTER),
                ("__MACOSX/lakeside/._theme.json", b"junk"),
                ("lakeside/.DS_Store", b"junk"),
            ],
        );
        let id = import_theme_into(&root, &z).unwrap();
        assert_eq!(id, "lakeside");
        assert!(root.join("lakeside/theme.json").is_file());
        assert!(!root.join("lakeside/__MACOSX").exists());
        assert!(!root.join("__MACOSX").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 같은 이름을 다시 가져오면 **덮지 않고** 옛것을 `_trash` 로 물린다 —
    /// 손수 고쳐 둔 테마를 드롭 한 번으로 잃으면 되돌릴 방법이 없다.
    #[test]
    fn reimport_parks_the_old_one_in_trash() {
        let root = tmp_root("replace");
        let z = make_zip(&root, "pack.zip", &[("orchard/theme.json", ROSTER)]);
        import_theme_into(&root, &z).unwrap();
        // 사용자가 고쳐 둔 흔적.
        std::fs::write(root.join("orchard/mine.txt"), b"hand-edited").unwrap();

        let id = import_theme_into(&root, &z).unwrap();
        assert_eq!(id, "orchard");
        assert!(root.join("orchard/theme.json").is_file());
        // 새로 온 것에는 그 흔적이 없고,
        assert!(!root.join("orchard/mine.txt").exists());
        // 옛것은 살아서 `_trash` 에 있다.
        assert!(root.join("_trash/orchard/mine.txt").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}

fn window_member_rects(surfaces: &[String], rects: Vec<PaneRect>) -> Vec<PaneRect> {
    // Internal room markers become %0 in the numeric tmux layout adapter. They
    // must not overwrite a real %0 pane's geometry in another room.
    rects.into_iter().filter(|rect| surfaces.contains(&rect.surface_id)).collect()
}

/// tmux 배치 트리의 leaf 들을 창 대비 백분율 사각형으로 — 미니맵·`layout` 명령이 같이 쓴다.
/// 크기가 0 인 배치는 빈 목록.
/// 소환 관계 짝(자식 키, 부모 키) 파일. 격리 앱은 collab 루트 아래로.
fn spawner_file() -> std::path::PathBuf {
    kasa_socket::isolated_collab_root()
        .or_else(|| kasa_socket::home_dir().map(|h| h.join(".config/kasaterm")))
        .unwrap_or_else(std::env::temp_dir)
        .join("spawned-by.json")
}

const SPAWNER_PAIRS_MAX: usize = 512;

fn read_spawner_pairs(path: &std::path::Path) -> Vec<(String, String)> {
    std::fs::read_to_string(path).ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// 같은 자식은 새 부모로 덮고, 오래된 것부터 버려 `SPAWNER_PAIRS_MAX` 를 넘지 않는다.
fn remember_spawner_pair(pairs: &mut Vec<(String, String)>, pair: (String, String)) {
    pairs.retain(|(child, _)| *child != pair.0);
    pairs.push(pair);
    let over = pairs.len().saturating_sub(SPAWNER_PAIRS_MAX);
    pairs.drain(..over);
}

fn write_spawner_pairs(path: &std::path::Path, pairs: &[(String, String)]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if serde_json::to_vec(pairs).ok().is_some_and(|bytes| std::fs::write(&tmp, bytes).is_ok()) {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// 칸에 사람이 읽는 행·열(1부터)을 단다 — 위 가장자리가 같은 칸끼리 한 행, 행 안에서는 왼쪽부터.
fn where_cells(rects: &[PaneRect]) -> Vec<(PaneRect, usize, usize)> {
    let mut tops: Vec<u16> = rects.iter().map(|r| r.y).collect();
    tops.sort_unstable();
    tops.dedup();
    let mut cells: Vec<_> = rects.iter().map(|r| {
        let row = tops.iter().position(|y| *y == r.y).unwrap_or(0) + 1;
        let col = rects.iter().filter(|o| o.y == r.y && o.x < r.x).count() + 1;
        (r.clone(), row, col)
    }).collect();
    cells.sort_by_key(|(_, row, col)| (*row, *col));
    cells
}

fn where_kind(content: &crate::PaneContent) -> &'static str {
    match content {
        crate::PaneContent::Terminal(_) => "terminal",
        crate::PaneContent::Web(_) => "web",
        crate::PaneContent::Screen(_) => "screen",
        crate::PaneContent::Markdown(_) => "doc",
        crate::PaneContent::Image(_) => "image",
        crate::PaneContent::SharedRooms => "shared-rooms",
    }
}

fn rects_of(layout: &Layout) -> Vec<PaneRect> {
    let (_, _, tw, th) = layout.rect();
    if tw == 0 || th == 0 {
        return Vec::new();
    }
    // round(v/total * 100); total 은 위에서 0 이 아님을 확인했다.
    let pct = |v: u16, total: u16| -> u16 { ((v as u32 * 100 + total as u32 / 2) / total as u32) as u16 };
    layout
        .leaves()
        .into_iter()
        .filter_map(|leaf| {
            let Layout::Pane { id, x, y, w, h } = leaf else {
                return None; // leaves() 는 Pane 노드만 준다
            };
            Some(PaneRect {
                surface_id: format!("%{id}"),
                x: pct(*x, tw),
                y: pct(*y, th),
                w: pct(*w, tw),
                h: pct(*h, th),
                ..Default::default()
            })
        })
        .collect()
}

#[cfg(test)]
mod window_geometry_tests {
    use super::*;

    #[test]
    fn internal_room_cannot_replace_real_pane_zero_geometry() {
        let source = kasa_pty::PtyLayout::Split {
            dir: kasa_pty::SplitDir::Vertical,
            ratio: 0.5,
            a: Box::new(kasa_pty::PtyLayout::single("%8")),
            b: Box::new(kasa_pty::PtyLayout::single("%0")),
        };
        let real = window_member_rects(
            &["%8".into(), "%0".into()],
            rects_of(&source.to_tmux_layout(100, 100)),
        );
        for kind in crate::internal_room::InternalRoomKind::ALL {
            let marker = kind.pane_id();
            let ghost = rects_of(&kasa_pty::PtyLayout::single(marker).to_tmux_layout(100, 100));
            assert_eq!(ghost[0].surface_id, "%0");
            assert!(window_member_rects(&[marker.into()], ghost).is_empty());
        }
        assert_eq!(real.len(), 2);
        let bottom = real.iter().find(|r| r.surface_id == "%0").unwrap();
        assert_eq!((bottom.x, bottom.y, bottom.w, bottom.h), (0, 50, 100, 50));
        let cells = real.into_iter().map(|r| (r.surface_id, [
            r.x as f32 / 100.0, r.y as f32 / 100.0,
            r.w as f32 / 100.0, r.h as f32 / 100.0,
        ])).collect::<Vec<_>>();
        assert!(matches!(crate::layout::layout_from_rects(&cells),
            Some(kasa_pty::PtyLayout::Split { dir: kasa_pty::SplitDir::Vertical, .. })));
    }
}

#[cfg(test)]
mod codex_repair_tests {
    use super::codex_repair_thread_paths_at;

    #[test]
    fn 죽은_shim_경로만_실체_자리로_옮긴다() {
        let dir = std::env::temp_dir().join(format!("kasaterm-codex-repair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let day = ["2026", "09", "08"].iter().fold(dir.join("sessions"), |p, c| p.join(c));
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join("rollout-a.jsonl"), "x").unwrap();
        std::fs::write(day.join("rollout-w.jsonl"), "w").unwrap();
        let alive = dir.join("alive").join("sessions");
        std::fs::create_dir_all(&alive).unwrap();
        std::fs::write(alive.join("rollout-b.jsonl"), "y").unwrap();
        let db = dir.join("state.sqlite");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL)").unwrap();
        // codex 는 제 OS 구분자로 적는다 — 맥·리눅스의 `/`, Windows 의 `\`. 어느 OS 의 앱이 읽든 둘 다 고친다.
        let dead = "/tmp/kasaterm-shim-1/codex-home-%3/sessions/2026/09/08/rollout-a.jsonl";
        let dead_win = r"C:\Users\x\AppData\Local\Temp\kasaterm-shim-7\codex-home-%5\sessions\2026\09\08\rollout-w.jsonl";
        // 실재하는 경로는 이름에 shim 이 들어도 안 건드린다.
        let live_real = alive.join("rollout-b.jsonl").to_string_lossy().into_owned();
        let gone = "/tmp/kasaterm-shim-2/codex-home-%4/sessions/2026/09/08/rollout-none.jsonl";
        let escape = r"C:\Temp\kasaterm-shim-8\codex-home-%6\sessions\..\state.sqlite";
        // 드라이브 성분 — Windows 에서 통째 `join` 이면 `C:\Windows\win.ini` 로 바뀌어 실재한다.
        let drive = "/tmp/kasaterm-shim-9/codex-home-%7/sessions/C:/Windows/win.ini";
        // 콜론 이름 — 맥에선 실제 파일 이름, Windows 에선 rollout-s.jsonl 의 대체 스트림이 된다.
        let _ = std::fs::write(day.join("rollout-s.jsonl:ads"), "s");
        let stream = "/tmp/kasaterm-shim-9/codex-home-%7/sessions/2026/09/08/rollout-s.jsonl:ads";
        conn.execute(
            "INSERT INTO threads VALUES ('a', ?1), ('w', ?2), ('b', ?3), ('c', ?4), ('e', ?5), ('d', ?6), ('s', ?7)",
            rusqlite::params![dead, dead_win, live_real, gone, escape, drive, stream],
        ).unwrap();
        drop(conn);
        assert_eq!(codex_repair_thread_paths_at(&db, &dir.join("sessions")), 2);
        let conn = rusqlite::Connection::open(&db).unwrap();
        let row = |id: &'static str| -> String {
            conn.query_row("SELECT rollout_path FROM threads WHERE id=?1", [id], |r| r.get(0)).unwrap()
        };
        assert_eq!(row("a"), day.join("rollout-a.jsonl").to_string_lossy());
        assert_eq!(row("w"), day.join("rollout-w.jsonl").to_string_lossy());
        assert_eq!(row("b"), live_real, "실재하는 경로는 그대로");
        assert_eq!(row("c"), gone, "실체가 없으면 손대지 않는다");
        assert_eq!(row("e"), escape, "sessions 밖을 가리키는 꼬리는 버린다");
        assert_eq!(row("d"), drive, "드라이브 성분은 기준을 바꾸니 버린다");
        assert_eq!(row("s"), stream, "대체 스트림 꼴 콜론 이름은 버린다");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollout_tail_takes_only_plain_names_under_sessions() {
        use super::shim_rollout_tail;
        let tail = |p: &str| shim_rollout_tail(p).map(|t| t.join("|"));
        assert_eq!(tail("/tmp/kasaterm-shim-1/h/sessions/2026/09/08/r.jsonl").as_deref(), Some("2026|09|08|r.jsonl"));
        assert_eq!(tail(r"C:\T\kasaterm-shim-1\h\sessions\2026\09\08\r.jsonl").as_deref(), Some("2026|09|08|r.jsonl"));
        for bad in [
            "/tmp/kasaterm-shim-1/h/sessions/C:/Windows/win.ini",
            r"C:\T\kasaterm-shim-1\h\sessions\C:\Windows\win.ini",
            "/tmp/kasaterm-shim-1/h/sessions/2026/r.jsonl:stream",
            "/tmp/kasaterm-shim-1/h/sessions/../state.sqlite",
            "/tmp/kasaterm-shim-1/h/sessions/./r.jsonl",
            "/tmp/kasaterm-shim-1/h/sessions//r.jsonl",
            "/tmp/kasaterm-shim-1/h/sessions/",
            "/tmp/kasaterm-shim-1/h/sessions",
            "/tmp/h/sessions/2026/r.jsonl",
        ] {
            assert_eq!(tail(bad), None, "{bad}");
        }
    }
}
