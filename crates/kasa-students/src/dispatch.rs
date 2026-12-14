//! 학생 자동 호출 — 일감 큐를 보고 빈 학생에게 배정하고, 없으면 새로 부른다.
//!
//! 판단이 2층인 이유: "몇 명을 부를지"는 절대 어겨선 안 되는 금지선(동시 상한·파일
//! 충돌·증식)과, 정답이 없는 취향(이 지시가 독립적으로 쪼개지나)이 섞여 있다. 앞은
//! 코드가 결정론적으로 지키고(층1), 뒤만 LLM 에 묻는다(층2, `plan_tasks`). 층2 가
//! 죽어도 층1 만으로 동작한다 — 그때는 지시 전체가 작업 1개다.
//!
//! 호출 수는 판단이 아니라 계산으로 나온다:
//!   필요 인원 = 실행 가능한 독립 작업 수 − 지금 비어 있는 자기 학생 수
//!   스폰 수  = clamp(필요 인원, 0, 상한 − 현재 자기 학생 수)
//! 그래서 일감이 1개면 아무도 부르지 않고, 파일이 겹치면 재우고, 상한이면 대기한다.
//!
//! **자기 학생만 부린다**: 선생님이 직접 쓰는 pane 에 지시를 주입하면 대화 중인 화면을
//! 덮어쓰는 사고가 된다. 그래서 디스패처는 `dispatch-state.json` 에 자기가 스폰한
//! surface 만 적어 두고 그 안에서만 배정한다.

use kasa_agents::claude_bin;
use anyhow::Result;
use kasa_acp::runner::RunnerStatus;
use kasa_socket::backend::{Backend, PaneActivity};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// 큐·상태 파일을 읽고 쓰는 사이에 다른 요청이 끼어들면 갱신이 사라진다(read-modify-write).
/// 파일 하나에 프로세스 하나라 프로세스 내 락으로 충분하다.
static STORE_LOCK: Mutex<()> = Mutex::new(());

// ── 저장 모델 ────────────────────────────────────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct QueueTask {
    pub id: String,
    /// 학생에게 그대로 주입할 지시문.
    pub brief: String,
    /// 이 작업이 만질 파일 추정 — 충돌 검사의 유일한 근거. 비면 충돌 검사를 못 해
    /// 병렬 배정 대상에서 빠진다(안전 우선).
    #[serde(default)]
    pub files_hint: Vec<String>,
    /// pending | assigned | done | failed
    pub status: String,
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub character: String,
    /// 선행 작업 id — 전부 done 이어야 실행 가능.
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// 0 = 선생님 지시에서 나온 것, 1+ = 학생이 만든 것. 1 이상은 새 학생을 못 부른다
    /// (학생이 학생을 부르면 지수로 증식한다).
    #[serde(default)]
    pub depth: u8,
    /// light | heavy — 모델 티어 선택에만 쓴다.
    #[serde(default)]
    pub weight: String,
    /// 이 작업을 만든 지시 원문(추적용).
    #[serde(default)]
    pub origin: String,
    /// 작업 레포 절대경로. split 은 **그때 활성 pane** 의 cwd 를 물려받아, 다른 창을
    /// 보고 있었다면 학생이 엉뚱한 레포에서 뜬다(실측: kasaterm 지시인데 mission-control
    /// 에서 부팅됐다). 그래서 지시를 받은 시점의 경로를 작업에 새겨 두고 스폰할 때 cd 한다.
    #[serde(default)]
    pub cwd: String,
    /// 완료 보고를 받을 pane(`%N`). 비면 보고 지시를 붙이지 않는다 — 웹 작업공간 처럼
    /// pane 이 아닌 곳에서 낸 지시는 받을 주소가 없다.
    #[serde(default)]
    pub report_to: String,
    /// 배정 시도 횟수. pane 은 떴는데 claude 가 안 올라오는 경우(런처 실패·키 만료·
    /// 셸 에러)를 세어 `max_attempts` 에서 접는다 — 이게 없으면 되돌리기와 재스폰이
    /// 영원히 반복되며 pane 만 쌓인다.
    #[serde(default)]
    pub attempts: u8,
    /// 수확한 보고(그 학생의 마지막 답변). `failed` 면 접은 사유.
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub created_ts: f64,
    #[serde(default)]
    pub updated_ts: f64,
    /// 배정 시각 — 이 시각 직후엔 claude 가 아직 부팅 중이라 idle 로 보인다. 유예
    /// (`settle_sec`) 안에서는 수확 판정을 하지 않는다.
    #[serde(default)]
    pub assigned_ts: f64,
    /// ACP 학생에게 준 작업이면 그 runner 의 몇 번째 턴이 이 작업인가. 상태 파일의 `turn` 이
    /// 여기에 닿고 쉬면 끝난 것이다. 0 = TUI 학생(board 로 판정).
    #[serde(default)]
    pub acp_turn: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct DispatchConfig {
    /// 꺼져 있으면 큐만 쌓이고 아무도 부르지 않는다. 처음 들어가는 기능이라 기본 OFF —
    /// 켜는 순간부터는 상한 안에서 선생님 확인 없이 자유롭게 부른다.
    #[serde(default)]
    pub enabled: bool,
    /// 디스패처가 동시에 거느릴 수 있는 자기 학생 수.
    #[serde(default = "d_max_students")]
    pub max_students: usize,
    /// 몇 tick 연속 idle 이어야 "정말 끝났다"로 보는지. `agents --json` 상태가 2초
    /// 캐시라 한 번의 idle 은 방금 배정한 학생일 수도 있다.
    #[serde(default = "d_idle_ticks")]
    pub idle_ticks: u8,
    /// 배정 후 이 시간 안에는 수확 판정을 미룬다(claude 부팅 + 첫 턴 시작 유예).
    #[serde(default = "d_settle_sec")]
    pub settle_sec: f64,
    /// 컨텍스트를 이 % 이상 쓴 학생에겐 새 일을 주지 않는다.
    #[serde(default = "d_ctx_cap")]
    pub context_cap: u8,
    /// 층2 판단기 모델. 판단은 짧아 가벼운 티어로 충분하다.
    #[serde(default = "d_planner_model")]
    pub planner_model: String,
    /// pane 은 떴는데 claude 가 올라오지 않을 때 몇 번까지 다시 시도할지.
    #[serde(default = "d_max_attempts")]
    pub max_attempts: u8,
    /// heavy 작업 학생 모델. 빈 값 = 사용자 기본 모델.
    #[serde(default)]
    pub heavy_model: String,
    /// light 작업 학생 모델. 빈 값 = 사용자 기본 모델.
    #[serde(default)]
    pub light_model: String,
    /// 학생을 띄울 때 `claude` 앞에 끼울 래퍼 — 가볍고 급한 일은 싸고 빠른 백엔드로
    /// 돌리려는 것(사용자). `"glm"` 이면 `glm claude '<브리프>'` 가 되고, 그 셸 함수가
    /// 게이트웨이 env 와 모델을 스스로 세팅한다. 래퍼가 모델을 강제하므로 이때
    /// `*_model` 은 붙이지 않는다(두 지정이 싸운다).
    #[serde(default)]
    pub heavy_launcher: String,
    #[serde(default)]
    pub light_launcher: String,
    /// 스폰할 때 돌려 쓸 캐릭터 이름. 비면 `characters.json` 순서를 따른다.
    #[serde(default)]
    pub characters: Vec<String>,
    /// 새 학생을 어떻게 띄우나. `"acp"`(기본) = 칸에 ACP runner(`kasa-acp run`, docs/acp.md),
    /// `"tui"` = 칸에 TUI(`claude '<브리프>'`). acp 학생은 board 를 짐작하지 않고 runner 상태 파일로
    /// 수확하고, 지시는 칸 입력 대신 inbox 파일로 준다.
    #[serde(default = "d_runtime")]
    pub runtime: String,
    /// 새 학생의 하네스(`claude`·`codex`). 빈 값은 로그인된 전체 계정의 사용량으로 선택한다.
    #[serde(default)]
    pub acp_harness: String,
    /// runtime=acp 의 세션 모드(claude `acceptEdits`·`bypassPermissions`, codex `agent`·`agent-full-access`).
    /// 빈 값이면 TUI 학생과 같게 둔다 — claude 는 그 기기 사용자 설정, codex 는 칸 shim 처럼 샌드박스 없이
    /// (`agent-full-access`). 그래도 오는 권한 요청은 칸에서 사람에게 묻는다.
    #[serde(default)]
    pub acp_mode: String,
}

fn d_max_students() -> usize {
    4
}
fn d_idle_ticks() -> u8 {
    2
}
fn d_settle_sec() -> f64 {
    45.0
}
fn d_ctx_cap() -> u8 {
    85
}
fn d_planner_model() -> String {
    "sonnet".into()
}
fn d_max_attempts() -> u8 {
    2
}
fn d_runtime() -> String {
    "acp".into()
}

impl Default for DispatchConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_students: d_max_students(),
            idle_ticks: d_idle_ticks(),
            settle_sec: d_settle_sec(),
            context_cap: d_ctx_cap(),
            planner_model: d_planner_model(),
            max_attempts: d_max_attempts(),
            heavy_model: String::new(),
            light_model: String::new(),
            heavy_launcher: String::new(),
            light_launcher: String::new(),
            characters: Vec::new(),
            runtime: d_runtime(),
            acp_harness: String::new(),
            acp_mode: String::new(),
        }
    }
}

/// 디스패처가 스폰한 학생 명부 — 이 목록 밖의 pane 은 건드리지 않는다.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct DispatchState {
    #[serde(default)]
    pub students: Vec<OwnedStudent>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct OwnedStudent {
    pub surface: String,
    #[serde(default)]
    pub character: String,
    #[serde(default)]
    pub spawned_ts: f64,
    /// ACP runner 학생이면 상태·inbox 파일 이름(`acp/<key>.status.json`·`acp/<key>.inbox`). 빈 값 = TUI 학생.
    #[serde(default)]
    pub acp: String,
}

// ── 파일 IO ──────────────────────────────────────────────────────────────────

/// 큐·명부를 둘 디렉터리. `KASATERM_DISPATCH_DIR` 로 갈아탈 수 있어야 하는 이유:
/// 검증용 인스턴스를 하나 더 띄우면 그 부팅이 라이브의 학생 명부를 리셋하고 배정을
/// 되돌린다(파일 하나를 두 프로세스가 소유하는 셈). 헤드리스 검증은 이 env 로 격리한다.
fn cfg_dir() -> Option<std::path::PathBuf> {
    if let Ok(d) = std::env::var("KASATERM_DISPATCH_DIR") {
        if !d.is_empty() {
            return Some(std::path::PathBuf::from(d));
        }
    }
    let home = kasa_socket::home_var().ok()?;
    Some(std::path::PathBuf::from(home).join(".config/kasaterm"))
}

fn queue_path() -> Option<std::path::PathBuf> {
    Some(cfg_dir()?.join("queue.json"))
}

fn config_path() -> Option<std::path::PathBuf> {
    Some(cfg_dir()?.join("dispatch.json"))
}

fn state_path() -> Option<std::path::PathBuf> {
    Some(cfg_dir()?.join("dispatch-state.json"))
}

fn acp_status_path(key: &str) -> Option<std::path::PathBuf> {
    Some(cfg_dir()?.join("acp").join(format!("{key}.status.json")))
}

fn acp_inbox_path(key: &str) -> Option<std::path::PathBuf> {
    Some(cfg_dir()?.join("acp").join(format!("{key}.inbox")))
}

/// tmp + rename — 강제종료가 큐 파일을 반쯤 쓴 상태로 남기면 다음 부팅에 전부 잃는다.
fn write_json<T: serde::Serialize>(path: &std::path::Path, val: &T) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let Ok(s) = serde_json::to_string_pretty(val) else { return };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn read_json<T: serde::de::DeserializeOwned + Default>(path: Option<std::path::PathBuf>) -> T {
    let Some(p) = path else { return T::default() };
    let Ok(s) = std::fs::read_to_string(&p) else { return T::default() };
    serde_json::from_str(&s).unwrap_or_default()
}

pub fn read_queue() -> Vec<QueueTask> {
    read_json(queue_path())
}

fn write_queue(items: &[QueueTask]) {
    if let Some(p) = queue_path() {
        write_json(&p, &items);
    }
}

pub fn read_config() -> DispatchConfig {
    let Some(p) = config_path() else { return DispatchConfig::default() };
    let Ok(s) = std::fs::read_to_string(&p) else { return DispatchConfig::default() };
    serde_json::from_str(&s).unwrap_or_default()
}

pub fn write_config(cfg: &DispatchConfig) {
    if let Some(p) = config_path() {
        write_json(&p, cfg);
    }
}

fn read_state() -> DispatchState {
    read_json(state_path())
}

fn write_state(st: &DispatchState) {
    if let Some(p) = state_path() {
        write_json(&p, st);
    }
}

pub fn now_unix() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn new_id(seed: usize) -> String {
    format!("{:08x}{:02x}", (now_unix() * 1000.0) as u64 & 0xffff_ffff, seed & 0xff)
}

// ── 큐 조작 ──────────────────────────────────────────────────────────────────

/// 작업을 큐에 넣는다. `depends_on` 의 임시 인덱스 참조(`#0`,`#1`)를 실제 id 로 바꾼다 —
/// 판단기는 아직 발급되지 않은 id 를 알 수 없어 자기 목록 안 위치로만 의존을 말한다.
pub fn push_tasks(mut tasks: Vec<QueueTask>) -> Vec<String> {
    let _g = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let now = now_unix();
    let ids: Vec<String> = (0..tasks.len()).map(new_id).collect();
    for (i, t) in tasks.iter_mut().enumerate() {
        t.id = ids[i].clone();
        t.status = "pending".into();
        t.created_ts = now;
        t.updated_ts = now;
        t.depends_on = t
            .depends_on
            .iter()
            .map(|d| match d.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()) {
                Some(idx) if idx < ids.len() => ids[idx].clone(),
                _ => d.clone(),
            })
            .collect();
    }
    let mut q = read_queue();
    q.extend(tasks);
    write_queue(&q);
    ids
}

pub fn delete_task(id: &str) -> bool {
    let _g = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut q = read_queue();
    let before = q.len();
    q.retain(|t| t.id != id);
    write_queue(&q);
    before != q.len()
}

/// 부팅 시 정리 — 재시작하면 surface id 가 새로 발급돼 옛 배정은 존재하지 않는 pane 을
/// 가리킨다. 그대로 두면 영원히 수확되지 않는 유령 배정이 된다.
///
/// 되돌릴 배정이 없으면 아무 파일도 만들지 않는다 — 큐를 쓰지 않는 사람의 설정 폴더에
/// 빈 파일을 남기지 않고, 검증 인스턴스가 떠도 라이브 명부를 건드리지 않는다.
pub fn reset_on_boot() {
    let _g = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut q = read_queue();
    let mut changed = false;
    for t in q.iter_mut().filter(|t| t.status == "assigned") {
        t.status = "pending".into();
        t.surface.clear();
        t.character.clear();
        t.assigned_ts = 0.0;
        t.acp_turn = 0;
        t.updated_ts = now_unix();
        changed = true;
    }
    if changed {
        write_queue(&q);
        write_state(&DispatchState::default());
    }
}

// ── 층1: 결정론 게이트 ───────────────────────────────────────────────────────

fn is_idle(row: &PaneActivity) -> bool {
    row.status == "idle"
}

/// 이 작업이 지금 실행 가능한가 — 선행 작업이 모두 done.
fn deps_clear(t: &QueueTask, q: &[QueueTask]) -> bool {
    t.depends_on.iter().all(|d| {
        q.iter()
            .find(|x| &x.id == d)
            .map(|x| x.status == "done")
            .unwrap_or(true) // 사라진 선행은 막지 않는다(수동 삭제)
    })
}

fn norm_path(p: &str) -> String {
    p.trim().trim_start_matches("./").to_string()
}

/// 파일 충돌 — 겹치면 병렬로 못 돌린다. 이 레포는 `main.rs` 의 `struct App` 처럼
/// 서로 다른 기능이 같은 정의를 건드리는 지점이 있어 실제로 git 충돌이 난다.
fn collides(files: &[String], busy: &HashSet<String>) -> bool {
    files.iter().any(|f| busy.contains(&norm_path(f)))
}

// ── 디스패처 ─────────────────────────────────────────────────────────────────

/// idle 연속 카운트 — tick 사이에 유지해야 해서 루프가 소유한다.
#[derive(Default)]
pub struct DispatchRuntime {
    idle_streak: HashMap<String, u8>,
    /// 캐릭터 순환 커서.
    cursor: usize,
}

/// 한 tick 에 할 일. 판단(`decide`)과 실행(PTY·스폰)을 갈라 두면 판단을 파일도 터미널도
/// 없이 검증할 수 있다 — 이 로직은 잘못 돌면 학생을 이중으로 부르거나 남의 화면을
/// 덮어쓰는 종류라, 눈으로 확인하는 것 말고 테스트가 필요하다.
/// 인박스로 말을 걸 수 있는 pane 의 좌표 — `teams/<team>/inboxes/<agent>.json`.
/// board 가 pane 프로세스 env 에서 실측한 값만 담는다(이름 규칙 추측 금지 — 어긋나면
/// 고아 인박스가 되고 지시가 조용히 사라진다).
#[derive(Debug, PartialEq, Clone)]
pub struct InboxAddr {
    pub team: String,
    pub agent: String,
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    /// 끝났다 — 그 학생의 마지막 답변을 결과로 걷는다.
    Harvest { idx: usize, result: String },
    /// 다시 대기열로. `close_pane` 이면 그 pane 도 치운다 — claude 가 올라오지 않은
    /// 껍데기 pane 을 남겨 두면 화면만 쌓인다.
    Requeue { idx: usize, close_pane: bool },
    /// 몇 번 시도해도 학생이 올라오지 않아 접는다. 조용히 반복하는 것보다 큐에
    /// 실패로 남는 게 낫다(선생님이 `GET /tasks` 에서 사유를 본다).
    Fail { idx: usize, reason: String },
    /// 이미 도는 자기 학생에게 지시를 준다. `inbox` 가 있으면 인박스로(SendMessage 와
    /// 같은 경로), 없으면 입력창 주입으로 — 후자는 상대가 타이핑 중이면 섞인다.
    AssignExisting {
        idx: usize,
        surface: String,
        character: String,
        inbox: Option<InboxAddr>,
    },
    /// 새 학생을 부른다(브리프를 부팅 인자로 싣는다).
    SpawnFor { idx: usize, character: String },
    /// runner 가 끝나 셸만 남은 자기 ACP 학생 — 칸을 치우고 명부에서 뺀다.
    Retire { surface: String },
}

/// 순수 판단 — 큐·board·명부·설정·idle 연속 카운트를 보고 무엇을 할지만 정한다.
/// 아무것도 쓰지 않고 아무것도 호출하지 않는다.
///
/// `live_panes` 와 `board` 는 다른 것이고, 섞으면 학생이 무한 증식한다. board 는
/// **claude 가 도는 pane** 만 담는다(transcript 가 근거) — 방금 스폰해 셸만 뜬 pane 은
/// 없다. 그래서 board 로 "pane 이 사라졌다"를 판정하면 부팅 중인 학생을 죽은 것으로
/// 보고 되돌리고, 명부에서도 빼 상한을 우회한 뒤 또 부른다. 실제 pane 목록은
/// `list_surfaces()` 가 정본이다.
#[allow(clippy::too_many_arguments)]
pub fn decide(
    q: &[QueueTask],
    board: &[PaneActivity],
    live_panes: &HashSet<String>,
    state: &DispatchState,
    cfg: &DispatchConfig,
    streak: &HashMap<String, u8>,
    acp: &HashMap<String, RunnerStatus>,
    now: f64,
    cursor: &mut usize,
) -> Vec<Decision> {
    let by_surface: HashMap<&str, &PaneActivity> =
        board.iter().map(|r| (r.surface_id.as_str(), r)).collect();
    let mut out = Vec::new();

    // ── 수확 ── 배정 앞에 둔다: 방금 끝난 학생이 같은 tick 에 다음 일을 받게.
    let mut freed: HashSet<String> = HashSet::new();
    for (i, t) in q.iter().enumerate().filter(|(_, t)| t.status == "assigned") {
        // pane 자체가 없다 = 선생님이 닫았다. 결과를 못 봤으니 done 이 아니고, 치울 것도 없다.
        if !live_panes.contains(&t.surface) {
            out.push(Decision::Requeue { idx: i, close_pane: false });
            continue;
        }
        // ACP 학생은 runner 가 쓴 상태가 정본이다 — 유예·idle 연속을 기다리지 않는다. 상태가 아직
        // 없으면(runner 부팅 중이거나 못 떴다) 아래 board 판정의 유예·재시도로 간다.
        if let Some(st) = acp.get(t.surface.as_str()).filter(|_| t.acp_turn > 0) {
            let reached = st.turn >= t.acp_turn;
            match st.state.as_str() {
                "idle" if reached => {
                    out.push(Decision::Harvest { idx: i, result: st.answer.clone() });
                    freed.insert(t.surface.clone());
                }
                "exited" if reached && st.stop.as_deref() == Some("end_turn") => {
                    out.push(Decision::Harvest { idx: i, result: st.answer.clone() });
                }
                "exited" => {
                    let why = st.error.clone().or_else(|| st.stop.clone()).unwrap_or_else(|| "turn not finished".into());
                    out.push(Decision::Fail { idx: i, reason: format!("ACP runner 가 끝났다: {why}") });
                }
                _ => {}
            }
            continue;
        }
        match by_surface.get(t.surface.as_str()) {
            Some(row) => {
                if now - t.assigned_ts < cfg.settle_sec {
                    continue; // 부팅 유예 — 아직 idle 로 보이는 게 정상이다
                }
                if streak.get(t.surface.as_str()).copied().unwrap_or(0) >= cfg.idle_ticks {
                    out.push(Decision::Harvest { idx: i, result: row.last_reply.clone() });
                    freed.insert(t.surface.clone());
                }
            }
            // pane 은 살아 있는데 claude 가 안 보인다 — 부팅 중이거나, 부팅에 실패했다
            // (런처 없음·키 만료·셸 에러). 유예를 넘겼으면 실패로 취급하고 껍데기를 치운다.
            None => {
                if now - t.assigned_ts < cfg.settle_sec {
                    continue;
                }
                if t.attempts + 1 >= cfg.max_attempts.max(1) {
                    out.push(Decision::Fail {
                        idx: i,
                        reason: format!("캐릭터가 올라오지 않았다({}회 시도)", t.attempts + 1),
                    });
                } else {
                    out.push(Decision::Requeue { idx: i, close_pane: true });
                }
            }
        }
    }

    // ── 금지선 ── 진행 중 작업이 잡은 파일 + 남이 지금 만지는 파일.
    // 후자를 넣는 이유: 선생님이 직접 고치는 파일에 학생을 붙이면 그것도 충돌이다.
    let mut busy: HashSet<String> = HashSet::new();
    for t in q.iter().filter(|t| t.status == "assigned") {
        if freed.contains(&t.surface) {
            continue; // 이번 tick 에 끝난 작업의 파일은 이미 풀렸다
        }
        busy.extend(t.files_hint.iter().map(|f| norm_path(f)));
    }
    for row in board.iter().filter(|r| !is_idle(r)) {
        busy.extend(row.files.iter().map(|f| norm_path(f)));
        busy.extend(row.changed_files.iter().map(|f| norm_path(f)));
    }

    // ── 쓸 수 있는 자기 학생 ── idle 이 충분히 이어졌고 컨텍스트 여유가 있는 것.
    let mut free: Vec<String> = state
        .students
        .iter()
        .filter(|s| {
            let Some(row) = by_surface.get(s.surface.as_str()) else { return false };
            let held = q
                .iter()
                .any(|t| t.status == "assigned" && t.surface == s.surface && !freed.contains(&t.surface));
            // ACP 학생의 idle 은 runner 가 직접 쓴 사실이라 연속 확인이 필요 없다.
            let settled = match acp.get(s.surface.as_str()) {
                Some(st) => st.state == "idle",
                None => is_idle(row) && streak.get(s.surface.as_str()).copied().unwrap_or(0) >= cfg.idle_ticks,
            };
            settled && row.context_pct < cfg.context_cap && !held
        })
        .map(|s| s.surface.clone())
        .collect();

    let mut headcount = state.students.len();
    let mut taken: HashSet<String> = board
        .iter()
        .filter_map(|r| r.character.clone())
        .chain(state.students.iter().map(|s| s.character.clone()))
        .collect();

    for i in 0..q.len() {
        if q[i].status != "pending" || !deps_clear(&q[i], q) {
            continue;
        }
        // files_hint 가 비면 무엇과 겹칠지 알 수 없다 — 다른 작업이 도는 동안은 재운다.
        let blind = q[i].files_hint.is_empty();
        if collides(&q[i].files_hint, &busy) || (blind && !busy.is_empty()) {
            continue;
        }
        if let Some(surface) = free.pop() {
            let row = by_surface.get(surface.as_str());
            let character = row.and_then(|r| r.character.clone()).unwrap_or_default();
            let inbox = row.and_then(|r| {
                Some(InboxAddr { team: r.team.clone()?, agent: r.agent_name.clone()? })
            });
            out.push(Decision::AssignExisting { idx: i, surface, character, inbox });
        } else if q[i].depth == 0 && headcount < cfg.max_students {
            let character = pick_character(cfg, &taken, cursor);
            taken.insert(character.clone());
            headcount += 1;
            out.push(Decision::SpawnFor { idx: i, character });
        } else {
            continue; // 상한이거나 학생이 만든 작업 — 빈 학생이 날 때까지 대기
        }
        busy.extend(q[i].files_hint.iter().map(|f| norm_path(f)));
    }
    for s in &state.students {
        let exited = acp.get(s.surface.as_str()).is_some_and(|st| st.state == "exited");
        let held = q.iter().any(|t| t.status == "assigned" && t.surface == s.surface);
        if exited && !held {
            out.push(Decision::Retire { surface: s.surface.clone() });
        }
    }
    out
}

/// 한 tick — 읽고, 판단하고, 실행하고, 쓴다.
pub fn dispatch_tick(backend: &Arc<dyn Backend>, rt: &mut DispatchRuntime) {
    let cfg = read_config();
    if !cfg.enabled {
        return;
    }
    let _g = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut q = read_queue();
    // 일이 없어도 끝난 runner 칸은 치운다 — 안 그러면 다음 일이 올 때까지 셸만 남은 학생 칸이 선다.
    if q.iter().all(|t| t.status == "done" || t.status == "failed") && !has_exited_runner(&read_state()) {
        return;
    }
    let mut board = backend.collab_board().unwrap_or_default();
    // 실제 pane 목록 — 셸만 뜬 pane 도 여기 있다. 이걸 명부·상한의 기준으로 삼아야
    // 부팅 중인 학생을 죽은 것으로 오해하지 않는다(`decide` 주석 참고).
    let live: HashSet<String> = backend
        .list_surfaces()
        .map(|v| v.into_iter().map(|s| s.id).collect())
        .unwrap_or_else(|_| board.iter().map(|r| r.surface_id.clone()).collect());

    // 사라진 pane 은 명부에서 잊는다 — 선생님이 닫은 학생.
    let mut state = read_state();
    state.students.retain(|s| live.contains(&s.surface));

    // ACP 학생은 transcript 훅이 없어 board 에 안 뜬다. runner 상태로 같은 꼴의 줄을 지어 넣어
    // 파일 충돌·컨텍스트 상한·캐릭터 중복 판단을 TUI 학생과 같은 길로 지나게 한다.
    let acp: HashMap<String, RunnerStatus> = state
        .students
        .iter()
        .filter(|s| !s.acp.is_empty())
        .filter_map(|s| Some((s.surface.clone(), RunnerStatus::read(&acp_status_path(&s.acp)?)?)))
        .collect();
    board.retain(|r| !acp.contains_key(&r.surface_id));
    board.extend(state.students.iter().filter_map(|s| Some(acp_row(s, acp.get(&s.surface)?))));

    for row in board.iter() {
        let e = rt.idle_streak.entry(row.surface_id.clone()).or_insert(0);
        *e = if is_idle(row) { e.saturating_add(1) } else { 0 };
    }
    rt.idle_streak.retain(|k, _| live.contains(k));

    let now = now_unix();
    let decisions = decide(&q, &board, &live, &state, &cfg, &rt.idle_streak, &acp, now, &mut rt.cursor);
    let mut changed = false;

    for d in decisions {
        match d {
            Decision::Harvest { idx, result } => {
                q[idx].result = result;
                q[idx].status = "done".into();
                q[idx].updated_ts = now;
                changed = true;
            }
            Decision::Requeue { idx, close_pane } => {
                if close_pane {
                    // 학생이 안 올라온 껍데기 — 놔두면 화면만 쌓인다.
                    let surface = q[idx].surface.clone();
                    if let Err(e) = backend.close_surface(&surface) {
                        eprintln!("[dispatch] close {surface} failed: {e:#}");
                    }
                    state.students.retain(|s| s.surface != surface);
                    q[idx].attempts = q[idx].attempts.saturating_add(1);
                }
                q[idx].status = "pending".into();
                q[idx].surface.clear();
                q[idx].character.clear();
                q[idx].assigned_ts = 0.0;
                q[idx].acp_turn = 0;
                q[idx].updated_ts = now;
                changed = true;
            }
            Decision::Fail { idx, reason } => {
                let surface = q[idx].surface.clone();
                let _ = backend.close_surface(&surface);
                state.students.retain(|s| s.surface != surface);
                q[idx].attempts = q[idx].attempts.saturating_add(1);
                q[idx].status = "failed".into();
                q[idx].result = reason;
                q[idx].updated_ts = now;
                changed = true;
            }
            Decision::AssignExisting { idx, surface, character, inbox } => {
                let brief = compose_brief(idx, &q, &board);
                // 이미 도는 학생에겐 인박스가 정답이다 — 입력창 주입은 상대가 타이핑
                // 중이면 글자가 섞이고, 그 pane 이 무엇을 하던 중이든 화면을 가로챈다.
                //
                // 유휴 pane 도 인박스를 읽는다(실측 2026-08-04: 넣고 5초 만에 드레인+
                // 턴 시작). "유휴는 못 깨운다"는 관찰이 한 번 있었지만 그건 **다른 방에
                // 만든 학생에게 자기 팀 이름으로 보내** 고아 인박스가 된 것이었다 —
                // 그래서 team 은 규칙으로 짐작하지 않고 board 실측값만 쓴다.
                let acp_key = state.students.iter().find(|s| s.surface == surface).map(|s| s.acp.clone());
                let acp_turn = acp.get(&surface).map(|st| st.turn + 1);
                let delivered = match (&inbox, acp_key.filter(|k| !k.is_empty())) {
                    // ACP runner 는 칸 입력 대신 inbox 파일을 읽는다 — 긴 브리프가 터미널 한 줄 상한에 안 잘린다.
                    (_, Some(key)) => acp_inbox_path(&key)
                        .ok_or_else(|| anyhow::anyhow!("no config dir"))
                        .and_then(|path| kasa_acp::runner::write_inbox(&path, &brief).map_err(anyhow::Error::from)),
                    (Some(addr), None) => crate::team::append_message(
                        &crate::team::teams_root(),
                        &addr.team,
                        &addr.agent,
                        &crate::team::InboxMessage {
                            from: "선생님",
                            text: &brief,
                            summary: Some(&brief_summary(&brief)),
                            color: None,
                        },
                    )
                    .map_err(anyhow::Error::from),
                    // 트리플 없이 뜬 pane(비-claude·shim 밖)은 인박스를 안 읽는다.
                    (None, None) => backend.send_text(Some(&surface), &submit_payload(&brief)),
                };
                if let Err(e) = delivered {
                    eprintln!("[dispatch] assign failed to {surface}: {e:#}");
                    continue; // 배정하지 않은 채로 남긴다 — 다음 tick 에 재시도
                }
                name_seat(backend, &surface, &q[idx].brief);
                q[idx].character = character;
                q[idx].status = "assigned".into();
                q[idx].surface = surface;
                q[idx].assigned_ts = now;
                q[idx].acp_turn = acp_turn.unwrap_or_default();
                q[idx].updated_ts = now;
                changed = true;
            }
            Decision::Retire { surface } => {
                if let Err(e) = backend.close_surface(&surface) {
                    eprintln!("[dispatch] close {surface} failed: {e:#}");
                }
                state.students.retain(|s| s.surface != surface);
            }
            Decision::SpawnFor { idx, character } => {
                // 맥락을 실은 사본으로 부팅한다 — 큐에는 원래 브리프를 남겨 이력이 지저분해지지 않게.
                let mut booted = q[idx].clone();
                booted.brief = compose_brief(idx, &q, &board);
                let spawned = if cfg.runtime == "acp" {
                    spawn_acp(backend, &cfg, &character, &booted, now)
                } else {
                    spawn_with_brief(backend, &cfg, &character, &booted).map(|sid| (sid, String::new()))
                };
                match spawned {
                    Ok((sid, acp_key)) if !sid.is_empty() => {
                        name_seat(backend, &sid, &q[idx].brief);
                        q[idx].acp_turn = u32::from(!acp_key.is_empty());
                        state.students.push(OwnedStudent {
                            surface: sid.clone(),
                            character: character.clone(),
                            spawned_ts: now,
                            acp: acp_key,
                        });
                        q[idx].character = character;
                        q[idx].status = "assigned".into();
                        q[idx].surface = sid;
                        q[idx].assigned_ts = now;
                        q[idx].updated_ts = now;
                        changed = true;
                    }
                    Ok(_) => eprintln!("[dispatch] spawn made no pane"),
                    Err(e) => eprintln!("[dispatch] spawn failed: {e:#}"),
                }
            }
        }
    }

    if changed {
        write_queue(&q);
    }
    write_state(&state);
}

/// 인박스 카드에 뜰 한 줄 — 브리프 첫 줄을 자른다.
/// 맡긴 일감의 첫 줄을 그 학생 창 이름(「지금 일」)으로 — 사이드바·창 머리·관측이 창 이름을 읽는다.
/// 안 하면 새로 부른 학생 줄에 「Claude Code」나 claude 가 붙인 제목이 선다(docs/boards.md ④). 표시일 뿐이라 실패는 버린다.
fn name_seat(backend: &Arc<dyn Backend>, surface: &str, brief: &str) {
    let title = brief_summary(brief);
    if !title.is_empty() {
        let _ = backend.rename_surface(surface, &title);
    }
}

fn brief_summary(brief: &str) -> String {
    let head = brief.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    head.chars().take(60).collect()
}

/// TUI 입력창을 비우고(0x15) 붙여넣기로 감싼 뒤 제출 — 잔류 draft 에 지시가 합승해
/// 뒤섞이는 것을 막는다. `http::submit_payload` 와 같은 이유의 같은 형식.
fn submit_payload(text: &str) -> String {
    format!("\x15\x1b[200~{}\x1b[201~\r", text)
}

/// 이미 쓰이는 이름은 건너뛴다 — 같은 캐릭터 둘이 뜨면 board·교실에서 구분이 안 된다.
fn pick_character(cfg: &DispatchConfig, taken: &HashSet<String>, cursor: &mut usize) -> String {
    let pool: Vec<String> = if !cfg.characters.is_empty() {
        cfg.characters.clone()
    } else {
        kasa_characters::character::characters_json()
            .map(|v| kasa_characters::character::assignable_names(&v))
            .unwrap_or_default()
    };
    if pool.is_empty() {
        return String::new();
    }
    for _ in 0..pool.len() {
        let name = pool[*cursor % pool.len()].clone();
        *cursor += 1;
        if !taken.contains(&name) {
            return name;
        }
    }
    pool[*cursor % pool.len()].clone()
}

/// 새 학생을 부르고 브리프를 **부팅 인자로** 싣는다. pane 을 먼저 만들고 나중에 지시를
/// 주입하면 claude 가 뜨기까지의 몇 초를 노려야 하고, 그 사이 텍스트는 셸이 먹는다.
/// `claude '<브리프>'` 는 인터랙티브로 뜨면서 그 프롬프트를 첫 턴으로 실행하니 경합이 없다
/// (실측 확인: 프롬프트 인자가 shim 을 지나서도 첫 턴으로 실행된다).
fn launch_config(cfg: &DispatchConfig, task: &QueueTask, choose: impl FnOnce() -> Result<String>) -> Result<DispatchConfig> {
    let mut selected = cfg.clone();
    let light = task.weight == "light";
    let model = if light { &cfg.light_model } else { &cfg.heavy_model };
    let launcher = if light { &cfg.light_launcher } else { &cfg.heavy_launcher };
    // Explicit models, wrappers and modes belong to their requested harness.
    if (cfg.acp_harness.is_empty() || cfg.acp_harness == "auto")
        && model.is_empty() && launcher.is_empty() && cfg.acp_mode.is_empty() {
        let provider = choose()?;
        anyhow::ensure!(matches!(provider.as_str(), "claude" | "codex"), "알 수 없는 하네스 선택 응답");
        selected.acp_harness = provider;
    } else if selected.acp_harness == "auto" {
        selected.acp_harness.clear();
    }
    Ok(selected)
}

fn account_launch_config(backend: &dyn Backend, cfg: &DispatchConfig, task: &QueueTask) -> Result<(DispatchConfig, Option<kasa_socket::agent_choice::Selection>)> {
    let mut account=None;
    let selected=launch_config(cfg,task,|| {
        let choice=backend.agent_plan(None,false)?;
        let plan=kasa_socket::agent_choice::selection(&choice).map_err(anyhow::Error::msg)?;
        let provider=plan.provider.clone();
        account=Some(plan);
        Ok(provider)
    })?;
    Ok((selected,account))
}

fn spawn_with_brief(
    backend: &Arc<dyn Backend>,
    cfg: &DispatchConfig,
    character: &str,
    task: &QueueTask,
) -> Result<String> {
    let (selected, account) = account_launch_config(backend.as_ref(), cfg, task)?;
    let cfg = &selected;
    let surface = backend.spawn_student(character)?;
    if surface.is_empty() {
        anyhow::bail!("no pane created");
    }
    boot_tui(backend, cfg, &surface, task, account.as_ref())?;
    Ok(surface)
}

fn boot_tui(backend: &Arc<dyn Backend>, cfg: &DispatchConfig, surface: &str, task: &QueueTask, account: Option<&kasa_socket::agent_choice::Selection>) -> Result<()> {
    if let Some(account)=account {
        let (command,brief)=boot_parts(cfg,task);
        let command=account.command(&command).map_err(anyhow::Error::msg)?;
        return launch_in_pane(backend,surface,&command,&task.cwd,Some(&brief));
    }
    use kasa_socket::shell_line::ShellKind;
    match backend.pane_shell(surface).as_deref().and_then(ShellKind::from_process_name) {
        // cmd·PowerShell 칸은 POSIX 줄의 작은따옴표·`&&` 를 못 읽는다 — 그 셸 문법은 `surface.launch` 가 짓는다.
        Some(ShellKind::Cmd | ShellKind::PowerShell) => {
            let (command, brief) = boot_parts(cfg, task);
            launch_in_pane(backend, surface, &command, &task.cwd, Some(&brief))?;
        }
        _ => send_with_retry(backend, surface, &boot_command(cfg, task))?,
    }
    Ok(())
}

/// `command`(POSIX 셸 꼴)를 그 칸 셸의 문법으로 지어 친다(`surface.launch`). 받는 칸이 cmd·PowerShell 이어도
/// 작은따옴표·`&&` 가 글자로 남지 않는다.
fn launch_in_pane(backend: &Arc<dyn Backend>, surface: &str, command: &str, cwd: &str, prompt: Option<&str>) -> Result<()> {
    let mut params = serde_json::json!({ "surface_id": surface, "command": command });
    if !cwd.is_empty() {
        params["cwd"] = serde_json::json!(cwd);
    }
    if let Some(prompt) = prompt {
        params["prompt"] = serde_json::json!(prompt);
    }
    retry_registration(|| {
        let reply = kasa_socket::methods::dispatch(backend.as_ref(), kasa_socket::protocol::Request {
            id: serde_json::json!("dispatch"),
            method: "surface.launch".into(),
            params: params.clone(),
        });
        match reply.ok {
            true => Ok(()),
            false => Err(anyhow::anyhow!("{}", reply.error.map(|e| e.message).unwrap_or_default())),
        }
    })
}

/// ACP runner 학생을 부른다. 브리프는 부팅 명령에 싣지 않고 inbox 파일에 먼저 놓는다 — 셸 한 줄로
/// 펴지 않아도 되고(cmd·PowerShell 칸은 줄바꿈·큰따옴표를 못 넘긴다), runner 는 뜨자마자 그것을 첫
/// 턴으로 집어 간다. 돌려주는 둘째 값이 상태 파일 열쇠다.
fn spawn_acp(
    backend: &Arc<dyn Backend>,
    cfg: &DispatchConfig,
    character: &str,
    task: &QueueTask,
    now: f64,
) -> Result<(String, String)> {
    let (selected, account) = account_launch_config(backend.as_ref(), cfg, task)?;
    let cfg = &selected;
    let surface = backend.spawn_student(character)?;
    if surface.is_empty() {
        anyhow::bail!("no pane created");
    }
    let key = format!("{}-{}", surface.trim_start_matches('%'), (now * 1000.0) as u64);
    let (Some(status), Some(inbox)) = (acp_status_path(&key), acp_inbox_path(&key)) else {
        anyhow::bail!("no config dir for ACP status");
    };
    kasa_acp::runner::write_inbox(&inbox, &task.brief)?;
    let command = acp_boot_command(cfg, task, &kasa_acp_program(), &status, &inbox);
    let command = match account {Some(account)=>account.command(&command).map_err(anyhow::Error::msg)?,None=>command};
    launch_in_pane(backend, &surface, &command, &task.cwd, None)?;
    Ok((surface, key))
}

/// runner 부팅 명령(POSIX 셸 꼴, 폴더 옮기기·Enter 없이). 칸 셸 문법으로는 `launch_in_pane` 이 옮긴다.
fn acp_boot_command(
    cfg: &DispatchConfig,
    task: &QueueTask,
    program: &str,
    status: &std::path::Path,
    inbox: &std::path::Path,
) -> String {
    let harness = if cfg.acp_harness.is_empty() { "claude" } else { cfg.acp_harness.as_str() };
    let mut line = format!(
        "{} run --harness {harness} --status {} --inbox {} --permission ask",
        sh_quote(program),
        sh_quote(&status.to_string_lossy()),
        sh_quote(&inbox.to_string_lossy()),
    );
    // 칸 shim 은 TUI codex 를 샌드박스 없이 띄운다(`--dangerously-bypass-approvals-and-sandbox`). 기본은 그와
    // 같게 둔다 — 자동 검토 모드는 학생의 kasaterm-cli 가 앱 소켓에 붙는 것부터 한 번 막는다.
    let mode = match (cfg.acp_mode.as_str(), harness) {
        ("", "codex") => "agent-full-access",
        (mode, _) => mode,
    };
    if !mode.is_empty() {
        line.push_str(&format!(" --mode {}", sh_quote(mode)));
    }
    let model = if task.weight == "light" { &cfg.light_model } else { &cfg.heavy_model };
    if !model.is_empty() {
        line.push_str(&format!(" --set {}", sh_quote(&format!("model={model}"))));
    }
    line
}

/// 앱 묶음은 `kasa-acp` 를 본판 실행 파일 옆에 둔다. 칸의 PATH 에는 없어 절대 경로로 부른다.
fn kasa_acp_program() -> String {
    let name = if cfg!(windows) { "kasa-acp.exe" } else { "kasa-acp" };
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(name)))
        .filter(|p| p.is_file())
        .map_or_else(|| name.to_owned(), |p| p.to_string_lossy().into_owned())
}

fn has_exited_runner(state: &DispatchState) -> bool {
    state.students.iter().filter(|s| !s.acp.is_empty()).any(|s| {
        acp_status_path(&s.acp)
            .and_then(|path| RunnerStatus::read(&path))
            .is_some_and(|st| st.state == "exited")
    })
}

/// runner 상태를 board 줄 꼴로. `status` 는 `working`·`idle`·`exited` 그대로 — 이 줄은 판단에만 쓰고
/// board 로 내보내지 않는다.
fn acp_row(student: &OwnedStudent, st: &RunnerStatus) -> PaneActivity {
    PaneActivity {
        surface_id: student.surface.clone(),
        status: st.state.clone(),
        last_reply: st.answer.clone(),
        changed_files: st.files.clone(),
        context_pct: st.context_percent().unwrap_or_default(),
        character: Some(student.character.clone()).filter(|c| !c.is_empty()),
        ..Default::default()
    }
}

/// 학생이 실제로 받는 지시문 = 원래 브리프 + 이 작업의 맥락.
///
/// 사용법(board·tell·done)은 학생 시스템 프롬프트에 이미 있으니 반복하지 않는다.
/// 여기서 주는 건 **배정 순간의 사실**이다: 형제 작업이 누구에게 갔는지, 지금 어떤 파일이
/// 잡혀 있는지, 내 앞 작업이 무엇을 알아냈는지, 보고는 어디로 하는지. 이걸 안 주면 학생은
/// 남이 같은 파일을 만지는 줄 모르고, 선행이 이미 밝힌 것을 처음부터 다시 조사한다.
fn compose_brief(idx: usize, q: &[QueueTask], board: &[PaneActivity]) -> String {
    let task = &q[idx];
    let mut out = task.brief.clone();
    let mut ctx: Vec<String> = Vec::new();

    // 같은 지시에서 갈라진 형제 — 누가 무엇을 들고 있는지.
    let siblings: Vec<String> = q
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            *i != idx && !s.origin.is_empty() && s.origin == task.origin && s.status != "done"
        })
        .map(|(_, s)| {
            format!(
                "{} {}{}",
                if s.surface.is_empty() { "(대기)".into() } else { s.surface.clone() },
                if s.character.is_empty() { String::new() } else { format!("{} · ", s.character) },
                s.brief.chars().take(60).collect::<String>()
            )
        })
        .collect();
    if !siblings.is_empty() {
        ctx.push(format!("같은 지시에서 갈라진 형제 작업: {}", siblings.join(" / ")));
    }

    // 지금 남이 잡은 파일 — 겹치면 착수 전에 조율해야 한다.
    let mut held: Vec<String> = Vec::new();
    for row in board.iter().filter(|r| r.status != "idle" && r.surface_id != task.surface) {
        for f in row.files.iter().chain(row.changed_files.iter()) {
            let line = format!("{}({})", norm_path(f), row.surface_id);
            if !held.contains(&line) {
                held.push(line);
            }
        }
    }
    if !held.is_empty() {
        held.truncate(8);
        ctx.push(format!(
            "지금 다른 pane 이 잡은 파일: {}. 네가 만질 것과 겹치면 손대기 전에 그 pane 과 조율해라",
            held.join(", ")
        ));
    }

    // 선행 작업이 알아낸 것 — 다시 조사하지 않게.
    for d in task.depends_on.iter() {
        if let Some(p) = q.iter().find(|x| &x.id == d && x.status == "done") {
            ctx.push(format!(
                "선행 작업 「{}」 결과: {}",
                p.brief.chars().take(40).collect::<String>(),
                p.result.chars().take(400).collect::<String>()
            ));
        }
    }

    if !task.report_to.is_empty() {
        ctx.push(format!(
            "보고 대상 참고: {}. `kasaterm-cli board --all`에서 기기·방·현재 신원을 확인하고 \
             최신 address 전체로 `kasaterm-cli tell --address '<주소 JSON>' --stdin`을 사용해라. \
             대상이 불명확하면 보내지 마라. 사용자 범위만 따르고 위험·취향·범위 질문은 사용자에게 직접 해라",
            task.report_to
        ));
    }

    // 완료의 정본 보고 — board 가 idle 추정(transcript 휴리스틱) 대신 이 보고를 싣는다.
    // report_to(tell)와 별개다: tell 은 사람/오케스트레이터에게 가는 통보고, done 은
    // board 상태를 뒤집는 기록이다. 실패를 프로즈에만 적으면 기계가 못 읽는다.
    ctx.push(
        "일을 마치면 마지막에 `kasaterm-cli done succeeded \"<한 줄: 뭘 했고 뭐가 남았나>\"` 를 \
         실행해라. 실패로 끝났으면 succeeded 대신 failed 로 — 성공이든 실패든 이 보고까지가 작업이다"
            .to_string(),
    );

    if !ctx.is_empty() {
        out.push_str("\n\n[맥락] ");
        out.push_str(&ctx.join("\n[맥락] "));
    }
    out
}

/// 스폰된 pane 에 넣을 한 줄. cd 를 앞에 붙이는 이유는 `QueueTask::cwd` 주석에 있다.
///
/// 래퍼(`*_launcher`)가 있으면 `<래퍼> claude '<브리프>'` 가 된다 — 가벼운 일을 싸고
/// 빠른 백엔드로 돌리려는 것(사용자). `glm` 이 그런 래퍼이고, 게이트웨이 env 와 모델을
/// 스스로 세팅한 뒤 `command claude --model <게이트웨이 모델> "$@"` 로 넘긴다. 그래서
/// 래퍼가 있을 때 `--model` 을 또 주면 두 지정이 싸운다 — 이때는 붙이지 않는다.
/// 래퍼는 셸 함수일 수 있어(실제로 `glm` 이 그렇다) pane 의 인터랙티브 zsh 에서만
/// 해석된다 — 그래서 명령 문자열로 넣고 프로세스를 직접 spawn 하지 않는다.
fn boot_command(cfg: &DispatchConfig, task: &QueueTask) -> String {
    let (command, brief) = boot_parts(cfg, task);
    let cd = if task.cwd.is_empty() {
        String::new()
    } else {
        format!("cd {} && ", sh_quote(&task.cwd))
    };
    format!("{cd}{command} {}\r", sh_quote(&brief))
}

/// 부팅 명령(POSIX 셸 꼴)과 한 줄로 편 브리프.
fn boot_parts(cfg: &DispatchConfig, task: &QueueTask) -> (String, String) {
    let light = task.weight == "light";
    let launcher = if light { &cfg.light_launcher } else { &cfg.heavy_launcher };
    let model = if light { &cfg.light_model } else { &cfg.heavy_model };
    let prefix = if launcher.is_empty() {
        String::new()
    } else {
        format!("{} ", launcher.trim())
    };
    let model_arg = if launcher.is_empty() && !model.is_empty() {
        format!(" --model {}", sh_quote(model))
    } else {
        String::new()
    };
    // 개행은 셸 인자에서 줄을 끊어 명령을 두 동으로 쪼갠다 — 한 줄로 평탄화한다.
    let brief = task.brief.replace(['\n', '\r'], " ");
    let provider = if launcher.is_empty() && cfg.acp_harness == "codex" { "codex" } else { "claude" };
    (format!("{prefix}{provider}{model_arg}"), brief)
}

/// split 이 id 를 돌려준 직후엔 그 pane 이 아직 send 경로에 등록되지 않아 "surface 없음"
/// 으로 거부된다(실측). 등록은 곧바로 끝나니 짧게 재시도하면 되고, 이걸 안 하면 학생은
/// 떴는데 브리프만 사라진 pane 이 남는다.
fn send_with_retry(backend: &Arc<dyn Backend>, surface: &str, text: &str) -> Result<()> {
    retry_registration(|| backend.send_text(Some(surface), text))
}

fn retry_registration(mut send: impl FnMut() -> Result<()>) -> Result<()> {
    let mut last = None;
    for attempt in 0..6 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        match send() {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("send failed")))
}

/// 셸 single-quote 인용 — 브리프에 백틱·`$`·`&&` 가 섞여도 명령으로 새지 않는다.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// 외부에서 온 소식을 지금 일하는 학생들에게 흘린다 — 슬랙 훅·CI 훅이 부르는 통로.
/// 일감이 아니라 정보라 큐에 넣지 않고 바로 제출한다(busy 면 그 학생의 다음 턴에 읽힌다).
///
/// 기본 대상은 디스패처가 부른 학생뿐이다. `all` 이면 board 의 모든 pane 까지 — 선생님이
/// 쓰는 화면에도 들어가니 외부 훅이 명시적으로 골라야 하고, 기본값이 되면 안 된다.
/// 알린 pane 목록을 돌려준다.
pub fn broadcast(backend: &Arc<dyn Backend>, text: &str, all: bool) -> Vec<String> {
    let board = backend.collab_board().unwrap_or_default();
    let live: HashSet<String> = board.iter().map(|r| r.surface_id.clone()).collect();
    let targets: Vec<String> = if all {
        board.iter().map(|r| r.surface_id.clone()).collect()
    } else {
        read_state()
            .students
            .into_iter()
            .map(|s| s.surface)
            .filter(|s| live.contains(s))
            .collect()
    };
    let mut sent = Vec::new();
    for t in targets {
        match backend.send_text(Some(&t), &submit_payload(text)) {
            Ok(()) => sent.push(t),
            Err(e) => eprintln!("[dispatch] broadcast to {t} failed: {e:#}"),
        }
    }
    sent
}

/// 10초 tick. 스케줄러(`schedule_loop`)와 같은 주기 — 학생의 턴은 분 단위라 더 조밀하게
/// 볼 이유가 없고, board 조회는 transcript 를 읽어 공짜가 아니다.
pub async fn dispatch_loop(backend: Arc<dyn Backend>) {
    reset_on_boot();
    let mut rt = DispatchRuntime::default();
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        dispatch_tick(&backend, &mut rt);
    }
}

// ── 층2: LLM 판단 ────────────────────────────────────────────────────────────

/// 지시를 작업들로 쪼갠다. 실패하면 지시 전체를 작업 1개로 돌려준다 — 판단기가 죽어도
/// 디스패처는 계속 도는 게 옳다(층1만으로도 배정·수확은 된다).
pub async fn plan_tasks(instruction: &str, backend: &Arc<dyn Backend>) -> (Vec<QueueTask>, String) {
    let cfg = read_config();
    let board = backend.collab_board().unwrap_or_default();
    // 지시를 받은 지금의 경로를 새긴다 — 스폰 시점의 활성 pane 은 다른 레포일 수 있다.
    let cwd = kasa_socket::backend::resolve_cwd(backend).to_string_lossy().to_string();
    let prompt = planner_prompt(instruction, &board);
    match run_planner(&cfg.planner_model, &prompt).await {
        Ok(text) => match parse_plan(&text, instruction, &cwd) {
            Some(v) if !v.is_empty() => (v, String::new()),
            _ => (
                vec![solo_task(instruction, &cwd)],
                format!("판단 결과를 못 읽어 1건으로: {text:.200}"),
            ),
        },
        Err(e) => (vec![solo_task(instruction, &cwd)], format!("판단기 실패로 1건으로: {e}")),
    }
}

/// `/dispatch` 와 같은 일을 런타임 없는 호출자(데스크톱 나쵸 판)에서 — 쪼개서 대기열에 넣고 id 를 준다.
pub fn plan_and_push_blocking(instruction: &str, backend: &Arc<dyn Backend>) -> std::io::Result<Vec<String>> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let (tasks, _) = runtime.block_on(plan_tasks(instruction, backend));
    Ok(push_tasks(tasks))
}

pub fn solo_task(instruction: &str, cwd: &str) -> QueueTask {
    QueueTask {
        id: String::new(),
        brief: instruction.to_string(),
        files_hint: Vec::new(),
        status: "pending".into(),
        surface: String::new(),
        character: String::new(),
        depends_on: Vec::new(),
        depth: 0,
        weight: "heavy".into(),
        origin: instruction.to_string(),
        cwd: cwd.to_string(),
        report_to: String::new(),
        attempts: 0,
        result: String::new(),
        created_ts: 0.0,
        updated_ts: 0.0,
        assigned_ts: 0.0,
        acp_turn: 0,
    }
}

fn planner_prompt(instruction: &str, board: &[PaneActivity]) -> String {
    let mut who = String::new();
    for r in board.iter() {
        let name = r.character.clone().unwrap_or_else(|| r.surface_id.clone());
        who.push_str(&format!(
            "- {} ({}): {} · 만지는 파일 {}\n",
            name,
            r.status,
            if r.intent.is_empty() { "-" } else { &r.intent },
            if r.files.is_empty() { "없음".to_string() } else { r.files.join(", ") }
        ));
    }
    if who.is_empty() {
        who.push_str("- (지금 일하는 캐릭터 없음)\n");
    }
    format!(
        "너는 작업 분배 판단기다. 아래 지시를 캐릭터(각자 독립된 claude 인스턴스)에게 나눠 줄 작업으로 쪼갠다.\n\
\n지시:\n{instruction}\n\
\n지금 일하는 캐릭터:\n{who}\
\n판단 규칙:\n\
- **쪼갤 이득이 증명될 때만 쪼갠다.** 기본값은 작업 1개다. 한 사람이 순서대로 하는 게 빠른 일을 나누면 병합 비용만 생긴다.\n\
- 같은 파일을 만질 갈래는 절대 나누지 말고, 굳이 나눠야 하면 depends_on 으로 순차화한다.\n\
- files_hint 에는 그 작업이 **편집할** 파일 경로를 추정해 적는다(레포 상대경로). 이게 충돌 검사의 유일한 근거다. 조사만 하는 작업은 빈 배열.\n\
- 작업은 최대 3개. depends_on 은 같은 응답 안 위치를 `#0` `#1` 로 가리킨다.\n\
- weight: 코드를 고치는 일은 heavy, 읽고 찾는 일은 light.\n\
- brief 는 그 캐릭터가 다른 맥락 없이 바로 착수할 수 있게 자족적으로 쓴다(무엇을·어디를·완료 조건).\n\
\n다른 말 없이 JSON 만 출력:\n\
{{\"tasks\":[{{\"brief\":\"...\",\"files_hint\":[\"...\"],\"depends_on\":[],\"weight\":\"heavy\"}}],\"reason\":\"쪼갠 또는 안 쪼갠 이유 한 줄\"}}"
    )
}

/// `claude -p` 1회성 호출. tokio 의 process feature 를 켜지 않으려고(같은 워크스페이스를
/// 동시에 빌드하는 쪽까지 재컴파일된다) blocking 스레드에서 std Command 를 쓴다.
/// `output()` 은 파이프를 스스로 드레인하니 출력이 커도 자식이 막히지 않는다.
async fn run_planner(model: &str, prompt: &str) -> Result<String> {
    let (model, prompt) = (model.to_string(), prompt.to_string());
    let job = tokio::task::spawn_blocking(move || run_planner_blocking(&model, &prompt));
    match tokio::time::timeout(std::time::Duration::from_secs(120), job).await {
        Ok(joined) => joined?,
        // 스레드는 자식이 끝나며 스스로 풀린다 — 결과만 버린다.
        Err(_) => anyhow::bail!("planner timeout"),
    }
}

/// 이름이 아니라 절대경로로 부른다 — `.app` 의 PATH 에는 claude 가 없어 이름 호출은
/// 조용히 실패한다(과거에 이 함정을 밟았다).
fn run_planner_blocking(model: &str, prompt: &str) -> Result<String> {
    let mut cmd = kasa_socket::process::no_window_command(claude_bin());
    cmd.arg("-p").arg(prompt);
    if !model.is_empty() {
        cmd.arg("--model").arg(model);
    }
    // 중첩 claude 마커가 남아 있으면 자식이 자기를 팀원·pane 학생으로 착각한다.
    for k in [
        "CLAUDECODE",
        "CLAUDE_CODE_SESSION_ID",
        "KASATERM_SESSION_ID",
        "KASATERM_PANE_ID",
        "KASATERM_CHARACTER",
        "ANTHROPIC_MODEL",
    ] {
        cmd.env_remove(k);
    }
    cmd.stdin(std::process::Stdio::null());
    let out = cmd.output()?;
    if !out.status.success() {
        anyhow::bail!(
            "planner exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// 응답에서 JSON 본문만 뽑는다 — 모델이 설명을 앞뒤에 붙여도 살아남게.
fn parse_plan(text: &str, origin: &str, cwd: &str) -> Option<Vec<QueueTask>> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&text[start..=end]).ok()?;
    let arr = v.get("tasks")?.as_array()?;
    let mut out = Vec::new();
    for t in arr.iter().take(3) {
        let brief = t.get("brief").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        if brief.is_empty() {
            continue;
        }
        out.push(QueueTask {
            id: String::new(),
            brief,
            files_hint: t
                .get("files_hint")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str()).map(|s| s.to_string()).collect())
                .unwrap_or_default(),
            status: "pending".into(),
            surface: String::new(),
            character: String::new(),
            depends_on: t
                .get("depends_on")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str()).map(|s| s.to_string()).collect())
                .unwrap_or_default(),
            depth: 0,
            weight: t.get("weight").and_then(|x| x.as_str()).unwrap_or("heavy").to_string(),
            origin: origin.to_string(),
            cwd: cwd.to_string(),
            report_to: String::new(),
            attempts: 0,
            result: String::new(),
            created_ts: 0.0,
            updated_ts: 0.0,
            assigned_ts: 0.0,
            acp_turn: 0,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(sid: &str, status: &str, files: &[&str]) -> PaneActivity {
        PaneActivity {
            surface_id: sid.into(),
            status: status.into(),
            files: files.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    /// board 에 뜬 pane 은 당연히 살아 있다 — 대부분의 테스트가 그 경우라 래퍼로 줄인다.
    /// "pane 은 살아 있는데 claude 가 없다"를 시험하는 테스트만 `decide` 를 직접 부른다.
    fn decide_t(
        q: &[QueueTask],
        board: &[PaneActivity],
        state: &DispatchState,
        cfg: &DispatchConfig,
        streak: &HashMap<String, u8>,
        now: f64,
        cursor: &mut usize,
    ) -> Vec<Decision> {
        let live: HashSet<String> = board.iter().map(|r| r.surface_id.clone()).collect();
        decide(q, board, &live, state, cfg, streak, &HashMap::new(), now, cursor)
    }

    #[test]
    fn selected_account_wraps_both_launch_forms() {
        let task=task("quota","pending",&[],&[]);
        let cfg=DispatchConfig {acp_harness:"codex".into(),..Default::default()};
        let account=kasa_socket::agent_choice::Selection {provider:"codex".into(),account_id:"spare".into()};
        let tui=account.command(&boot_parts(&cfg,&task).0).unwrap();
        assert_eq!(tui,"kasaterm-cli account-run codex 'spare' -- codex");
        let acp=acp_boot_command(&cfg,&task,"kasa-acp",std::path::Path::new("state"),std::path::Path::new("inbox"));
        assert!(account.command(&acp).unwrap().starts_with("kasaterm-cli account-run codex 'spare' -- 'kasa-acp' run --harness codex"));
    }

    #[test]
    fn new_student_auto_choice_preserves_explicit_configuration() {
        let task = task("quota", "pending", &[], &[]);
        let cfg = DispatchConfig::default();
        let picked = launch_config(&cfg, &task, || Ok("codex".into())).unwrap();
        assert_eq!(picked.acp_harness, "codex");
        assert!(boot_parts(&picked, &task).0.starts_with("codex"));
        assert!(cfg.acp_harness.is_empty());
        for explicit in [
            DispatchConfig { acp_harness: "claude".into(), ..cfg.clone() },
            DispatchConfig { acp_harness: "codex".into(), ..cfg.clone() },
            DispatchConfig { heavy_model: "opus".into(), ..cfg.clone() },
            DispatchConfig { heavy_launcher: "glm".into(), ..cfg.clone() },
            DispatchConfig { acp_mode: "acceptEdits".into(), ..cfg.clone() },
        ] {
            let result = launch_config(&explicit, &task, || panic!("explicit configuration must win")).unwrap();
            assert_eq!(result.acp_harness, explicit.acp_harness);
        }
        assert!(launch_config(&cfg, &task, || Ok("untrusted-program".into())).is_err());
        let explicit = DispatchConfig { acp_harness: "auto".into(), heavy_model: "opus".into(), ..cfg.clone() };
        let selected = launch_config(&explicit, &task, || panic!("model override must keep its harness")).unwrap();
        assert!(selected.acp_harness.is_empty());
        assert!(boot_parts(&selected, &task).0.starts_with("claude --model"));
    }

    fn task(id: &str, status: &str, files: &[&str], deps: &[&str]) -> QueueTask {
        QueueTask {
            id: id.into(),
            brief: "일".into(),
            files_hint: files.iter().map(|s| s.to_string()).collect(),
            status: status.into(),
            surface: String::new(),
            character: String::new(),
            depends_on: deps.iter().map(|s| s.to_string()).collect(),
            depth: 0,
            weight: "heavy".into(),
            origin: String::new(),
            cwd: "/repo".into(),
            report_to: String::new(),
            attempts: 0,
            result: String::new(),
            created_ts: 0.0,
            updated_ts: 0.0,
            assigned_ts: 0.0,
            acp_turn: 0,
        }
    }

    #[test]
    fn deps_block_until_done() {
        let q = vec![task("a", "assigned", &[], &[]), task("b", "pending", &[], &["a"])];
        assert!(!deps_clear(&q[1], &q), "선행이 안 끝났으면 실행 불가");
        let q = vec![task("a", "done", &[], &[]), task("b", "pending", &[], &["a"])];
        assert!(deps_clear(&q[1], &q));
    }

    #[test]
    fn missing_dep_does_not_block() {
        let q = vec![task("b", "pending", &[], &["삭제된id"])];
        assert!(deps_clear(&q[0], &q), "사라진 선행은 영구 정지시키지 않는다");
    }

    #[test]
    fn file_collision_detected() {
        let busy: HashSet<String> = ["app/kasaterm/src/main.rs".to_string()].into_iter().collect();
        assert!(collides(&["./app/kasaterm/src/main.rs".into()], &busy), "./ 접두는 같은 파일");
        assert!(!collides(&["crates/kasa-http/src/http.rs".into()], &busy));
    }

    #[test]
    fn plan_parses_and_rewrites_index_deps() {
        let text = r##"설명이 앞에 붙어도 된다
        {"tasks":[{"brief":"A 고치기","files_hint":["a.rs"],"weight":"heavy"},
                  {"brief":"B 검증","depends_on":["#0"],"weight":"light"}],"reason":"순차"}"##;
        let v = parse_plan(text, "원문", "/repo").expect("parse");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].depends_on, vec!["#0"], "push 전에는 인덱스 표기 그대로");
        assert_eq!(v[0].files_hint, vec!["a.rs"]);
        assert_eq!(v[1].weight, "light");
    }

    #[test]
    fn plan_rejects_garbage() {
        assert!(parse_plan("JSON 이 없다", "x", "/repo").is_none());
        assert!(parse_plan("{\"nope\":1}", "x", "/repo").is_none());
    }

    #[test]
    fn brief_carries_the_context_a_student_cannot_see() {
        let mut q = vec![
            task("t1", "done", &["a.rs"], &[]),
            task("t2", "assigned", &["b.rs"], &[]),
            task("t3", "pending", &["c.rs"], &["t1"]),
        ];
        for t in q.iter_mut() {
            t.origin = "설정 화면 손보기".into(); // 같은 지시에서 갈라진 형제
        }
        q[0].brief = "A: 자간 배선 조사".into();
        q[0].result = "cell_tighten() 이 env 만 읽는다".into();
        q[1].brief = "B: 슬라이더 위젯".into();
        q[1].surface = "%2".into();
        q[1].character = "나기".into();
        q[2].brief = "C: 렌더 연결".into();
        q[2].report_to = "%3".into();

        let board = vec![row("%2", "working", &["app/kasaterm/src/settings.rs"])];
        let brief = compose_brief(2, &q, &board);

        assert!(brief.starts_with("C: 렌더 연결"), "원래 지시가 앞에 온다");
        assert!(brief.contains("%2") && brief.contains("B: 슬라이더 위젯"), "형제가 누구인지: {brief}");
        assert!(!brief.contains("A: 자간 배선 조사 /"), "끝난 형제는 진행 목록에 안 넣는다");
        assert!(brief.contains("app/kasaterm/src/settings.rs(%2)"), "남이 잡은 파일: {brief}");
        assert!(brief.contains("cell_tighten() 이 env 만 읽는다"), "선행이 알아낸 것을 물려준다");
        assert!(brief.contains("보고 대상 참고: %3"), "보고 대상은 참고 정보로 유지한다");
        assert!(brief.contains("kasaterm-cli board --all") && brief.contains("tell --address"));
        assert!(!brief.contains("tell %3"), "창 번호만으로 전송하지 않는다");
    }

    #[test]
    fn brief_stays_bare_when_there_is_no_context() {
        // 혼자 도는 첫 작업 — 붙일 사실이 없으면 원래 지시에 아무 맥락도 얹지 않는다
        // (잡음 금지). 완료 보고 안내만은 예외로 늘 붙는다(ae4161c): 그건 맥락이 아니라
        // 작업의 일부라, 형제도 선행도 없는 첫 작업일수록 오히려 빠뜨리면 안 된다.
        let q = vec![task("t1", "pending", &["a.rs"], &[])];
        let brief = compose_brief(0, &q, &[]);
        assert!(brief.starts_with("일"), "원래 지시가 앞에 온다: {brief}");
        assert!(brief.contains("kasaterm-cli done"), "완료 보고 안내: {brief}");
        for noise in ["진행", "남이 잡은", "물려받", "tell %"] {
            assert!(!brief.contains(noise), "붙일 사실이 없는데 {noise} 가 붙었다: {brief}");
        }
    }

    #[test]
    fn light_work_can_run_on_a_cheaper_backend() {
        // 사용자 지시: 급하거나 덜 중요한 일은 GLM 게이트웨이로 — 모델명이 아니라 셸 래퍼다.
        let mut cfg = cfg_for(2);
        cfg.light_launcher = "glm".into();
        cfg.light_model = "무시돼야-한다".into();
        cfg.heavy_model = "claude-opus-5[1m]".into();
        let mut t = task("t1", "pending", &[], &[]);
        t.brief = "로그 한 줄 찾아줘".into();
        t.cwd = "/repo".into();

        t.weight = "light".into();
        let light = boot_command(&cfg, &t);
        assert!(light.contains("&& glm claude '로그 한 줄 찾아줘'"), "래퍼 경유: {light}");
        assert!(!light.contains("--model"), "래퍼가 모델을 정하니 --model 은 빼야 한다: {light}");

        t.weight = "heavy".into();
        let heavy = boot_command(&cfg, &t);
        assert!(heavy.contains("&& claude --model 'claude-opus-5[1m]'"), "무거운 일은 그대로: {heavy}");
        assert!(!heavy.contains("glm"), "래퍼는 light 에만 붙는다");
    }

    #[test]
    fn boot_command_pins_the_repo_and_model() {
        let mut cfg = cfg_for(2);
        cfg.heavy_model = "claude-opus-5[1m]".into();
        cfg.light_model = "sonnet".into();
        let mut t = task("t1", "pending", &[], &[]);
        t.brief = "여러 줄\n지시문".into();
        t.cwd = "/Users/kasa/repo".into();

        let heavy = boot_command(&cfg, &t);
        assert!(heavy.starts_with("cd '/Users/kasa/repo' && claude "), "레포를 고정한다: {heavy}");
        assert!(heavy.contains("--model 'claude-opus-5[1m]'"), "대괄호 모델도 인용된다: {heavy}");
        assert!(!heavy.contains('\n'), "개행은 셸 명령을 쪼개니 남기지 않는다");
        assert!(heavy.ends_with("'여러 줄 지시문'\r"), "브리프는 부팅 인자로 실린다: {heavy}");

        t.weight = "light".into();
        assert!(boot_command(&cfg, &t).contains("--model 'sonnet'"));

        // cwd 를 모르면 cd 를 붙이지 않는다 — 빈 경로로 cd 하면 명령 전체가 실패한다.
        t.cwd.clear();
        assert!(boot_command(&cfg, &t).starts_with("claude "));
    }

    #[test]
    fn quote_survives_shell_metachars() {
        let q = sh_quote("rm -rf $HOME `whoami` && echo 'x'");
        assert!(q.starts_with('\'') && q.ends_with('\''));
        assert!(q.contains("'\\''"), "내부 인용부호는 이스케이프");
    }

    #[test]
    fn character_pick_avoids_taken() {
        let cfg = DispatchConfig {
            characters: vec!["아사히".into(), "나기".into(), "스즈".into()],
            ..Default::default()
        };
        let taken: HashSet<String> = ["아사히".to_string()].into_iter().collect();
        let mut cur = 0;
        assert_eq!(pick_character(&cfg, &taken, &mut cur), "나기", "쓰이는 이름은 건너뛴다");
    }

    // ── 판단(decide) ──

    fn cfg_for(max: usize) -> DispatchConfig {
        DispatchConfig {
            enabled: true,
            max_students: max,
            characters: vec!["아사히".into(), "나기".into(), "스즈".into()],
            ..Default::default()
        }
    }

    fn owned(surface: &str, character: &str) -> OwnedStudent {
        OwnedStudent { surface: surface.into(), character: character.into(), spawned_ts: 0.0, acp: String::new() }
    }

    /// idle 이 충분히 이어진 상태 — 실제로는 tick 을 여러 번 돌아 쌓인다.
    fn settled(surfaces: &[&str], ticks: u8) -> HashMap<String, u8> {
        surfaces.iter().map(|s| ((*s).to_string(), ticks)).collect()
    }

    #[test]
    fn single_task_never_spawns_when_a_student_is_free() {
        let q = vec![task("t1", "pending", &["a.rs"], &[])];
        let board = vec![row("%1", "idle", &[])];
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;
        let d = decide_t(&q, &board, &state, &cfg_for(4), &settled(&["%1"], 2), 1000.0, &mut cur);
        assert_eq!(
            d,
            vec![Decision::AssignExisting { idx: 0, surface: "%1".into(), character: String::new(), inbox: None }],
            "빈 학생이 있으면 부르지 않고 그에게 준다"
        );
    }

    #[test]
    fn spawns_only_up_to_the_cap() {
        // 실행 가능한 독립 작업 4건, 상한 2, 빈 학생 0 → 2건만 스폰되고 나머지는 대기.
        let q = vec![
            task("t1", "pending", &["a.rs"], &[]),
            task("t2", "pending", &["b.rs"], &[]),
            task("t3", "pending", &["c.rs"], &[]),
            task("t4", "pending", &["d.rs"], &[]),
        ];
        let mut cur = 0;
        let d = decide_t(&q, &[], &DispatchState::default(), &cfg_for(2), &HashMap::new(), 1000.0, &mut cur);
        assert_eq!(d.len(), 2, "상한을 넘겨 부르지 않는다");
        assert!(matches!(d[0], Decision::SpawnFor { idx: 0, .. }));
        assert!(matches!(d[1], Decision::SpawnFor { idx: 1, .. }));
        // 서로 다른 캐릭터여야 board 에서 구분된다.
        let names: Vec<&str> = d
            .iter()
            .map(|x| match x {
                Decision::SpawnFor { character, .. } => character.as_str(),
                _ => "",
            })
            .collect();
        assert_ne!(names[0], names[1]);
    }

    #[test]
    fn colliding_files_wait_instead_of_spawning() {
        let q = vec![
            task("t1", "assigned", &["app/main.rs"], &[]),
            task("t2", "pending", &["app/main.rs"], &[]),
        ];
        let board = vec![row("%1", "working", &[])];
        let mut state = DispatchState { students: vec![owned("%1", "아사히")] };
        state.students[0].surface = "%1".into();
        let mut q = q;
        q[0].surface = "%1".into();
        q[0].assigned_ts = 999.0;
        let mut cur = 0;
        let d = decide_t(&q, &board, &state, &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert!(d.is_empty(), "같은 파일을 만질 작업엔 아무도 붙이지 않는다");
    }

    #[test]
    fn student_made_task_never_spawns() {
        let mut q = vec![task("t1", "pending", &["a.rs"], &[])];
        q[0].depth = 1;
        let mut cur = 0;
        let d = decide_t(&q, &[], &DispatchState::default(), &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert!(d.is_empty(), "학생이 만든 작업은 증식을 막으려 새 학생을 못 부른다");
    }

    #[test]
    fn settle_window_blocks_premature_harvest() {
        let mut q = vec![task("t1", "assigned", &["a.rs"], &[])];
        q[0].surface = "%1".into();
        q[0].assigned_ts = 990.0; // 10초 전 — 기본 유예 45초 안
        let mut board = vec![row("%1", "idle", &[])];
        board[0].last_reply = "아직 시작도 안 했다".into();
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;
        let d = decide_t(&q, &board, &state, &cfg_for(4), &settled(&["%1"], 9), 1000.0, &mut cur);
        assert!(d.is_empty(), "부팅 직후의 idle 을 완료로 오해하면 안 된다");
    }

    #[test]
    fn idle_streak_required_before_harvest() {
        let mut q = vec![task("t1", "assigned", &["a.rs"], &[])];
        q[0].surface = "%1".into();
        q[0].assigned_ts = 100.0;
        let mut board = vec![row("%1", "idle", &[])];
        board[0].last_reply = "다 했어요".into();
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;
        // idle 1회 — agents 상태가 2초 캐시라 이것만으론 못 믿는다.
        let d = decide_t(&q, &board, &state, &cfg_for(4), &settled(&["%1"], 1), 1000.0, &mut cur);
        assert!(d.is_empty(), "idle 1 tick 은 완료 근거가 못 된다");
        let d = decide_t(&q, &board, &state, &cfg_for(4), &settled(&["%1"], 2), 1000.0, &mut cur);
        assert_eq!(d, vec![Decision::Harvest { idx: 0, result: "다 했어요".into() }]);
    }

    #[test]
    fn harvest_frees_the_student_in_the_same_tick() {
        let mut q = vec![
            task("t1", "assigned", &["a.rs"], &[]),
            task("t2", "pending", &["b.rs"], &[]),
        ];
        q[0].surface = "%1".into();
        q[0].assigned_ts = 100.0;
        let mut board = vec![row("%1", "idle", &[])];
        board[0].last_reply = "끝".into();
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;
        let d = decide_t(&q, &board, &state, &cfg_for(1), &settled(&["%1"], 3), 1000.0, &mut cur);
        assert_eq!(d.len(), 2, "수확과 재배정이 한 tick 에 이어진다");
        assert!(matches!(d[0], Decision::Harvest { idx: 0, .. }));
        assert_eq!(
            d[1],
            Decision::AssignExisting { idx: 1, surface: "%1".into(), character: String::new(), inbox: None },
            "상한 1이라 새로 부를 수 없지만 방금 빈 학생을 쓴다"
        );
    }

    // ── 학생이 올라오지 않는 pane (무한 증식이 나던 자리) ──

    #[test]
    fn booting_student_is_not_mistaken_for_a_dead_one() {
        // 방금 스폰 → pane 은 있지만 board 에는 없다(transcript 가 아직 없다).
        // 이걸 죽음으로 보면 되돌리고 또 부르며 pane 만 쌓인다.
        let mut q = vec![task("t1", "assigned", &["a.rs"], &[])];
        q[0].surface = "%1".into();
        q[0].assigned_ts = 995.0; // 5초 전 — 유예 45초 안
        let live: HashSet<String> = ["%1".to_string()].into_iter().collect();
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;
        let d = decide(&q, &[], &live, &state, &cfg_for(4), &HashMap::new(), &HashMap::new(), 1000.0, &mut cur);
        assert!(d.is_empty(), "부팅 중인 학생은 건드리지 않는다: {d:?}");
    }

    #[test]
    fn shell_only_pane_is_retried_then_given_up() {
        // 유예를 넘겨도 claude 가 없다 = 부팅 실패(런처 없음·키 만료 등).
        let mut q = vec![task("t1", "assigned", &["a.rs"], &[])];
        q[0].surface = "%1".into();
        q[0].assigned_ts = 100.0;
        let live: HashSet<String> = ["%1".to_string()].into_iter().collect();
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;

        // 1회차 — 껍데기를 치우고 다시 대기열로.
        let d = decide(&q, &[], &live, &state, &cfg_for(4), &HashMap::new(), &HashMap::new(), 1000.0, &mut cur);
        assert_eq!(
            d,
            vec![Decision::Requeue { idx: 0, close_pane: true }],
            "학생이 안 올라온 pane 은 닫아야 쌓이지 않는다"
        );

        // 상한(기본 2)에 닿으면 접는다 — 조용히 영원히 반복하지 않는다.
        q[0].attempts = 1;
        let d = decide(&q, &[], &live, &state, &cfg_for(4), &HashMap::new(), &HashMap::new(), 1000.0, &mut cur);
        match &d[..] {
            [Decision::Fail { idx: 0, reason }] => assert!(reason.contains("올라오지"), "{reason}"),
            other => panic!("접어야 한다: {other:?}"),
        }
    }

    #[test]
    fn spawn_cap_counts_shell_only_panes() {
        // 껍데기 pane 도 자기 학생이다 — 명부에서 빠지면 상한이 무력해져 무한 증식한다.
        let q = vec![task("t1", "pending", &["a.rs"], &[]), task("t2", "pending", &["b.rs"], &[])];
        let live: HashSet<String> = ["%1".to_string(), "%2".to_string()].into_iter().collect();
        let state =
            DispatchState { students: vec![owned("%1", "아사히"), owned("%2", "나기")] };
        let mut cur = 0;
        // board 는 비어 있다(둘 다 아직 claude 없음) — 그래도 상한 2 는 이미 찼다.
        let d = decide(&q, &[], &live, &state, &cfg_for(2), &HashMap::new(), &HashMap::new(), 1000.0, &mut cur);
        assert!(d.is_empty(), "board 가 비었다고 상한을 우회해선 안 된다: {d:?}");
    }

    #[test]
    fn vanished_pane_requeues_without_result() {
        let mut q = vec![task("t1", "assigned", &["a.rs"], &[])];
        q[0].surface = "%9".into();
        q[0].assigned_ts = 100.0;
        let mut cur = 0;
        let d = decide_t(&q, &[], &DispatchState::default(), &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert_eq!(d, vec![Decision::Requeue { idx: 0, close_pane: false }], "닫힌 학생의 작업은 done 이 아니다");
    }

    #[test]
    fn busy_or_full_context_student_is_not_reused() {
        let q = vec![task("t1", "pending", &["a.rs"], &[])];
        // 컨텍스트가 꽉 찬 학생 — 새 일을 주면 바로 한도에 부딪힌다.
        let mut board = vec![row("%1", "idle", &[])];
        board[0].context_pct = 90;
        let state = DispatchState { students: vec![owned("%1", "아사히")] };
        let mut cur = 0;
        let d = decide_t(&q, &board, &state, &cfg_for(1), &settled(&["%1"], 5), 1000.0, &mut cur);
        assert!(d.is_empty(), "상한이 1이고 그 학생은 쓸 수 없으니 대기");
    }

    #[test]
    fn others_working_files_are_off_limits() {
        // 선생님이나 다른 학생이 지금 만지는 파일 — 디스패처가 붙이면 그것도 충돌이다.
        let q = vec![task("t1", "pending", &["app/kasaterm/src/main.rs"], &[])];
        let board = vec![row("%2", "working", &["app/kasaterm/src/main.rs"])];
        let mut cur = 0;
        let d = decide_t(&q, &board, &DispatchState::default(), &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert!(d.is_empty(), "남이 만지는 파일에는 학생을 붙이지 않는다");
    }

    #[test]
    fn blind_task_runs_alone_but_waits_when_others_work() {
        // files_hint 가 비면 충돌 판정이 불가 — 혼자일 때만 돈다.
        let q = vec![task("t1", "pending", &[], &[])];
        let mut cur = 0;
        let d = decide_t(&q, &[], &DispatchState::default(), &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert_eq!(d.len(), 1, "아무도 일하지 않으면 파일 미상이어도 착수");
        let board = vec![row("%2", "working", &["x.rs"])];
        let d = decide_t(&q, &board, &DispatchState::default(), &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert!(d.is_empty(), "누군가 일하는 중엔 파일 미상 작업을 재운다");
    }

    #[test]
    fn dependent_task_waits_for_its_predecessor() {
        let mut q = vec![task("t1", "pending", &["a.rs"], &[]), task("t2", "pending", &["b.rs"], &["t1"])];
        q[0].files_hint = vec!["a.rs".into()];
        let mut cur = 0;
        let d = decide_t(&q, &[], &DispatchState::default(), &cfg_for(4), &HashMap::new(), 1000.0, &mut cur);
        assert_eq!(d.len(), 1, "선행이 안 끝났으면 후행은 배정 대상이 아니다");
        assert!(matches!(d[0], Decision::SpawnFor { idx: 0, .. }));
    }

    // ── ACP runner 학생 ──

    fn acp_owned(surface: &str, character: &str) -> OwnedStudent {
        OwnedStudent { acp: format!("{}-1", surface.trim_start_matches('%')), ..owned(surface, character) }
    }

    fn runner(state: &str, turn: u32, stop: Option<&str>, answer: &str) -> RunnerStatus {
        RunnerStatus {
            state: state.into(),
            turn,
            stop: stop.map(Into::into),
            answer: answer.into(),
            ..Default::default()
        }
    }

    fn acp_task(id: &str, status: &str, surface: &str, acp_turn: u32, assigned_ts: f64) -> QueueTask {
        QueueTask { surface: surface.into(), acp_turn, assigned_ts, ..task(id, status, &["a.rs"], &[]) }
    }

    fn decide_acp(
        q: &[QueueTask],
        state: &DispatchState,
        acp: &[(&str, RunnerStatus)],
        now: f64,
    ) -> Vec<Decision> {
        let acp: HashMap<String, RunnerStatus> = acp.iter().map(|(s, st)| ((*s).to_string(), st.clone())).collect();
        let board: Vec<PaneActivity> = state
            .students
            .iter()
            .filter_map(|s| Some(acp_row(s, acp.get(&s.surface)?)))
            .collect();
        let live: HashSet<String> = state.students.iter().map(|s| s.surface.clone()).collect();
        let mut cur = 0;
        decide(q, &board, &live, state, &cfg_for(4), &HashMap::new(), &acp, now, &mut cur)
    }

    #[test]
    fn acp_task_is_harvested_the_moment_its_turn_is_done() {
        let state = DispatchState { students: vec![acp_owned("%5", "아사히")] };
        // 배정 2초 뒤 — TUI 라면 45초 유예와 idle 연속을 기다릴 자리다.
        let q = vec![acp_task("t1", "assigned", "%5", 2, 998.0)];
        assert!(decide_acp(&q, &state, &[("%5", runner("idle", 1, Some("end_turn"), "old"))], 1000.0).is_empty(),
            "the previous turn's answer is not this task's");
        assert!(decide_acp(&q, &state, &[("%5", runner("working", 2, Some("end_turn"), "old"))], 1000.0).is_empty());
        assert_eq!(
            decide_acp(&q, &state, &[("%5", runner("idle", 2, Some("end_turn"), "done"))], 1000.0),
            vec![Decision::Harvest { idx: 0, result: "done".into() }]
        );
    }

    #[test]
    fn acp_runner_death_fails_the_task_unless_its_turn_finished() {
        let state = DispatchState { students: vec![acp_owned("%5", "아사히")] };
        let q = vec![acp_task("t1", "assigned", "%5", 1, 900.0)];
        let mut dead = runner("exited", 1, Some("error"), "");
        dead.error = Some("agent exited".into());
        assert_eq!(
            decide_acp(&q, &state, &[("%5", dead)], 1000.0),
            vec![Decision::Fail { idx: 0, reason: "ACP runner 가 끝났다: agent exited".into() }]
        );
        assert_eq!(
            decide_acp(&q, &state, &[("%5", runner("exited", 1, Some("end_turn"), "ok"))], 1000.0),
            vec![Decision::Harvest { idx: 0, result: "ok".into() }]
        );
    }

    #[test]
    fn acp_runner_that_never_wrote_status_falls_back_to_the_boot_grace() {
        let state = DispatchState { students: vec![acp_owned("%5", "아사히")] };
        let q = vec![acp_task("t1", "assigned", "%5", 1, 990.0)];
        assert!(decide_acp(&q, &state, &[], 1000.0).is_empty(), "still booting");
        assert_eq!(
            decide_acp(&q, &state, &[], 1100.0),
            vec![Decision::Requeue { idx: 0, close_pane: true }]
        );
    }

    #[test]
    fn idle_acp_student_takes_work_without_an_idle_streak() {
        let state = DispatchState { students: vec![acp_owned("%5", "아사히")] };
        let q = vec![task("t2", "pending", &["b.rs"], &[])];
        let d = decide_acp(&q, &state, &[("%5", runner("idle", 3, Some("end_turn"), ""))], 1000.0);
        assert_eq!(
            d,
            vec![Decision::AssignExisting { idx: 0, surface: "%5".into(), character: "아사히".into(), inbox: None }]
        );
    }

    #[test]
    fn working_acp_student_holds_the_files_it_edited() {
        let state = DispatchState { students: vec![acp_owned("%5", "아사히")] };
        let q = vec![task("t2", "pending", &["/repo/a.rs"], &[])];
        let mut busy = runner("working", 1, None, "");
        busy.files = vec!["/repo/a.rs".into()];
        let d = decide_acp(&q, &state, &[("%5", busy)], 1000.0);
        assert!(d.iter().all(|x| !matches!(x, Decision::SpawnFor { .. } | Decision::AssignExisting { .. })), "{d:?}");
    }

    #[test]
    fn exited_acp_student_without_work_is_retired() {
        let state = DispatchState { students: vec![acp_owned("%5", "아사히"), acp_owned("%6", "나기")] };
        let q = vec![acp_task("t1", "assigned", "%6", 1, 900.0)];
        let d = decide_acp(
            &q,
            &state,
            &[("%5", runner("exited", 2, Some("end_turn"), "")), ("%6", runner("working", 1, None, ""))],
            1000.0,
        );
        assert_eq!(d, vec![Decision::Retire { surface: "%5".into() }]);
    }

    #[test]
    fn acp_boot_command_keeps_the_brief_out_of_the_shell_line() {
        let mut cfg = cfg_for(4);
        cfg.acp_harness = "codex".into();
        cfg.heavy_model = "gpt-6.1-sol".into();
        let mut t = task("t1", "pending", &[], &[]);
        t.brief = "여러 줄\n브리프 `$(rm -rf /)`".into();
        let status = std::path::Path::new("/c/acp/5-1.status.json");
        let inbox = std::path::Path::new("/c/acp/5-1.inbox");
        let line = acp_boot_command(&cfg, &t, "/Applications/kasaterm.app/Contents/MacOS/kasa-acp", status, inbox);
        assert_eq!(
            line,
            "'/Applications/kasaterm.app/Contents/MacOS/kasa-acp' run --harness codex \
             --status '/c/acp/5-1.status.json' --inbox '/c/acp/5-1.inbox' --permission ask \
             --mode 'agent-full-access' --set 'model=gpt-6.1-sol'"
        );
        assert!(!line.contains("브리프"));
        cfg.acp_harness = String::new();
        cfg.acp_mode = String::new();
        assert!(!acp_boot_command(&cfg, &t, "kasa-acp", status, inbox).contains("--mode"), "claude follows the user's own default");
    }

    #[test]
    fn acp_boot_line_is_built_for_the_panes_own_shell() {
        use kasa_socket::shell_line::{ShellKind, launch_line};
        let cfg = DispatchConfig { acp_harness: "codex".into(), ..cfg_for(4) };
        let t = task("t1", "pending", &[], &[]);
        let command = acp_boot_command(
            &cfg,
            &t,
            r"C:\Program Files\kasaterm\kasa-acp.exe",
            std::path::Path::new(r"C:\Users\me\.config\kasaterm\acp\5-1.status.json"),
            std::path::Path::new(r"C:\Users\me\.config\kasaterm\acp\5-1.inbox"),
        );
        let ps = launch_line(ShellKind::PowerShell, Some(r"C:\work\repo"), &command, None, None).expect("powershell");
        assert!(ps.starts_with(r"Set-Location -LiteralPath 'C:\work\repo' -ErrorAction Stop; & 'C:\Program Files\kasaterm\kasa-acp.exe' run"), "{ps}");
        let cmd = launch_line(ShellKind::Cmd, Some(r"C:\work\repo"), &command, None, None).expect("cmd");
        assert!(cmd.starts_with(r#"cd /d "C:\work\repo" && "C:\Program Files\kasaterm\kasa-acp.exe" run"#), "{cmd}");
        assert!(cmd.ends_with("--mode agent-full-access\r"), "{cmd}");
    }

    #[test]
    fn acp_is_the_default_runtime() {
        assert_eq!(DispatchConfig::default().runtime, "acp");
        let parsed: DispatchConfig = serde_json::from_str(r#"{"enabled": true}"#).expect("json");
        assert_eq!(parsed.runtime, "acp", "a config file without the key follows the default");
    }

    #[test]
    fn idle_row_detection() {
        assert!(is_idle(&row("%1", "idle", &[])));
        assert!(!is_idle(&row("%1", "working", &[])));
        assert!(!is_idle(&row("%1", "waiting", &[])), "권한 대기는 비어 있는 게 아니다");
    }
}
