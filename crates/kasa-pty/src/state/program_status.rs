//! OSC 7501(Program Status Protocol 0.4) — 칸 안 프로그램이 스스로 알리는 지금 상태.
//!
//! 규격: <https://www.superlogical.com/rex/docs/build/program-status>. 질의(`OSC 7501 ; ? ST`)에 지원한다고
//! 답하면 Claude Code(2.1.346 실측)가 턴마다 `working`·`blocked`(승인·질문)·`done`·`idle`, 끝낼 때 `clear` 를 보낸다.
//! 화면을 읽어 짐작하던 상태 판정(앱 `agent_state`)이 이 기록을 먼저 쓴다.
//!
//! 기록은 칸(PTY) 소유다. 읽기 스레드가 바이트 순서대로 보고·OSC 133 `A`·RIS 를 적용하고, 판정 쪽은 요약만 읽는다.

use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

/// `blocked` 의 까닭.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

/// 기록 하나 — 같은 id 의 마지막 보고가 통째로 바꿔 낀다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramReport {
    pub state: ProgramState,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
    /// 이 보고를 받은 때.
    pub at: Instant,
}

/// 지원한다는 답. 목록을 붙이지 않으면 규격의 기본 다섯 상태·세 종류 전부를 뜻하고, 그것이 여기서 받는 전부다.
pub(super) const QUERY_REPLY: &[u8] = b"\x1b]7501;?";

const MARKER: &[u8] = b"\x1b]7501;";
const PROMPT: &[u8] = b"\x1b]133;A";
const RIS: &[u8] = b"\x1bc";
/// OSC 부터 ST 까지 한 보고의 상한.
const MAX_SEQUENCE: usize = 4096;
const MAX_KEY: usize = 16;
const MAX_MSG: (usize, usize) = (2732, 2048);
const MAX_TITLE: (usize, usize) = (256, 192);
const MAX_APP: usize = 32;
const MAX_ID: usize = 128;
const MAX_ID_SEGMENT: usize = 32;
const MAX_ID_DEPTH: usize = 8;
const MAX_RECORDS: usize = 256;

#[derive(Debug, PartialEq, Eq)]
enum Parsed {
    Query,
    Report { id: String, report: ProgramReport },
    Clear { id: Option<String> },
}

fn value_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-')
}

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-')
}

fn valid_id(id: &str) -> bool {
    id.len() <= MAX_ID
        && id.split('/').count() <= MAX_ID_DEPTH
        && id.split('/').all(|seg| (1..=MAX_ID_SEGMENT).contains(&seg.len()) && seg.bytes().all(name_byte))
}

/// 패딩은 있어도 없어도 된다. 다른 글자가 섞이면 None — 규격상 그 보고는 통째로 버린다.
fn strict_b64(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let body = s.trim_end_matches('=');
    if s.len() - body.len() > 2 || body.len() % 4 == 1 || (s.len() != body.len() && s.len() % 4 != 0) {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in body.bytes() {
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// 자유 글(`msg`·`title`)을 푼다. 한도·디코드·제어 문자 중 하나라도 어기면 None(보고째 버림).
/// 격자 밖(보드·폰·알림)에 보일 글이라 방향 뒤집기·보이지 않는 서식 문자는 걷어 낸다.
fn free_text(encoded: &str, (max_encoded, max_decoded): (usize, usize)) -> Option<String> {
    if encoded.len() > max_encoded {
        return None;
    }
    let bytes = strict_b64(encoded)?;
    if bytes.len() > max_decoded {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(
        text.chars()
            .filter(|c| !matches!(c, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'))
            .collect(),
    )
}

/// `OSC 7501 ;` 뒤 본문 하나를 읽는다. None = 무시할 보고.
fn parse(body: &[u8], at: Instant) -> Option<Parsed> {
    let body = std::str::from_utf8(body).ok()?;
    if body.trim() == "?" {
        return Some(Parsed::Query);
    }
    let mut pairs: HashMap<&str, &str> = HashMap::new();
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim());
        if key.len() > MAX_KEY {
            return None;
        }
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase()) || !value.bytes().all(value_byte) {
            continue;
        }
        pairs.insert(key, value);
    }
    let id = match pairs.get("id") {
        Some(id) if valid_id(id) => Some((*id).to_string()),
        Some(_) => return None,
        None => None,
    };
    let state = match *pairs.get("state")? {
        "idle" => ProgramState::Idle,
        "working" => ProgramState::Working,
        "done" => ProgramState::Done,
        "blocked" => ProgramState::Blocked,
        "error" => ProgramState::Error,
        "clear" => return Some(Parsed::Clear { id }),
        _ => return None,
    };
    let app = match pairs.get("app") {
        Some(app) if app.len() > MAX_APP => return None,
        Some(app) if !app.is_empty() && app.bytes().all(name_byte) => Some((*app).to_string()),
        _ => None,
    };
    let title = match pairs.get("title") {
        Some(t) => Some(free_text(t, MAX_TITLE)?),
        None => None,
    };
    let msg = match pairs.get("msg") {
        Some(m) => Some(free_text(m, MAX_MSG)?),
        None => None,
    };
    let kind = match (state, pairs.get("kind").copied()) {
        (ProgramState::Blocked, Some("permission")) => Some(BlockedKind::Permission),
        (ProgramState::Blocked, Some("question")) => Some(BlockedKind::Question),
        (ProgramState::Blocked, Some("auth")) => Some(BlockedKind::Auth),
        _ => None,
    };
    let progress = pairs
        .get("progress")
        .filter(|_| matches!(state, ProgramState::Working | ProgramState::Blocked))
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|p| p.parse::<u8>().ok())
        .filter(|p| *p <= 100);
    let report = ProgramReport { state, kind, progress, app, title, msg, at };
    Some(Parsed::Report { id: id.unwrap_or_default(), report })
}

impl super::PtySession {
    /// 칸 상태로 쓸 기록(`ProgramStatus::summary`). 보고를 받은 적 없거나 다 지워졌으면 None.
    pub fn program_status(&self) -> Option<ProgramReport> {
        self.program_status.lock().unwrap().summary()
    }

    /// 루트 아래 기록 중 아직 `working` 인 것이 있나. 루트가 일한다고 할 때 그 일이 자식 기록뿐인지 가르는 재료다.
    pub fn program_workers_running(&self) -> bool {
        self.program_status.lock().unwrap().workers_running()
    }

    /// 상태를 알린 프로그램의 프로세스가 끝났다 — 셸 통합이 없는 칸에서도 규격의 종료 규칙을 지킨다.
    pub fn program_ended(&self) {
        self.program_status.lock().unwrap().program_ended();
    }
}

/// 칸 하나의 기록들. 키 `""` 가 루트 기록이다.
#[derive(Default)]
pub(crate) struct ProgramStatus {
    records: HashMap<String, (ProgramReport, u64)>,
    order: u64,
}

impl ProgramStatus {
    fn apply(&mut self, parsed: Parsed) {
        match parsed {
            Parsed::Query => {}
            Parsed::Clear { id: None } => self.records.clear(),
            Parsed::Clear { id: Some(id) } => {
                let below = format!("{id}/");
                self.records.retain(|key, _| key != &id && !key.starts_with(&below));
            }
            Parsed::Report { id, report } => {
                if !self.records.contains_key(&id) && self.records.len() >= MAX_RECORDS {
                    if let Some(stale) = self.records.iter().min_by_key(|(_, (_, n))| *n).map(|(k, _)| k.clone()) {
                        self.records.remove(&stale);
                    }
                }
                self.order += 1;
                self.records.insert(id, (report, self.order));
            }
        }
    }

    /// 프로그램이 끝났다(새 셸 프롬프트·프로세스 종료) — 진행 중이던 기록은 거짓이 된다. 끝남·오류는 사람이 볼
    /// 결과라 남는다. 쉬는 중(`idle`)은 규격상 버려도 되고, 끝난 프로그램의 「쉼」은 뜻이 없어 버린다.
    pub(crate) fn program_ended(&mut self) {
        self.records.retain(|_, (r, _)| matches!(r.state, ProgramState::Done | ProgramState::Error));
    }

    fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub(crate) fn workers_running(&self) -> bool {
        self.records.iter().any(|(id, (r, _))| !id.is_empty() && r.state == ProgramState::Working)
    }

    /// 칸 상태로 쓸 기록 하나. 어디서든 사람을 기다리는 기록이 있으면 그것(가장 새것), 아니면 루트, 루트가 없으면
    /// 가장 최근 기록. `app` 이 빠진 기록은 가장 가까운 조상의 것을 물려받는다.
    pub(crate) fn summary(&self) -> Option<ProgramReport> {
        let newest = |want: fn(&ProgramReport) -> bool| {
            self.records.iter().filter(|(_, (r, _))| want(r)).max_by_key(|(_, (_, n))| *n)
        };
        let (id, (report, _)) = newest(|r| r.state == ProgramState::Blocked)
            .or_else(|| self.records.get_key_value(""))
            .or_else(|| newest(|_| true))?;
        let mut report = report.clone();
        let mut at = id.as_str();
        while report.app.is_none() && !at.is_empty() {
            at = at.rsplit_once('/').map_or("", |(parent, _)| parent);
            report.app = self.records.get(at).and_then(|(r, _)| r.app.clone());
        }
        Some(report)
    }
}

/// 읽기 스레드의 OSC 7501 따라가기. 보고가 read 경계에 걸칠 수 있어 앞부분을 다음 배치까지 들고 있는다.
/// 바이트는 그대로 VT 파서에도 간다 — 파서는 모르는 OSC 를 버린다.
#[derive(Default)]
pub(super) struct StatusScan {
    carry: Vec<u8>,
    /// 한도를 넘은 시퀀스의 나머지를 끝까지 버리는 중.
    skipping: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Event {
    /// 질의 — 같은 종결자로 답한다.
    Query { st: &'static [u8] },
    Report(Vec<u8>),
    /// OSC 133 `A`(새 셸 프롬프트).
    Prompt,
    /// RIS — 모든 기록을 지운다.
    Reset,
}

/// 시퀀스 종결 자리: (본문 끝, 다음 읽을 자리, 종결자). 종결자가 아닌 ESC·CAN·SUB 는 시퀀스를 버린다(None 종결자).
fn terminator(data: &[u8], from: usize) -> Option<(usize, usize, Option<&'static [u8]>)> {
    let at = from + data[from..].iter().position(|&b| matches!(b, 0x07 | 0x1b | 0x18 | 0x1a))?;
    match data[at] {
        0x07 => Some((at, at + 1, Some(b"\x07".as_slice()))),
        0x1b => match data.get(at + 1) {
            Some(b'\\') => Some((at, at + 2, Some(b"\x1b\\".as_slice()))),
            Some(_) => Some((at, at, None)),
            None => None,
        },
        _ => Some((at, at + 1, None)),
    }
}

impl StatusScan {
    /// 배치 하나에서 보고·질의와 (기록이 있을 때) 프롬프트·RIS 를 나온 차례대로 넘긴다.
    pub(super) fn scan(&mut self, bytes: &[u8], lifecycle: bool, mut on: impl FnMut(Event)) {
        if self.carry.is_empty() && !self.skipping && !bytes.contains(&0x1b) {
            return;
        }
        let joined;
        let data: &[u8] = if self.carry.is_empty() {
            bytes
        } else {
            let mut v = std::mem::take(&mut self.carry);
            v.extend_from_slice(bytes);
            joined = v;
            &joined
        };
        let mut from = 0;
        if self.skipping {
            match terminator(data, 0) {
                Some((_, next, _)) => {
                    self.skipping = false;
                    from = next;
                }
                None => return,
            }
        }
        loop {
            let rest = &data[from..];
            let mut hits = vec![memchr::memmem::find(rest, MARKER).map(|at| (at, MARKER))];
            if lifecycle {
                hits.push(memchr::memmem::find(rest, PROMPT).map(|at| (at, PROMPT)));
                hits.push(memchr::memmem::find(rest, RIS).map(|at| (at, RIS)));
            }
            let Some((at, what)) = hits.into_iter().flatten().min_by_key(|(at, _)| *at) else {
                // 꼬리가 표식의 앞부분이면 다음 배치와 이어 본다.
                if let Some(tail) = rest.iter().rposition(|&b| b == 0x1b).map(|esc| &rest[esc..]) {
                    let partial = |m: &[u8]| tail.len() < m.len() && m.starts_with(tail);
                    if partial(MARKER) || (lifecycle && partial(PROMPT)) {
                        self.carry = tail.to_vec();
                    }
                }
                return;
            };
            let start = from + at;
            if what == RIS {
                on(Event::Reset);
                from = start + RIS.len();
                continue;
            }
            if what == PROMPT {
                match data.get(start + PROMPT.len()) {
                    Some(0x07 | 0x1b | b';') => on(Event::Prompt),
                    Some(_) => {}
                    None => {
                        self.carry = data[start..].to_vec();
                        return;
                    }
                }
                from = start + PROMPT.len();
                continue;
            }
            let body = start + MARKER.len();
            match terminator(data, body) {
                Some((end, next, st)) => {
                    if let Some(st) = st.filter(|st| end - start + st.len() <= MAX_SEQUENCE) {
                        let content = &data[body..end];
                        if content == b"?" {
                            on(Event::Query { st });
                        } else {
                            on(Event::Report(content.to_vec()));
                        }
                    }
                    from = next;
                }
                None if data.len() - start > MAX_SEQUENCE => {
                    self.skipping = true;
                    return;
                }
                None => {
                    self.carry = data[start..].to_vec();
                    return;
                }
            }
        }
    }
}

/// 배치 하나를 칸 기록에 적용하고, 질의에는 `reply` 로 답한다. 읽기 스레드가 VT 파서보다 **먼저** 부른다 —
/// 질의 바로 뒤에 붙는 DA1(`CSI c`)의 답이 먼저 나가면 프로그램은 「지원 안 함」으로 읽는다.
pub(super) fn feed(scan: &mut StatusScan, store: &std::sync::Mutex<ProgramStatus>, bytes: &[u8], reply: impl Fn(&[u8])) {
    // 프롬프트·RIS 는 지울 기록이 있을 때만 찾는다. 이 배치에서 생길 수도 있으니 보고가 보이면 함께 찾는다.
    let lifecycle = !store.lock().unwrap().is_empty() || !scan.carry.is_empty() || memchr::memmem::find(bytes, MARKER).is_some();
    let now = Instant::now();
    scan.scan(bytes, lifecycle, |event| match event {
        Event::Query { st } => reply(&[QUERY_REPLY, st].concat()),
        Event::Report(body) => {
            if let Some(parsed) = parse(&body, now) {
                store.lock().unwrap().apply(parsed);
            }
        }
        Event::Prompt => store.lock().unwrap().program_ended(),
        Event::Reset => store.lock().unwrap().records.clear(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(s: &str) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in s.as_bytes().chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
        }
        out
    }

    fn report(body: &str) -> Option<ProgramReport> {
        match parse(body.as_bytes(), Instant::now())? {
            Parsed::Report { report, .. } => Some(report),
            _ => None,
        }
    }

    fn feed_all(store: &std::sync::Mutex<ProgramStatus>, scan: &mut StatusScan, chunks: &[&[u8]]) -> Vec<Vec<u8>> {
        let replies = std::cell::RefCell::new(Vec::new());
        for chunk in chunks {
            feed(scan, store, chunk, |r| replies.borrow_mut().push(r.to_vec()));
        }
        replies.into_inner()
    }

    #[test]
    fn claude_code_reports_parse_as_measured() {
        let r = report("state=working:app=claude-code").unwrap();
        assert_eq!((r.state, r.app.as_deref(), r.kind, r.msg), (ProgramState::Working, Some("claude-code"), None, None));
        let r = report("state=blocked:app=claude-code:kind=permission:msg=YXBwcm92ZSBCYXNoOiB0b3VjaCAvdG1wL29zYzc1MDEtY2FwL3dvcmsvcHJvYmUudHh0").unwrap();
        assert_eq!((r.state, r.kind), (ProgramState::Blocked, Some(BlockedKind::Permission)));
        assert_eq!(r.msg.as_deref(), Some("approve Bash: touch /tmp/osc7501-cap/work/probe.txt"));
        let msg = b64("answer: 빨강과 파랑 중 어느 색을 더 선호하세요? (빨강 · 파랑)");
        let r = report(&format!("state=blocked:app=claude-code:kind=question:msg={msg}")).unwrap();
        assert_eq!(r.kind, Some(BlockedKind::Question));
        assert_eq!(r.msg.as_deref(), Some("answer: 빨강과 파랑 중 어느 색을 더 선호하세요? (빨강 · 파랑)"));
        assert_eq!(parse(b"state=clear", Instant::now()), Some(Parsed::Clear { id: None }));
        assert_eq!(parse(b"?", Instant::now()), Some(Parsed::Query));
    }

    #[test]
    fn pair_rules_follow_the_spec() {
        // 공백은 걷고, 잘못된 쌍은 건너뛰고, 모르는 키는 무시하고, 겹친 키는 마지막이 이긴다.
        let r = report(" state = idle : bogus : =x : Key=1 : future=yes : app=a : app=cargo ").unwrap();
        assert_eq!((r.state, r.app.as_deref()), (ProgramState::Idle, Some("cargo")));
        // 값 집합 밖 바이트가 든 쌍만 버린다.
        assert_eq!(report("state=working:app=a b").unwrap().app, None);
        // state 가 없거나 모르는 값이면 보고째 무시 — 뒷날의 상태가 옛 터미널에서 idle 로 바뀌지 않게.
        assert!(report("app=x").is_none());
        assert!(report("state=paused:app=x").is_none());
        // kind 는 blocked 에만, progress 는 working·blocked 에만, 0~100 정수만.
        assert_eq!(report("state=working:kind=permission").unwrap().kind, None);
        assert_eq!(report("state=blocked:kind=telepathy").unwrap().kind, None);
        assert_eq!(report("state=blocked:kind=auth").unwrap().kind, Some(BlockedKind::Auth));
        assert_eq!(report("state=working:progress=40").unwrap().progress, Some(40));
        assert_eq!(report("state=done:progress=40").unwrap().progress, None);
        for bad in ["101", "-1", "4.5", "+3", ""] {
            assert_eq!(report(&format!("state=working:progress={bad}")).unwrap().progress, None, "{bad}");
        }
        // app 글자 집합 밖은 없는 것으로, 길이 한도를 넘으면 보고째 버린다.
        assert_eq!(report("state=idle:app=a,b").unwrap().app, None);
        assert!(report(&format!("state=idle:app={}", "a".repeat(33))).is_none());
        // 잘못된 id 는 루트로 떨어지지 않고 보고째 무시된다.
        assert!(parse(b"state=done:id=a//b", Instant::now()).is_none());
        assert!(parse(format!("state=done:id={}", "a".repeat(33)).as_bytes(), Instant::now()).is_none());
        assert!(parse(b"state=done:id=1/2/3/4/5/6/7/8/9", Instant::now()).is_none());
        assert!(matches!(parse(b"state=done:id=build/test", Instant::now()), Some(Parsed::Report { id, .. }) if id == "build/test"));
    }

    #[test]
    fn free_text_is_refused_whole_when_unsafe() {
        // 제어 문자(줄바꿈·탭·C1)가 들면 보고째 버린다.
        for text in ["a\nb", "a\tb", "a\u{7f}", "a\u{85}b"] {
            assert!(report(&format!("state=done:msg={}", b64(text))).is_none(), "{text:?}");
        }
        // 디코드 실패·UTF-8 아님·한도 초과도 보고째.
        assert!(report("state=done:msg=ab.c").is_none());
        assert!(report("state=done:msg=A").is_none());
        assert!(report(&format!("state=done:msg={}", b64_bytes(&[0xff, 0xfe]))).is_none());
        assert!(report(&format!("state=done:title={}", b64(&"가".repeat(65)))).is_none());
        assert!(report(&format!("state=done:msg={}", b64(&"a".repeat(2049)))).is_none());
        assert!(report(&format!("state=done:msg={}", b64(&"a".repeat(2048)))).is_some());
        // 패딩은 있어도 없어도 된다.
        assert_eq!(report("state=done:msg=aGk").unwrap().msg.as_deref(), Some("hi"));
        assert_eq!(report("state=done:msg=aGk=").unwrap().msg.as_deref(), Some("hi"));
        // 방향 뒤집기·보이지 않는 서식 문자는 걷는다.
        let r = report(&format!("state=done:msg={}", b64("ok\u{202E}gnp.exe\u{200B}"))).unwrap();
        assert_eq!(r.msg.as_deref(), Some("okgnp.exe"));
        // 키 길이 한도를 넘으면 보고째 버린다.
        assert!(report("state=done:abcdefghijklmnopq=1").is_none());
    }

    fn b64_bytes(bytes: &[u8]) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
        }
        out
    }

    #[test]
    fn lifetime_rules_drop_only_transient_records() {
        let store = std::sync::Mutex::new(ProgramStatus::default());
        let mut scan = StatusScan::default();
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=working:app=claude-code\x07"]);
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Working);
        // 새 셸 프롬프트(OSC 133 A)는 working·blocked·idle 을 버린다.
        feed_all(&store, &mut scan, &[b"\x1b]133;A\x07$ \x1b]133;B\x07"]);
        assert!(store.lock().unwrap().summary().is_none());
        // done·error 는 프롬프트와 프로세스 종료를 넘어 남는다.
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=done:app=claude-code\x1b\\", b"\x1b]133;A\x1b\\"]);
        store.lock().unwrap().program_ended();
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Done);
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=error\x07\x1b]133;A;k=i\x07"]);
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Error);
        // 같은 배치 안에서도 순서를 지킨다: 프롬프트 뒤에 온 working 은 남는다.
        feed_all(&store, &mut scan, &[b"\x1b]133;A\x07\x1b]7501;state=working\x07"]);
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Working);
        store.lock().unwrap().program_ended();
        assert!(store.lock().unwrap().summary().is_none(), "error 는 working 이 바꿔 끼웠다");
        // RIS 는 전부, clear 는 그 id 와 아래를 지운다.
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=done\x07\x1bc"]);
        assert!(store.lock().unwrap().summary().is_none());
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=done:id=a\x07\x1b]7501;state=working:id=a/b\x07\x1b]7501;state=done:id=ab\x07"]);
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=clear:id=a\x07"]);
        let left: Vec<String> = store.lock().unwrap().records.keys().cloned().collect();
        assert_eq!(left, vec!["ab".to_string()]);
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=clear\x07"]);
        assert!(store.lock().unwrap().summary().is_none());
    }

    #[test]
    fn summary_prefers_blocked_then_root_and_inherits_app() {
        let mut s = ProgramStatus::default();
        let now = Instant::now();
        let mut put = |body: &str| s.apply(parse(body.as_bytes(), now).unwrap());
        put("state=working:app=deploy");
        put("state=working:id=us-east:progress=40");
        put("state=blocked:kind=permission:id=eu-west");
        put("state=done:id=us-east");
        let top = s.summary().unwrap();
        assert_eq!((top.state, top.kind, top.app.as_deref()), (ProgramState::Blocked, Some(BlockedKind::Permission), Some("deploy")));
        s.apply(Parsed::Clear { id: Some("eu-west".into()) });
        assert_eq!(s.summary().unwrap().state, ProgramState::Working, "막힘이 풀리면 루트가 칸 상태다");
    }

    /// Claude Code 2.1.347 이 배경 셸을 연 턴을 닫을 때 보낸 그대로(실측 캡처). 턴 끝에 `done` 이 없고 루트는
    /// working 으로 남는다 — 루트만 보면 턴이 도는 중과 같아서, 자식 기록이 도는지를 따로 읽는다.
    #[test]
    fn a_turn_closed_over_a_background_shell_keeps_root_working_beside_a_child() {
        let store = std::sync::Mutex::new(ProgramStatus::default());
        let mut scan = StatusScan::default();
        let turn: &[&[u8]] = &[
            b"\x1b]7501;state=working:app=claude-code\x07",
            b"\x1b]7501;state=working:app=claude-code:id=bkz2hp1jb:title=UnVuIHNsZWVwIDkwIHRoZW4gZWNobyBiZ2RvbmUgaW4gYmFja2dyb3VuZA==\x07",
        ];
        feed_all(&store, &mut scan, turn);
        assert!(store.lock().unwrap().workers_running());
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=working:app=claude-code:msg=MSBzaGVsbCBzdGlsbCBydW5uaW5n\x07"]);
        let top = store.lock().unwrap().summary().unwrap();
        assert_eq!((top.state, top.msg.as_deref()), (ProgramState::Working, Some("1 shell still running")));
        assert!(store.lock().unwrap().workers_running(), "루트가 바뀌어도 자식은 그대로다");
        // 셸이 끝나면 자식을 지우고 그 알림으로 짧은 턴을 연 뒤 done 으로 닫는다.
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=working:app=claude-code\x07\x1b]7501;state=clear:id=bkz2hp1jb\x07"]);
        assert!(!store.lock().unwrap().workers_running());
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=done:app=claude-code\x07"]);
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Done);
        // 끝난 자식·막힌 자식은 도는 일이 아니고, 루트만 있는 칸도 아니다.
        let mut s = ProgramStatus::default();
        let now = Instant::now();
        s.apply(parse(b"state=working", now).unwrap());
        assert!(!s.workers_running());
        s.apply(parse(b"state=done:id=a", now).unwrap());
        s.apply(parse(b"state=blocked:id=b", now).unwrap());
        assert!(!s.workers_running());
        s.apply(parse(b"state=working:id=b/c", now).unwrap());
        assert!(s.workers_running());
        s.program_ended();
        assert!(!s.workers_running(), "프로그램이 끝나면 도는 자식도 버린다");
    }

    #[test]
    fn record_cap_evicts_least_recently_updated() {
        let mut s = ProgramStatus::default();
        let now = Instant::now();
        for n in 0..MAX_RECORDS {
            s.apply(parse(format!("state=idle:id=r{n}").as_bytes(), now).unwrap());
        }
        s.apply(parse(b"state=idle:id=r0", now).unwrap());
        s.apply(parse(b"state=idle:id=new", now).unwrap());
        assert_eq!(s.records.len(), MAX_RECORDS);
        assert!(s.records.contains_key("r0") && s.records.contains_key("new") && !s.records.contains_key("r1"));
    }

    #[test]
    fn query_is_answered_with_the_same_terminator_at_every_split() {
        let store = std::sync::Mutex::new(ProgramStatus::default());
        for (query, st) in [(b"\x1b]7501;?\x07".as_slice(), b"\x07".as_slice()), (b"\x1b]7501;?\x1b\\", b"\x1b\\")] {
            let seq = [query, b"\x1b[c".as_slice()].concat();
            for split in 0..=seq.len() {
                let mut scan = StatusScan::default();
                let replies = feed_all(&store, &mut scan, &[&seq[..split], &seq[split..]]);
                assert_eq!(replies, vec![[QUERY_REPLY, st].concat()], "split {split}");
            }
        }
    }

    #[test]
    fn reports_survive_every_read_boundary() {
        let seq = b"ab\x1b]7501;state=blocked:app=claude-code:kind=question:msg=aGk\x1b\\cd";
        for split in 0..=seq.len() {
            let store = std::sync::Mutex::new(ProgramStatus::default());
            let mut scan = StatusScan::default();
            feed_all(&store, &mut scan, &[&seq[..split], &seq[split..]]);
            let top = store.lock().unwrap().summary().unwrap_or_else(|| panic!("split {split}"));
            assert_eq!((top.kind, top.msg.as_deref()), (Some(BlockedKind::Question), Some("hi")), "split {split}");
        }
        // 프롬프트 표식이 갈려도 지운다.
        let seq = b"\x1b]133;A\x07";
        for split in 0..=seq.len() {
            let store = std::sync::Mutex::new(ProgramStatus::default());
            let mut scan = StatusScan::default();
            feed_all(&store, &mut scan, &[b"\x1b]7501;state=working\x07"]);
            feed_all(&store, &mut scan, &[&seq[..split], &seq[split..]]);
            assert!(store.lock().unwrap().summary().is_none(), "split {split}");
        }
    }

    /// 실제 PTY — Claude Code 의 시작 질의(`OSC 7501;?` 바로 뒤 DA1)에 7501 답이 DA1 답보다 먼저 간다.
    #[cfg(unix)]
    #[test]
    fn real_pty_answers_the_query_before_da1() {
        use super::super::test_support::{test_posix_shell, wait_text};
        use super::super::PtyOptions;
        let s = super::super::PtySession::start(PtyOptions {
            shell: Some(test_posix_shell()), cols: 160, rows: 10, pane_id: "%osc7501".into(), ..Default::default()
        }).unwrap();
        s.send_bytes(b"stty raw -echo; printf '\\033]7501;?\\007\\033[c'; r=$(dd bs=1 count=18 2>/dev/null | od -An -tx1 | tr -d ' \\n'); stty sane; echo \"R=$r=\"\n").unwrap();
        // `ESC ] 7501 ; ? BEL` 다음에 `ESC [ ? 62 ; 22 c`.
        assert!(wait_text(&s, "R=1b5d373530313b3f071b5b3f36323b323263="), "{}", s.visible_text(10));
        s.send_bytes(b"printf '\\033]7501;state=blocked:app=t:kind=permission:msg=aGk\\033\\\\'; echo sent\n").unwrap();
        let until = Instant::now() + std::time::Duration::from_secs(3);
        while s.program_status().is_none_or(|r| r.state != ProgramState::Blocked) && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let top = s.program_status().expect("보고가 칸에 남는다");
        assert_eq!((top.kind, top.msg.as_deref(), top.app.as_deref()), (Some(BlockedKind::Permission), Some("hi"), Some("t")));
    }

    /// 거울 칸은 원본 기기가 답한다 — 여기서는 기록만 하고 답하지 않는다.
    #[test]
    fn mirror_parser_records_but_never_answers() {
        let (s, tx, written, _) = super::super::test_support::ext_session(40, 6);
        tx.send(super::super::ExtEvent::Bytes(b"\x1b]7501;?\x07\x1b[c\x1b]7501;state=working:app=claude-code\x07ok".to_vec())).unwrap();
        assert!(super::super::test_support::wait_text(&s, "ok"));
        assert_eq!(s.program_status().map(|r| r.state), Some(ProgramState::Working));
        assert!(written.try_recv().is_err(), "거울이 답하면 원본 프로그램이 답을 두 번 받는다");
    }

    #[test]
    fn oversized_or_cancelled_sequences_change_nothing() {
        let store = std::sync::Mutex::new(ProgramStatus::default());
        let mut scan = StatusScan::default();
        let huge = format!("\x1b]7501;state=working:pad={}", "a".repeat(MAX_SEQUENCE));
        feed_all(&store, &mut scan, &[huge.as_bytes(), b"aaaa", b"\x07\x1b]7501;state=idle\x07"]);
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Idle, "넘친 보고는 버리고 다음 보고는 받는다");
        // ESC·CAN 으로 끊긴 시퀀스는 버린다.
        feed_all(&store, &mut scan, &[b"\x1b]7501;state=working\x1b[0m\x1b]7501;state=done\x18"]);
        assert_eq!(store.lock().unwrap().summary().unwrap().state, ProgramState::Idle);
        // 질의 답에는 보고 내용이 실리지 않는다.
        let replies = feed_all(&store, &mut scan, &[b"\x1b]7501;state=done:msg=aGk\x07\x1b]7501;?\x07"]);
        assert_eq!(replies, vec![b"\x1b]7501;?\x07".to_vec()]);
    }
}
