//! 칸 이벤트를 받아 기다리는 명령 — `events`(흐름)·`wait`(지금 도는 명령의 끝·화면 글)·`launch --wait`.
//!
//! 이 기기 칸(`%N`)은 `pane.events`, 그 밖의 대상(`%N@기계`·`이름@기계`·주소 JSON)은 보드 주소로 `collab.events` 를
//! 묻는다 — 다른 기기 칸은 그 기기가 칸 열쇠를 다시 확인하고 제 이벤트로 답한다. 학생이 `peek` 를 되풀이해 화면을
//! 긁던 자리를 대신한다.
//!
//! 끝 코드는 `board --wait` 와 같다: 0 성공 · 1 실패 · 3 시간 초과 · 4 사라짐. 명령 자체의 종료 코드는 `--json` 의
//! `exit_code` 다. 셸 통합(OSC 133, 칸의 zsh)이 없는 셸은 「전경 프로세스가 셸로 돌아옴」으로 끝을 판정하고, 그때는
//! 종료 코드를 모른다고(`exit_known: false`) 밝힌다.

use super::*;
use std::time::{Duration, Instant};

const LOCAL_WAIT_MS: u64 = 15_000;
/// 다른 기기 칸은 관문 우회가 답 머리를 20초까지만 기다린다.
const REMOTE_WAIT_MS: u64 = 10_000;
/// 연결이 이만큼 거푸 끊기면 칸이 사라진 것으로 본다(`board --wait` 의 15회와 같은 뜻).
const MISSES: u32 = 15;
const DEFAULT_FOR: Duration = Duration::from_secs(30 * 60);
/// 셸 통합 없는 셸에서 명령이 프로세스 표에 보이기도 전에 끝날 수 있다 — 이만큼 셸만 보이면 끝난 것으로 본다.
const JOBLESS_GRACE: Duration = Duration::from_secs(2);
/// `wait` 를 `tell --raw … --enter` 바로 뒤에 부르면 명령 시작 표지가 아직 안 왔을 수 있다.
const START_GRACE_MS: u64 = 1_500;

enum Target {
    Local(String),
    Address(Value, String),
}

impl Target {
    fn parse(arg: &str) -> Result<Self> {
        if arg.starts_with('%') && !arg.contains('@') {
            return Ok(Self::Local(arg.to_owned()));
        }
        if arg.starts_with('{') {
            let address = view_address(Some(&arg.to_owned()))?;
            let label = row_address(&json!({ "address": &address }), "surface_id").to_owned();
            return Ok(Self::Address(address, label));
        }
        let rows = snapshot_rows(&resolve_socket_path()?, false)?;
        match board_rows_named(&rows, arg).as_slice() {
            [one] => {
                eprintln!("→ {} {}", row_address(one, "surface_id"), describe_row(one));
                let label = format!("{}@{}", row_address(one, "surface_id"), row_text(one, "machine_label"));
                Ok(Self::Address(one.get("address").cloned().unwrap_or(Value::Null), label))
            }
            [] => Err(anyhow!("「{arg}」 이(가) 보드에 없어요 — 이 기기 칸은 %N, 다른 기기 칸은 %N@기계 (`kasaterm-cli board --all`)")),
            many => Err(anyhow!("「{arg}」 이(가) 여럿이에요 — %N@기계 로 골라 주세요:\n{}",
                many.iter().map(|p| format!("  {} {}", row_address(p, "surface_id"), describe_row(p))).collect::<Vec<_>>().join("\n"))),
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Local(pane) => pane,
            Self::Address(_, label) => label,
        }
    }

    fn wait_cap(&self) -> u64 {
        if matches!(self, Self::Local(_)) { LOCAL_WAIT_MS } else { REMOTE_WAIT_MS }
    }

    fn ask(&self, socket: &str, since: Option<u64>, wait_ms: u64, text: Option<&str>) -> Result<Value> {
        let (method, mut params) = match self {
            Self::Local(pane) => ("pane.events", json!({ "pane": pane })),
            Self::Address(address, _) => ("collab.events", json!({ "address": address })),
        };
        params["wait_ms"] = json!(wait_ms.min(self.wait_cap()));
        if let Some(since) = since {
            params["since"] = json!(since);
        }
        if let Some(text) = text {
            params["text"] = json!(text);
        }
        let resp = roundtrip(socket, &Request { id: json!("pane-events"), method: method.into(), params })?;
        if !resp.ok {
            return Err(anyhow!("{}", resp.error.map(|e| e.message).unwrap_or_else(|| format!("{method} 실패"))));
        }
        let value = resp.result.unwrap_or(Value::Null);
        if !value["events"].is_array() || !value["last"].is_u64() {
            return Err(anyhow!("이벤트를 모르는 앱이에요 — 그 기기 카사텀을 새 버전으로 올려 주세요"));
        }
        Ok(value)
    }
}

/// 한 칸을 오래 붙들고 묻는 쪽. 다른 기기 칸은 연결이 흔들려도 바로 「사라짐」으로 끝내지 않는다.
struct Watch {
    socket: String,
    target: Target,
    instance: Option<u64>,
    deadline: Instant,
    misses: u32,
}

/// `ask` 의 결말: 답, 칸 사라짐, 시간 다 됨.
enum Step {
    Answer(Value),
    Gone,
    Timeout,
}

impl Watch {
    fn new(target: Target, limit: Duration) -> Result<Self> {
        Ok(Self { socket: resolve_socket_path()?, target, instance: None, deadline: Instant::now() + limit, misses: 0 })
    }

    fn now(&self, text: Option<&str>) -> Result<Value> {
        self.target.ask(&self.socket, None, 0, text)
    }

    /// 답을 받으면 칸이 끝났어도 그대로 돌려준다 — 같은 답에 실린 명령 끝을 먼저 봐야 해서다(`ended`).
    fn step(&mut self, since: u64, wait: Duration, text: Option<&str>) -> Result<Step> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(Step::Timeout);
        }
        match self.target.ask(&self.socket, Some(since), wait.min(left).as_millis() as u64, text) {
            Ok(answer) => {
                self.misses = 0;
                Ok(Step::Answer(answer))
            }
            Err(error) => {
                let why = error.to_string();
                if why.contains("identity changed") {
                    return Ok(Step::Gone);
                }
                if ["unknown method", "unknown view", "unsupported", "이벤트를 모르는"].iter().any(|k| why.contains(k)) {
                    return Err(error);
                }
                self.misses += 1;
                if self.misses >= MISSES {
                    eprintln!("{} 에 {MISSES}번 거푸 못 닿았어요 — {why}", self.target.label());
                    return Ok(Step::Gone);
                }
                std::thread::sleep(Duration::from_secs(2).min(left));
                Ok(Step::Answer(json!({ "last": since, "events": [], "pane": Value::Null, "missed": true })))
            }
        }
    }

    fn mine<'a>(&self, answer: &'a Value) -> impl Iterator<Item = &'a Value> + 'a {
        let instance = self.instance;
        answer["events"].as_array().into_iter().flatten().filter(move |e| instance.is_none_or(|i| e["instance"].as_u64() == Some(i)))
    }

    /// 칸이 닫혔거나 같은 번호에 다른 세션이 섰다. 칸을 닫으면 앱이 돌던 일에 Ctrl-C 를 보내 `D;130` 이 뒤따르므로
    /// 같은 답의 명령 끝보다 먼저 본다.
    fn closed(&self, answer: &Value) -> bool {
        let pane = &answer["pane"];
        let replaced = self.instance.is_some() && pane.is_object() && pane["instance"].as_u64() != self.instance;
        pane["exists"] == false || replaced
    }

    /// 셸까지 끝났다 — 같은 답에 실린 명령 끝을 먼저 본 뒤에 본다.
    fn ended(&self, answer: &Value) -> bool {
        self.closed(answer) || self.mine(answer).any(|e| e["kind"] == "pane.exited")
    }
}

/// 한 걸음 받아 끝났으면 그 결말을, 아니면 답을 준다.
macro_rules! step_or_end {
    ($watch:expr, $since:expr, $wait:expr, $text:expr) => {
        match $watch.step($since, $wait, $text)? {
            Step::Answer(answer) if $watch.closed(&answer) => return Ok(Outcome::gone()),
            Step::Answer(answer) => answer,
            Step::Gone => return Ok(Outcome::gone()),
            Step::Timeout => return Ok(Outcome { kind: "timeout", ..Outcome::default() }),
        }
    };
}

/// 기다림의 끝 한 줄과 `--json` 한 덩어리.
#[derive(Default)]
struct Outcome {
    kind: &'static str,
    exit_code: Option<i32>,
    exit_known: bool,
    block: Option<u64>,
    duration_ms: Option<u64>,
    line: Option<String>,
    note: String,
}

impl Outcome {
    fn finished(event: &Value) -> Self {
        let exit_code = event["exit_code"].as_i64().map(|c| c as i32);
        Self {
            kind: if exit_code.is_some_and(|c| c != 0) { "failed" } else { "succeeded" },
            exit_code,
            exit_known: exit_code.is_some(),
            block: event["block"].as_u64(),
            duration_ms: event["duration_ms"].as_u64(),
            ..Self::default()
        }
    }

    fn gone() -> Self {
        Self { kind: "gone", ..Self::default() }
    }

    fn jobless() -> Self {
        Self { kind: "succeeded", note: "종료 코드 모름(셸 통합 없음 — 셸로 돌아온 것만 봤어요)".into(), ..Self::default() }
    }

    fn code(&self) -> i32 {
        match self.kind {
            "failed" => 1,
            "timeout" => 3,
            "gone" => 4,
            _ => 0,
        }
    }

    fn report(&self, target: &Target, json_out: bool, limit: Duration) -> i32 {
        let who = target.label();
        if json_out {
            println!("{}", json!({
                "pane": who, "outcome": self.kind, "exit_code": self.exit_code, "exit_known": self.exit_known,
                "block": self.block, "duration_ms": self.duration_ms, "line": self.line,
            }));
            return self.code();
        }
        let took = self.duration_ms.map(|ms| format!(" · {}", human_ms(ms))).unwrap_or_default();
        let text = match self.kind {
            "timeout" => format!("{who} {} 안에 안 끝남 — kasaterm-cli peek {who} 로 확인하세요", human_ms(limit.as_millis() as u64)),
            "gone" => format!("{who} 칸이 사라졌어요(닫힘·셸 끝)"),
            _ if self.line.is_some() => format!("{who} 글 뜸: {}", self.line.as_deref().unwrap_or("")),
            _ => match (self.exit_known, self.exit_code) {
                (true, Some(code)) => format!("{who} 명령 끝 — 종료 {code}{took}"),
                _ if self.note.is_empty() => format!("{who} 명령 끝{took}"),
                _ => format!("{who} {}{took}", self.note),
            },
        };
        println!("{text}");
        self.code()
    }
}

fn human_ms(ms: u64) -> String {
    match ms {
        0..=59_999 => format!("{:.1}초", ms as f64 / 1000.0),
        60_000..=3_599_999 => format!("{}분 {}초", ms / 60_000, ms % 60_000 / 1000),
        _ => format!("{}시간 {}분", ms / 3_600_000, ms % 3_600_000 / 60_000),
    }
}

/// `10m`·`90s`·`2h`·`600`(초).
fn parse_for(text: &str) -> Option<Duration> {
    let (number, unit) = text.find(|c: char| !c.is_ascii_digit()).map_or((text, ""), |at| text.split_at(at));
    let n: u64 = number.parse().ok()?;
    let seconds = match unit {
        "" | "s" => n,
        "m" => n * 60,
        "h" => n * 3600,
        _ => return None,
    };
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

struct Flags {
    positional: Vec<String>,
    limit: Duration,
    text: Option<String>,
    json: bool,
}

fn flags(args: &[String], usage: &str) -> Result<Flags> {
    let mut out = Flags { positional: Vec::new(), limit: DEFAULT_FOR, text: None, json: false };
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--for" => {
                out.limit = args.get(i + 1).and_then(|v| parse_for(v))
                    .ok_or_else(|| anyhow!("--for 뒤에 시간(10m·90s·2h)을 주세요"))?;
                i += 1;
            }
            "--text" => {
                out.text = Some(args.get(i + 1).filter(|t| !t.is_empty()).cloned()
                    .ok_or_else(|| anyhow!("--text 뒤에 정규식을 주세요"))?);
                i += 1;
            }
            "--json" => out.json = true,
            "--address" => {
                out.positional.push(args.get(i + 1).cloned().ok_or_else(|| anyhow!("--address 뒤에 보드 주소 JSON 을 주세요"))?);
                i += 1;
            }
            a if a.starts_with("--") => return Err(anyhow!("모르는 옵션 {a} — {usage}")),
            _ => out.positional.push(arg.clone()),
        }
        i += 1;
    }
    Ok(out)
}

/// `wait <칸> [--for 10m] [--text '<정규식>'] [--json]` — 끝 코드를 돌려준다.
pub(super) fn wait(args: &[String]) -> Result<i32> {
    const USAGE: &str = "wait <%N|%N@기계|이름@기계|--address JSON> [--for 10m] [--text '<정규식>'] [--json]";
    let f = flags(args, USAGE)?;
    let [target] = f.positional.as_slice() else { return Err(anyhow!("{USAGE}")) };
    let mut watch = Watch::new(Target::parse(target)?, f.limit)?;
    let first = watch.now(f.text.as_deref())?;
    let pane = &first["pane"];
    if pane["exists"] != true {
        return Ok(Outcome::gone().report(&watch.target, f.json, f.limit));
    }
    watch.instance = pane["instance"].as_u64();
    let since = first["last"].as_u64().unwrap_or(0);
    let running = pane["block"]["running"] == true;
    let outcome = if let Some(text) = f.text.as_deref() {
        match first["text"]["line"].as_str() {
            Some(line) => Outcome { kind: "succeeded", line: Some(line.to_owned()), ..Outcome::default() },
            None => wait_text(&mut watch, since, text, running.then(|| pane["block"]["id"].as_u64()).flatten())?,
        }
    } else if pane["integration"] == true {
        if running {
            if pane["block"]["tui"] == true || pane["alt_screen"] == true {
                eprintln!("{} 전체 화면 프로그램이 떠 있어요 — 그게 끝날 때까지 기다려요(학생 칸이면 board --wait)", watch.target.label());
            }
            let id = pane["block"]["id"].as_u64().unwrap_or(0);
            wait_block(&mut watch, since, |block| block >= id)?
        } else {
            let before = pane["block"]["id"].as_u64().unwrap_or(0);
            wait_start(&mut watch, since, before)?
        }
    } else {
        match pane["job"].as_bool() {
            Some(true) => wait_jobless(&mut watch, since, true)?,
            Some(false) => Outcome { kind: "succeeded", note: "도는 명령 없음".into(), ..Outcome::default() },
            None => return Err(anyhow!("{} 은(는) 명령 끝을 알 길이 없어요 — 셸 통합(zsh)도 프로세스 표도 없는 칸이에요", watch.target.label())),
        }
    };
    Ok(outcome.report(&watch.target, f.json, f.limit))
}

/// `launch <칸> [--wait …]` — 다른 기기 칸이거나 기다릴 때. 띄우기 전에 마지막 블록 번호를 적어 두고 그 뒤 블록의 `D` 를 기다린다.
pub(super) fn launch(args: LaunchArgs) -> Result<i32> {
    let limit = match args.limit.as_deref() {
        Some(text) => parse_for(text).ok_or_else(|| anyhow!("--for 뒤에 시간(10m·90s·2h)을 주세요"))?,
        None => DEFAULT_FOR,
    };
    let target = Target::parse(args.target.as_deref().unwrap_or_default())?;
    let mut params = json!({ "command": args.command });
    if let Some(cwd) = &args.cwd {
        params["cwd"] = json!(cwd);
    }
    let request = match &target {
        Target::Local(pane) => {
            params["surface_id"] = json!(pane);
            if let Some(me) = std::env::var("KASATERM_PANE_ID").ok().filter(|me| !me.is_empty() && me != pane) {
                params["from"] = json!(me);
            }
            Request { id: json!("launch"), method: "surface.launch".into(), params }
        }
        Target::Address(address, _) => {
            params["address"] = address.clone();
            act(json!("launch"), "launch", params)
        }
    };
    let mut watch = Watch::new(target, limit)?;
    if !args.wait {
        let resp = roundtrip(&watch.socket, &request)?;
        println!("{}", serde_json::to_string(&resp)?);
        return Ok(if resp.ok { 0 } else { 1 });
    }
    let mut first = watch.now(None)?;
    if first["pane"]["exists"] != true {
        return Ok(Outcome::gone().report(&watch.target, args.json, limit));
    }
    // 갓 세운 zsh 칸은 첫 프롬프트를 그리기 전이라 통합 표지가 아직 없다 — 그 틈에 띄우면 종료 코드를 잃는다.
    let zsh = first["pane"]["shell"].as_str().is_some_and(|s| s.ends_with("zsh"));
    let settle = Instant::now() + Duration::from_secs(3);
    while zsh && first["pane"]["integration"] != true && Instant::now() < settle {
        std::thread::sleep(Duration::from_millis(200));
        first = watch.now(None)?;
    }
    let pane = &first["pane"];
    let integration = pane["integration"] == true;
    if !integration && pane["job"].is_null() {
        return Err(anyhow!("{} 은(는) 명령 끝을 알 길이 없어요 — --wait 없이 띄우세요", watch.target.label()));
    }
    watch.instance = pane["instance"].as_u64();
    let since = first["last"].as_u64().unwrap_or(0);
    let before = pane["block"]["id"].as_u64().unwrap_or(0);
    if integration && pane["block"]["running"] == true {
        eprintln!("{} 에서 이미 무언가 돌고 있어요 — 그게 셸로 돌아와야 이 명령이 시작돼요", watch.target.label());
    }
    let resp = roundtrip(&watch.socket, &request)?;
    if !resp.ok {
        return Err(anyhow!("{}", resp.error.map(|e| e.message).unwrap_or_else(|| "launch 실패".into())));
    }
    let outcome = if integration {
        wait_block(&mut watch, since, |block| block > before)?
    } else {
        wait_jobless(&mut watch, since, false)?
    };
    Ok(outcome.report(&watch.target, args.json, limit))
}

fn wait_block(watch: &mut Watch, mut since: u64, wanted: impl Fn(u64) -> bool) -> Result<Outcome> {
    loop {
        let answer = step_or_end!(watch, since, Duration::from_millis(watch.target.wait_cap()), None);
        if let Some(done) = watch.mine(&answer).find(|e| e["kind"] == "pane.command_finished" && e["block"].as_u64().is_some_and(&wanted)) {
            return Ok(Outcome::finished(done));
        }
        // 그 사이 이벤트가 밀려났으면(앱이 오래 멈췄다) 상태에서 마지막 블록을 본다.
        let block = &answer["pane"]["block"];
        if answer["reset"] == true && block["running"] == false && block["id"].as_u64().is_some_and(&wanted) {
            return Ok(Outcome::finished(block));
        }
        if watch.ended(&answer) {
            return Ok(Outcome::gone());
        }
        since = answer["last"].as_u64().unwrap_or(since);
    }
}

/// 지금은 도는 게 없다 — 방금 친 명령의 시작 표지가 오는 중일 수 있어 잠깐 더 본다.
fn wait_start(watch: &mut Watch, since: u64, before: u64) -> Result<Outcome> {
    let started = step_or_end!(watch, since, Duration::from_millis(START_GRACE_MS), None);
    if let Some(done) = watch.mine(&started).find(|e| e["kind"] == "pane.command_finished" && e["block"].as_u64() > Some(before)) {
        return Ok(Outcome::finished(done));
    }
    if watch.ended(&started) {
        return Ok(Outcome::gone());
    }
    let block = &started["pane"]["block"];
    if block["running"] == true && block["id"].as_u64() > Some(before) {
        let id = block["id"].as_u64().unwrap_or(0);
        let since = started["last"].as_u64().unwrap_or(since);
        return wait_block(watch, since, |b| b >= id);
    }
    Ok(Outcome { kind: "succeeded", note: "도는 명령 없음".into(), ..Outcome::default() })
}

/// 셸 통합이 없는 칸 — 셸 아래 프로세스가 사라지면 끝. `seen` 은 이미 도는 걸 봤는가.
fn wait_jobless(watch: &mut Watch, mut since: u64, mut seen: bool) -> Result<Outcome> {
    let started = Instant::now();
    loop {
        let answer = step_or_end!(watch, since, Duration::from_millis(700), None);
        if watch.ended(&answer) {
            return Ok(Outcome::gone());
        }
        match answer["pane"]["job"].as_bool() {
            Some(true) => seen = true,
            Some(false) if seen || started.elapsed() >= JOBLESS_GRACE => return Ok(Outcome::jobless()),
            _ => {}
        }
        since = answer["last"].as_u64().unwrap_or(since);
        if answer["missed"] != true {
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

/// 글이 뜰 때까지. 기다리던 명령(`running`)이 글 없이 끝나면 더 기다리지 않는다.
fn wait_text(watch: &mut Watch, mut since: u64, text: &str, running: Option<u64>) -> Result<Outcome> {
    loop {
        let answer = step_or_end!(watch, since, Duration::from_millis(watch.target.wait_cap()), Some(text));
        if let Some(line) = answer["text"]["line"].as_str() {
            return Ok(Outcome { kind: "succeeded", line: Some(line.to_owned()), ..Outcome::default() });
        }
        if let Some(done) = watch.mine(&answer).find(|e| e["kind"] == "pane.command_finished" && running.is_some() && e["block"].as_u64() == running) {
            let mut out = Outcome::finished(done);
            out.kind = "failed";
            out.note = "글이 뜨기 전에 명령이 끝났어요".into();
            return Ok(out);
        }
        if watch.ended(&answer) {
            return Ok(Outcome::gone());
        }
        since = answer["last"].as_u64().unwrap_or(since);
    }
}

/// `events [--pane 칸] [--since N] [--once] [--json]` — 흐름은 끊길 때까지 한 줄씩 흘린다.
pub(super) fn events(args: &[String]) -> Result<i32> {
    const USAGE: &str = "events [--pane %N|%N@기계] [--since N] [--once] [--json]";
    let (mut pane, mut since, mut once, mut json_out) = (None, None, false, false);
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "--pane" => {
                pane = Some(args.get(i + 1).cloned().ok_or_else(|| anyhow!("{USAGE}"))?);
                i += 1;
            }
            "--since" => {
                since = Some(args.get(i + 1).and_then(|n| n.parse::<u64>().ok()).ok_or_else(|| anyhow!("--since 뒤에 이벤트 번호를 주세요"))?);
                i += 1;
            }
            "--once" => once = true,
            "--json" => json_out = true,
            _ => return Err(anyhow!("모르는 인자 {arg} — {USAGE}")),
        }
        i += 1;
    }
    let socket = resolve_socket_path()?;
    let target = pane.as_deref().map(Target::parse).transpose()?;
    let ask = |since: Option<u64>, wait: u64| -> Result<Value> {
        if let Some(target) = &target {
            return target.ask(&socket, since, wait, None);
        }
        let mut params = json!({ "wait_ms": wait });
        if let Some(since) = since {
            params["since"] = json!(since);
        }
        let resp = roundtrip(&socket, &Request { id: json!("events"), method: "pane.events".into(), params })?;
        if !resp.ok {
            return Err(anyhow!("{}", resp.error.map(|e| e.message).unwrap_or_else(|| "pane.events 실패".into())));
        }
        Ok(resp.result.unwrap_or(Value::Null))
    };
    if once {
        let answer = ask(since, 0)?;
        if json_out {
            println!("{answer}");
        } else {
            print_events(&answer, false);
            println!("last {}", answer["last"]);
        }
        return Ok(0);
    }
    let mut epoch = None;
    let mut at = since;
    loop {
        let answer = ask(at, target.as_ref().map_or(LOCAL_WAIT_MS, Target::wait_cap))?;
        let fresh_epoch = answer["epoch"].as_u64();
        if epoch.is_some() && fresh_epoch != epoch {
            note_reset(json_out, "앱이 다시 떴어요 — 새 번호로 이어 받아요", &answer);
            epoch = fresh_epoch;
            at = Some(0);
            continue;
        }
        epoch = fresh_epoch;
        if answer["reset"] == true && at.is_some() {
            note_reset(json_out, "그 사이 이벤트 일부를 놓쳤어요", &answer);
        }
        print_events(&answer, json_out);
        if let Some(target) = target.as_ref().filter(|_| answer["pane"]["exists"] == false) {
            if !json_out {
                println!("{} 칸이 사라졌어요", target.label());
            }
            return Ok(4);
        }
        at = answer["last"].as_u64().or(at);
    }
}

fn note_reset(json_out: bool, why: &str, answer: &Value) {
    if json_out {
        println!("{}", json!({ "kind": "reset", "reason": why, "last": answer["last"], "epoch": answer["epoch"] }));
    } else {
        println!("— {why}");
    }
}

fn print_events(answer: &Value, json_out: bool) {
    let mut out = std::io::stdout().lock();
    for event in answer["events"].as_array().into_iter().flatten() {
        let _ = if json_out { writeln!(out, "{event}") } else { writeln!(out, "{}", describe_event(event)) };
    }
    let _ = out.flush();
}

fn describe_event(e: &Value) -> String {
    let at = e["at_ms"].as_u64().and_then(crate::tell::clock_hm).unwrap_or_default();
    let what = match e["kind"].as_str().unwrap_or("") {
        "pane.command_finished" => {
            let took = e["duration_ms"].as_u64().map(|ms| format!(" · {}", human_ms(ms))).unwrap_or_default();
            let exit = e["exit_code"].as_i64().map_or("종료 코드 모름".to_owned(), |c| format!("종료 {c}"));
            format!("명령 끝 #{} — {exit}{took}{}", e["block"], if e["tui"] == true { " (전체 화면)" } else { "" })
        }
        "pane.exited" => "셸 끝남".to_owned(),
        "pane.cwd_changed" => format!("폴더 {}", e["cwd"].as_str().unwrap_or("")),
        "pane.notification" => format!("알림 {} — {}", e["title"].as_str().unwrap_or(""), e["body"].as_str().unwrap_or("")),
        other => other.to_owned(),
    };
    format!("{at} {} {} {what}", e["seq"], e["pane"].as_str().unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_people_write_them() {
        assert_eq!(parse_for("10m"), Some(Duration::from_secs(600)));
        assert_eq!(parse_for("90s"), Some(Duration::from_secs(90)));
        assert_eq!(parse_for("2h"), Some(Duration::from_secs(7200)));
        assert_eq!(parse_for("45"), Some(Duration::from_secs(45)));
        assert_eq!(parse_for("0"), None);
        assert_eq!(parse_for("10x"), None);
        assert_eq!(parse_for("m"), None);
    }

    #[test]
    fn exit_codes_match_board_wait() {
        let event = |code: Value| json!({ "kind": "pane.command_finished", "block": 4, "exit_code": code, "duration_ms": 10 });
        assert_eq!(Outcome::finished(&event(json!(0))).code(), 0);
        let failed = Outcome::finished(&event(json!(1)));
        assert_eq!((failed.code(), failed.exit_code, failed.exit_known), (1, Some(1), true));
        let unknown = Outcome::finished(&event(Value::Null));
        assert_eq!((unknown.code(), unknown.exit_known), (0, false), "종료 코드를 모르면 실패로 지어내지 않는다");
        assert_eq!(Outcome { kind: "timeout", ..Outcome::default() }.code(), 3);
        assert_eq!(Outcome::gone().code(), 4);
        assert!(!Outcome::jobless().exit_known);
    }

    #[test]
    fn flags_take_values_and_refuse_strangers() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let got = flags(&args(&["%3", "--for", "5m", "--text", "ready on", "--json"]), "u").unwrap();
        assert_eq!(got.positional, ["%3"]);
        assert_eq!(got.limit, Duration::from_secs(300));
        assert_eq!(got.text.as_deref(), Some("ready on"));
        assert!(got.json);
        assert!(flags(&args(&["%3", "--forever"]), "u").is_err());
        assert!(flags(&args(&["%3", "--text"]), "u").is_err());
    }

    #[test]
    fn event_lines_carry_no_command_text() {
        let line = describe_event(&json!({ "seq": 9, "pane": "%3", "kind": "pane.command_finished", "block": 2,
            "exit_code": 1, "duration_ms": 1500, "tui": false, "at_ms": 0 }));
        assert!(line.contains("9 %3 명령 끝 #2 — 종료 1 · 1.5초"), "{line}");
        let notice = describe_event(&json!({ "seq": 10, "pane": "%3", "kind": "pane.notification", "title": "빌드", "body": "끝", "at_ms": 0 }));
        assert!(notice.ends_with("알림 빌드 — 끝"));
    }

    #[test]
    fn local_targets_skip_the_board() {
        assert!(matches!(Target::parse("%12").unwrap(), Target::Local(p) if p == "%12"));
        let address = r#"{"machine_id":"m","surface_id":"%4","surface_key":"k"}"#;
        assert!(matches!(Target::parse(address).unwrap(), Target::Address(_, label) if label == "%4"));
    }
}
