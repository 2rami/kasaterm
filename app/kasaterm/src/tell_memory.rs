//! 머리(`⟦이름⟧`)가 화면 밖으로 밀려난 쪽지를 누가 보냈는지 찾는다.
//!
//! 전체 화면으로 도는 에이전트는 스크롤을 스스로 해서 터미널 스크롤백에 머리가 없다. 머리가 보이던 때의 본문 줄을 기억해
//! 두고, 처음 보는 본문이면 이 기기의 대화 기록에서 같은 글을 찾는다. 다른 기기의 칸은 기록이 없어 기억만 쓴다.
use crate::GridCell;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 이보다 짧은 줄은 여러 쪽지에 똑같이 나온다.
const LEAST: usize = 8;
const MOST_LINES: usize = 3000;
const READ_BACK: u64 = 8 * 1024 * 1024;
/// 못 찾은 동안 자라는 기록을 다시 읽는 사이.
const REREAD: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sender {
    Character(String),
    /// 이 칸에 사람이 직접 친 말.
    Person,
}

#[derive(Default)]
pub(crate) struct TellMemory {
    lines: HashMap<String, String>,
    /// 마지막으로 찾은 발신자 — 짧은 끝줄이나 빈 띠 줄만 남았을 때 쓴다.
    last: Option<Sender>,
    record: Option<Record>,
}

struct Record {
    path: PathBuf,
    read_to: u64,
    at: Instant,
    said: Vec<(Sender, String)>,
}

/// 글자와 숫자만 — 줄바꿈·표시 기호·마크다운 기호는 기록과 화면이 다르다.
fn letters(text: impl Iterator<Item = char>) -> String {
    text.filter(|c| c.is_alphanumeric()).collect()
}

fn trace(row: &[GridCell]) -> Option<String> {
    let line = letters(row.iter().map(|c| c.ch));
    (line.chars().count() >= LEAST).then_some(line)
}

impl TellMemory {
    pub(crate) fn remember(&mut self, rows: &[Vec<GridCell>], name: &str) {
        for line in rows.iter().filter_map(|row| trace(row)) {
            if self.lines.len() >= MOST_LINES {
                self.lines.clear();
            }
            if self.lines.get(&line).is_none_or(|known| known != name) {
                self.lines.insert(line, name.to_owned());
            }
        }
    }

    /// 화면 맨 위에서 이어지는 띠 `rows` 는 누구 말인가. `record` 는 이 칸의 대화 기록.
    pub(crate) fn sender(&mut self, rows: &[Vec<GridCell>], record: Option<&Path>) -> Option<Sender> {
        let seen: Vec<String> = rows.iter().filter_map(|row| trace(row)).collect();
        if seen.is_empty() {
            return self.last.clone();
        }
        let found = self.remembered(&seen).or_else(|| self.recorded(&seen, record?));
        self.last = found.clone();
        found
    }

    fn remembered(&self, seen: &[String]) -> Option<Sender> {
        let mut weight: HashMap<&str, usize> = HashMap::new();
        for line in seen {
            if let Some(name) = self.lines.get(line) {
                *weight.entry(name).or_default() += line.len();
            }
        }
        weight.into_iter().max_by_key(|(_, weight)| *weight).map(|(name, _)| Sender::Character(name.to_owned()))
    }

    fn recorded(&mut self, seen: &[String], path: &Path) -> Option<Sender> {
        if self.record.as_ref().is_none_or(|record| record.path != path) {
            self.record = Some(Record::open(path));
        }
        let record = self.record.as_mut()?;
        record.find(seen).or_else(|| {
            if record.at.elapsed() < REREAD {
                return None;
            }
            record.read_more();
            record.find(seen)
        })
    }
}

impl Record {
    fn open(path: &Path) -> Self {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        let mut record = Self { path: path.to_owned(), read_to: size.saturating_sub(READ_BACK), at: Instant::now(), said: Vec::new() };
        record.read_more();
        record
    }

    fn read_more(&mut self) {
        self.at = Instant::now();
        let mut bytes = Vec::new();
        let read = std::fs::File::open(&self.path).and_then(|mut file| {
            file.seek(SeekFrom::Start(self.read_to))?;
            file.take(READ_BACK).read_to_end(&mut bytes)
        });
        // 쓰는 중인 마지막 줄은 다음에 읽는다.
        let Some(end) = read.ok().and_then(|_| bytes.iter().rposition(|b| *b == b'\n')) else { return };
        self.read_to += end as u64 + 1;
        for line in String::from_utf8_lossy(&bytes[..end]).lines() {
            if let Some(text) = said(line) {
                let sender = sender_of(&text).map_or(Sender::Person, Sender::Character);
                self.said.push((sender, letters(text.chars())));
            }
        }
    }

    fn find(&self, seen: &[String]) -> Option<Sender> {
        let weight = |text: &str| seen.iter().filter(|line| text.contains(line.as_str())).map(String::len).sum::<usize>();
        self.said.iter().map(|(sender, text)| (weight(text), sender)).filter(|(weight, _)| *weight > 0)
            .max_by_key(|(weight, _)| *weight).map(|(_, sender)| sender.clone())
    }
}

/// 기록 한 줄이 이 칸에 들어온 말이면 그 글 — Codex 는 `payload`, Claude 는 `message` 에 싣는다.
fn said(line: &str) -> Option<String> {
    if !line.contains("\"role\":\"user\"") {
        return None;
    }
    let row: serde_json::Value = serde_json::from_str(line).ok()?;
    let message = [&row["payload"], &row["message"]].into_iter().find(|m| m["role"] == "user")?;
    if let Some(text) = message["content"].as_str() {
        return Some(text.to_owned());
    }
    let text: Vec<&str> = message["content"].as_array()?.iter().filter_map(|part| part["text"].as_str()).collect();
    (!text.is_empty()).then(|| text.join("\n"))
}

fn sender_of(text: &str) -> Option<String> {
    let (name, _) = text.trim_start().strip_prefix('⟦')?.split_once('⟧')?;
    Some(kasa_socket::tell::split_sender(name).0.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(lines: &[&str]) -> Vec<Vec<GridCell>> {
        lines.iter().map(|line| line.chars().map(|ch| GridCell { ch, ..GridCell::blank() }).collect()).collect()
    }

    #[test]
    fn a_body_seen_with_its_head_keeps_its_sender() {
        let mut memory = TellMemory::default();
        assert_eq!(memory.sender(&rows(&["  2. a line nobody has shown yet"]), None), None);
        memory.remember(&rows(&["  1. the first thing to do today", "  ok"]), "가람");
        memory.remember(&rows(&["  another letter from someone else"]), "나래");
        assert_eq!(memory.sender(&rows(&["", "  1. the first thing to do today", "  and more"]), None), Some(Sender::Character("가람".into())));
        assert_eq!(memory.sender(&rows(&["  ", ""]), None), Some(Sender::Character("가람".into())), "only the last blank row is left");
        assert_eq!(memory.sender(&rows(&["  ok", ""]), None), Some(Sender::Character("가람".into())), "or a last line too short to tell apart");
        assert_eq!(TellMemory::default().sender(&rows(&["  ok"]), None), None);
    }

    #[test]
    fn an_unseen_body_is_found_in_the_record() {
        let dir = std::env::temp_dir().join(format!("tell-memory-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("record.jsonl");
        let codex = |text: &str| serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": text}]}}).to_string() + "\n";
        let claude = serde_json::json!({"type": "user", "message": {"role": "user", "content": "⟦다솔⟧ check the **second** list again"}}).to_string() + "\n";
        std::fs::write(&path, codex("⟦가람@mini⟧ hello\n2. open the `settings` window first\n3. then close it") + &claude
            + &codex("a long request typed by the person here") + "{\"half\":").unwrap();

        let mut memory = TellMemory::default();
        let mut who = |line: &str| memory.sender(&rows(&[line]), Some(&path));
        assert_eq!(who("  2. open the settings window"), Some(Sender::Character("가람".into())), "wrapped, and without the code marks");
        assert_eq!(who("     check the second list"), Some(Sender::Character("다솔".into())));
        assert_eq!(who("  request typed by the person"), Some(Sender::Person));
        assert_eq!(who("  nothing like this was said"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
