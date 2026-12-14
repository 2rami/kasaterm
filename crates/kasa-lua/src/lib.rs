//! 카사텀의 Lua — `init.lua` 설정과 `kasaterm-cli do` 스크립트.
//!
//! - 프로그램(설정 한 번 불러온 것, 스크립트 하나)마다 제 Lua 5.4 상태와 제 스레드를 가진다.
//!   GUI 스레드는 메시지만 보내고 기다리지 않는다.
//! - `kasa.call` 은 앱이 넘긴 [`Host`] 로 소켓 메서드 디스패처를 부른다. 그래서 Lua 계약과
//!   `kasaterm-cli` 계약이 하나다. 래퍼(`kasa.pane.*` 등)는 `prelude.lua` 에 있다.
//! - 파일은 설정 폴더의 것만 읽고(`require`), 손잡이마다 시간 상한이 있다.
//!
//! 사용법은 `docs/lua.md`.

mod convert;
mod keys;
mod program;

pub use keys::{check_action, parse_chord, Chord, ACTIONS};

use program::{describe, Kind, Out, Program, LOAD_LIMIT, SCRIPT_LIMIT};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const METHOD_NOT_FOUND: i32 = -32601;
/// 이벤트 원천(`docs/pane-events.md`). 롱폴이라 Lua 스레드가 아니라 따로 된 스레드가 기다린다.
pub const EVENTS_METHOD: &str = "pane.events";

#[derive(Clone, Debug)]
pub struct CallError {
    pub code: i32,
    pub message: String,
}

/// 앱이 Lua 에 빌려 주는 것.
pub trait Host: Send + Sync + 'static {
    /// 소켓 메서드 하나. `kasaterm-cli` 가 부르는 것과 같은 디스패처다.
    fn call(&self, method: &str, params: Value) -> Result<Value, CallError>;
    /// 함께 실린 `kasaterm-cli` 를 이 앱의 소켓으로 돌린다(`summon`·`tell` 처럼 CLI 쪽에서 주소를 푸는 명령).
    fn cli(&self, args: &[String]) -> Result<Value, String>;
    fn toast(&self, text: &str);
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Action { name: String, args: Value },
    Function { id: u64 },
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub key: String,
    pub chord: Chord,
    pub target: Target,
    pub desc: Option<String>,
    /// `init.lua:3`
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct Setting {
    pub key: String,
    pub value: Value,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub error: bool,
    /// `init.lua:3: kasa.bind: …`
    pub text: String,
}

impl Problem {
    pub fn error(at: &str, text: impl Into<String>) -> Self {
        Self { error: true, text: format!("{at}: {}", text.into()) }
    }
    pub fn warning(at: &str, text: impl Into<String>) -> Self {
        Self { error: false, text: format!("{at}: {}", text.into()) }
    }
}

/// 설정 한 번 불러온 결과. `fatal` 이면 파일 자체가 못 돌았고 앞 설정이 그대로 산다.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub path: String,
    pub exists: bool,
    pub fatal: bool,
    pub bindings: Vec<Binding>,
    pub settings: Vec<Setting>,
    pub handlers: usize,
    pub problems: Vec<Problem>,
}

impl Report {
    pub fn errors(&self) -> impl Iterator<Item = &Problem> {
        self.problems.iter().filter(|p| p.error)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "exists": self.exists,
            "fatal": self.fatal,
            "bindings": self.bindings.iter().map(|b| json!({
                "key": b.key,
                "target": match &b.target { Target::Action { name, .. } => json!(name), Target::Function { .. } => json!("function") },
                "source": b.source,
            })).collect::<Vec<_>>(),
            "settings": self.settings.iter().map(|s| json!({"key": s.key, "value": s.value, "source": s.source})).collect::<Vec<_>>(),
            "handlers": self.handlers,
            "errors": self.problems.iter().filter(|p| p.error).map(|p| &p.text).collect::<Vec<_>>(),
            "warnings": self.problems.iter().filter(|p| !p.error).map(|p| &p.text).collect::<Vec<_>>(),
        })
    }
}

enum Msg {
    Reload(Sender<Report>),
    Fire(u64, Value),
    Events(u64, Vec<Value>),
}

/// init.lua 를 들고 있는 스레드의 손잡이.
#[derive(Clone)]
pub struct Config {
    tx: Sender<Msg>,
}

/// 불러온 결과를 앱에 넘기고, 앱이 설정을 맞춰 본 뒤의 최종 결과(모르는 설정 키 경고 등)를 받는다.
pub type Apply = Box<dyn Fn(Report) -> Report + Send>;

impl Config {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("init.lua")
    }

    /// 스레드를 띄우고 init.lua 를 한 번 불러온다. 결과는 `apply` 로 간다.
    pub fn start(host: Arc<dyn Host>, dir: PathBuf, apply: Apply) -> Config {
        let (tx, rx) = mpsc::channel::<Msg>();
        let me = Config { tx: tx.clone() };
        let spawned = std::thread::Builder::new().name("kasa-lua-config".into()).spawn(move || {
            let generation = Arc::new(AtomicU64::new(0));
            let mut current: Option<Program> = None;
            let load = |current: &mut Option<Program>| -> Report {
                let (program, report) = load_config(host.clone(), &dir);
                // 못 돈 파일은 세대를 올리지 않는다 — 앞 설정이 이벤트를 계속 받는다.
                if let Some(program) = program {
                    let gen = generation.fetch_add(1, Ordering::SeqCst) + 1;
                    if program.has_handlers() {
                        spawn_events(host.clone(), tx.clone(), gen, generation.clone(), |tx, gen, evs| {
                            tx.send(Msg::Events(gen, evs)).is_ok()
                        });
                    }
                    *current = Some(program);
                }
                apply(report)
            };
            load(&mut current);
            loop {
                let wait = current.as_ref().and_then(Program::next_due).map(|due| due.saturating_duration_since(Instant::now()));
                let msg = match wait {
                    Some(w) => rx.recv_timeout(w),
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match msg {
                    Ok(Msg::Reload(reply)) => {
                        let report = load(&mut current);
                        let _ = reply.send(report);
                    }
                    Ok(Msg::Fire(id, ctx)) => {
                        if let Some(p) = &current {
                            if let Err(e) = p.fire(id, &ctx) {
                                host.toast(&format!("init.lua: {e}"));
                                eprintln!("[init.lua] {e}");
                            }
                        }
                    }
                    Ok(Msg::Events(gen, evs)) => {
                        if let Some(p) = current.as_ref().filter(|_| gen == generation.load(Ordering::SeqCst)) {
                            for ev in &evs {
                                for e in p.event(ev) {
                                    eprintln!("[init.lua] {e}");
                                }
                            }
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if let Some(p) = &current {
                            for e in p.run_due(Instant::now()) {
                                eprintln!("[init.lua] {e}");
                            }
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        if let Err(e) = spawned {
            eprintln!("[init.lua] Lua 스레드를 못 띄웠다: {e}");
        }
        me
    }

    /// 다시 불러오고 결과를 기다린다. 깨진 파일이면 앞 설정이 남고 `fatal` 이 선다.
    pub fn reload(&self, timeout: Duration) -> Result<Report, String> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Msg::Reload(tx)).map_err(|_| "Lua 스레드가 없다".to_string())?;
        rx.recv_timeout(timeout).map_err(|_| "init.lua 다시 불러오기가 시간 안에 안 끝났다".to_string())
    }

    /// 묶인 Lua 함수를 부른다. 기다리지 않는다 — 키를 누른 GUI 스레드가 멈추지 않게.
    pub fn fire(&self, id: u64, ctx: Value) {
        let _ = self.tx.send(Msg::Fire(id, ctx));
    }
}

fn load_config(host: Arc<dyn Host>, dir: &Path) -> (Option<Program>, Report) {
    let path = Config::path(dir);
    let mut report = Report { path: path.display().to_string(), ..Report::default() };
    let source = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (empty_config(host, dir), report);
        }
        Err(e) => {
            report.fatal = true;
            report.problems.push(Problem::error("init.lua", format!("읽지 못했다: {e}")));
            return (None, report);
        }
    };
    report.exists = true;
    let out: Out = Arc::new(|line: &str| eprintln!("[init.lua] {line}"));
    let program = match Program::new(Kind::Config, host, dir, out) {
        Ok(p) => p,
        Err(e) => {
            report.fatal = true;
            report.problems.push(Problem::error("init.lua", describe(&e)));
            return (None, report);
        }
    };
    let result = program.run_main(&source, "init.lua", LOAD_LIMIT);
    let (bindings, settings, handlers, problems) = program.take_report();
    report.problems = problems;
    match result {
        Ok(_) => {
            report.bindings = bindings;
            report.settings = settings;
            report.handlers = handlers;
            (Some(program), report)
        }
        Err(e) => {
            report.fatal = true;
            report.problems.push(Problem { error: true, text: e });
            (None, report)
        }
    }
}

// init.lua 가 없으면 빈 설정이다 — 지운 파일을 다시 불러오면 묶음이 다 풀려야 한다.
fn empty_config(host: Arc<dyn Host>, dir: &Path) -> Option<Program> {
    Program::new(Kind::Config, host, dir, Arc::new(|_: &str| {})).ok()
}

/// `pane.events` 롱폴. 세대가 바뀌면(다시 불러옴·스크립트 끝) 다음 답 뒤에 그친다.
fn spawn_events<T: Send + 'static>(
    host: Arc<dyn Host>,
    tx: T,
    gen: u64,
    current: Arc<AtomicU64>,
    send: impl Fn(&T, u64, Vec<Value>) -> bool + Send + 'static,
) {
    let _ = std::thread::Builder::new().name("kasa-lua-events".into()).spawn(move || {
        let mut since: Option<u64> = None;
        while current.load(Ordering::SeqCst) == gen {
            let mut params = json!({ "wait_ms": 20_000 });
            if let Some(s) = since {
                params["since"] = json!(s);
            }
            match host.call(EVENTS_METHOD, params) {
                Ok(reply) => {
                    let events = reply.get("events").and_then(Value::as_array).cloned().unwrap_or_default();
                    since = reply.get("last").and_then(Value::as_u64).or(since);
                    if !events.is_empty() && current.load(Ordering::SeqCst) == gen && !send(&tx, gen, events) {
                        return;
                    }
                }
                Err(e) if e.code == METHOD_NOT_FOUND => {
                    eprintln!("[lua] 이 앱에는 이벤트 원천({EVENTS_METHOD})이 아직 없다 — kasa.on 손잡이는 불리지 않는다");
                    return;
                }
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        }
    });
}

/// `kasaterm-cli do` 가 보낸 스크립트 하나.
pub struct RunRequest {
    pub source: String,
    /// 메시지에 찍힐 이름(`build.lua`, `-e`).
    pub name: String,
    pub args: Value,
    pub machine: Option<String>,
    /// 스크립트를 친 칸(`KASATERM_PANE_ID`).
    pub here: Option<String>,
    /// `--for` — 손잡이가 남아 있어도 이만큼 지나면 끝낸다.
    pub max_life: Option<Duration>,
}

#[derive(Default)]
struct Output {
    lines: Vec<String>,
    done: Option<Value>,
}

struct Slot {
    out: Mutex<Output>,
    cv: Condvar,
    stop: AtomicBool,
    polled: Mutex<Instant>,
}

/// 돌고 있는 `do` 스크립트들. 부른 CLI 가 물음을 그치면(Ctrl-C·끊김) 잠시 뒤 스크립트도 끝난다.
pub struct Scripts {
    host: Arc<dyn Host>,
    dir: PathBuf,
    slots: Mutex<HashMap<u64, Arc<Slot>>>,
    next: AtomicU64,
}

/// CLI 가 이만큼 묻지 않으면 사람이 떠난 것으로 본다.
const LEASE: Duration = Duration::from_secs(15);

impl Scripts {
    pub fn new(host: Arc<dyn Host>, dir: PathBuf) -> Self {
        Self { host, dir, slots: Mutex::new(HashMap::new()), next: AtomicU64::new(1) }
    }

    pub fn run(&self, req: RunRequest) -> Result<u64, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let slot = Arc::new(Slot { out: Mutex::default(), cv: Condvar::new(), stop: AtomicBool::new(false), polled: Mutex::new(Instant::now()) });
        self.slots.lock().map_err(|_| "스크립트 표가 깨졌다")?.insert(id, slot.clone());
        let (host, dir) = (self.host.clone(), self.dir.clone());
        std::thread::Builder::new()
            .name(format!("kasa-lua-do-{id}"))
            .spawn(move || run_script(host, &dir, req, &slot))
            .map_err(|e| format!("스크립트 스레드를 못 띄웠다: {e}"))?;
        Ok(id)
    }

    /// `since` 번째 줄부터. 새 줄이나 끝이 오면, 아니면 `wait` 가 지나면 답한다.
    pub fn poll(&self, id: u64, since: usize, wait: Duration) -> Result<Value, String> {
        let slot = self.slots.lock().map_err(|_| "스크립트 표가 깨졌다")?.get(&id).cloned().ok_or("그런 스크립트가 없다")?;
        *slot.polled.lock().map_err(|_| "스크립트 표가 깨졌다")? = Instant::now();
        let until = Instant::now() + wait;
        let mut out = slot.out.lock().map_err(|_| "스크립트 출력이 깨졌다")?;
        while out.lines.len() <= since && out.done.is_none() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            out = slot.cv.wait_timeout(out, left).map_err(|_| "스크립트 출력이 깨졌다")?.0;
        }
        let lines: Vec<&String> = out.lines.iter().skip(since).collect();
        let reply = json!({ "lines": lines, "next": out.lines.len(), "done": out.done });
        if out.done.is_some() {
            drop(out);
            if let Ok(mut slots) = self.slots.lock() {
                slots.remove(&id);
            }
        }
        Ok(reply)
    }

    pub fn stop(&self, id: u64) -> bool {
        let slot = self.slots.lock().ok().and_then(|s| s.get(&id).cloned());
        slot.map(|s| s.stop.store(true, Ordering::SeqCst)).is_some()
    }
}

fn finish(slot: &Slot, done: Value) {
    if let Ok(mut out) = slot.out.lock() {
        out.done = Some(done);
    }
    slot.cv.notify_all();
}

fn run_script(host: Arc<dyn Host>, dir: &Path, req: RunRequest, slot: &Arc<Slot>) {
    let printer = slot.clone();
    let out: Out = Arc::new(move |line: &str| {
        if let Ok(mut o) = printer.out.lock() {
            o.lines.push(line.to_string());
        }
        printer.cv.notify_all();
    });
    let kind = Kind::Script { args: req.args, machine: req.machine, here: req.here };
    let program = match Program::new(kind, host.clone(), dir, out.clone()) {
        Ok(p) => p,
        Err(e) => return finish(slot, json!({"ok": false, "error": describe(&e), "code": 1})),
    };
    let result = match program.run_main(&req.source, &req.name, SCRIPT_LIMIT) {
        Ok(v) => v,
        Err(e) => return finish(slot, json!({"ok": false, "error": e, "code": 1})),
    };
    let started = Instant::now();
    let (tx, rx) = mpsc::channel::<Vec<Value>>();
    let generation = Arc::new(AtomicU64::new(1));
    if program.alive() && program.has_handlers() {
        spawn_events(host, tx, 1, generation.clone(), |tx, _, evs| tx.send(evs).is_ok());
    }
    let mut ending = None;
    while program.alive() {
        if slot.stop.load(Ordering::SeqCst) {
            ending = Some("멈춤 요청으로 끝났다");
            break;
        }
        if slot.polled.lock().map(|t| t.elapsed() > LEASE).unwrap_or(true) {
            ending = Some("부른 쪽이 떠나 끝났다");
            break;
        }
        if req.max_life.is_some_and(|life| started.elapsed() >= life) {
            break;
        }
        let tick = Duration::from_millis(500);
        let wait = program.next_due().map_or(tick, |due| due.saturating_duration_since(Instant::now()).min(tick));
        match rx.recv_timeout(wait) {
            Ok(evs) => {
                for ev in &evs {
                    for e in program.event(ev) {
                        out(&format!("오류: {e}"));
                    }
                }
            }
            Err(_) => {
                for e in program.run_due(Instant::now()) {
                    out(&format!("오류: {e}"));
                }
            }
        }
    }
    generation.store(0, Ordering::SeqCst);
    let code = program.stop_code().unwrap_or(0);
    finish(slot, json!({"ok": code == 0, "result": result, "code": code, "note": ending}));
}

#[cfg(test)]
mod tests;
