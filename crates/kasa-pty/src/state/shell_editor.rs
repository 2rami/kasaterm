use super::*;
use base64::Engine;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

const PREFIX: &[u8] = b"\x1b]777;kasaterm;";
const BODY_MAX: usize = 1 << 20;

/// zsh 연결이 알려 준 입력줄 상태.
#[derive(Default)]
pub(super) struct ShellEditor {
    /// 0 셸이 입력을 안 받음 · 1 편집 중 · 2 고른 글이 있음.
    state: AtomicU8,
    completes: AtomicBool,
    completion: Mutex<Option<ShellCompletion>>,
}

/// Tab 에 대한 zsh 의 답.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellCompletion {
    /// 물을 때 준 번호.
    pub ticket: u64,
    /// 물을 때 커서 앞에 있던 글.
    pub line: String,
    /// 후보 전체 수 — 실린 것보다 많을 수 있다.
    pub total: usize,
    pub rows: Vec<ShellCandidate>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellCandidate {
    /// 고를 때 돌려줄 번호.
    pub id: usize,
    /// 이 후보에 맞은, 이미 친 글.
    pub part: String,
    pub word: String,
    pub about: String,
    pub folder: bool,
    pub file: bool,
    /// zsh 가 정한 차례를 지켜야 하는 묶음이면 `false`.
    pub sorted: bool,
}

fn parse_completion(body: &[u8]) -> Option<ShellCompletion> {
    let mut parts = std::str::from_utf8(body).ok()?.splitn(3, ';');
    let (ticket, total) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let raw = base64::engine::general_purpose::STANDARD.decode(parts.next()?).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let (line, rows) = text.split_once('\x1e').unwrap_or((&text, ""));
    let clean = |text: &str| text.chars().filter(|c| !c.is_control()).collect::<String>();
    let rows = rows.split('\x1e').filter_map(|row| {
        let mut cells = row.split('\x1f');
        let (id, part, kind, sorted, word) = (cells.next()?.parse().ok()?, cells.next()?, cells.next()?, cells.next()?, cells.next()?);
        Some(ShellCandidate {
            id, part: part.into(), word: clean(word), about: clean(cells.next().unwrap_or_default()),
            folder: kind == "d", file: kind == "f", sorted: sorted == "s",
        })
    }).collect();
    Some(ShellCompletion { ticket, line: line.into(), total, rows })
}

pub(super) struct Scanner {
    editor: Arc<ShellEditor>,
    matched: usize,
    body: Vec<u8>,
}

impl Scanner {
    pub(super) fn new(editor: Arc<ShellEditor>) -> Self {
        Self { editor, matched: 0, body: Vec::new() }
    }

    pub(super) fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.matched < PREFIX.len() {
                self.matched = if byte == PREFIX[self.matched] { self.matched + 1 } else { usize::from(byte == 0x1b) };
                continue;
            }
            if byte >= b' ' && self.body.len() < BODY_MAX {
                self.body.push(byte);
                continue;
            }
            if byte == 7 { self.take(); }
            self.body.clear();
            self.matched = usize::from(byte == 0x1b);
        }
    }

    fn take(&self) {
        match self.body.as_slice() {
            [b'z', b'l', b'e', b';', value @ b'0'..=b'2'] => self.editor.state.store(value - b'0', Ordering::Release),
            b"complete;ready" => self.editor.completes.store(true, Ordering::Release),
            body => if let Some(found) = body.strip_prefix(b"complete;").and_then(parse_completion) {
                *self.editor.completion.lock().unwrap() = Some(found);
            },
        }
    }
}

impl Drop for Scanner {
    fn drop(&mut self) {
        self.editor.state.store(0, Ordering::Release);
    }
}

impl PtySession {
    pub fn shell_editor_selection(&self) -> bool {
        self.shell_editor.state.load(Ordering::Acquire) == 2
    }

    pub fn shell_editor_active(&self) -> bool {
        self.shell_editor.state.load(Ordering::Acquire) > 0
    }

    /// 셸이 Tab 완성 목록을 앱에 넘길 줄 안다. 앱을 새 버전으로 바꾸기 전에 뜬 셸은 모른다.
    pub fn shell_completes(&self) -> bool {
        self.shell_editor_active() && self.shell_editor.completes.load(Ordering::Acquire)
    }

    pub fn take_shell_completion(&self) -> Option<ShellCompletion> {
        self.shell_editor.completion.lock().unwrap().take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(editor: &ShellEditor) -> u8 { editor.state.load(Ordering::Acquire) }

    #[test]
    fn editor_readiness_survives_every_read_boundary_and_ends_with_the_reader() {
        let on = b"\x1b]777;kasaterm;zle;1\x07";
        for split in 0..=on.len() {
            let editor = Arc::new(ShellEditor::default());
            let mut scanner = Scanner::new(editor.clone());
            scanner.feed(&on[..split]);
            if split < on.len() { assert_eq!(state(&editor), 0); }
            scanner.feed(&on[split..]);
            assert_eq!(state(&editor), 1);
            scanner.feed(b"output\x1b]777;notify;title;body\x07");
            assert_eq!(state(&editor), 1);
            scanner.feed(b"\x1b]777;kasaterm;zle;2\x07");
            assert_eq!(state(&editor), 2);
            scanner.feed(b"\x1b]777;kasaterm;zle;0\x07");
            assert_eq!(state(&editor), 0);
            scanner.feed(on);
            drop(scanner);
            assert_eq!(state(&editor), 0);
        }
    }

    #[test]
    fn a_completion_list_arrives_whole_across_reads_and_broken_ones_are_dropped() {
        let text = "git che\x1e1\x1fche\x1f\x1fs\x1fcheckout\x1fswitch branches\x1e2\x1fche\x1fd\x1f\x1fche\x07st\x1f";
        let packet = format!("\x1b]777;kasaterm;complete;7;9;{}\x07", base64::engine::general_purpose::STANDARD.encode(text));
        for split in [0, 5, 20, 30, packet.len() - 1] {
            let editor = Arc::new(ShellEditor::default());
            let mut scanner = Scanner::new(editor.clone());
            scanner.feed(&packet.as_bytes()[..split]);
            scanner.feed(&packet.as_bytes()[split..]);
            let found = editor.completion.lock().unwrap().take().unwrap();
            assert_eq!((found.ticket, found.total, found.line.as_str(), found.rows.len()), (7, 9, "git che", 2));
            assert_eq!(found.rows[0], ShellCandidate { id: 1, part: "che".into(), word: "checkout".into(), about: "switch branches".into(), sorted: true, ..Default::default() });
            assert_eq!((found.rows[1].word.as_str(), found.rows[1].folder, found.rows[1].sorted), ("chest", true, false));
        }
        let editor = Arc::new(ShellEditor::default());
        let mut scanner = Scanner::new(editor.clone());
        scanner.feed(b"\x1b]777;kasaterm;complete;7;9;@@\x07\x1b]777;kasaterm;complete;x\x07\x1b]777;kasaterm;complete;ready\x1b\\");
        assert!(editor.completion.lock().unwrap().is_none());
        assert!(!editor.completes.load(Ordering::Acquire));
        scanner.feed(b"\x1b]777;kasaterm;complete;ready\x07\x1b]777;kasaterm;zle;1\x07");
        assert!(editor.completes.load(Ordering::Acquire));
        assert_eq!(state(&editor), 1);
    }
}
