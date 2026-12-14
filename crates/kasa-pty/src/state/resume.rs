//! OSC 7577(Program Resume Protocol, rev 0.5) 받기.
//!
//! 칸마다 새 토큰을 만들어 첫 프로세스 환경에만 넣고, 칸 안 프로그램이 「나를 이 명령으로 다시 켜 달라」고
//! 알린 보고를 검증해 기록으로 둔다. 기록을 실제로 다시 켤지(신뢰 규칙·폴더·플래그)는 앱이 정한다.
//! 명세: <https://control-codes.page/proposals/osc-7577/>
//!
//! 순서는 명세 그대로다 — `mac`·`time` 이 틀리면 **무시**(기존 기록도 그대로), 둘을 통과했는데 모양·한도·주인
//! 검사에서 걸리면 **거절**(그 주인의 기록을 지운다: 명령이 바뀌었는데 옛 명령이 남으면 틀린 것을 되살린다).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use base64::Engine as _;
use sha2::{Digest, Sha256};

pub const TOKEN_ENV: &str = "OSC7577_TOKEN";
const MARKER: &[u8] = b"\x1b]7577;";
/// 명세는 시퀀스 전체 2048바이트까지 받아야 한다. 그 두 배까지 받고, 넘으면 검증할 수 없어 무시한다.
const MAX_BODY: usize = 4096;
const MAX_ARGV: usize = 64;
const TIME_WINDOW_SECS: u64 = 60;
/// 주인을 칸 셸까지 거슬러 올라갈 때의 한도 — 부모 고리가 꼬인 표에서도 끝나게.
const MAX_DEPTH: u32 = 64;
const MAX_RECORDS: usize = 16;
const IMPLEMENTED: [&str; 7] = ["pid", "time", "argv", "cwd", "clear", "need", "mac"];

/// 받아 둔 기록 하나. 앱이 저장할 때 다시 걸러 쓴다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeRecord {
    pub pid: u32,
    /// 주인이 시작한 시각. 저장 때 같은 pid 가 여전히 그 프로세스인지 가른다.
    pub started: Option<u64>,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub time: u64,
    /// 칸 셸에서 몇 대 아래인가. 한 칸에 기록이 여럿이면 셸에 가까운 쪽(부모)이 이긴다.
    pub depth: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Ignore,
    Reject(u32),
    Report { pid: u32, time: u64, argv: Vec<String>, cwd: Option<String> },
    Clear { pid: u32, time: u64 },
}

/// 칸 하나의 받은편지함. 읽기 스레드가 바이트를 먹이고, 앱이 기록을 읽어 간다.
pub(crate) struct Inbox {
    token: String,
    shell_pid: Option<u32>,
    tty: Option<String>,
    state: Mutex<State>,
    rev: AtomicU64,
}

#[derive(Default)]
struct State {
    scan: Scan,
    records: Vec<ResumeRecord>,
    last_time: HashMap<u32, u64>,
}

impl Inbox {
    pub(crate) fn new(token: String) -> Self {
        Self { token, shell_pid: None, tty: None, state: Mutex::default(), rev: AtomicU64::new(0) }
    }

    /// 셸이 뜬 뒤에야 아는 것 — 주인이 이 칸의 자손인지 볼 기준.
    pub(crate) fn bind(mut self, shell_pid: Option<u32>, tty: Option<String>) -> Self {
        self.shell_pid = shell_pid;
        self.tty = tty;
        self
    }

    pub(crate) fn feed(&self, bytes: &[u8]) {
        let mut done = Vec::new();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.scan.feed(bytes, &mut done);
        drop(state);
        for body in done {
            self.handle(&body, unix_now());
        }
    }

    fn handle(&self, body: &[u8], now: u64) {
        let verdict = {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            verify(body, &self.token, now, |pid| state.last_time.get(&pid).copied())
        };
        let verdict = match verdict {
            Verdict::Report { pid, time, argv, cwd } => match self.owner(pid) {
                Some((started, depth)) => {
                    let record = ResumeRecord { pid, started, argv, cwd, time, depth };
                    let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    state.records.retain(|r| r.pid != pid);
                    if state.records.len() >= MAX_RECORDS {
                        state.records.remove(0);
                    }
                    state.records.push(record);
                    note_time(&mut state.last_time, pid, time);
                    self.rev.fetch_add(1, Ordering::Release);
                    return;
                }
                None => Verdict::Reject(pid),
            },
            other => other,
        };
        let pid = match verdict {
            Verdict::Ignore | Verdict::Report { .. } => return,
            Verdict::Reject(pid) => pid,
            Verdict::Clear { pid, time } => {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                note_time(&mut state.last_time, pid, time);
                pid
            }
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let before = state.records.len();
        state.records.retain(|r| r.pid != pid);
        if state.records.len() != before {
            self.rev.fetch_add(1, Ordering::Release);
        }
    }

    /// 보고의 주인이 이 칸 셸의 자손이고, 같은 사용자이며, 그 사이에 셸 아닌 프로그램(샌드박스·sudo)이
    /// 끼지 않았는가. 통과하면 (시작 시각, 셸에서의 깊이). 이것은 보안 경계가 아니다 — 토큰을 가진 프로그램은
    /// 아무 pid 나 댈 수 있다. 틀린 주인을 기록하지 않게 하는 정합성 검사다.
    fn owner(&self, pid: u32) -> Option<(Option<u64>, u32)> {
        let shell = self.shell_pid?;
        if pid == shell || !crate::pid_alive(pid) {
            return None;
        }
        let me = crate::procinfo::proc_brief(pid)?;
        #[cfg(unix)]
        if me.uid.is_some_and(|uid| uid != unsafe { libc::getuid() }) {
            return None;
        }
        if let Some(tty) = self.tty.as_deref() {
            if crate::runs_on_tty(pid, tty) == Some(false) {
                return None;
            }
        }
        let mut depth = 1;
        let mut parent = me.ppid;
        while parent != shell {
            let up = crate::procinfo::proc_brief(parent)?;
            if !is_shell_name(&up.name) && !same_program(&up.name, &me.name) {
                return None;
            }
            depth += 1;
            if depth > MAX_DEPTH || up.ppid == parent || up.ppid == 0 {
                return None;
            }
            parent = up.ppid;
        }
        Some((me.started, depth))
    }

    pub(crate) fn records(&self) -> Vec<ResumeRecord> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).records.clone()
    }

    pub(crate) fn revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }

    /// 다른 프로세스가 같은 토큰으로 받아 둔 기록을 들인다 — 이 사본이 뜨기 전에 온 보고는 바이트로 다시 오지 않는다.
    pub(crate) fn seed(&self, records: Vec<ResumeRecord>) {
        if records.is_empty() {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for record in records {
            state.records.retain(|r| r.pid != record.pid);
            if state.records.len() >= MAX_RECORDS {
                state.records.remove(0);
            }
            note_time(&mut state.last_time, record.pid, record.time);
            state.records.push(record);
        }
        self.rev.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn retain(&self, mut keep: impl FnMut(&ResumeRecord) -> bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let before = state.records.len();
        state.records.retain(|r| keep(r));
        if state.records.len() != before {
            self.rev.fetch_add(1, Ordering::Release);
        }
    }
}

impl super::PtySession {
    /// 이 칸이 받아 둔 7577 기록. 거울·입양 칸은 토큰을 모르니 늘 비었다.
    pub fn resume_records(&self) -> Vec<ResumeRecord> {
        self.resume.as_ref().map(|inbox| inbox.records()).unwrap_or_default()
    }

    /// 기록이 바뀔 때마다 오른다 — 앱이 세션 저장을 다시 할지 이것만 보고 가른다.
    pub fn resume_revision(&self) -> u64 {
        self.resume.as_ref().map_or(0, |inbox| inbox.revision())
    }

    /// 같은 셸을 보는 다른 사본(쥐는 프로세스)이 받아 둔 기록을 이어받는다.
    pub fn seed_resume_records(&self, records: Vec<ResumeRecord>) {
        if let Some(inbox) = &self.resume {
            inbox.seed(records);
        }
    }

    /// 칸 셸 환경의 OSC 7577 토큰 — 같은 셸을 보는 다른 사본에 넘겨 보고를 함께 받게 한다.
    pub fn resume_token(&self) -> Option<String> {
        self.resume.as_ref().map(|inbox| inbox.token.clone())
    }

    /// 주인이 끝난 기록 같은 것을 앱이 걷는다.
    pub fn retain_resume_records(&self, keep: impl FnMut(&ResumeRecord) -> bool) {
        if let Some(inbox) = &self.resume {
            inbox.retain(keep);
        }
    }

    /// 이 기기가 PTY 를 가진 칸인가 — 재시작 복원 기록은 그 기기만 갖는다.
    pub fn owns_resume(&self) -> bool {
        self.resume.is_some()
    }
}

fn note_time(map: &mut HashMap<u32, u64>, pid: u32, time: u64) {
    if map.len() >= 256 && !map.contains_key(&pid) {
        map.clear();
    }
    let slot = map.entry(pid).or_insert(time);
    *slot = (*slot).max(time);
}

/// 칸마다 새 토큰 — 22~64자 `[A-Za-z0-9_-]`. 앱 환경에서 물려받은 값은 쓰지 않는다.
pub(crate) fn new_token() -> String {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn is_shell_name(name: &str) -> bool {
    let lower = name.trim_start_matches('-').to_ascii_lowercase();
    let base = lower.strip_suffix(".exe").unwrap_or(&lower);
    matches!(
        base,
        "sh" | "bash" | "zsh" | "dash" | "fish" | "ksh" | "mksh" | "csh" | "tcsh" | "nu" | "pwsh" | "powershell" | "cmd"
    )
}

/// 스스로 다시 띄우는 프로그램(부모와 같은 이름)은 셸 아닌 부모로 치지 않는다.
fn same_program(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

/// 표지(`ESC ] 7577 ;`)부터 종결(BEL·ST)까지를 읽기 경계와 상관없이 모은다.
#[derive(Default)]
struct Scan {
    /// 지난 읽기 끝에 걸친 표지 앞 조각의 길이.
    matched: usize,
    capturing: bool,
    /// 종결 ST 의 ESC 가 읽기 끝에 걸렸다.
    esc: bool,
    overflow: bool,
    body: Vec<u8>,
}

impl Scan {
    fn feed(&mut self, mut data: &[u8], out: &mut Vec<Vec<u8>>) {
        while !data.is_empty() {
            if self.capturing {
                let used = self.capture(data, out);
                data = &data[used..];
                continue;
            }
            if self.matched > 0 {
                let need = &MARKER[self.matched..];
                let take = need.len().min(data.len());
                if data[..take] == need[..take] {
                    self.matched += take;
                    data = &data[take..];
                    if self.matched == MARKER.len() {
                        self.start();
                    }
                    continue;
                }
                self.matched = 0;
            }
            match memchr::memmem::find(data, MARKER) {
                Some(at) => {
                    data = &data[at + MARKER.len()..];
                    self.start();
                }
                None => {
                    self.matched = partial_marker(data);
                    return;
                }
            }
        }
    }

    fn start(&mut self) {
        self.matched = 0;
        self.capturing = true;
        self.esc = false;
        self.overflow = false;
        self.body.clear();
    }

    fn stop(&mut self) {
        self.capturing = false;
        self.esc = false;
        self.overflow = false;
        self.body.clear();
    }

    /// 쓴 바이트 수를 돌려준다. ESC 가 OSC 를 끊으면 그 ESC 부터 표지를 다시 맞추게 그 앞에서 멈춘다.
    fn capture(&mut self, data: &[u8], out: &mut Vec<Vec<u8>>) -> usize {
        for (i, &b) in data.iter().enumerate() {
            if self.esc {
                self.esc = false;
                if b == b'\\' {
                    self.finish(out);
                    return i + 1;
                }
                self.stop();
                self.matched = 1;
                return i;
            }
            match b {
                0x07 => {
                    self.finish(out);
                    return i + 1;
                }
                0x1b => self.esc = true,
                // CAN·SUB 는 VT 파서가 시퀀스를 버리는 바이트다 — 같이 버린다.
                0x18 | 0x1a => {
                    self.stop();
                    return i + 1;
                }
                _ if self.body.len() < MAX_BODY => self.body.push(b),
                _ => self.overflow = true,
            }
        }
        data.len()
    }

    fn finish(&mut self, out: &mut Vec<Vec<u8>>) {
        if !self.overflow {
            out.push(std::mem::take(&mut self.body));
        }
        self.stop();
    }
}

/// `data` 끝이 표지의 앞 조각이면 그 길이. 표지 안에 ESC 가 하나뿐이라 마지막 ESC 만 보면 된다.
fn partial_marker(data: &[u8]) -> usize {
    let Some(at) = memchr::memrchr(0x1b, data) else { return 0 };
    let tail = &data[at..];
    if tail.len() < MARKER.len() && MARKER.starts_with(tail) { tail.len() } else { 0 }
}

/// 본문 하나를 판정한다. 프로세스 검사는 부르는 쪽 몫이다.
fn verify(body: &[u8], token: &str, now: u64, last_time: impl Fn(u32) -> Option<u64>) -> Verdict {
    let Some(cut) = memchr::memmem::rfind(body, b":mac=") else { return Verdict::Ignore };
    let (signed, mac) = (&body[..cut], &body[cut + 5..]);
    if mac.len() != 64 || !mac.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Verdict::Ignore;
    }
    let mut hasher = Sha256::new();
    hasher.update(signed);
    hasher.update(b":");
    hasher.update(token.as_bytes());
    let want = hex(&hasher.finalize());
    // 길이가 같은 두 값을 끝까지 비교한다 — 어디서 갈렸는지가 시간으로 새지 않게.
    if want.bytes().zip(mac).fold(0u8, |acc, (a, b)| acc | (a ^ b)) != 0 {
        return Verdict::Ignore;
    }
    let Ok(signed) = std::str::from_utf8(signed) else { return Verdict::Ignore };
    let single = |key: &str| -> Option<&str> {
        let mut found = signed.split(':').filter_map(|pair| pair.split_once('=')).filter(|(k, _)| *k == key);
        let (_, value) = found.next()?;
        found.next().is_none().then_some(value)
    };
    let (Some(pid), Some(time)) = (single("pid").and_then(positive::<u32>), single("time").and_then(positive::<u64>)) else {
        return Verdict::Ignore;
    };
    if now.abs_diff(time) > TIME_WINDOW_SECS || last_time(pid).is_some_and(|last| time < last) {
        return Verdict::Ignore;
    }
    match parse_pairs(signed) {
        Some(Parsed { argv: Some(argv), cwd, clear: false }) => Verdict::Report { pid, time, argv, cwd },
        Some(Parsed { argv: None, cwd: _, clear: true }) => Verdict::Clear { pid, time },
        _ => Verdict::Reject(pid),
    }
}

struct Parsed {
    argv: Option<Vec<String>>,
    cwd: Option<String>,
    clear: bool,
}

/// 엄격한 모양 검사. `None` 이면 거절이다.
fn parse_pairs(signed: &str) -> Option<Parsed> {
    let mut seen: Vec<&str> = Vec::new();
    let mut parsed = Parsed { argv: None, cwd: None, clear: false };
    let mut needs: Vec<&str> = Vec::new();
    for pair in signed.split(':') {
        let (key, value) = pair.split_once('=')?;
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_lowercase())
            || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b))
            || seen.contains(&key)
        {
            return None;
        }
        seen.push(key);
        match key {
            "pid" | "time" => {}
            "argv" => {
                let argv = value.split(',').map(decode_text).collect::<Option<Vec<_>>>()?;
                if argv.len() > MAX_ARGV || !program_ok(&argv[0]) {
                    return None;
                }
                parsed.argv = Some(argv);
            }
            "cwd" => {
                let cwd = decode_text(value)?;
                if !absolute(&cwd) {
                    return None;
                }
                parsed.cwd = Some(cwd);
            }
            "clear" if value == "1" => parsed.clear = true,
            "clear" => return None,
            "need" => {
                for name in value.split(',') {
                    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_lowercase()) {
                        return None;
                    }
                    needs.push(name);
                }
            }
            _ => {}
        }
    }
    if needs.iter().any(|name| !IMPLEMENTED.contains(name)) || parsed.argv.is_some() == parsed.clear {
        return None;
    }
    Some(parsed)
}

fn positive<T: std::str::FromStr>(value: &str) -> Option<T> {
    let ok = value.len() <= 20 && value.bytes().all(|b| b.is_ascii_digit()) && !value.starts_with('0');
    if ok { value.parse().ok() } else { None }
}

/// base64(패딩은 있어도 없어도 되지만 있으면 정확해야 한다) → 제어 문자 없는 UTF-8.
fn decode_text(value: &str) -> Option<String> {
    let engine = if value.ends_with('=') {
        &base64::engine::general_purpose::STANDARD
    } else {
        &base64::engine::general_purpose::STANDARD_NO_PAD
    };
    let text = String::from_utf8(engine.decode(value).ok()?).ok()?;
    (!text.chars().any(|c| c.is_control())).then_some(text)
}

/// 첫 원소는 맨 이름(PATH 에서 찾는다) 아니면 절대 경로. 상대 경로·`-` 로 시작하는 이름은 안 된다.
fn program_ok(program: &str) -> bool {
    if program.is_empty() {
        return false;
    }
    absolute(program) || (!program.starts_with('-') && !program.contains(['/', '\\']) && !has_drive(program))
}

fn absolute(path: &str) -> bool {
    if cfg!(windows) {
        let b = path.as_bytes();
        (has_drive(path) && matches!(b.get(2), Some(b'\\' | b'/'))) || path.starts_with("\\\\")
    } else {
        path.starts_with('/')
    }
}

fn has_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "dummy-token-replace-me";
    const NOW: u64 = 1795543200;
    const NVIM: &[u8] = b"pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt:mac=9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b";
    const CLEAR: &[u8] = b"pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93";

    fn sign(body: &str, token: &str) -> Vec<u8> {
        let mut hasher = Sha256::new();
        hasher.update(body.as_bytes());
        hasher.update(b":");
        hasher.update(token.as_bytes());
        format!("{body}:mac={}", hex(&hasher.finalize())).into_bytes()
    }

    fn b64(s: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(s)
    }

    #[test]
    fn spec_examples_verify_with_their_published_macs() {
        assert_eq!(
            verify(NVIM, TOKEN, NOW, |_| None),
            Verdict::Report {
                pid: 74877,
                time: NOW,
                argv: vec!["nvim".into(), "-S".into(), "/home/user/.local/state/nvim/sessions/8f2c1d.vim".into()],
                cwd: None,
            }
        );
        assert_eq!(verify(CLEAR, TOKEN, NOW, |_| None), Verdict::Clear { pid: 74877, time: NOW });
    }

    #[test]
    fn wrong_token_stale_time_and_replay_after_a_newer_report_are_ignored() {
        assert_eq!(verify(NVIM, "another-token-of-this-pane", NOW, |_| None), Verdict::Ignore);
        assert_eq!(verify(NVIM, TOKEN, NOW + 61, |_| None), Verdict::Ignore);
        assert_eq!(verify(NVIM, TOKEN, NOW - 61, |_| None), Verdict::Ignore);
        assert_eq!(verify(NVIM, TOKEN, NOW, |_| Some(NOW + 1)), Verdict::Ignore);
        let mut tampered = NVIM.to_vec();
        tampered[4] = b'8';
        assert_eq!(verify(&tampered, TOKEN, NOW, |_| None), Verdict::Ignore);
        assert_eq!(verify(b"?", TOKEN, NOW, |_| None), Verdict::Ignore);
    }

    #[test]
    fn malformed_reports_that_pass_mac_and_time_reject_their_owner() {
        let bad = [
            format!("pid=7:time={NOW}:argv={}:argv={}", b64("a"), b64("b")),
            format!("pid=7:time={NOW}"),
            format!("pid=7:time={NOW}:argv={}:clear=1", b64("a")),
            format!("pid=7:time={NOW}:argv=Zm9v="),
            format!("pid=7:time={NOW}:argv={}", b64("./run")),
            format!("pid=7:time={NOW}:argv={}", b64("-x")),
            format!("pid=7:time={NOW}:argv={}", b64("a\nb")),
            format!("pid=7:time={NOW}:argv={}:cwd={}", b64("a"), b64("relative")),
            format!("pid=7:time={NOW}:argv={}:need=future", b64("a")),
            format!("pid=7:time={NOW}:argv=,{}", b64("a")),
            format!("pid=7:time={NOW}:clear=2"),
            format!("pid=7:time={NOW}:Bad=1:argv={}", b64("a")),
            format!("pid=7:time={NOW}:argv={}", vec![b64("a"); 65].join(",")),
        ];
        for body in bad {
            assert_eq!(verify(&sign(&body, TOKEN), TOKEN, NOW, |_| None), Verdict::Reject(7), "{body}");
        }
    }

    #[test]
    fn unknown_keys_padding_and_empty_later_arguments_are_accepted() {
        let body = format!("pid=7:time={NOW}:argv={},,{}:cwd={}:future=x:need=cwd", b64("ssh"), "QQ", b64("/tmp"));
        assert_eq!(
            verify(&sign(&body, TOKEN), TOKEN, NOW, |_| None),
            Verdict::Report { pid: 7, time: NOW, argv: vec!["ssh".into(), String::new(), "A".into()], cwd: Some("/tmp".into()) }
        );
    }

    #[test]
    fn scanner_finds_reports_across_every_read_boundary_and_both_terminators() {
        for term in [b"\x07".as_slice(), b"\x1b\\"] {
            let stream = [b"before\x1b]7577;".as_slice(), NVIM, term, b"after"].concat();
            for split in 0..=stream.len() {
                let mut scan = Scan::default();
                let mut out = Vec::new();
                scan.feed(&stream[..split], &mut out);
                scan.feed(&stream[split..], &mut out);
                assert_eq!(out, vec![NVIM.to_vec()], "split {split}");
            }
        }
    }

    #[test]
    fn scanner_drops_oversized_and_interrupted_sequences() {
        let mut scan = Scan::default();
        let mut out = Vec::new();
        scan.feed(b"\x1b]7577;", &mut out);
        scan.feed(&vec![b'a'; MAX_BODY + 10], &mut out);
        scan.feed(b"\x07", &mut out);
        assert!(out.is_empty());
        scan.feed(b"\x1b]7577;pid=1\x1b[0m\x1b]7577;x\x07", &mut out);
        assert_eq!(out, vec![b"x".to_vec()]);
    }

    #[test]
    fn report_from_a_process_outside_the_pane_rejects_and_clears_its_owner() {
        let inbox = Inbox::new(TOKEN.into()).bind(Some(1), None);
        let me = std::process::id();
        let body = format!("pid={me}:time={NOW}:argv={}", b64("ssh"));
        inbox.handle(&sign(&body, TOKEN), NOW);
        assert!(inbox.records().is_empty(), "test runner is not a descendant of pid 1's shell");
    }

    #[cfg(unix)]
    #[test]
    fn report_from_a_child_of_the_pane_shell_is_recorded_then_cleared() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let inbox = Inbox::new(TOKEN.into()).bind(Some(std::process::id()), None);
        let pid = child.id();
        let now = unix_now();
        inbox.handle(&sign(&format!("pid={pid}:time={now}:argv={},{}", b64("sleep"), b64("30")), TOKEN), now);
        let records = inbox.records();
        assert_eq!(records.len(), 1);
        assert_eq!((records[0].argv.clone(), records[0].depth), (vec!["sleep".to_string(), "30".to_string()], 1));
        assert!(records[0].started.is_some());
        inbox.handle(&sign(&format!("pid={pid}:time={now}:clear=1"), TOKEN), now);
        assert!(inbox.records().is_empty());
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn tokens_are_fresh_and_in_the_allowed_alphabet() {
        let (a, b) = (new_token(), new_token());
        assert_ne!(a, b);
        assert!((22..=64).contains(&a.len()));
        assert!(a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'));
    }
}
