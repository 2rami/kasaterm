//! 스크롤백에서 글 찾기. 감겨서 이어진 줄은 한 줄로 보고, 두 칸 글자는 앞칸의 글자 하나로 본다.

use super::*;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use unicode_normalization::UnicodeNormalization;

/// 찾은 자리 하나 — 감긴 줄에 걸치면 조각이 여럿이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindHit {
    /// (절대 줄, 첫 칸, 칸 수). 절대 줄은 `scroll_to_abs` 와 같은 번호다.
    pub spans: Vec<(i64, u16, u16)>,
}

impl FindHit {
    pub fn line(&self) -> i64 {
        self.spans.first().map_or(0, |span| span.0)
    }
}

/// 이만큼 찾으면 그만둔다 — 한 글자를 찾으면 십만 줄 어디에나 있다.
pub const FIND_MAX: usize = 9_999;
/// 격자를 한 번에 쥐는 줄 수. 다 쥐고 훑으면 그동안 출력도 그리기도 선다.
const STRIDE: usize = 2_000;
/// 덩이 사이에 쉬는 시간. 놓자마자 다시 잡으면 기다리던 쪽이 끼어들 틈이 없다 — 6만 줄에서 최악 대기가 19~31ms 였고,
/// 쉬면 1~2ms 다.
const BREATH: std::time::Duration = std::time::Duration::from_micros(200);
/// 이보다 길게 이어진 줄은 여기서 끊는다(줄바꿈 없는 거대한 출력).
const JOIN_MAX: usize = 20_000;

fn fold(c: char, exact: bool) -> char {
    if exact { c } else if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) }
}

/// 이어진 줄 하나를 모으는 통. `at` 은 글자마다의 (절대 줄, 칸, 칸 수)다.
#[derive(Default)]
struct Joined {
    text: Vec<char>,
    at: Vec<(i64, u16, u16)>,
}

impl Joined {
    fn search(&mut self, needle: &[char], hits: &mut Vec<FindHit>) {
        let n = needle.len();
        let mut i = 0;
        while i + n <= self.text.len() && hits.len() < FIND_MAX {
            if self.text[i] != needle[0] || self.text[i..i + n] != *needle {
                i += 1;
                continue;
            }
            let mut spans: Vec<(i64, u16, u16)> = Vec::new();
            for &(line, col, cells) in &self.at[i..i + n] {
                match spans.last_mut() {
                    Some(last) if last.0 == line => last.2 = col + cells - last.1,
                    _ => spans.push((line, col, cells)),
                }
            }
            hits.push(FindHit { spans });
            i += n;
        }
        self.text.clear();
        self.at.clear();
    }
}

/// `from..to`(절대 줄)를 훑어 `joined` 에 잇고, 줄이 끝나는 곳마다 찾는다.
fn scan(term: &Term<PtyEventForwarder>, from: usize, to: usize, needle: &[char], exact: bool, joined: &mut Joined, hits: &mut Vec<FindHit>) {
    let grid = term.grid();
    let (cols, hist) = (grid.columns(), grid.history_size());
    for abs in from..to.min(hist + grid.screen_lines()) {
        let row = &grid[Line(abs as i32 - hist as i32)];
        for c in 0..cols {
            let cell = &row[Column(c)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let cells = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            joined.text.push(if cell.c == '\0' { ' ' } else { fold(cell.c, exact) });
            joined.at.push((abs as i64, c as u16, cells));
        }
        if !row[Column(cols - 1)].flags.contains(Flags::WRAPLINE) || joined.text.len() > JOIN_MAX {
            joined.search(needle, hits);
        }
    }
}

impl PtySession {
    /// 스크롤백과 화면에서 `needle` 을 위에서부터 찾는다. 대문자가 섞이면 대소문자를 가린다. `stop` 이 참이면 그만둔다
    /// (그새 다른 말을 쳤다). 격자를 나눠 쥐므로 훑는 동안 출력이 흐르면 자리가 밀릴 수 있다 — 부르는 쪽이
    /// `viewer_revision` 이 바뀌면 다시 찾는다.
    pub fn find_text(&self, needle: &str, stop: impl Fn() -> bool) -> Option<Vec<FindHit>> {
        let exact = needle.chars().any(char::is_uppercase);
        // 화면의 글은 읽을 때 모아 쓴 꼴로 바뀐다. 파인더에서 베낀 파일 이름처럼 자모가 풀린 말도 같은 꼴로 맞춘다.
        let needle: Vec<char> = needle.nfc().map(|c| fold(c, exact)).collect();
        let mut hits = Vec::new();
        if needle.is_empty() {
            return Some(hits);
        }
        let mut joined = Joined::default();
        let mut from = 0;
        loop {
            if stop() {
                return None;
            }
            let total = {
                let term = self.term.lock().unwrap();
                scan(&term, from, from + STRIDE, &needle, exact, &mut joined, &mut hits);
                term.grid().history_size() + term.grid().screen_lines()
            };
            from += STRIDE;
            if from >= total || hits.len() >= FIND_MAX {
                break;
            }
            std::thread::sleep(BREATH);
        }
        joined.search(&needle, &mut hits);
        Some(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::test_support::ext_session;

    fn found(cols: u16, rows: u16, text: &str, needle: &str) -> Vec<Vec<(i64, u16, u16)>> {
        let session = feed(cols, rows, text);
        session.find_text(needle, || false).unwrap().into_iter().map(|hit| hit.spans).collect()
    }

    fn feed(cols: u16, rows: u16, text: &str) -> std::sync::Arc<PtySession> {
        let (session, events, _writes, _sizes) = ext_session(cols, rows);
        events.send(ExtEvent::Bytes(text.as_bytes().to_vec())).unwrap();
        let tail: String = text.chars().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect();
        assert!(super::super::test_support::wait_text(&session, &tail));
        session
    }

    #[test]
    fn finds_in_history_and_on_screen_with_smart_case() {
        let text = "Alpha one\r\nbeta\r\nalpha two\r\ngamma\r\nALPHA end";
        assert_eq!(found(20, 3, text, "alpha"), [vec![(0, 0, 5)], vec![(2, 0, 5)], vec![(4, 0, 5)]]);
        assert_eq!(found(20, 3, text, "Alpha"), [vec![(0, 0, 5)]], "대문자를 치면 가린다");
        assert!(found(20, 3, text, "nope").is_empty());
    }

    #[test]
    fn a_wrapped_line_matches_across_the_fold_and_wide_letters_take_two_cells() {
        assert_eq!(found(10, 4, "0123456 needle x", "needle"), [vec![(0, 8, 2), (1, 0, 4)]]);
        assert_eq!(found(20, 3, "ab 찾기 끝", "찾기"), [vec![(0, 3, 4)]]);
        let apart: String = "찾기".nfd().collect();
        assert_eq!(found(20, 3, "ab 찾기 끝", &apart), [vec![(0, 3, 4)]], "자모가 풀린 말로도 찾는다");
    }

    #[test]
    fn a_newer_query_stops_the_old_one() {
        assert!(feed(20, 3, "something").find_text("some", || true).is_none());
    }
}
