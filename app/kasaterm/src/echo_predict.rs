//! 거울 칸 타자를 원본 메아리보다 먼저 보여 준다(mosh 의 예측 메아리).
//!
//! 거울 바이트는 로컬 칸과 같은 파서·그리기 길을 타고 원본 안 메아리도 1ms 아래인데, 친 글자는 길 왕복만큼
//! 늦게 뜬다. 와이파이 맥북에서 공유기 왕복만 최대 100ms 라 미니 거울의 메아리가 p50 14ms·p90 82ms 로
//! 튀었다(2026-12-21). 길은 못 줄이니 친 글자를 커서 자리에 조합 글자처럼 먼저 그리고, 원본 화면이 그
//! 칸에 같은 글자를 그리고 커서가 그만큼 나아가면 걷는다.
//!
//! 비밀번호처럼 메아리가 없는 입력을 화면에 내면 안 된다. 그래서 줄마다 메아리가 한 번 확인돼야(`proven`)
//! 보인다 — Enter·방향키 같은 다른 바이트가 나가면 다시 확인을 기다린다. IME 로 확정한 글자는 조합 중에
//! 이미 화면에 보였으니 바로 보인다(`trust`).

use std::sync::Mutex;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

/// 메아리가 이만큼 안 오면 예측을 버린다 — 원본이 멈췄거나 입력을 삼키는 화면이다.
const GIVE_UP: Duration = Duration::from_secs(2);
/// 한 번에 보낸 글이 이보다 길면 붙여넣기로 보고 예측하지 않는다.
const MAX_RUN: usize = 64;

struct Pending {
    surface: String,
    /// 아직 메아리가 안 온 첫 글자의 자리(행, 열).
    at: (u16, u16),
    text: String,
    since: Instant,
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
    Other,
}

fn classify(bytes: &[u8]) -> Input<'_> {
    if bytes == [0x7f] || bytes == [0x08] {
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

fn width(text: &str) -> u16 {
    text.chars().map(|c| c.width().unwrap_or(1) as u16).sum()
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 거울 칸으로 바이트가 나갔다. `cursor` 는 보낸 순간 그 칸의 커서와 열 수 — 커서가 안 보이거나 지난 줄을 보고
/// 있으면 None 이라 새 예측을 시작하지 않는다.
pub(crate) fn sent(surface: &str, bytes: &[u8], cursor: Option<((u16, u16), u16)>) {
    let mut s = state();
    if s.pending.as_ref().is_some_and(|p| p.surface != surface) {
        s.pending = None;
    }
    if s.proven.as_deref().is_some_and(|p| p != surface) {
        s.proven = None;
    }
    match classify(bytes) {
        Input::Text(text) => {
            let cols = cursor.map_or(0, |(_, cols)| cols);
            let next = match s.pending.take() {
                Some(mut p) => {
                    p.text.push_str(text);
                    Some(p)
                }
                None => cursor.map(|(at, _)| Pending { surface: surface.to_owned(), at, text: text.to_owned(), since: Instant::now() }),
            };
            // 줄을 넘기면 원본이 어디서 접을지 모른다 — 이 줄의 확인도 거둬, 밀린 커서 자리에 다음 예측이 서지 않게 한다.
            match next {
                Some(p) if p.at.1 + width(&p.text) < cols.max(1) => s.pending = Some(p),
                Some(_) => s.proven = None,
                None => {}
            }
        }
        Input::Erase => {
            if let Some(p) = s.pending.as_mut() {
                p.text.pop();
                if p.text.is_empty() {
                    s.pending = None;
                }
            }
        }
        Input::Other => {
            s.pending = None;
            s.proven = None;
        }
    }
}

/// 조합 중에 이미 보인 IME 확정 글자 — 확인을 기다리지 않고 보인다. 그 칸에 예측이 있으면 true 라,
/// 부른 쪽이 같은 글을 그리던 확정 덮개(`commit_overlay`)를 거둔다.
pub(crate) fn trust(surface: &str) -> bool {
    let mut s = state();
    let held = s.pending.as_ref().is_some_and(|p| p.surface == surface);
    if held {
        s.proven = Some(surface.to_owned());
    }
    held
}

/// 그 칸의 화면이 바뀌었을 수 있을 때 부른다. 메아리가 그린 만큼 앞에서 걷고, 다른 글자가 서면 버린다.
pub(crate) fn reconcile(surface: &str, cursor: (u16, u16), cell: impl Fn(u16, u16) -> Option<char>) {
    let mut s = state();
    let Some(p) = s.pending.as_mut().filter(|p| p.surface == surface) else { return };
    if cursor == p.at {
        if p.since.elapsed() > GIVE_UP {
            s.pending = None;
            s.proven = None;
        }
        return;
    }
    let mut col = p.at.1;
    let mut echoed = None;
    if cursor.0 == p.at.0 {
        for (i, ch) in p.text.char_indices() {
            if cell(p.at.0, col) != Some(ch) {
                break;
            }
            col += ch.width().unwrap_or(1) as u16;
            if col == cursor.1 {
                echoed = Some(i + ch.len_utf8());
                break;
            }
        }
    }
    match echoed {
        Some(n) => {
            p.text.drain(..n);
            p.at = cursor;
            p.since = Instant::now();
            if p.text.is_empty() {
                s.pending = None;
            }
            s.proven = Some(surface.to_owned());
        }
        None => {
            s.pending = None;
            s.proven = None;
        }
    }
}

/// 커서 자리에 먼저 그릴 글. 그 칸의 커서가 예측을 시작한 자리 그대로일 때만.
pub(crate) fn shown(surface: &str, cursor: (u16, u16)) -> Option<String> {
    let s = state();
    let p = s.pending.as_ref()?;
    (p.surface == surface && p.at == cursor && s.proven.as_deref() == Some(surface)).then(|| p.text.clone())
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

    #[test]
    fn first_key_of_a_line_waits_for_a_real_echo_then_the_rest_shows_at_once() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", b"a", Some(((0, 2), 80)));
        assert_eq!(shown("%m", (0, 2)), None, "메아리 확인 전에는 안 보인다 — 비밀번호 입력일 수 있다");
        sent("%m", b"b", Some(((0, 2), 80)));
        reconcile("%m", (0, 3), grid("$ a"));
        assert_eq!(shown("%m", (0, 3)).as_deref(), Some("b"), "첫 메아리 뒤로는 밀린 글자가 바로 보인다");
        sent("%m", b"c", Some(((0, 3), 80)));
        assert_eq!(shown("%m", (0, 3)).as_deref(), Some("bc"));
        reconcile("%m", (0, 5), grid("$ abc"));
        assert_eq!(shown("%m", (0, 5)), None, "다 메아리가 오면 걷는다");
        sent("%m", b"d", Some(((0, 5), 80)));
        assert_eq!(shown("%m", (0, 5)).as_deref(), Some("d"), "같은 줄의 다음 글자는 바로 보인다");
    }

    #[test]
    fn no_echo_never_shows_and_a_control_key_takes_the_proof_back() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", b"x", Some(((0, 2), 80)));
        reconcile("%m", (0, 3), grid("$ x"));
        sent("%m", b"\r", Some(((0, 3), 80)));
        sent("%m", b"s", Some(((1, 10), 80)));
        reconcile("%m", (1, 10), grid(""));
        assert_eq!(shown("%m", (1, 10)), None, "Enter 뒤 메아리 없는 칸(비밀번호)은 끝까지 안 보인다");
    }

    #[test]
    fn a_different_glyph_or_a_jump_drops_the_prediction() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%v", b"a", Some(((0, 0), 80)));
        reconcile("%v", (0, 1), grid("a"));
        sent("%v", b"j", Some(((0, 1), 80)));
        assert_eq!(shown("%v", (0, 1)).as_deref(), Some("j"));
        reconcile("%v", (1, 1), grid("a"));
        assert_eq!(shown("%v", (1, 1)), None, "vim 의 j 처럼 커서가 다른 데로 가면 버린다");
        sent("%v", b"l", Some(((1, 1), 80)));
        reconcile("%v", (1, 2), |_, _| Some('?'));
        assert_eq!(shown("%v", (1, 2)), None, "확인 안 된 줄이라 안 보이고, 다른 글자가 서서 버린다");
    }

    #[test]
    fn erase_pops_an_unechoed_glyph_and_paste_or_wrap_is_not_predicted() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", b"a", Some(((0, 0), 80)));
        reconcile("%m", (0, 1), grid("a"));
        sent("%m", b"bc", Some(((0, 1), 80)));
        sent("%m", b"\x7f", Some(((0, 1), 80)));
        assert_eq!(shown("%m", (0, 1)).as_deref(), Some("b"));
        sent("%m", "줄\n바꿈".as_bytes(), Some(((0, 1), 80)));
        assert_eq!(shown("%m", (0, 1)), None, "줄바꿈이 든 붙여넣기는 예측하지 않는다");
        reset();
        sent("%m", b"a", Some(((0, 0), 4)));
        reconcile("%m", (0, 1), grid("a"));
        sent("%m", b"bcd", Some(((0, 1), 4)));
        assert_eq!(shown("%m", (0, 1)), None, "줄 끝을 넘기면 접을 자리를 몰라 예측하지 않는다");
    }

    #[test]
    fn wide_glyphs_advance_two_columns_and_ime_commits_show_at_once() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        sent("%m", "안".as_bytes(), Some(((0, 2), 80)));
        trust("%m");
        assert_eq!(shown("%m", (0, 2)).as_deref(), Some("안"), "조합 중 이미 보인 글자는 바로 보인다");
        sent("%m", "녕".as_bytes(), Some(((0, 2), 80)));
        reconcile("%m", (0, 4), grid("$ 안\0"));
        assert_eq!(shown("%m", (0, 4)).as_deref(), Some("녕"));
    }
}
