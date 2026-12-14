//! 칸 이벤트 흐름 — 칸에서 일어난 일을 프로세스 전역 일련번호로 적는다(`kasaterm-cli events`·`wait`).
//!
//! 읽기 스레드가 그 자리에서 낸다: 명령 끝(OSC 133 `D`)·셸 끝(EOF)·폴더 바뀜(OSC 9;9)·알림(OSC 777).
//! 받는 쪽은 `since` 번호 뒤의 것만 받고, 답에 실린 `last` 로 다음을 묻는다 — 상태를 읽은 번호부터 이벤트를 이어
//! 받으면 그 사이에 빠지는 일이 없다. 명령 원문·출력처럼 민감할 수 있는 값은 싣지 않는다(블록 id 로 따로 읽는다).
//!
//! 칸 번호(`%N`)는 비면 다시 쓰이므로 이벤트마다 세션 일련번호(`instance`)를 단다. 닫힌 칸이 뒤늦게 내는
//! `pane.exited` 가 같은 번호로 새로 뜬 칸을 끝난 것으로 만들면 안 된다.
//!
//! 새 종류는 [`What`] 에 변형 하나와 내는 자리 한 줄이다. 학생 상태 보고(OSC 7501)가 들어오면
//! `agent.state_changed` 를 같은 식으로 붙인다 — 앱 쪽에서 낼 때는 `lookup_session(id)` 의
//! [`crate::PtySession::event_source`] 로 낸다.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 들고 있는 이벤트 수. 한 칸이 1초에 몇 개를 넘기는 일이 드물어 몇 분 끊겼다 이어 받아도 넉넉하다.
const KEEP: usize = 2048;
/// 한 답에 싣는 이벤트 상한 — 넘치면 `last` 가 실은 것까지만 가리켜 다음 물음이 이어 받는다.
const BATCH: usize = 500;
/// 알림 글 상한. 이벤트는 화면에 띄울 한 줄이지 본문 전달 통로가 아니다.
const NOTE_MAX: usize = 300;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind")]
pub enum What {
    /// 셸 통합(OSC 133)이 알린 명령 끝. `exit_code` 가 없으면 `D` 없이 다음 명령이 시작된 것이다.
    #[serde(rename = "pane.command_finished")]
    CommandFinished { block: u64, exit_code: Option<i32>, duration_ms: Option<u64>, tui: bool },
    #[serde(rename = "pane.exited")]
    Exited,
    #[serde(rename = "pane.cwd_changed")]
    CwdChanged { cwd: String },
    #[serde(rename = "pane.notification")]
    Notification { title: String, body: String },
}

#[derive(Clone, Debug, Serialize)]
pub struct PaneEvent {
    pub seq: u64,
    pub at_ms: u64,
    pub pane: String,
    pub instance: u64,
    #[serde(flatten)]
    pub what: What,
}

/// 이벤트를 내는 세션의 이름표. 읽기 스레드가 한 벌 쥔다.
#[derive(Clone, Debug)]
pub struct Source {
    pane: String,
    instance: u64,
}

impl Source {
    pub(crate) fn new(pane: &str, instance: u64) -> Self {
        Self { pane: pane.to_owned(), instance }
    }

    pub(crate) fn pane(&self) -> &str {
        &self.pane
    }

    pub fn emit(&self, what: What) {
        let hub = hub();
        let mut log = hub.log.lock().unwrap_or_else(|e| e.into_inner());
        log.last += 1;
        let event = PaneEvent { seq: log.last, at_ms: now_ms(), pane: self.pane.clone(), instance: self.instance, what };
        log.events.push_back(event);
        while log.events.len() > KEEP {
            log.events.pop_front();
        }
        drop(log);
        hub.wake.notify_all();
    }
}

struct Hub {
    log: Mutex<Log>,
    wake: Condvar,
}

#[derive(Default)]
struct Log {
    last: u64,
    events: VecDeque<PaneEvent>,
}

fn hub() -> &'static Hub {
    static HUB: OnceLock<Hub> = OnceLock::new();
    HUB.get_or_init(|| Hub { log: Mutex::default(), wake: Condvar::new() })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// 이 프로세스가 번호를 매기기 시작한 때. 앱이 다시 뜨면 번호가 처음부터라, 받는 쪽은 이 값이 바뀌면
/// 옛 번호로 이어 받지 않는다.
pub fn epoch() -> u64 {
    static EPOCH: OnceLock<u64> = OnceLock::new();
    *EPOCH.get_or_init(now_ms)
}

pub fn last() -> u64 {
    hub().log.lock().unwrap_or_else(|e| e.into_inner()).last
}

pub struct Batch {
    pub events: Vec<PaneEvent>,
    pub last: u64,
    /// `since` 가 이 프로세스 번호보다 앞섰거나(앱이 다시 떴다) 그 사이 이벤트가 밀려나 빈틈이 생겼다.
    pub reset: bool,
}

fn collect(log: &Log, since: u64, pane: Option<&str>) -> Batch {
    let oldest = log.events.front().map_or(log.last + 1, |e| e.seq);
    let ahead = since > log.last;
    let mut events = Vec::new();
    let mut last = log.last;
    if !ahead {
        for event in log.events.iter().filter(|e| e.seq > since && pane.is_none_or(|p| p == e.pane)) {
            if events.len() == BATCH {
                last = events.last().map_or(since, |e: &PaneEvent| e.seq);
                break;
            }
            events.push(event.clone());
        }
    }
    Batch { events, last, reset: ahead || since + 1 < oldest }
}

/// `since` 뒤의 이벤트가 생기거나 `stop` 이 참이 되거나 `deadline` 이 될 때까지 기다린다.
/// `tick` 이 있으면 그 간격마다 `stop` 을 다시 본다 — 화면 글자·칸 닫힘은 이벤트가 아니라서.
pub fn wait_for(since: u64, pane: Option<&str>, deadline: Instant, tick: Option<Duration>, mut stop: impl FnMut() -> bool) -> Batch {
    let hub = hub();
    loop {
        let stopped = stop();
        let log = hub.log.lock().unwrap_or_else(|e| e.into_inner());
        let batch = collect(&log, since, pane);
        let now = Instant::now();
        if stopped || !batch.events.is_empty() || batch.reset || now >= deadline {
            return batch;
        }
        let nap = tick.map_or(deadline - now, |t| t.min(deadline - now));
        drop(hub.wake.wait_timeout(log, nap).unwrap_or_else(|e| e.into_inner()));
    }
}

/// 한 번의 물음 — 소켓 `pane.events` 와 HTTP `/collab/events` 가 같은 모양으로 받는다.
#[derive(Debug, Default)]
pub struct Ask {
    pub pane: Option<String>,
    /// 없으면 지금부터 — 지난 이벤트 없이 상태와 `last` 만 받는다.
    pub since: Option<u64>,
    pub wait: Duration,
    /// 이 정규식이 칸에 뜨면 기다림을 끝낸다. 셸 통합 칸은 도는 명령의 출력만, 통합 없는 칸·전체 화면 프로그램은
    /// 화면을 본다 — 지난번 실행이 남긴 「ready」에 속지 않게.
    pub text: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Answer {
    pub epoch: u64,
    pub last: u64,
    pub reset: bool,
    pub events: Vec<PaneEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextHit>,
}

/// 기다리는 쪽이 「지금 도는 게 있나」를 이벤트 없이 판정할 재료.
#[derive(Debug, Serialize)]
pub struct PaneView {
    pub id: String,
    pub exists: bool,
    pub instance: Option<u64>,
    /// 셸 통합 표지(OSC 133)를 본 적이 있다 — 없으면 종료 코드를 모르고 `job` 으로만 판정한다.
    pub integration: bool,
    /// 바이트가 다른 기기에서 오는 거울 칸이다. 이벤트도 그 바이트에서 나온다.
    pub mirror: bool,
    /// 칸을 띄운 셸 이름(`zsh`) — 통합 표지가 아직 안 온 새 zsh 칸을 기다릴지 가른다.
    pub shell: Option<String>,
    pub alt_screen: bool,
    /// 셸 아래에서 도는 프로세스가 있나. 거울처럼 프로세스 표를 못 보면 없다.
    pub job: Option<bool>,
    pub block: Option<BlockView>,
}

#[derive(Debug, Serialize)]
pub struct BlockView {
    pub id: u64,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub tui: bool,
}

#[derive(Debug, Serialize)]
pub struct TextHit {
    pub line: String,
}

/// `exists` 는 그 칸이 아직 창에 있나(앱 배치). 닫힌 칸도 되살리기 목록에서 세션이 살아 있어 등록부만으로는 못 가른다.
pub fn answer(ask: &Ask, exists: &dyn Fn(&str) -> bool) -> Result<Answer, String> {
    let pane = ask.pane.as_deref().filter(|p| !p.is_empty());
    let pattern = match ask.text.as_deref().filter(|t| !t.is_empty()) {
        Some(_) if pane.is_none() => return Err("text 는 칸 하나에만 걸 수 있어요".into()),
        Some(text) => Some(regex::Regex::new(text).map_err(|e| format!("정규식이 틀렸어요: {e}"))?),
        None => None,
    };
    let since = ask.since.unwrap_or_else(last);
    let deadline = Instant::now() + ask.wait;
    let tick = pane.map(|_| Duration::from_millis(250));
    let mut hit = None;
    let mut gone = false;
    let batch = wait_for(since, pane, deadline, tick, || {
        let Some(id) = pane else { return false };
        gone = !exists(id);
        if !gone {
            hit = pattern.as_ref().and_then(|re| text_hit(id, re));
        }
        gone || hit.is_some()
    });
    Ok(Answer {
        epoch: epoch(),
        last: batch.last,
        reset: batch.reset,
        events: batch.events,
        pane: pane.map(|id| view(id, !gone && exists(id))),
        text: hit,
    })
}

fn view(id: &str, exists: bool) -> PaneView {
    let session = exists.then(|| crate::lookup_session(id)).flatten();
    let Some(s) = session else {
        return PaneView { id: id.into(), exists, instance: None, integration: false, mirror: false, shell: None, alt_screen: false, job: None, block: None };
    };
    let block = s.blocks_arc().lock().unwrap_or_else(|e| e.into_inner()).back().map(|b| BlockView {
        id: b.id,
        running: b.duration_ms.is_none(),
        exit_code: b.exit_code,
        duration_ms: b.duration_ms,
        tui: b.is_tui,
    });
    PaneView {
        id: id.into(),
        exists,
        instance: Some(s.instance()),
        integration: s.blocks_rev() > 0,
        mirror: s.is_external(),
        shell: s.shell_program().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p).to_owned()),
        alt_screen: s.alt_screen(),
        job: (!s.is_external() && s.shell_pid().is_some()).then(|| s.running_job().is_some()),
        block,
    }
}

/// 셸 통합이 있는 칸은 도는 명령의 출력만 본다. 도는 게 없으면 새 글이 나올 데가 없으니 화면도 보지 않는다 —
/// `launch` 직후 시작 표지가 오기 전에 물으면 화면에 남은 지난 실행의 글을 잡기 때문이다. 전체 화면 프로그램과
/// 통합 없는 셸만 화면을 본다.
fn text_hit(id: &str, re: &regex::Regex) -> Option<TextHit> {
    let session = crate::lookup_session(id)?;
    let last = session.blocks_arc().lock().unwrap_or_else(|e| e.into_inner()).back()
        .map(|b| (b.duration_ms.is_none(), b.is_tui, b.output.clone()));
    let lines: Vec<String> = match last {
        Some((true, false, output)) => crate::block_lines::block_lines(&output).iter()
            .map(|line| line.iter().map(|span| span.text.as_str()).collect())
            .collect(),
        Some((false, _, _)) if !session.alt_screen() => return None,
        None if session.blocks_rev() > 0 => return None,
        _ => session.visible_text(usize::MAX).lines().map(str::to_owned).collect(),
    };
    lines.iter().rev().find(|line| re.is_match(line)).map(|line| TextHit { line: clip(line.trim_end()) })
}

pub(crate) fn clip(text: &str) -> String {
    match text.char_indices().nth(NOTE_MAX) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_pane(tag: &str) -> Source {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Source::new(&format!("%ev-{tag}-{n}"), 9_000_000 + n)
    }

    #[test]
    fn numbers_climb_and_filter_by_pane() {
        let (a, b) = (fresh_pane("a"), fresh_pane("b"));
        let start = last();
        a.emit(What::CwdChanged { cwd: "/tmp".into() });
        b.emit(What::Exited);
        a.emit(What::Exited);
        let mine = wait_for(start, Some(a.pane()), Instant::now(), None, || false);
        assert_eq!(mine.events.iter().map(|e| &e.what).collect::<Vec<_>>(), [&What::CwdChanged { cwd: "/tmp".into() }, &What::Exited]);
        assert!(mine.events.windows(2).all(|w| w[0].seq < w[1].seq));
        assert!(mine.last >= mine.events[1].seq);
        assert!(!mine.reset);
    }

    #[test]
    fn a_waiter_wakes_on_the_next_event() {
        let a = fresh_pane("wake");
        let since = last();
        let source = a.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            source.emit(What::CommandFinished { block: 3, exit_code: Some(1), duration_ms: Some(5), tui: false });
        });
        let started = Instant::now();
        let got = wait_for(since, Some(a.pane()), Instant::now() + Duration::from_secs(5), None, || false);
        t.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(4));
        assert_eq!(got.events.len(), 1);
        assert_eq!(got.events[0].instance, a.instance);
    }

    #[test]
    fn a_number_from_another_run_asks_for_a_reset() {
        let got = wait_for(u64::MAX / 2, None, Instant::now(), None, || false);
        assert!(got.reset);
        assert!(got.events.is_empty());
    }

    #[test]
    fn events_serialize_as_flat_kinds_without_command_text() {
        let a = fresh_pane("json");
        let since = last();
        a.emit(What::CommandFinished { block: 7, exit_code: None, duration_ms: Some(12), tui: true });
        let got = wait_for(since, Some(a.pane()), Instant::now(), None, || false);
        let value = serde_json::to_value(&got.events[0]).unwrap();
        assert_eq!(value["kind"], "pane.command_finished");
        assert_eq!(value["block"], 7);
        assert!(value["exit_code"].is_null());
        assert_eq!(value["tui"], true);
        assert!(value.get("command").is_none());
        let exited = serde_json::to_value(PaneEvent { seq: 1, at_ms: 0, pane: "%1".into(), instance: 2, what: What::Exited }).unwrap();
        assert_eq!(exited["kind"], "pane.exited");
    }

    #[test]
    fn a_closed_pane_ends_the_wait_and_reports_gone() {
        let a = fresh_pane("gone");
        let ask = Ask { pane: Some(a.pane().into()), wait: Duration::from_secs(5), ..Ask::default() };
        let started = Instant::now();
        let got = answer(&ask, &|_| false).unwrap();
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(got.pane.as_ref().map(|p| p.exists), Some(false));
    }

    #[test]
    fn text_needs_a_pane_and_a_valid_pattern() {
        let bad = Ask { pane: Some("%x".into()), text: Some("(".into()), ..Ask::default() };
        assert!(answer(&bad, &|_| true).is_err());
        let loose = Ask { text: Some("ready".into()), ..Ask::default() };
        assert!(answer(&loose, &|_| true).is_err());
    }

    #[test]
    fn long_notes_are_clipped_on_a_char_boundary() {
        let long = "가".repeat(NOTE_MAX + 5);
        let got = clip(&long);
        assert_eq!(got.chars().count(), NOTE_MAX + 1);
        assert!(got.ends_with('…'));
    }
}
