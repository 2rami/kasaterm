use super::*;
use kasa_socket::tell::{Address, Hold, Record, State};
use kasa_socket::Backend;
use std::time::Duration;
use std::collections::{BTreeMap,HashSet};
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering};

/// 붙여넣기가 화면에 닿았는지 보는 앞머리·끝머리 길이(공백 제외). 짧은 본문은 통째로 확인된다.
const PROBE_CHARS: usize = 24;
/// 하네스가 긴 붙여넣기를 접어 보이는 자리표시(공백을 뺀 꼴) — claude 는 800자 넘거나 줄바꿈이 셋 이상이면
/// `[Pasted text #1 +3 lines]`, 1만 자 넘으면 가운데를 `[...Truncated text #1 +N lines...]` 로, codex 는
/// `[Pasted Content 1234 chars]`. 좁은 칸에서는 이 표시도 두 줄로 접혀 공백을 빼고 맞춘다.
const COLLAPSED_PASTE: [&str; 3] = ["[Pastedtext#", "[...Truncatedtext#", "[PastedContent"];

const PROOF_DEADLINE: Duration = Duration::from_secs(2);
/// 붙여넣은 글이 화면에 그려지기를 기다리는 한도. 막 뜬 claude 는 첫 붙여넣기를 늦게 그린다 — 2초만 보고
/// Enter 를 보류하면 글은 입력창에 들어가 있는데 제출만 안 된 채 끝났다(2026-10-05 리그 실측: 새 세션 첫
/// 붙여넣기가 0~15초 뒤에 그려졌고, 대화가 있던 칸은 0.1~0.4초). 입력이 그대로인 동안만 기다린다.
const ECHO_DEADLINE: Duration = Duration::from_secs(15);
const ECHO_POLL: Duration = Duration::from_millis(160);
/// 증명이 끝난 뒤 GUI 가 Enter 를 판정하기까지 허용하는 시간. 칸이 많아 이벤트 고리가 바쁘면 250ms 를
/// 넘겨 붙여넣은 글을 둔 채 보류하던 자리다(2026-10-05 「identity proof stale」 두 건). 넘으면 다시 증명한다.
const PROOF_FRESHNESS: Duration = Duration::from_secs(1);
/// 붙여넣기부터 Enter 까지 사람 입력을 붙들어 두는 한도 — 반영 기다림과 마지막 신원 증명을 덮는다.
/// 이것이 먼저 풀리면 그 뒤 친 키가 본문 뒤에 붙는다. 보통은 그보다 훨씬 먼저 `release_input` 이 푼다.
const HOLD_FOR: Duration = Duration::from_secs(20);
const WORKERS: usize = 4;
/// 키를 친 뒤 이만큼은 화면이 아직 못 따라왔을 수 있어 초안 표시를 믿는다. 에코는 수 ms, 이미지 붙여넣기의
/// 첨부 표시는 1초 안팎이라 넉넉히 잡았다. 그 뒤는 화면이 정본이다 — Esc·Ctrl+C 로 비운 입력칸이 Enter 를
/// 칠 때까지 초안으로 남아 tell 을 15분 붙들다 버리던 자리다(2026-10-01, 하루 61건 중 21건).
const DRAFT_TRUST: Duration = Duration::from_secs(5);
/// 받는 칸에서 사람이 마지막으로 친 뒤 이만큼 조용해야 넣는다. 0.3초만 보던 때는 치다 잠깐 멈춘 사이에 쪽지가
/// 들어가 사람이 치던 글·도구 실행이 끊겼다(2026-11-18 「Request interrupted」).
const TYPING_QUIET: Duration = Duration::from_secs(3);
/// 쪽지를 넣은 칸이 그 쪽지로 일을 시작하기를 기다리는 한도. 시작한 것이 보이면 그 일이 끝난 뒤에, 끝내 안
/// 보이면 이 시간이 지나서 다음 쪽지를 넣는다.
const TAKE_DEADLINE: Duration = Duration::from_secs(15);

#[derive(Clone,Debug)]
struct Proof {
    completed: Instant,
    binding_epoch: u64,
    harness: kasa_pty::AgentKind,
}

#[derive(Clone)]
pub(crate) struct Commit {
    record: Record,
    pty: Arc<kasa_pty::PtySession>,
    revision: u64,
    proof: std::result::Result<Proof,String>,
    /// 붙여넣은 시각 — 반영을 기다릴 한도의 기준. 붙여넣기 전에는 `None`.
    pasted_at: Option<Instant>,
}

/// 쪽지를 넣고 그 칸이 받아 가기를 기다리는 중 — 칸 하나에 쪽지가 여럿 줄 서도 앞 것이 모델 차례로 들어간 뒤에
/// 다음 것을 넣는다. 일하는 칸에 이어 넣으면 claude 가 줄 선 입력을 한 덩어리로 합쳐 제출했다(2026-11-18).
#[derive(Clone,Copy,Debug)]
struct Taking { submitted: Instant, seen_busy: bool }

fn taking() -> &'static std::sync::Mutex<HashMap<String,Taking>> {
    static T: std::sync::OnceLock<std::sync::Mutex<HashMap<String,Taking>>> = std::sync::OnceLock::new();
    T.get_or_init(Default::default)
}

/// 앞 쪽지를 아직 받는 중인가. 일하는 동안, 또는 넣은 뒤 일을 시작하는 것이 아직 안 보였고 한도 안이면 그렇다.
fn still_taking(taking: Option<Taking>, busy: bool) -> bool {
    match taking {
        None => false,
        Some(_) if busy => true,
        Some(t) => !t.seen_busy && t.submitted.elapsed() < TAKE_DEADLINE,
    }
}

/// 차례가 끝날 때까지 붙들 쪽지인가. 사람의 말은 책상에서 친 말과 같다 — 일하는 칸이면 claude 는 예약 줄에
/// 세우고 codex 는 진행 중인 턴에 넣는다. 앞 쪽지를 받는 중이어도 기다리지 않는다.
/// codex 칸에는 쪽지도 그렇게 넣는다. 일하는 중의 Enter 는 진행 중인 턴에 한 입력씩 얹혀(steer) claude 처럼 차례
/// 끝에 뭉치지 않는다. claude 는 도구 사이 훅이 받아 가지만 codex 에는 그 길이 없어, 기다리면 차례가 끝날 때까지
/// 못 들어갔다(2026-12-01 일하는 codex 칸에 보낸 쪽지가 몇 분째 `waiting:busy`).
fn waits_for_turn(person: bool, harness: kasa_pty::AgentKind, busy: bool, taking: Option<Taking>) -> bool {
    !person && !matches!(harness, kasa_pty::AgentKind::Codex) && (busy || still_taking(taking, busy))
}

#[derive(Default)]
struct Scheduler { cursor: Option<String>, active: HashSet<String> }

impl Scheduler {
    fn select(&mut self, pending: Vec<Record>, limit: usize) -> Vec<Record> {
        let mut recipients = BTreeMap::<String,Record>::new();
        for record in pending {
            if self.active.contains(&record.address.surface_id) { continue; }
            // 칸마다 맨 앞 하나 — 사람의 말은 차례 끝을 기다리는 쪽지들 앞에 선다.
            match recipients.entry(record.address.surface_id.clone()) {
                std::collections::btree_map::Entry::Vacant(slot) => { slot.insert(record); }
                std::collections::btree_map::Entry::Occupied(mut first) => {
                    if record.person && !first.get().person { first.insert(record); }
                }
            }
        }
        let mut ordered: Vec<_> = recipients.into_iter().collect();
        if let Some(cursor) = &self.cursor {
            let next = ordered.partition_point(|(surface,_)|surface <= cursor);
            let len = ordered.len();
            if len > 0 { ordered.rotate_left(next % len); }
        }
        ordered.into_iter().take(limit).map(|(surface,record)| {
            self.cursor = Some(surface.clone()); self.active.insert(surface); record
        }).collect()
    }
}

fn scheduler() -> &'static std::sync::Mutex<Scheduler> {
    static VALUE: std::sync::OnceLock<std::sync::Mutex<Scheduler>> = std::sync::OnceLock::new();
    VALUE.get_or_init(Default::default)
}

fn release(surface: &str) { scheduler().lock().unwrap().active.remove(surface); }

fn finish(record: &Record, state: State, reason: &str) {
    let record = record.clone(); let reason = reason.to_owned();
    std::thread::spawn(move || {
        let _ = kasa_collab::tell_service::transition(&record.message_id,state,&reason);
        release(&record.address.surface_id);
    });
}

fn deadline_proof<T: Send + 'static>(deadline: Duration, collect: impl FnOnce() -> std::result::Result<T,String> + Send + 'static) -> std::result::Result<T,String> {
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    if ACTIVE.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|(n < WORKERS).then_some(n+1)).is_err() {
        return Err("identity proof workers are occupied".into());
    }
    let (tx,rx) = std::sync::mpsc::channel();
    struct Permit(&'static AtomicUsize);
    impl Drop for Permit { fn drop(&mut self) { self.0.fetch_sub(1,Ordering::AcqRel); } }
    let permit = Permit(&ACTIVE);
    std::thread::spawn(move || {
        let _permit = permit;
        let result = collect();
        let _ = tx.send(result);
    });
    rx.recv_timeout(deadline).map_err(|_|"identity proof deadline expired".to_string())?
}

fn collect_proof(backend: Arc<crate::socket::PtyBackend>, record: Record, pty: Arc<kasa_pty::PtySession>) -> std::result::Result<Proof,String> {
    deadline_proof(PROOF_DEADLINE,move || {
        let epoch = backend.tell_binding_epoch(&record.address.surface_id);
        let identity = backend.collab_tell_identity(&record.address.surface_id).map_err(|e|e.to_string())?;
        if Address::parse(&identity).ok().as_ref() != Some(&record.address)
            || identity["agent_pid"].as_u64() != Some(record.receiver_agent_pid as u64)
            || backend.tell_binding_epoch(&record.address.surface_id) != epoch
            || !kasa_pty::lookup_session(&record.address.surface_id).is_some_and(|current|Arc::ptr_eq(&current,&pty)) {
            return Err("live target session, binding or PTY changed".into());
        }
        let harness = identity["harness"].as_str().and_then(kasa_pty::AgentKind::from_id)
            .filter(|kind|matches!(kind,kasa_pty::AgentKind::Claude | kasa_pty::AgentKind::Codex))
            .ok_or_else(||"unsupported harness identity".to_owned())?;
        Ok(Proof { completed:Instant::now(),binding_epoch:epoch,harness })
    })
}

/// 지금 화면 한 장을 행 배열로.
fn live_cells(pty: &kasa_pty::PtySession) -> (Vec<Vec<GridCell>>, kasa_bridge::screen::ScreenUpdate) {
    let screen = pty.live_screen();
    let mut cells = vec![Vec::new();screen.rows as usize];
    for (index,row) in &screen.dirty {
        if let Some(target) = cells.get_mut(*index as usize) { *target = row.clone(); }
    }
    (cells,screen)
}

/// 입력창 안의 글 — 붙여넣은 글이 거기 들어갔는지 보는 자리. 입력창을 못 찾으면 `None`.
fn input_box_text(cells: &[Vec<GridCell>]) -> Option<String> {
    let rows = crate::screenread::prompt_box(cells)?.rows();
    Some(cells[rows].iter().map(|row|row.iter().map(|cell|cell.ch).filter(|ch|*ch != '\0').chain(['\n']).collect::<String>()).collect())
}

/// 입력창에 보이는 글(`shown`)이 붙여넣은 본문인가. 앞머리·끝머리 중 하나가 보이거나 접힌 자리표시가 있으면
/// 된다. 앞머리만 보면, 좁은 칸에서 긴 본문이 여러 줄로 접힐 때 claude 입력창이 커서 쪽 끝 몇 줄만 보여 줘
/// 글은 다 들어갔는데 Enter 를 보류했다(2026-10-05 리그 52칸·395자 재현: 입력창에 마지막 6줄만). 붙여넣기 직후
/// 커서는 본문 끝에 있으므로 끝머리는 늘 보인다. 어느 쪽이든 24자는 남의 글과 우연히 겹치지 않는다.
fn paste_echoed(body: &str, shown: &str) -> bool {
    let compact = |text: &str|text.chars().filter(|c|!c.is_whitespace()).collect::<Vec<char>>();
    let body = compact(body);
    if body.is_empty() { return false; }
    let shown: String = compact(shown).into_iter().collect();
    let head: String = body.iter().take(PROBE_CHARS).collect();
    let tail: String = body[body.len().saturating_sub(PROBE_CHARS)..].iter().collect();
    shown.contains(&head) || shown.contains(&tail) || COLLAPSED_PASTE.iter().any(|mark|shown.contains(mark))
}

/// Enter 직전 신원 증명의 상태.
#[derive(Debug,PartialEq,Eq)]
enum ProofState { Current, Renew, Broken }

#[derive(Debug,PartialEq,Eq)]
enum CommitStep { Enter, Wait, Prove, Withhold(&'static str) }

/// 붙여넣은 뒤 한 번 볼 때의 판정. 입력이나 대상이 바뀌었으면(`blocked`) 기다리지 않고 보류한다 — 기다림이
/// 남의 입력 위에 Enter 를 치는 일은 없다. 글이 아직 안 그려졌으면 한도까지 더 보고, 그려졌으면 신원을 새로
/// 증명받아 그 증명이 살아 있을 때만 Enter 를 친다. 증명 일꾼이 다 찼거나 늦은 것은 다시 받는다.
fn commit_step(blocked: Option<&'static str>, echoed: bool, proof: ProofState, since_paste: Option<Duration>) -> CommitStep {
    if let Some(why) = blocked { return CommitStep::Withhold(why); }
    if proof == ProofState::Broken { return CommitStep::Withhold("receiver identity no longer matches"); }
    if echoed && proof == ProofState::Current { return CommitStep::Enter; }
    if !since_paste.is_some_and(|waited|waited < ECHO_DEADLINE) {
        return CommitStep::Withhold(if echoed { "identity proof not renewed in time" } else { "paste echo not seen" });
    }
    if echoed { CommitStep::Prove } else { CommitStep::Wait }
}

/// 증명 실패 중 다시 받으면 되는 것 — 일꾼이 다 찼거나 기한을 넘긴 것. 나머지는 대상이 바뀐 것이다.
fn proof_transient(reason: &str) -> bool { reason.contains("occupied") || reason.contains("deadline") }

/// 잠시 두고 GUI 에 Enter 판정을 맡긴다 — 반영을 기다리는 동안 되풀이된다. 신원 증명은 `prove` 일 때만 새로
/// 받는다(글이 보인 뒤). 기다리는 매 회차마다 증명하면 일꾼 넷을 한 칸이 붙들어 다른 칸 쪽지가 밀린다.
fn schedule_commit(backend: Arc<crate::socket::PtyBackend>, proxy: winit::event_loop::EventLoopProxy<UserEvent>, mut commit: Commit, prove: bool) {
    std::thread::spawn(move || {
        std::thread::sleep(ECHO_POLL);
        if prove {
            match collect_proof(backend,commit.record.clone(),commit.pty.clone()) {
                Ok(proof) => commit.proof = Ok(proof),
                Err(reason) if proof_transient(&reason) => {}
                Err(reason) => commit.proof = Err(reason),
            }
        }
        if proxy.send_event(UserEvent::SafeTellCommit(commit.clone())).is_err() {
            let _ = commit.pty.release_input();
            finish(&commit.record,State::Uncertain,"GUI stopped after paste; automatic retry prohibited");
        }
    });
}

fn begin_proof(backend: Arc<crate::socket::PtyBackend>, proxy: winit::event_loop::EventLoopProxy<UserEvent>, record: Record) {
    std::thread::spawn(move || {
        let Some(pty) = kasa_pty::lookup_session(&record.address.surface_id) else {
            finish(&record,State::Failed,"live target PTY disappeared"); return;
        };
        let revision = pty.input_revision();
        let proof = collect_proof(backend,record.clone(),pty.clone());
        if let Err(reason) = &proof {
            if reason.contains("occupied") || reason.contains("deadline") { release(&record.address.surface_id); }
            else { finish(&record,State::Failed,reason); }
            return;
        }
        if kasa_collab::tell_service::transition(&record.message_id,State::Dispatching,"identity proven; awaiting guarded first write").is_err() {
            release(&record.address.surface_id); return;
        }
        let delivery = Commit {record,pty,revision,proof,pasted_at:None};
        if proxy.send_event(UserEvent::SafeTellReady(delivery.clone())).is_err() {
            finish(&delivery.record,State::Failed,"GUI stopped before the first write");
        }
    });
}
const WATCH_POLL: Duration = Duration::from_secs(20);
const WATCH_TICK: Duration = Duration::from_secs(5);

/// 보낸 쪽지 하나 — 끝날 때까지 지켜본다.
struct Watch {
    id: String,
    address: serde_json::Value,
    notify: String,
    label: String,
    first_line: String,
    sent_at: Instant,
    next_poll: Instant,
}

fn watches() -> &'static std::sync::Mutex<Vec<Watch>> {
    static VALUE: std::sync::OnceLock<std::sync::Mutex<Vec<Watch>>> = std::sync::OnceLock::new();
    VALUE.get_or_init(Default::default)
}

/// 이 기기 창이 보낸 쪽지를 맡는다. 보낸 쪽은 `tell --status` 를 따로 보지 않으면 버려진 줄을 몰랐다
/// (2026-10-01: 15분 만료 두 건을 받는 쪽이 먼저 알아챘다).
pub(crate) fn watch_sent(receipt: &serde_json::Value, notify: &serde_json::Value, params: &serde_json::Value) {
    if !matches!(receipt["state"].as_str(), Some("accepted" | "dispatching")) { return; }
    let (Some(id), Some(surface)) = (receipt["message_id"].as_str(), notify["surface"].as_str()) else { return };
    let label = notify["label"].as_str().or_else(||receipt["address"]["surface_id"].as_str()).unwrap_or("받는 창");
    let body = params["body"].as_str().unwrap_or_default();
    let line = body.lines().map(str::trim).find(|line|!line.is_empty()).unwrap_or_default();
    let line = line.strip_prefix('⟦').and_then(|rest|rest.split_once('⟧')).map_or(line,|(_,rest)|rest.trim_start());
    let mut first_line: String = line.chars().take(40).collect();
    if line.chars().count() > 40 { first_line.push('…'); }
    let now = Instant::now();
    watches().lock().unwrap().push(Watch {
        id: id.into(), address: receipt["address"].clone(), notify: surface.into(), label: label.into(),
        first_line, sent_at: now, next_poll: now + WATCH_POLL,
    });
    // GUI 틱에 붙어 있으면 칸이 다 쉬는 동안 이벤트 루프가 잠들어, 버려진 쪽지를 다음에 화면이 깨어날 때에야
    // 알렸다(2026-10-06 리그: 만료 뒤 1분 넘게 조용) — 지켜보기는 제 스레드에서 돈다.
    static WATCHER: std::sync::Once = std::sync::Once::new();
    WATCHER.call_once(||{ std::thread::spawn(||loop { std::thread::sleep(WATCH_TICK); poll_watches(); }); });
}

/// 지켜보는 쪽지마다 영수증을 다시 묻고, 버려졌을 때만 보낸 칸 mod 의 토스트로 알린다. 예전엔 대기·버려짐·
/// 확인 못 함을 보낸 칸에 tell 로 넣었는데, 그것이 정식 프롬프트라 한 시간에 여러 번 보낸 쪽 턴을 깨워 일을
/// 끊었다(2026-10-06). 대기와 확인 못 함은 영수증과 받는 칸 표시에만 남는다.
fn poll_watches() {
    let now = Instant::now();
    let due: Vec<(String,serde_json::Value)> = watches().lock().unwrap().iter()
        .filter(|watch|watch.next_poll <= now).map(|watch|(watch.id.clone(),watch.address.clone())).collect();
    for (id,address) in due {
        // 다른 기기 영수증은 HTTP 라 늦을 수 있어 목록 자물쇠 밖에서 묻는다.
        let receipt = kasa_collab::tell_service::status(&serde_json::json!({"message_id":id,"address":address}));
        let notice = {
            let mut list = watches().lock().unwrap();
            let Some(index) = list.iter().position(|watch|watch.id == id) else { continue };
            list[index].next_poll = Instant::now() + WATCH_POLL;
            let step = match &receipt {
                Ok(receipt) => watch_step(&list[index],receipt),
                // 영수증을 못 물으면(다른 기기가 꺼짐 등) 다음 차례에 다시 본다 — 하루가 지나면 영수증째 없다.
                Err(_) if list[index].sent_at.elapsed() > Duration::from_millis(kasa_socket::tell::RECEIPT_LIFETIME_MS) => WatchStep::Drop(None),
                Err(_) => WatchStep::Keep,
            };
            match step {
                WatchStep::Keep => None,
                WatchStep::Drop(notice) => {
                    let watch = list.remove(index);
                    notice.map(|text|(watch.notify,text))
                }
            }
        };
        // mod 없는 칸(codex·mod 없는 claude)에는 턴을 안 깨우고 띄울 자리가 없다 — 영수증이 정본이다.
        if let Some((surface,text)) = notice { kasa_students::claude_mod::notice(&surface,&text); }
    }
}

enum WatchStep { Keep, Drop(Option<String>) }

fn watch_step(watch: &Watch, receipt: &serde_json::Value) -> WatchStep {
    match receipt["state"].as_str() {
        Some("failed") => {
            let reason = receipt["reason"].as_str().unwrap_or_default();
            let why = if reason == "queued message expired" { "기다리다 만료됐어요" } else { reason };
            // 토스트 칸이 좁아 쪽지 ID 는 잘린다 — 사람은 받는 칸과 첫 줄로 알아보고, ID 는 영수증에 있다.
            WatchStep::Drop(Some(format!("쪽지 못 감 → {} — {why}. «{}»", watch.label, watch.first_line)))
        }
        Some("submitted" | "uncertain") => WatchStep::Drop(None),
        _ => WatchStep::Keep,
    }
}

/// tell 로 들어간 「지금 일」 — 받는 pane 의 다음 턴 시작 훅이 가져가 claude 세션 이름으로 쓴다. 입력칸에
/// `/rename` 을 쳐 넣으면 사람이 쓰던 글과 섞일 수 있어, 프롬프트 제출 훅의 공식 `sessionTitle` 로 간다.
/// claude 가 바쁘면 그 글은 줄을 섰다 제출되므로 한 시간까지 기다린다.
fn session_titles() -> &'static std::sync::Mutex<HashMap<String,(String,Instant)>> {
    static VALUE: std::sync::OnceLock<std::sync::Mutex<HashMap<String,(String,Instant)>>> = std::sync::OnceLock::new();
    VALUE.get_or_init(Default::default)
}

pub(crate) fn take_session_title(surface: &str) -> Option<String> {
    let (title,at) = session_titles().lock().unwrap().remove(surface)?;
    (at.elapsed() < Duration::from_secs(kasa_socket::tell::QUEUE_TTL_SECONDS)).then_some(title)
}

impl std::fmt::Debug for Commit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TellCommit").field("message_id",&self.record.message_id).finish()
    }
}

#[cfg(test)]
fn prompt_empty(cells: &[Vec<GridCell>], cursor_row: usize, harness: kasa_pty::AgentKind) -> bool {
    prompt_empty_at(cells,cursor_row,2,harness)
}

fn prompt_empty_at(cells: &[Vec<GridCell>], cursor_row: usize, cursor_col: usize, harness: kasa_pty::AgentKind) -> bool {
    prompt_empty_with_particles(cells, cursor_row, cursor_col, harness, false)
}

fn prompt_empty_with_particles(cells: &[Vec<GridCell>], cursor_row: usize, cursor_col: usize, harness: kasa_pty::AgentKind, particles: bool) -> bool {
    use crate::screenread::PromptBox;
    use kasa_bridge::screen::Color;
    let Some(row) = cells.get(cursor_row) else { return false };
    let prompt = |ch: char| match harness {
        kasa_pty::AgentKind::Claude => ch == '❯',
        kasa_pty::AgentKind::Codex => crate::screenread::is_codex_composer_marker(ch),
        _ => false,
    };
    let blank = |cell: &GridCell|cell.ch == '\0' || cell.ch.is_whitespace()
        || (particles && harness == kasa_pty::AgentKind::Codex && crate::screenread::is_particle(cell.ch));
    let Some(marker) = row.iter().position(|cell|!blank(cell)) else { return false };
    if !prompt(row[marker].ch) { return false; }
    let region = crate::screenread::prompt_box(cells).and_then(|area| {
        let supported = matches!((&area,harness),
            (PromptBox::Bordered {..},kasa_pty::AgentKind::Claude)
            | (PromptBox::Filled {..},kasa_pty::AgentKind::Codex));
        let rows = area.rows();
        (supported && rows.contains(&cursor_row)).then_some(rows)
    });
    let mut placeholder = false;
    if let Some(first) = row.iter().enumerate().skip(marker+1).find(|(_,cell)|!blank(cell)).map(|(index,_)|index) {
        // A hint is not editable text: it starts at the insertion cursor,
        // has a distinct muted style and belongs to a recognized input box.
        let hint = &row[first];
        let muted = hint.dim || matches!(hint.fg,Color::Idx(8) | Color::Idx(240..=247))
            || matches!(hint.fg,Color::Rgb(r,g,b) if r == g && g == b && (80..=190).contains(&r));
        let distinct = hint.dim != row[marker].dim || hint.fg != row[marker].fg;
        placeholder = region.is_some() && cursor_col == first && muted && distinct
            && row[first..].iter().filter(|cell|!blank(cell)).all(|cell|
                cell.fg == hint.fg && cell.dim == hint.dim && !cell.bold && !cell.inverse && !cell.hidden);
        if !placeholder { return false; }
    }
    let input = region.clone().unwrap_or(cursor_row..cells.len());
    // Footer text is outside the bordered/filled input region. The identical
    // text inside that region remains a draft, regardless of its wording.
    for (index,row) in cells[input.clone()].iter().enumerate() {
        let absolute = input.start+index;
        if absolute == cursor_row { continue; }
        if row.iter().any(|cell|!blank(cell)) { return false; }
    }
    if !placeholder && row.iter().skip(marker+1).any(|cell|!blank(cell)) { return false; }
    let start = region.as_ref().map_or(cursor_row,|range|range.start);
    for row in cells[start.saturating_sub(3)..start].iter().rev() {
        let text: String = row.iter().map(|cell|cell.ch).collect();
        let lower = text.to_lowercase();
        if lower.contains("[image") || lower.contains("[attachment") || lower.contains("[pasted text")
            || lower.contains("image #") || text.contains('\u{fffc}') { return false; }
    }
    true
}

/// 입력창에 사람이 쓰던 글이 있고 커서가 그 글 끝이다 — 폰·미러가 친 Enter 앞에 출처 꼬리표를 쳐 넣어도 되는 때
/// (`kasa_socket::tell::origin_tag`). 승인·고르기·이어 하기·대화 목록 창, 빈 입력창, 슬래시·셸·메모 명령은 아니다 —
/// 거기에 글자를 치면 메뉴를 고르거나 명령 인자가 된다.
pub(crate) fn composer_has_draft(pty: &kasa_pty::PtySession) -> bool {
    let Some(harness) = pty.active_agent() else { return false };
    let (cells, screen) = live_cells(pty);
    composer_draft_at(&cells, screen.cursor_row as usize, screen.cursor_col as usize, harness)
}

fn composer_draft_at(cells: &[Vec<GridCell>], row: usize, col: usize, harness: kasa_pty::AgentKind) -> bool {
    use crate::screenread::{self, PromptBox};
    let Some(area) = screenread::prompt_box(cells) else { return false };
    let rows = area.rows();
    let supported = matches!((&area, harness), (PromptBox::Bordered {..}, kasa_pty::AgentKind::Claude)
        | (PromptBox::Filled {..}, kasa_pty::AgentKind::Codex));
    if !supported || !rows.contains(&row) || crate::input::rows_show_approval_prompt(cells).is_some()
        || screenread::screen_is_resume_picker(cells) || screenread::screen_is_agents_list(cells)
        || screenread::screen_is_ask_picker(cells) || prompt_empty_with_particles(cells, row, col, harness, true) {
        return false;
    }
    let edge = |ch: char| ch == '\0' || ch.is_whitespace() || matches!(ch, '│' | '┃' | '║');
    let marker = |ch: char| ch == '❯' || screenread::is_codex_composer_marker(ch);
    let typed = |r: &Vec<GridCell>| r.iter().any(|cell| !edge(cell.ch) && !marker(cell.ch));
    let draft: String = cells[rows.clone()].iter().flat_map(|r| r.iter().map(|cell| cell.ch)).collect();
    let draft = draft.trim_start_matches(|ch: char| edge(ch) || marker(ch));
    if draft.starts_with(['/', '!', '#']) {
        return false;
    }
    // 커서가 마지막 글 줄의 끝 — 글 가운데에서 친 Enter 에 붙이면 꼬리표가 글 가운데 박힌다.
    let last = rows.clone().filter(|&r| cells.get(r).is_some_and(typed)).last();
    last == Some(row) && cells[row].iter().skip(col).all(|cell| edge(cell.ch))
}

pub(crate) fn resumed_input_ready(pty: &kasa_pty::PtySession, harness: kasa_pty::AgentKind) -> bool {
    let (cells, screen) = live_cells(pty);
    screen.bracketed_paste && resumed_prompt_ready(&cells, screen.cursor_row as usize, screen.cursor_col as usize, harness)
}

fn resumed_prompt_ready(cells: &[Vec<GridCell>], row: usize, col: usize, harness: kasa_pty::AgentKind) -> bool {
    use crate::screenread::{self, PromptBox};
    let Some(area) = screenread::prompt_box(cells) else { return false };
    matches!((&area, harness), (PromptBox::Bordered {..}, kasa_pty::AgentKind::Claude)
        | (PromptBox::Filled {..}, kasa_pty::AgentKind::Codex))
        && area.rows().contains(&row)
        && crate::input::rows_show_approval_prompt(cells).is_none()
        && !screenread::screen_is_resume_picker(cells)
        && !screenread::screen_is_agents_list(cells)
        && !screenread::screen_is_ask_picker(cells)
        && prompt_empty_with_particles(cells, row, col, harness, true)
}

impl App {
    pub(crate) fn tell_composing(&self, surface: &str) -> bool {
        let owner = self.os_ime_surface.as_deref().or_else(||self.ime_focus.as_ref().and_then(crate::ImeFocus::terminal_surface));
        (self.in_preedit || !self.preedit.is_empty() || self.os_ime_surface.is_some())
            && owner.is_none_or(|owner|owner == surface || self.ws.lock().unwrap().active_tab_pid(owner) == surface)
    }

    /// 증명 뒤 대상이 바뀌었나 — 바뀌었으면 무엇이 바뀌었는지. 영수증에 그 말이 실린다.
    fn tell_target_change(&self, delivery: &Commit) -> Option<&'static str> {
        let Ok(proof) = &delivery.proof else { return Some("proof missing") };
        let surface = delivery.record.address.surface_id.as_str();
        if !self.socket_backend.as_ref().is_some_and(|backend|backend.tell_binding_epoch(surface) == proof.binding_epoch) {
            return Some("target transcript binding changed");
        }
        if kasa_collab::surface_keys::get(surface).as_deref() != Some(delivery.record.address.surface_key.as_str()) {
            return Some("target surface identity changed");
        }
        // 탭 안의 학생도 받는다 — 바깥 pane 의 **활성 탭**이 아니라 그 surface 의 PTY 를 본다.
        // 활성 탭이 다른 학생이면 늘 「PTY 바뀜」으로 실패했다(2026-09-16 미니 미도리 실측).
        if !self.pty.get(surface).is_some_and(|current|Arc::ptr_eq(current,&delivery.pty)) {
            return Some("target PTY replaced");
        }
        if delivery.pty.input_closed() { return Some("target input closed"); }
        None
    }

    fn tell_proof_current(&self, delivery: &Commit) -> bool {
        delivery.proof.as_ref().is_ok_and(|proof|proof.completed.elapsed() <= PROOF_FRESHNESS)
            && delivery.pty.input_revision() == delivery.revision
            && delivery.record.expires_at_ms > kasa_socket::tell::now_ms()
    }

    /// `empty` — 붙여넣기 전 판정. 사람이 쓰던 글·막 친 키·조합 중인 글이 있거나, claude 칸이 일하는 중이거나 앞
    /// 쪽지를 아직 받는 중이면 넣지 않고 기다린다. 사람 초안을 치우고 넣던 길은 걷었다 — 치우기·되돌리기 사이에 사람이
    /// 치던 입력과 도구 실행이 끊겼다(2026-11-18).
    fn tell_ready(&self, record: &Record, pty: &kasa_pty::PtySession, harness: kasa_pty::AgentKind, empty: bool) -> std::result::Result<(),Hold> {
        if pty.input_closed() { return Err(Hold::Closed); }
        // 붙여넣은 뒤(`empty` 가 거짓)에 시작된 한글 조합은 입력이 붙들려 있어 본문에 안 섞인다 — 그것 때문에
        // Enter 를 보류하면 본문이 입력창에 남아 사람 글과 함께 제출된다.
        if empty && self.tell_composing(&record.address.surface_id) { return Err(Hold::Composition); }
        let (cells,screen) = live_cells(pty);
        if !screen.bracketed_paste { return Err(Hold::PasteMode); }
        // 사람 차례(승인·질문)면 글을 안 넣는다 — 판정이 정본이고, 아래 화면 검사는 지금
        // 커서 아래에 승인 위젯이 그려져 있나 보는 기계적 보호막이다(배경 탭 포함).
        if self.collab.hub.state(&record.address.surface_id).needs_you()
            || crate::input::rows_show_approval_prompt(&cells).is_some() { return Err(Hold::Approval); }
        if !empty { return Ok(()); }
        let surface = record.address.surface_id.as_str();
        let busy = self.collab.hub.state(surface).is_busy();
        if waits_for_turn(record.person, harness, busy, taking().lock().unwrap().get(surface).copied()) { return Err(Hold::Busy); }
        if pty.input_draft_recent(DRAFT_TRUST) || !pty.input_quiet_for(TYPING_QUIET) { return Err(Hold::Typing); }
        if !prompt_empty_at(&cells,screen.cursor_row as usize,screen.cursor_col as usize,harness) { return Err(Hold::Draft); }
        Ok(())
    }

    /// 쪽지를 넣은 칸이 일을 시작했나 본다 — 시작한 것을 본 칸은 쉬면 다음 쪽지를 받는다. 다 받은 칸은 놓는다.
    fn tell_watch_taking(&self) {
        let mut taking = taking().lock().unwrap();
        taking.retain(|surface,t| {
            let busy = self.collab.hub.state(surface).is_busy();
            t.seen_busy |= busy;
            still_taking(Some(*t), busy)
        });
    }

    pub(crate) fn safe_tell_tick(&mut self) {
        static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        static BATCH_ACTIVE: AtomicBool = AtomicBool::new(false);
        {
            let Ok(mut last) = LAST.lock() else { return };
            if last.is_some_and(|at|at.elapsed() < Duration::from_millis(500)) { return; }
            *last = Some(Instant::now());
        }
        self.tell_watch_taking();
        let Some(backend) = self.socket_backend.clone() else { return };
        if BATCH_ACTIVE.swap(true,Ordering::AcqRel) { return; }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Ok(pending) = kasa_collab::tell_service::pending() {
                let selected = scheduler().lock().unwrap().select(pending,WORKERS);
                for record in selected { begin_proof(backend.clone(),proxy.clone(),record); }
            }
            BATCH_ACTIVE.store(false,Ordering::Release);
        });
    }

    pub(crate) fn safe_tell_ready(&mut self, delivery: &Commit) {
        if let Some(why) = self.tell_target_change(delivery) {
            eprintln!("[tell] {} → {} 실패: {why}", delivery.record.message_id, delivery.record.address.surface_id);
            finish(&delivery.record,State::Failed,&format!("{why} before the first write"));
            return;
        }
        // claude 칸은 쉬는 차례에만 붙여넣는다. 일하는 칸에 넣으면 claude 가 줄 세웠다가 그 사이 온 다른 쪽지·사람 글과
        // 한 입력으로 합쳐 제출했고, 진행 중인 도구 실행이 끊기기도 했다(2026-11-18).
        let proof = delivery.proof.as_ref().unwrap();
        let hold = if self.tell_proof_current(delivery) { self.tell_ready(&delivery.record,&delivery.pty,proof.harness,true).err() }
            else { Some(Hold::Identity) };
        if let Some(hold) = hold {
            let state = if delivery.record.reject_if_busy { State::Failed } else { State::Accepted };
            finish(&delivery.record,state,hold.reason());
            return;
        }
        let payload = format!("\x1b[200~{}\x1b[201~",delivery.record.body);
        // 붙여넣기와 Enter 사이에 사람이 친 글이 본문 뒤에 붙어 함께 제출되던 자리다(2026-09-29 「빈 입력창에 뭐 치면
        // 같이 전송」). 그 사이 입력은 붙들었다가 Enter 뒤(또는 보류 뒤) 친 순서대로 흘려보낸다.
        delivery.pty.hold_input(HOLD_FOR);
        let pasted = delivery.pty.send_bytes_guarded(payload.as_bytes(),Some(delivery.revision));
        kasa_pty::input_trace::note("tell-paste", &delivery.record.address.surface_id,
            format!("{}B {} — Enter 까지 사람 키를 붙든다", payload.len(), if pasted.is_ok() { "ok" } else { "실패" }));
        let revision = match pasted {
            Ok(revision) => revision,
            Err(_) => {
                let _ = delivery.pty.release_input();
                finish(&delivery.record,State::Uncertain,"paste write failed or input changed; automatic retry prohibited"); return;
            }
        };
        let Some(backend) = self.socket_backend.clone() else {
            let _ = delivery.pty.release_input();
            finish(&delivery.record,State::Uncertain,"receiver disappeared after paste"); return;
        };
        let mut commit = delivery.clone(); commit.revision = revision; commit.pasted_at = Some(Instant::now());
        schedule_commit(backend,self.proxy.clone(),commit,true);
    }

    pub(crate) fn safe_tell_commit(&mut self, commit: &Commit) {
        let proof = match &commit.proof {
            Ok(proof) if proof.completed.elapsed() <= PROOF_FRESHNESS => ProofState::Current,
            Ok(_) => ProofState::Renew,
            Err(_) => ProofState::Broken,
        };
        // 보류 사유를 하나로 뭉치면 영수증만 보고는 무엇이 막았는지 가를 수 없다(2026-09-29 두 건).
        let blocked = commit.proof.as_ref().ok().and_then(|proof| self.tell_target_change(commit)
            .or_else(||(commit.pty.input_revision() != commit.revision).then_some("input changed after paste"))
            .or_else(||(commit.record.expires_at_ms <= kasa_socket::tell::now_ms()).then_some("tell expired"))
            .or_else(||self.tell_ready(&commit.record,&commit.pty,proof.harness,false).err().map(Hold::reason)));
        // 입력창 안을 본다. 화면 맨 아래 30줄만 보면, 대화가 아직 없는 새 세션은 입력창이 화면
        // **위쪽**에 있어 큰 창에서 그 범위 밖이었다 — 글은 들어갔는데 에코를 못 찾아 Enter 를
        // 영영 보류했다(2026-09-28 실측: 44행 창, 입력창 9행). 입력창을 못 찾는 하네스만 옛 방식.
        let shown = input_box_text(&live_cells(&commit.pty).0).unwrap_or_else(||commit.pty.visible_text(30));
        let echoed = paste_echoed(&commit.record.body,&shown);
        let step = commit_step(blocked,echoed,proof,commit.pasted_at.map(|at|at.elapsed()));
        match step {
            CommitStep::Enter => {}
            CommitStep::Wait | CommitStep::Prove if self.socket_backend.is_some() => {
                schedule_commit(self.socket_backend.clone().unwrap(),self.proxy.clone(),commit.clone(),step == CommitStep::Prove);
                return;
            }
            _ => {
                let why = match (&step,&commit.proof) {
                    (_,Err(reason)) => format!("identity proof failed: {reason}"),
                    (CommitStep::Withhold(why),_) => why.to_string(),
                    _ => "receiver disappeared after paste".into(),
                };
                eprintln!("[tell] {} → {} Enter 보류: {why}", commit.record.message_id, commit.record.address.surface_id);
                kasa_pty::input_trace::note("tell-withheld", &commit.record.address.surface_id, why.clone());
                let _ = commit.pty.release_input();
                finish(&commit.record,State::Uncertain,&format!("Enter withheld: {why}"));
                return;
            }
        }
        // 제목은 Enter **앞에** 맡긴다 — Enter 가 닿자마자 claude 의 제출 훅이 가져가러 온다. 슬래시 명령(`/rename`)은
        // 제출 훅을 안 거쳐, 맡겨 두면 다음 프롬프트까지 남았다가 그 사이 사람이 바꾼 이름을 되돌린다.
        // 칸 제목은 따로 꽂지 않는다. 훅이 넣은 세션 이름을 꼬리 스캔이 칸 머리로 옮긴다 — 따로 꽂으면 세션 이름과 갈린다.
        let surface = commit.record.address.surface_id.clone();
        if !commit.record.title.is_empty() && !commit.record.body.starts_with('/') {
            session_titles().lock().unwrap().insert(surface.clone(),(commit.record.title.clone(),Instant::now()));
        }
        let result = commit.pty.send_bytes_guarded(b"\r",Some(commit.revision));
        kasa_pty::input_trace::note("tell-enter", &surface, if result.is_ok() { "ok".into() } else { "실패".into() });
        if result.is_err() { session_titles().lock().unwrap().remove(&surface); }
        else { taking().lock().unwrap().insert(surface.clone(),Taking { submitted: Instant::now(), seen_busy: false }); }
        let _ = commit.pty.release_input();
        let (state,reason) = if result.is_ok() { (State::Submitted,"paste and Enter writes succeeded; model read is unconfirmed") }
            else { (State::Uncertain,"Enter write unconfirmed; automatic retry prohibited") };
        finish(&commit.record,state,reason);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(text: &str) -> Vec<GridCell> { text.chars().map(|ch|GridCell {ch,..GridCell::blank()}).collect() }
    fn record(surface: &str) -> Record {
        Record {message_id:kasa_socket::tell::new_message_id(),address:Address {
            machine_id:"fixture-local-machine".into(),surface_key:surface.into(),surface_id:surface.into(),
            session_id:"session".into(),instance_id:"instance".into()},body:"hello".into(),
            body_hash:kasa_socket::tell::fingerprint("hello"),state:State::Accepted,reason:String::new(),
            accepted_at_ms:0,updated_at_ms:0,expires_at_ms:u64::MAX,reject_if_busy:false,person:false,receiver_agent_pid:1,title:String::new()}
    }

    #[test]
    fn multiline_draft_attachments_and_unknown_placeholder_never_count_as_empty() {
        use kasa_pty::AgentKind::Codex;
        assert!(!prompt_empty(&[row("›"),row("  second draft line")],0,Codex));
        assert!(!prompt_empty(&[row("›"),row("────────────────────"),row("draft beyond separator")],0,Codex));
        assert!(!prompt_empty(&[row("[Image #1]"),row("›")],1,Codex));
        assert!(!prompt_empty(&[row("› Find and fix a bug")],0,Codex));
        assert!(!prompt_empty(&[row("›"),row("unverified footer or draft")],0,Codex));
    }

    fn input_box(harness: kasa_pty::AgentKind, input: &[String], footer: &str) -> Vec<Vec<GridCell>> {
        let wide = |text: &str| { let mut row = row(text); row.resize(90,GridCell::blank()); row };
        let filled = |text: &str| {
            let mut row = wide(text);
            for cell in &mut row { cell.bg = kasa_bridge::screen::Color::Rgb(63,69,77); }
            row
        };
        let mut rows = vec![wide("Thinking… (esc to interrupt)")];
        match harness {
            kasa_pty::AgentKind::Claude => {
                rows.push(wide(&"─".repeat(90)));
                rows.extend(input.iter().map(|text|wide(text)));
                rows.push(wide(&"─".repeat(90)));
            }
            kasa_pty::AgentKind::Codex => {
                rows.push(filled(""));
                rows.extend(input.iter().map(|text|filled(text)));
                rows.push(filled(""));
            }
            _ => unreachable!(),
        }
        rows.push(wide(footer)); rows.push(wide("")); rows
    }

    #[test]
    fn real_input_boundaries_allow_footers_but_protect_identical_draft_text() {
        use kasa_pty::AgentKind::{Claude,Codex};
        for (harness,prompt,footer) in [
            (Claude,"❯","  bypass permissions on (shift+tab to cycle)"),
            (Codex,"›","  gpt-5.5 medium · kasaterm · main · Ask for approval · Context 3% used"),
            (Codex,"»","  GPT-6-Astra ultra · main · kasaterm · Context 52% used · Main [default]"),
        ] {
            let empty = input_box(harness,&[prompt.into()],footer);
            assert!(prompt_empty_at(&empty,2,2,harness));
            let draft = input_box(harness,&[prompt.into(),footer.into()],footer);
            assert!(!prompt_empty_at(&draft,2,2,harness));
            let multiline = input_box(harness,&[prompt.into(),"  first draft line".into(),"  second line".into()],footer);
            assert!(!prompt_empty_at(&multiline,2,2,harness));
            let attached = input_box(harness,&[prompt.into(),"  [Image #1]".into()],footer);
            assert!(!prompt_empty_at(&attached,2,2,harness));
            let mut pending_attachment = empty.clone();
            pending_attachment[0] = row("[Attachment: image.png]");
            assert!(!prompt_empty_at(&pending_attachment,2,2,harness));
            // Text-only slices lack a real box edge and cannot prove footer ownership.
            assert!(!prompt_empty_at(&[row(prompt),row(footer)],0,2,harness));
        }
    }

    #[test]
    fn resumed_conversation_requires_the_live_input_box_and_tolerates_astra_particles() {
        use kasa_pty::AgentKind::{Claude, Codex};
        for (harness, marker) in [(Claude, "❯"), (Codex, "›"), (Codex, "»")] {
            let rows = input_box(harness, &[marker.into()], "status");
            assert!(resumed_prompt_ready(&rows, 2, 2, harness));
            assert!(!resumed_prompt_ready(&rows, 0, 2, harness));
            assert!(!resumed_prompt_ready(&[row(marker)], 0, 2, harness));
            let draft = input_box(harness, &[format!("{marker} draft")], "status");
            assert!(!resumed_prompt_ready(&draft, 2, 7, harness));
            let approval = input_box(harness, &[format!("{marker} 1. Yes"), "  2. No".into()], "status");
            assert!(!resumed_prompt_ready(&approval, 2, 2, harness));
        }
        let mut astra = input_box(Codex, &["›   ⠁  ⢀".into()], "status");
        astra[1][5].ch = '⠄';
        astra[3][10].ch = '⠁';
        assert!(resumed_prompt_ready(&astra, 2, 2, Codex));
        assert!(!prompt_empty_at(&astra, 2, 2, Codex), "tell draft protection remains conservative");
    }

    #[test]
    fn styled_placeholder_requires_input_geometry_and_the_insertion_cursor() {
        use kasa_pty::AgentKind::{Claude,Codex};
        for (harness,prompt,hint,footer) in [
            (Claude,"❯","Try \"fix lint errors\"","  bypass permissions on (shift+tab to cycle)"),
            (Codex,"›","Run /review on my current changes","  gpt-5.5 medium · main · Context 3% used"),
            (Codex,"»","Ask Codex to do anything","  GPT-6-Astra ultra · main · Context 52% used"),
        ] {
            let text = format!("{prompt} {hint}");
            let typed = input_box(harness,&[text.clone()],footer);
            assert!(!prompt_empty_at(&typed,2,2,harness));
            let mut placeholder = typed.clone();
            for cell in placeholder[2].iter_mut().skip(2) {
                cell.fg = kasa_bridge::screen::Color::Idx(8); cell.dim = true;
            }
            assert!(prompt_empty_at(&placeholder,2,2,harness));
            assert!(!prompt_empty_at(&placeholder,2,text.chars().count(),harness));
            let continuation = input_box(harness,&[prompt.into(),hint.into()],footer);
            assert!(!prompt_empty_at(&continuation,2,2,harness));
            let no_geometry = vec![placeholder[2].clone()];
            if harness == Claude { assert!(!prompt_empty_at(&no_geometry,0,2,harness)); }
        }
    }

    #[test]
    fn approval_and_question_options_inside_real_input_regions_remain_blocked() {
        use kasa_pty::AgentKind::{Claude,Codex};
        for (harness,prompt) in [(Claude,"❯"),(Codex,"›")] {
            for option in ["1. Yes","1. First option"] {
                let rows = input_box(harness,&[format!("{prompt} {option}"),"  2. Second option".into()],"status");
                assert!(!prompt_empty_at(&rows,2,2,harness));
                assert!(crate::input::rows_show_approval_prompt(&rows).is_some());
            }
        }
    }

    #[test]
    fn working_output_allows_empty_input_while_approval_and_question_are_blocked() {
        use kasa_pty::AgentKind::{Claude,Codex};
        for (harness,prompt) in [(Claude,"❯"),(Codex,"›")] {
            let cells = [row("Thinking... build running"),row(prompt)];
            assert!(prompt_empty(&cells,1,harness));
            assert!(crate::input::rows_show_approval_prompt(&cells).is_none());
            let cells = [row("Which option should be used?"),row(&format!("{prompt} 1. First"))];
            assert!(!prompt_empty(&cells,1,harness));
            assert!(crate::input::rows_show_approval_prompt(&cells).is_some());
        }
        assert!(!prompt_empty(&[row("$ ")],0,Claude));
    }

    #[test]
    fn eight_waiting_recipients_do_not_starve_the_ninth_ready_recipient() {
        let pending: Vec<_> = (0..9).map(|n|record(&format!("%{n:02}"))).collect();
        let mut scheduler = Scheduler::default();
        let mut seen = HashSet::new();
        for _ in 0..3 {
            for record in scheduler.select(pending.clone(),WORKERS) { seen.insert(record.address.surface_id); }
            scheduler.active.clear();
        }
        assert!(seen.contains("%08"));
        assert_eq!(seen.len(),9);
    }

    #[test]
    fn recipient_is_serialized_while_another_recipient_remains_eligible() {
        let mut scheduler = Scheduler::default();
        let selected = scheduler.select(vec![record("%1"),record("%1"),record("%2")],WORKERS);
        assert_eq!(selected.len(),2);
        assert!(scheduler.select(vec![record("%1"),record("%2")],WORKERS).is_empty());
        assert_eq!(scheduler.select(vec![record("%3")],WORKERS).len(),1);
    }

    #[test]
    fn a_persons_message_does_not_wait_for_the_turn_or_behind_queued_notes() {
        let just_sent = Some(Taking { submitted: Instant::now(), seen_busy: false });
        let claude = kasa_pty::AgentKind::Claude;
        assert!(waits_for_turn(false,claude,true,None) && waits_for_turn(false,claude,false,just_sent), "쪽지는 차례 끝·앞 쪽지를 기다린다");
        assert!(!waits_for_turn(true,claude,true,None) && !waits_for_turn(true,claude,false,just_sent));
        let person = Record { person: true, ..record("%1") };
        let selected = Scheduler::default().select(vec![record("%1"),person.clone(),record("%1")],WORKERS);
        assert_eq!(selected.iter().map(|r|r.message_id.as_str()).collect::<Vec<_>>(),[person.message_id.as_str()]);
    }

    #[test]
    fn a_working_codex_pane_takes_a_note_into_its_running_turn() {
        let codex = kasa_pty::AgentKind::Codex;
        let just_sent = Some(Taking { submitted: Instant::now(), seen_busy: true });
        assert!(!waits_for_turn(false,codex,true,None), "일하는 codex 칸은 쪽지를 진행 중인 턴에 받는다");
        assert!(!waits_for_turn(false,codex,true,just_sent), "앞 쪽지가 진행 중인 턴에 있어도 다음 것을 얹는다");
        assert!(waits_for_turn(false,kasa_pty::AgentKind::Claude,true,None), "claude 는 도구 사이 훅이나 차례 끝에 받는다");
    }

    #[derive(Clone)]
    struct Capture(Arc<std::sync::Mutex<Vec<Vec<u8>>>>);
    impl std::io::Write for Capture {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.0.lock().unwrap().push(bytes.to_vec()); Ok(bytes.len()) }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    fn fake_pty() -> (Arc<kasa_pty::PtySession>,Capture,crossbeam_channel::Sender<kasa_pty::ExtEvent>) {
        let (events,receiver) = crossbeam_channel::unbounded();
        let capture = Capture(Default::default());
        let session = kasa_pty::PtySession::start_external(kasa_pty::PtyOptions {
            pane_id:format!("tell-proof-{}",kasa_socket::tell::new_message_id()),cols:40,rows:8,..Default::default()
        },kasa_pty::ExternalIo {events:receiver,writer:Box::new(capture.clone()),on_resize:Arc::new(|_,_|{})}).unwrap();
        (Arc::new(session),capture,events)
    }

    #[test]
    fn deadline_worker_returns_evidence_off_thread_without_late_pty_input() {
        let (pty,capture,_events) = fake_pty();
        let caller = std::thread::current().id();
        let other = deadline_proof(Duration::from_secs(1),||Ok(std::thread::current().id())).unwrap();
        assert_ne!(caller,other);
        let revision = pty.input_revision();
        let observed = pty.clone();
        let late = deadline_proof(Duration::from_millis(10),move || {
            std::thread::sleep(Duration::from_millis(80)); Ok(observed.input_revision())
        });
        assert!(late.unwrap_err().contains("deadline"));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(pty.input_revision(),revision);
        assert!(capture.0.lock().unwrap().is_empty());
    }

    #[test]
    fn fake_pty_retains_multiline_and_pending_attachment_drafts() {
        let (pty,capture,_events) = fake_pty();
        pty.send_bytes(b"\r").unwrap();
        assert!(!pty.input_draft_present());
        pty.send_bytes(b"first\nsecond").unwrap();
        assert!(pty.input_draft_present());
        pty.send_bytes(b"\r").unwrap();
        let revision = pty.input_revision();
        pty.reserve_input_draft();
        assert!(pty.input_draft_present());
        assert!(pty.send_bytes_guarded(b"message",Some(revision)).is_err());
        assert_eq!(capture.0.lock().unwrap().as_slice(),[b"\r".to_vec(),b"first\nsecond".to_vec(),b"\r".to_vec()]);
    }

    /// 새 학생: 부팅 줄은 `send` 로 LF 로 끝나 초안 표시가 선 채 claude 가 뜬다. SessionStart 가
    /// 그 표시를 거둬야 첫 tell 이 들어간다 — 이 거둠을 빼면 첫 단언이 깨진다(한 번 빼 보고 확인했다).
    /// 부팅 줄 뒤에 사람이 친 글은 진짜 초안이라 SessionStart 가 와도 지키고, PTY 가 막 떠 아무것도
    /// 안 들어간 창(초기값 초안)도 빈 창으로 친다.
    /// 막 뜬 claude 는 붙여넣기를 늦게 그린다 — 입력이 그대로면 한도까지 기다리고, 누가 끼어들었거나
    /// 한도를 넘으면 보류한다. 기다림이 없으면 둘째 줄이 깨진다. 글이 보였는데 증명이 늦었거나 일꾼이
    /// 찼으면(`Renew`) 다시 증명받는다 — 붙여넣은 글을 둔 채 보류하던 「stale」·「proof missing」 자리다.
    #[test]
    fn slow_paste_echo_waits_but_interference_never_does() {
        use ProofState::{Broken,Current,Renew};
        let ms = Duration::from_millis;
        let early = Some(ms(160));
        assert_eq!(commit_step(None,true,Current,early),CommitStep::Enter);
        assert_eq!(commit_step(None,false,Current,early),CommitStep::Wait);
        assert_eq!(commit_step(None,false,Renew,Some(ms(10_000))),CommitStep::Wait, "새 세션은 수 초 늦게 그린다");
        assert_eq!(commit_step(None,false,Current,Some(ECHO_DEADLINE)),CommitStep::Withhold("paste echo not seen"));
        assert_eq!(commit_step(Some("input changed after paste"),false,Current,early),CommitStep::Withhold("input changed after paste"));
        assert_eq!(commit_step(Some("input changed after paste"),true,Current,early),CommitStep::Withhold("input changed after paste"));
        assert_eq!(commit_step(None,false,Current,None),CommitStep::Withhold("paste echo not seen"));
        assert_eq!(commit_step(None,true,Renew,early),CommitStep::Prove, "늦은 증명은 다시 받는다");
        assert_eq!(commit_step(None,true,Renew,Some(ECHO_DEADLINE)),CommitStep::Withhold("identity proof not renewed in time"));
        assert!(matches!(commit_step(None,true,Broken,early),CommitStep::Withhold(_)), "신원이 바뀌었으면 기다리지 않는다");
        assert!(proof_transient("identity proof workers are occupied") && proof_transient("identity proof deadline expired"));
        assert!(!proof_transient("live target session, binding or PTY changed"));
    }

    /// 2026-10-05 리그(52칸) 재현 화면: 395자 한 줄 본문을 붙이자 claude 입력창이 끝쪽 6줄만 보여 줘
    /// 앞머리가 없었다. 끝머리로 확인한다. 접힌 자리표시는 좁은 칸에서 두 줄로 갈려도 맞는다.
    #[test]
    fn echo_accepts_the_tail_when_a_narrow_box_scrolls_the_head_away() {
        let filler = "검증 문장을 늘리는 채움 글입니다 — 답은 받음 한 단어. ".repeat(9);
        let body = format!("⟦아즈사⟧ 폰 터미널 세로 스크롤 맡은 아즈사다. 원인: Claude 전체 화면은 alt 화면+마우스(SGR) 모드라 {filler}");
        let shown = "❯ 검증 문장을 늘리는 채움 글입니다 — 답은 받음 한\n  단어. 검증 문장을 늘리는 채움 글입니다 — 답은\n\
                     받음 한 단어. 검증 문장을 늘리는 채움 글입니다 —\n  답은 받음 한 단어. 검증 문장을 늘리는 채움\n\
                     글입니다 — 답은 받음 한 단어. 검증 문장을 늘리는\n  채움 글입니다 — 답은 받음 한 단어.\n";
        assert!(paste_echoed(&body,shown));
        assert!(paste_echoed(&body,&format!("❯ {}\n",&body.chars().take(40).collect::<String>())), "앞머리만 보여도 된다");
        assert!(!paste_echoed(&body,"❯ 남이 쓰던 초안 한 줄\n"));
        assert!(!paste_echoed(&body,"❯ Try \"how do I log an error?\"\n"), "빈 입력창의 예시 문구는 에코가 아니다");
        assert!(paste_echoed("a\nb\nc\nd","❯ [Pasted text #1 +3\n  lines]\n"));
        assert!(paste_echoed("long","› [Pasted Content 1204 chars]\n"));
        assert!(paste_echoed("long","❯ head [...Truncated text #2 +80 lines...] tail\n"));
        assert!(!paste_echoed("","❯ \n"));
    }

    #[test]
    fn the_origin_tag_goes_only_after_a_draft_with_the_cursor_at_its_end() {
        use kasa_pty::AgentKind::{Claude, Codex};
        let rule = row(&"─".repeat(40));
        let screen = |line: &str| vec![row("▐▛███▜▌ Claude Code"), row(""), rule.clone(), row(line), rule.clone(), row("  footer")];
        let draft = screen("❯ commit please");
        assert!(composer_draft_at(&draft, 3, 15, Claude), "글 끝 커서");
        assert!(!composer_draft_at(&draft, 3, 8, Claude), "글 가운데 커서");
        assert!(!composer_draft_at(&screen("❯ "), 3, 2, Claude), "빈 입력창");
        assert!(!composer_draft_at(&screen("❯ /model"), 3, 8, Claude), "슬래시 명령");
        assert!(!composer_draft_at(&screen("❯ !ls"), 3, 5, Claude), "셸 명령");
        assert!(!composer_draft_at(&draft, 3, 15, Codex), "하네스와 입력창 모양이 다르면 모른다");
        assert!(!composer_draft_at(&[row("plain shell $ ls")], 0, 16, Claude), "입력창이 없다");
    }

    /// 2026-11-18 모모이 칸 실화면: 747자 쪽지가 입력칸을 넘쳐 앞 5줄이 접히고(`↑ 5 more`) `❯` 행이 사라졌다.
    /// 위에 칠해진 지난 질문을 입력창으로 읽어 Enter 를 보류했다(같은 칸 12번).
    #[test]
    fn echo_reads_the_scrolled_box_not_the_shaded_past_prompt() {
        let shaded = |text: &str| row(text).into_iter()
            .map(|cell|GridCell {bg:kasa_bridge::screen::Color::Rgb(55,55,55),..cell}).collect::<Vec<_>>();
        let cells = vec![
            shaded("❯ ⟦미도리⟧ [미도리] 알림: 지금 서울 관문(kasa-relay)을 main 48a53430 판으로"),
            shaded("  갈아 끼워요 — 업링크가 몇 초 끊겼다 다시 붙어요."),
            row(""),
            row("- 옛 판은 백업해 뒀고, 문제가 생기면 바로 되돌려요."),
            row(""),
            row(&format!("─── ↑ 5 more {} 작업 영역: 배포 확인·미도리 소견 ─","─".repeat(30))),
            row("  보류 문턱·끊긴 올리기·탭 끄기(「꺼질 때 마지막 한 번·기기 빼면 묘비」는 안"),
            row("  만든 것이라 고침) midori/browser-sync-doc-rules 7579992, windows-port 위"),
            row("  FF 가능."),
            row(&"─".repeat(78)),
            row("  ⏵⏵ bypass permissions on (shift+tab to cycle)"),
        ];
        let body = "⟦미도리⟧ [미도리] ① 관문: … ② 브라우저 레포 문서 보류 문턱·끊긴 올리기·탭 끄기(「꺼질 때 마지막 한 번·\
                    기기 빼면 묘비」는 안 만든 것이라 고침) midori/browser-sync-doc-rules 7579992, windows-port 위 FF 가능.";
        let shown = input_box_text(&cells).expect("접힌 입력칸");
        assert!(!shown.contains("알림"), "지난 질문은 입력창이 아니다: {shown:?}");
        assert!(paste_echoed(body,&shown));
    }

    /// 새 세션 화면: 입력창이 맨 위에 있고 아래 40줄이 비었다 — 바닥 30줄만 보던 에코 확인이
    /// 놓친 배치다. 넓은 글자의 빈칸(`\0`)도 글을 끊지 않는다.
    #[test]
    fn echo_is_read_from_the_input_box_wherever_it_sits() {
        let rule = row(&"─".repeat(40));
        let mut cells = vec![row("▐▛███▜▌ Claude Code"), row(""), rule.clone(),
            row("❯ ⟦프\0라\0나\0⟧ 검\0증\0용"), rule, row("  footer")];
        cells.extend(std::iter::repeat_with(||row("")).take(40));
        let text = input_box_text(&cells).expect("입력창");
        let compact: String = text.chars().filter(|c|!c.is_whitespace()).collect();
        assert!(compact.contains("⟦프라나⟧검증용"), "{compact:?}");
        assert!(!compact.contains("footer"), "입력창 밖은 안 본다");
        assert!(input_box_text(&[row("plain shell $")]).is_none(), "입력창이 없으면 옛 방식으로 넘긴다");
    }

    #[test]
    fn session_start_clears_the_boot_line_draft_but_keeps_later_typing() {
        let (pty,_capture,_events) = fake_pty();
        pty.send_bytes(b"claude --session-id x\n").unwrap();
        assert!(pty.input_draft_present(), "LF 로 끝난 부팅 줄은 제출로 안 친다");
        assert!(pty.agent_session_started());
        assert!(!pty.input_draft_present(), "새 세션의 입력창은 비어 있다");

        let (typed,_capture,_events) = fake_pty();
        typed.send_bytes(b"claude\n").unwrap();
        std::thread::sleep(Duration::from_millis(2));
        typed.send_bytes(b"half typed").unwrap();
        assert!(!typed.agent_session_started());
        assert!(typed.input_draft_present(), "부팅 줄 뒤에 친 글은 지킨다");

        let (fresh,_capture,_events) = fake_pty();
        assert!(fresh.input_draft_present());
        assert!(fresh.agent_session_started());
        assert!(!fresh.input_draft_present());
    }

    /// 칸 하나에 쪽지 여럿: 앞 것을 넣은 뒤 그 칸이 일을 시작해 끝낼 때까지 다음 것은 기다린다. 시작이 끝내 안
    /// 보이면 한도 뒤에 넣는다. 일하는 claude 칸은 앞 쪽지가 없어도 기다린다(`tell_ready` 의 일하는 중 판정).
    #[test]
    fn one_tell_at_a_time_and_never_into_a_working_turn() {
        let just = Taking { submitted: Instant::now(), seen_busy: false };
        assert!(!still_taking(None,false));
        assert!(still_taking(Some(just),true), "앞 쪽지로 일하는 중이면 기다린다");
        assert!(still_taking(Some(just),false), "넣은 직후 아직 일을 시작 안 했으면 기다린다");
        assert!(!still_taking(Some(Taking { seen_busy: true, ..just }),false), "일을 시작했다 끝냈으면 다음 것");
        let stale = Taking { submitted: Instant::now() - TAKE_DEADLINE, seen_busy: false };
        assert!(!still_taking(Some(stale),false), "시작이 끝내 안 보이면 한도 뒤에 넣는다");
        assert!(TYPING_QUIET >= Duration::from_secs(3), "치다 잠깐 멈춘 사이에 넣지 않는다");
    }

    #[test]
    fn the_sender_hears_only_a_drop_and_never_while_it_waits() {
        let watch = Watch {
            id: "kt1.1.0123456789abcdef".into(), address: serde_json::json!({}), notify: "%25".into(),
            label: "아즈사@맥북".into(), first_line: "새 일 — 보드 걷기".into(),
            sent_at: Instant::now() - Duration::from_secs(3000), next_poll: Instant::now(),
        };
        let held = serde_json::json!({"state":"accepted","reason":Hold::Draft.reason(),"expires_at_ms":0});
        assert!(matches!(watch_step(&watch,&held), WatchStep::Keep), "오래 막혀도 보낸 칸엔 안 알린다");
        let queued = serde_json::json!({"state":"accepted","reason":kasa_socket::tell::STORED_REASON,"expires_at_ms":0});
        assert!(matches!(watch_step(&watch,&queued), WatchStep::Keep));
        let expired = serde_json::json!({"state":"failed","reason":"queued message expired"});
        let WatchStep::Drop(Some(gone)) = watch_step(&watch,&expired) else { panic!("버려지면 토스트 한 줄") };
        assert!(gone.starts_with("쪽지 못 감 → 아즈사@맥북") && gone.contains("만료") && gone.contains("보드 걷기"), "{gone}");
        assert!(!gone.starts_with('['), "프롬프트 꼴 머리표를 달지 않는다: {gone}");
        let uncertain = serde_json::json!({"state":"uncertain","reason":"GUI stopped after paste"});
        assert!(matches!(watch_step(&watch,&uncertain), WatchStep::Drop(None)), "확인 못 함은 영수증에만");
        let delivered = serde_json::json!({"state":"submitted","reason":""});
        assert!(matches!(watch_step(&watch,&delivered), WatchStep::Drop(None)), "들어가면 조용히 놓는다");
    }
}
