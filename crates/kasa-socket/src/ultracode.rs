//! ultracode 표시 — 이 세션이 여러 에이전트를 푸는 턴인지.
//!
//! claude 는 이것을 설정에도 상태줄 입력에도 싣지 않는다. 남는 흔적은 둘뿐이다: 프롬프트에 적은 「ultracode」(그 턴만)와,
//! `/effort` 로 켰을 때 대화 기록에 붙는 표식(그 프로세스가 끝날 때까지). 프롬프트마다 둘을 보고 `<세션>.on` 으로 남긴다.

use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

/// 여기까지 거슬러도 표식이 없으면 켠 적이 없다고 본다.
const REACH: u64 = 16 << 20;

pub fn dir() -> PathBuf {
    crate::collab_root().join("ultracode")
}

/// 이 구간에서 가장 뒤에 있는 표식의 자리와 켜짐 여부.
///
/// 셋 다 따옴표를 이스케이프하지 않은 꼴이라 사람이 쓴 글에는 못 나온다 — 메시지 본문의 따옴표는 `\"` 로 박힌다.
/// `Set effort level to` 는 ultracode 가 아닌 값도 잡아야 한다 — xhigh 로 내린 것도 이 줄로만 안다.
pub fn last_mark(text: &str) -> Option<(usize, bool)> {
    const ENTER: &str = r#""type":"ultra_effort_enter""#;
    const EXIT: &str = r#""type":"ultra_effort_exit""#;
    const COMMAND: &str = r#""content":"<local-command-stdout>Set effort level to "#;
    let command = text.rfind(COMMAND).map(|at| (at, text[at + COMMAND.len()..].starts_with("ultracode")));
    [text.rfind(ENTER).map(|at| (at, true)), text.rfind(EXIT).map(|at| (at, false)), command].into_iter().flatten().max_by_key(|(at, _)| *at)
}

/// 프롬프트를 보낸 순간 부른다. `pid` 는 그 세션을 돌리는 claude 다.
pub fn note_prompt(session: &str, prompt: &str, transcript: &Path, pid: u32) {
    if session.is_empty() || !session.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return;
    }
    let marker = dir().join(format!("{session}.on"));
    if prompt.to_lowercase().contains("ultracode") || on_since(transcript, started_at(pid)) {
        let _ = std::fs::create_dir_all(dir()).and_then(|()| std::fs::write(&marker, "1"));
    } else {
        let _ = std::fs::remove_file(&marker);
    }
}

/// claude 가 제 명부(`~/.claude/sessions/<pid>.json`)에 적은 시작 시각(초).
fn started_at(pid: u32) -> Option<f64> {
    let entry = std::fs::read(crate::home_dir()?.join(format!(".claude/sessions/{pid}.json"))).ok()?;
    Some(serde_json::from_slice::<serde_json::Value>(&entry).ok()?["startedAt"].as_f64()? / 1000.0)
}

/// `/effort` 로 켜져 있나. 켜짐은 프로세스를 못 넘는데 `--resume` 은 같은 기록에 이어 쓰므로, 이번 실행 전의 표식은 버린다.
fn on_since(transcript: &Path, started: Option<f64>) -> bool {
    let Some(tail) = tail(transcript) else { return false };
    let Some((at, on)) = last_mark(&tail) else { return false };
    let line = tail[..at].rfind('\n').map_or(0, |start| start + 1);
    let end = tail[at..].find('\n').map_or(tail.len(), |end| at + end);
    let when = tail[line..end].split("\"timestamp\":\"").nth(1).and_then(epoch);
    on && !matches!((when, started), (Some(when), Some(started)) if when < started)
}

fn tail(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(REACH))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `2026-12-30T08:12:07.123Z` 의 앞 열아홉 자를 유닉스 초로.
pub fn epoch(text: &str) -> Option<f64> {
    let part = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (part(0..4)?, part(5..7)?, part(8..10)?);
    // Howard Hinnant 의 days_from_civil.
    let shifted = if month <= 2 { year - 1 } else { year };
    let (era, of_era) = (shifted.div_euclid(400), shifted.rem_euclid(400));
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some((days * 86_400 + part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19)?) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_mark_of_this_run_decides() {
        let path = std::env::temp_dir().join(format!("kt-ultracode-{}.jsonl", std::process::id()));
        let enter = r#"{"timestamp":"2026-12-30T08:00:00.000Z","attachment":{"type":"ultra_effort_enter"}}"#;
        let lower = r#"{"content":"<local-command-stdout>Set effort level to xhigh</local-command-stdout>","timestamp":"2026-12-30T09:00:00.000Z"}"#;
        let quoted = r#"{"timestamp":"2026-12-30T10:00:00.000Z","text":"표식은 \"type\":\"ultra_effort_enter\" 다"}"#;
        let started = epoch("2026-12-30T07:00:00Z");
        let on = |lines: &[&str], started| {
            std::fs::write(&path, lines.join("\n")).unwrap();
            on_since(&path, started)
        };
        assert!(on(&[enter, quoted], started));
        assert!(on(&[enter], None));
        assert!(!on(&[enter], epoch("2026-12-30T08:30:00Z")), "지난 실행이 켠 것은 이어지지 않는다");
        assert!(!on(&[enter, lower], started));
        assert!(on(&[lower, enter], started));
        assert!(!on(&[quoted], started));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn timestamps_become_seconds() {
        assert_eq!(epoch("1970-01-01T00:00:00.000Z"), Some(0.0));
        assert_eq!(epoch("2024-02-29T12:34:56Z"), Some(1_709_210_096.0));
        assert_eq!(epoch("nonsense"), None);
    }
}
