//! 보낸 글자를 칸의 메아리보다 먼저 보여 준다(mosh 의 예측 메아리).
//!
//! 거울 칸은 친 글자 모두, 이 기기 칸은 조합이 끝난 한글부터 맡는다. 조합하던 글자는 이미 화면에 보였는데 보내는 순간
//! 걷으면 claude 가 다시 그릴 때까지 빈다 — 띄어쓰기마다 마지막 글자가 깜빡였다.
//!
//! 거울 바이트는 로컬 칸과 같은 파서·그리기 길을 타고 원본 안 메아리도 1ms 아래인데, 친 글자는 길 왕복만큼
//! 늦게 뜬다. 와이파이 맥북에서 공유기 왕복만 최대 100ms 라 미니 거울의 메아리가 p50 14ms·p90 82ms 로
//! 튀었다(2026-12-21). 길은 못 줄이니 친 글자를 커서 자리에 조합 글자처럼 먼저 그리고, 원본 화면이
//! 따라오면 걷는다.
//!
//! 보낸 것은 친 글자와 지우기를 **나간 차례대로** 쥔다. 화면의 커서 앞 글이 그 차례 어디까지 왔는지 보고, 남은 것을
//! 다 한 모양을 그린다. 글자만 한 줄로 쥐던 때는 지우고 바로 다시 치면 자리가 어긋나 통째로 버려, 지운 글자가 되살아나고
//! 새로 친 글자가 메아리가 올 때까지 사라졌다(2027-01-02).
//!
//! 비밀번호처럼 메아리가 없는 입력을 화면에 내면 안 된다. 그래서 줄마다 메아리가 한 번 확인돼야(`proven`)
//! 보인다 — Enter·방향키 같은 다른 바이트가 나가면 다시 확인을 기다린다. IME 로 확정한 글자는 조합 중에
//! 이미 화면에 보였으니 바로 보인다(`trust`).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

/// 마지막으로 보낸 뒤 메아리가 이만큼 안 오면 예측을 버린다 — 원본이 멈췄거나 입력을 삼키는 화면이다.
const GIVE_UP: Duration = Duration::from_secs(2);
/// 글자 뒤에 Enter·방향키가 나갔으면 이만큼만 더 보인다. 커서가 제자리로 돌아오는 키는 메아리와 구별되지 않는다.
const CLOSING: Duration = Duration::from_millis(150);
/// 화면이 보낸 것과 안 맞아도 이만큼은 쥐고 있는다. 다시 그리는 도중의 한 장이면 다음 장에 맞는다.
const ASTRAY: Duration = Duration::from_millis(120);
/// 한 번에 보낸 글이 이보다 길면 붙여넣기로 보고 예측하지 않는다.
const MAX_RUN: usize = 64;
/// 이보다 많이 밀리면 예측을 그만둔다.
const MAX_WAITING: usize = 256;

/// 보낸 순간의 줄 — 커서 자리, 칸의 열 수, 커서 앞 글.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub(crate) at: (u16, u16),
    pub(crate) cols: u16,
    pub(crate) left: String,
}

impl Line {
    pub(crate) fn read(at: (u16, u16), cols: u16, cell: impl Fn(u16, u16) -> Option<char>) -> Self {
        Self { at, cols, left: left_of(at, cell) }
    }
}

/// 먼저 그릴 것 — 커서 앞에서 `back` 열을 걷고 `text` 를 넣는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ahead {
    pub(crate) back: u16,
    pub(crate) text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Put(char),
    Erase,
}

#[derive(Clone)]
struct Pending {
    surface: String,
    /// 마지막으로 맞춰 본 화면. 여기까지는 메아리가 왔다.
    line: Line,
    /// 그 뒤로 보냈지만 아직 화면에 안 온 것.
    ops: VecDeque<Op>,
    since: Instant,
    /// 화면이 보낸 것과 안 맞기 시작한 때. 그동안은 그리지 않는다.
    astray: Option<Instant>,
    /// 뒤따라 나간 조작 키의 때.
    closing: Option<Instant>,
}

struct State {
    pending: Option<Pending>,
    /// 지금 줄에서 메아리가 확인된 칸.
    proven: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State { pending: None, proven: None });

#[derive(Debug, PartialEq)]
enum Input<'a> {
    Text(&'a str),
    Erase,
    /// 마우스·초점 보고처럼 글을 안 바꾸는 것.
    Report,
    Other,
}

fn classify(bytes: &[u8]) -> Input<'_> {
    if [b"\x1b[<".as_slice(), b"\x1b[M", b"\x1b[I", b"\x1b[O"].iter().any(|head| bytes.starts_with(head)) {
        return Input::Report;
    }
    if is_erase(bytes) {
        return Input::Erase;
    }
    match std::str::from_utf8(bytes) {
        Ok(text)
            if !text.is_empty()
                && text.chars().count() <= MAX_RUN
                && text.chars().all(|c| !c.is_control() && c.width().is_some_and(|w| w > 0)) =>
        {
            Input::Text(text)
        }
        _ => Input::Other,
    }
}

pub(crate) fn is_erase(bytes: &[u8]) -> bool {
    bytes == [0x7f] || bytes == [0x08]
}

fn width(text: &str) -> u16 {
    text.chars().map(|c| c.width().unwrap_or(1) as u16).sum()
}

/// 그 줄의 커서 앞 글. 넓은 글자의 뒤 칸은 건너뛰고 빈칸은 한 가지로 읽는다.
fn left_of((row, col): (u16, u16), cell: impl Fn(u16, u16) -> Option<char>) -> String {
    let (mut out, mut c) = (String::new(), 0);
    while c < col {
        let ch = match cell(row, c) {
            None | Some('\0' | '\u{a0}') => ' ',
            Some(ch) => ch,
        };
        out.push(ch);
        c += ch.width().unwrap_or(1).max(1) as u16;
    }
    out
}

/// claude·codex 입력칸의 첫 줄이면 지울 수 없는 머리(`❯ `)의 글자 수.
fn prompt(left: &str) -> Option<usize> {
    let at = left.chars().position(|c| c != ' ')?;
    matches!(left.chars().nth(at), Some('❯' | '›')).then_some(at + 2).filter(|n| left.chars().count() >= *n)
}

/// 보낸 것 하나를 커서 앞 글에 한다. 결과를 모르면 false.
fn apply(left: &mut String, op: Op) -> bool {
    match op {
        Op::Put(ch) => left.push(ch),
        Op::Erase => match prompt(left) {
            Some(head) if left.chars().count() <= head => {}
            // `[Image #1]` 같은 묶음은 한 번에 지워지고, 이어진 줄의 맨 앞에서는 윗줄과 붙는다.
            _ if left.ends_with(']') || left.trim().is_empty() => return false,
            _ => {
                left.pop();
            }
        },
    }
    true
}

impl Pending {
    fn new(surface: &str, line: Line) -> Self {
        Self { surface: surface.to_owned(), line, ops: VecDeque::new(), since: Instant::now(), astray: None, closing: None }
    }

    /// 보낸 것을 다 한 커서 앞 글.
    fn finished(&self) -> Option<String> {
        let mut left = self.line.left.clone();
        self.ops.iter().all(|op| apply(&mut left, *op)).then_some(left)
    }

    /// 커서 앞 글이 `left` 인 화면에서 더 그릴 것.
    fn ahead(&self, left: &str) -> Option<Ahead> {
        let done = self.finished()?;
        let same = left.char_indices().zip(done.chars()).find(|((_, a), b)| a != b).map_or(left.len().min(done.len()), |((i, _), _)| i);
        Some(Ahead { back: width(&left[same..]), text: done[same..].to_owned() }).filter(|a| *a != Ahead::default())
    }

    /// 화면 `now` 까지 온 것을 걷는다. 걷은 수를 돌려주고, 안 맞으면 None.
    fn settle(&mut self, now: Line) -> Option<usize> {
        let came = self.reached(&now)?;
        self.ops.drain(..came);
        self.line = now;
        Some(came)
    }

    /// 조작 키 뒤에 커서가 제자리로 돌아왔는데 그 자리에 이미 글이 섰다.
    fn landed(&self, ahead: Option<&Ahead>, under: Option<char>) -> bool {
        self.closing.is_some() && under.is_some() && ahead.is_some_and(|a| a.text.chars().next() == under)
    }

    /// 화면이 보낸 것 가운데 몇 개까지 왔나. 같은 모양이 여럿이면 가장 앞 — 아직 올 것이 남았다고 보아야 뒤늦은 메아리에
    /// 안 흔들린다.
    fn reached(&self, now: &Line) -> Option<usize> {
        let boxed = prompt(&self.line.left).is_some() && prompt(&now.left).is_some();
        let same_row = now.at.0 == self.line.at.0 || boxed;
        let folded = now.left.trim_start();
        let can_fold = now.at.0 != self.line.at.0 && prompt(&now.left).is_none() && now.left.starts_with("  ") && !folded.is_empty();
        let mut left = self.line.left.clone();
        if same_row && left == now.left {
            return Some(0);
        }
        for (i, op) in self.ops.iter().enumerate() {
            if !apply(&mut left, *op) {
                return None;
            }
            let wrapped = can_fold && width(&left) + 4 >= now.cols && left.ends_with(folded);
            if same_row && left == now.left || wrapped {
                return Some(i + 1);
            }
        }
        None
    }
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 칸으로 바이트가 나갔다. `line` 은 보낸 순간 그 칸의 줄 — 커서가 안 보이거나 지난 줄을 보고 있으면 None 이라 새 예측을
/// 시작하지 않는다. `composed` 면 조합 중에 이미 보인 글자라 메아리 확인을 기다리지 않는다.
pub(crate) fn sent(surface: &str, bytes: &[u8], line: Option<Line>, composed: bool) {
    let input = classify(bytes);
    if input == Input::Report { return; }
    let mut s = state();
    if s.pending.as_ref().is_some_and(|p| p.surface != surface) {
        s.pending = None;
    }
    if s.proven.as_deref().is_some_and(|p| p != surface) {
        s.proven = None;
    }
    if matches!(input, Input::Text(_) | Input::Erase) {
        if s.pending.as_ref().is_some_and(|p| p.closing.is_some()) {
            s.pending = None;
            s.proven = None;
        }
        // 어긋난 채면 지금 화면부터 다시 센다.
        if s.pending.as_ref().is_some_and(|p| p.astray.is_some()) {
            s.pending = None;
        }
    }
    match input {
        Input::Text(_) | Input::Erase => {
            let Some(mut p) = s.pending.take().or_else(|| line.map(|line| Pending::new(surface, line))) else { return };
            match input {
                Input::Text(text) => p.ops.extend(text.chars().map(Op::Put)),
                _ => p.ops.push_back(Op::Erase),
            }
            p.since = Instant::now();
            let done = p.finished().filter(|_| p.ops.len() <= MAX_WAITING);
            let head = prompt(&p.line.left);
            // 줄을 넘기면 원본이 어디서 접을지 모르고, 입력칸 맨 앞의 `!` 는 글이 아니라 모드를 바꾼다.
            let known = done.as_ref().is_some_and(|done| (composed || width(done) < p.line.cols.max(1))
                && !head.is_some_and(|n| done.chars().nth(n) == Some('!')));
            if !known {
                s.proven = None;
                return;
            }
            if composed || head.is_some() {
                s.proven = Some(surface.to_owned());
            }
            if p.ahead(&p.line.left).is_some() || p.ops.iter().any(|op| matches!(op, Op::Put(_))) {
                s.pending = Some(p);
            }
        }
        Input::Other => {
            // 조작 키 하나면 이미 보이던 글자는 원본이 받아들일 때까지 둔다. 붙여넣기처럼 글이 섞였으면 자리를 모른다.
            let key = bytes.first().is_some_and(u8::is_ascii_control) && !bytes.starts_with(b"\x1b[200~");
            if s.proven.is_some() && key {
                if let Some(p) = s.pending.as_mut() {
                    p.closing.get_or_insert_with(Instant::now);
                    return;
                }
            }
            s.pending = None;
            s.proven = None;
        }
        Input::Report => {}
    }
}

/// 그 칸에 아직 메아리를 기다리는 것이 있나. 이 기기 칸은 이때만 이어 친 글자도 뒤에 붙인다.
pub(crate) fn waiting(surface: &str) -> bool {
    state().pending.as_ref().is_some_and(|p| p.surface == surface)
}

/// 그 칸의 화면이 바뀌었을 수 있을 때 부른다. 메아리가 온 만큼 앞에서 걷고, 딴 화면이 되면 버린다.
pub(crate) fn reconcile(surface: &str, cursor: (u16, u16), cell: impl Fn(u16, u16) -> Option<char>) {
    let mut s = state();
    let Some(p) = s.pending.as_mut().filter(|p| p.surface == surface) else { return };
    let Some(came) = p.settle(Line::read(cursor, p.line.cols, &cell)) else {
        if p.closing.is_some() || p.astray.get_or_insert_with(Instant::now).elapsed() > ASTRAY {
            s.pending = None;
            s.proven = None;
        }
        return;
    };
    p.astray = None;
    if came > 0 {
        p.since = Instant::now();
        if p.ops.is_empty() {
            s.pending = None;
        }
        s.proven = Some(surface.to_owned());
        return;
    }
    let ahead = p.ahead(&p.line.left);
    let landed = p.landed(ahead.as_ref(), cell(cursor.0, cursor.1));
    if landed || p.since.elapsed() > GIVE_UP {
        s.pending = None;
        // 남은 것이 화면과 같은 모양이면 원본이 몰아서 처리한 것이지 입력을 삼킨 것이 아니다.
        if landed || ahead.is_some() {
            s.proven = None;
        }
    }
}

/// 조작 키 뒤에 남긴 글자를 걷을 때 — 화면이 안 바뀌어도 깨어나 걷는다.
pub(crate) fn closing_deadline() -> Option<Instant> {
    state().pending.as_ref()?.closing.map(|at| at + CLOSING)
}

/// 걷을 때가 지났으면 걷는다. 걷었으면 true.
pub(crate) fn close_due(now: Instant) -> bool {
    let mut s = state();
    let due = s.pending.as_ref().and_then(|p| p.closing).is_some_and(|at| now >= at + CLOSING);
    if due {
        s.pending = None;
        s.proven = None;
    }
    due
}

/// 커서 자리에 먼저 그릴 것. 그리는 그 화면으로 다시 맞춰 본다 — `reconcile` 뒤에 메아리가 도착한 장도 안 빈다.
pub(crate) fn shown(surface: &str, cursor: (u16, u16), cell: impl Fn(u16, u16) -> Option<char>) -> Option<Ahead> {
    let mut p = {
        let s = state();
        s.pending.clone().filter(|p| p.surface == surface && s.proven.as_deref() == Some(surface))?
    };
    p.settle(Line::read(cursor, p.line.cols, &cell))?;
    let ahead = p.ahead(&p.line.left);
    if p.landed(ahead.as_ref(), cell(cursor.0, cursor.1)) { None } else { ahead }
}

#[cfg(test)]
pub(crate) fn reset() {
    let mut s = state();
    s.pending = None;
    s.proven = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 상태가 전역이라 시험끼리 섞이지 않게 한 줄로 돌린다.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn grid(row: &str) -> impl Fn(u16, u16) -> Option<char> + '_ {
        move |r, c| (r == 0).then(|| row.chars().nth(c as usize)).flatten()
    }

    fn line(row: &str, col: u16, cols: u16) -> Option<Line> {
        Some(Line::read((0, col), cols, grid(row)))
    }

    /// 넓은 글자 뒤 칸까지 든 줄과 그 끝의 커서.
    fn cells(text: &str) -> (String, u16) {
        let row: String = text.chars().flat_map(|c| std::iter::once(c).chain((c.width() == Some(2)).then_some('\0'))).collect();
        let col = row.chars().count() as u16;
        (row, col)
    }

    /// 화면이 `text` 로 바뀐 장 하나. 먼저 그린 것까지 합쳐 사람이 본 글을 돌려준다.
    fn frame(text: &str) -> String {
        let (row, col) = cells(text);
        reconcile("%m", (0, col), grid(&row));
        let mut seen = text.to_owned();
        if let Some(ahead) = shown("%m", (0, col), grid(&row)) {
            let mut back = ahead.back;
            while back > 0 {
                back -= seen.pop().and_then(|c| c.width()).unwrap_or(1) as u16;
            }
            seen.push_str(&ahead.text);
        }
        seen
    }

    fn typed(screen: &str, bytes: &[u8]) {
        let (row, col) = cells(screen);
        sent("%m", bytes, line(&row, col, 80), !is_erase(bytes));
    }

    fn text(surface: &str, cursor: (u16, u16), cell: impl Fn(u16, u16) -> Option<char>) -> Option<String> {
        shown(surface, cursor, cell).map(|a| { assert_eq!(a.back, 0); a.text })
    }

    #[test]
    fn first_key_of_a_line_waits_for_a_real_echo_then_the_rest_shows_at_once() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", b"a", line("$ ", 2, 80), false);
        assert_eq!(shown("%m", (0, 2), grid("$ ")), None, "메아리 확인 전에는 안 보인다 — 비밀번호 입력일 수 있다");
        sent("%m", b"b", line("$ ", 2, 80), false);
        reconcile("%m", (0, 3), grid("$ a"));
        assert_eq!(text("%m", (0, 3), grid("$ a")).as_deref(), Some("b"), "첫 메아리 뒤로는 밀린 글자가 바로 보인다");
        sent("%m", b"c", line("$ a", 3, 80), false);
        assert_eq!(text("%m", (0, 3), grid("$ a")).as_deref(), Some("bc"));
        reconcile("%m", (0, 5), grid("$ abc"));
        assert_eq!(shown("%m", (0, 5), grid("$ abc")), None, "다 메아리가 오면 걷는다");
        sent("%m", b"d", line("$ abc", 5, 80), false);
        assert_eq!(text("%m", (0, 5), grid("$ abc")).as_deref(), Some("d"), "같은 줄의 다음 글자는 바로 보인다");
    }

    #[test]
    fn no_echo_never_shows_and_a_control_key_takes_the_proof_back() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", b"x", line("$ ", 2, 80), false);
        reconcile("%m", (0, 3), grid("$ x"));
        sent("%m", b"\r", line("$ x", 3, 80), false);
        let password = Line { at: (1, 10), cols: 80, left: "Password: ".into() };
        sent("%m", b"s", Some(password), false);
        let password_row = |r: u16, c: u16| (r == 1).then(|| "Password: ".chars().nth(c as usize)).flatten();
        reconcile("%m", (1, 10), password_row);
        assert!(waiting("%m"));
        assert_eq!(shown("%m", (1, 10), password_row), None, "Enter 뒤 메아리 없는 칸(비밀번호)은 끝까지 안 보인다");
    }

    #[test]
    fn a_different_glyph_or_a_jump_hides_the_prediction() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%v", b"a", line("", 0, 80), false);
        reconcile("%v", (0, 1), grid("a"));
        sent("%v", b"j", line("a", 1, 80), false);
        assert_eq!(text("%v", (0, 1), grid("a")).as_deref(), Some("j"));
        reconcile("%v", (1, 1), |_, _| Some('a'));
        assert_eq!(shown("%v", (1, 1), |_, _| Some('a')), None, "vim 의 j 처럼 커서가 다른 줄로 가면 앞 글이 같아도 안 보인다");
        std::thread::sleep(ASTRAY + Duration::from_millis(20));
        reconcile("%v", (1, 1), |_, _| Some('a'));
        assert!(!waiting("%v"), "딴 화면이 이어지면 버린다");
        sent("%v", b"l", Some(Line { at: (1, 1), cols: 80, left: "a".into() }), false);
        reconcile("%v", (1, 2), |_, _| Some('?'));
        assert_eq!(shown("%v", (1, 2), |_, _| Some('?')), None, "확인 안 된 줄이라 안 보이고, 다른 글자가 서서 버린다");
    }

    #[test]
    fn erase_pops_an_unechoed_glyph_and_paste_or_wrap_is_not_predicted() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", b"a", line("", 0, 80), false);
        reconcile("%m", (0, 1), grid("a"));
        sent("%m", b"bc", line("a", 1, 80), false);
        sent("%m", b"\x7f", line("a", 1, 80), false);
        assert_eq!(text("%m", (0, 1), grid("a")).as_deref(), Some("b"));
        sent("%m", "줄\n바꿈".as_bytes(), line("a", 1, 80), false);
        assert_eq!(shown("%m", (0, 1), grid("a")), None, "줄바꿈이 든 붙여넣기는 예측하지 않는다");
        reset();
        sent("%m", b"a", line("", 0, 4), false);
        reconcile("%m", (0, 1), grid("a"));
        sent("%m", b"bcd", line("a", 1, 4), false);
        assert_eq!(shown("%m", (0, 1), grid("a")), None, "줄 끝을 넘기면 접을 자리를 몰라 예측하지 않는다");
    }

    #[test]
    fn wide_glyphs_advance_two_columns_and_ime_commits_show_at_once() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", "안".as_bytes(), line("$ ", 2, 80), true);
        assert_eq!(text("%m", (0, 2), grid("$ ")).as_deref(), Some("안"), "조합 중 이미 보인 글자는 바로 보인다");
        sent("%m", "녕".as_bytes(), line("$ ", 2, 80), false);
        reconcile("%m", (0, 4), grid("$ 안\0"));
        assert_eq!(text("%m", (0, 4), grid("$ 안\0")).as_deref(), Some("녕"));
    }

    #[test]
    fn a_composed_syllable_stays_until_its_echo_even_when_a_space_or_the_line_end_follows() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", "그".as_bytes(), line("$ ", 2, 80), true);
        sent("%m", "래".as_bytes(), line("$ ", 2, 80), true);
        assert_eq!(text("%m", (0, 2), grid("$ ")).as_deref(), Some("그래"), "메아리보다 빨리 친 앞 글자가 안 사라진다");
        reconcile("%m", (0, 4), grid("$ 그\0"));
        assert_eq!(text("%m", (0, 4), grid("$ 그\0")).as_deref(), Some("래"), "앞 글자만 메아리가 와도 뒤 글자는 남는다");
        sent("%m", "서 ".as_bytes(), line("$ 그\0", 4, 80), true);
        assert_eq!(text("%m", (0, 4), grid("$ 그\0")).as_deref(), Some("래서 "));
        reconcile("%m", (0, 9), grid("$ 그\0래\0서\0 "));
        assert_eq!(shown("%m", (0, 9), grid("$ 그\0래\0서\0 ")), None);
        sent("%m", "끝".as_bytes(), line("", 79, 80), true);
        assert_eq!(text("%m", (0, 79), grid("")).as_deref(), Some("끝"), "줄 끝의 글자도 조합 중에 이미 보였다");
    }

    #[test]
    fn a_control_key_keeps_the_syllable_only_until_the_screen_answers() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", "서".as_bytes(), line("$ ", 2, 80), true);
        sent("%m", b"\x1b[<35;3;4M", line("$ ", 2, 80), false);
        sent("%m", b"\r", line("$ ", 2, 80), false);
        reconcile("%m", (0, 2), grid("$ "));
        assert_eq!(text("%m", (0, 2), grid("$ ")).as_deref(), Some("서"), "보내기를 눌러도 원본이 받기 전에는 안 사라진다");
        assert!(!close_due(Instant::now()));
        assert!(closing_deadline().is_some());
        reconcile("%m", (0, 2), grid("$ 서\0"));
        assert_eq!(shown("%m", (0, 2), grid("$ 서\0")), None, "왼쪽 키로 커서가 되돌아온 자리에 두 번 안 선다");
        sent("%m", "응".as_bytes(), line("$ ", 2, 80), true);
        sent("%m", b"\r", line("$ ", 2, 80), false);
        sent("%m", b"s", line("$ ", 2, 80), false);
        assert_eq!(shown("%m", (0, 2), grid("$ ")), None, "Enter 뒤에 친 글자는 비밀번호일 수 있다");
        sent("%m", "응".as_bytes(), line("$ ", 2, 80), true);
        sent("%m", b"\r", line("$ ", 2, 80), false);
        assert!(close_due(Instant::now() + CLOSING));
        assert!(!waiting("%m") && closing_deadline().is_none());
    }

    #[test]
    fn erasing_and_retyping_over_a_slow_echo_never_flashes_old_or_missing_letters() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        typed("❯ 디자", "인".as_bytes());
        typed("❯ 디자", "으 ".as_bytes());
        assert_eq!(frame("❯ 디자"), "❯ 디자인으 ");
        for _ in 0..3 { typed("❯ 디자", b"\x7f"); }
        assert_eq!(frame("❯ 디자"), "❯ 디자", "지우기도 메아리를 기다리지 않고 보인다");
        typed("❯ 디자", "이 ".as_bytes());
        // 맞추기 뒤에 메아리가 도착해도 그리는 장은 안 빈다.
        let (row, col) = cells("❯ 디자인으 ");
        assert_eq!(shown("%m", (0, col), grid(&row)), Some(Ahead { back: 5, text: "이 ".into() }));
        // 메아리는 지우기 전 모양부터 차례로 온다.
        for late in ["❯ 디자", "❯ 디자인", "❯ 디자인으 ", "❯ 디자인으", "❯ 디자인", "❯ 디자", "❯ 디자이 "] {
            assert_eq!(frame(late), "❯ 디자이 ", "늦은 메아리 {late:?}");
        }
        assert!(!waiting("%m"));
    }

    #[test]
    fn a_box_that_moves_or_wraps_keeps_the_letters_and_one_stray_frame_is_forgiven() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        typed("❯ 그", "래서".as_bytes());
        let (row, col) = cells("❯ 그");
        let moved = |r: u16, c: u16| (r == 3).then(|| row.chars().nth(c as usize)).flatten();
        reconcile("%m", (3, col), moved);
        assert_eq!(text("%m", (3, col), moved).as_deref(), Some("래서"), "입력칸이 위아래로 밀려도 글자는 따라간다");
        reconcile("%m", (1, 7), |_, _| Some('*'));
        assert_eq!(shown("%m", (1, 7), |_, _| Some('*')), None, "다시 그리는 도중의 커서에는 안 그린다");
        reconcile("%m", (3, col), moved);
        assert_eq!(text("%m", (3, col), moved).as_deref(), Some("래서"), "다음 장에 맞으면 이어 보인다");
        reset();
        let (row, col) = cells("❯ 가나다라마바 사");
        sent("%m", "아자".as_bytes(), line(&row, col, 20), true);
        let (next, at) = cells("  사아");
        let folded = |r: u16, c: u16| (r == 1).then(|| next.chars().nth(c as usize)).flatten();
        reconcile("%m", (1, at), folded);
        assert_eq!(text("%m", (1, at), folded).as_deref(), Some("자"), "줄이 접혀도 남은 글자가 이어진다");
    }

    #[test]
    fn erase_stops_at_the_prompt_and_does_not_guess_grouped_or_joined_text() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        typed("❯ ", b"\x7f");
        assert!(!waiting("%m"), "빈 입력칸에서 지울 것은 없다");
        typed("❯ [Image #1]", b"\x7f");
        assert!(!waiting("%m"), "사진 묶음은 한 번에 지워진다");
        typed("  ", b"\x7f");
        assert!(!waiting("%m"), "이어진 줄의 맨 앞에서는 윗줄과 붙는다");
        sent("%m", b"!", line("❯ ", 2, 80), false);
        assert_eq!(shown("%m", (0, 2), grid("❯ ")), None, "맨 앞의 ! 는 모드를 바꾼다");
    }
}
