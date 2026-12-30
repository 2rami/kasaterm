//! 「연결 기기」에서 펼친 기기에 다른 기기가 돌린 명령(카사셸 기록, `docs/kasa-shell.md`). 맥·Windows 설정이 같은 줄을 그린다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

/// 다 폈을 때 보일 줄 수. 더 보려면 `kasaterm-cli sh --log 기기`.
const SHOWN: usize = 8;
pub(super) const TITLE: &str = "다른 기기가 돌린 명령";

pub(super) fn button(open: bool) -> &'static str {
    if open { "접기" } else { "모두 보기" }
}

/// 접혀 있을 때 보일 마지막 명령 한 줄.
pub(super) fn latest(runs: &[Run]) -> String {
    runs.first().map_or_else(|| crate::native_strings::text("아직 없어요").into_owned(), |run| {
        let line: String = run.line.chars().take(36).collect();
        format!("{line}{} · {}", if line.len() < run.line.len() { "…" } else { "" }, run.about)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub line: String,
    /// 「시오 · 회사 맥북 · 20:28 · 끝남」
    pub about: String,
    pub failed: bool,
}

/// 읽은 그대로 둔다 — 글은 그릴 때 짓는다. 화면 언어는 그리는 스레드만 안다.
type Shelf = Mutex<HashMap<String, Arc<Vec<Value>>>>;

fn shelf() -> &'static Shelf {
    static SHELF: OnceLock<Shelf> = OnceLock::new();
    SHELF.get_or_init(Default::default)
}

/// 읽은 것이 있으면 그 줄들. 아직 못 읽었거나 그 기기가 카사셸을 모르면 없다 — 그때는 자리도 세우지 않는다.
pub(super) fn of(label: &str) -> Option<Vec<Run>> {
    let rows = shelf().lock().unwrap().get(label).cloned()?;
    Some(rows.iter().map(run).collect())
}

/// 기기를 펼칠 때 뒤에서 읽는다. `machine` 이 없으면 이 기기 기록이다.
pub(crate) fn load(label: String, machine: Option<String>, done: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("shell-runs".into()).spawn(move || {
        let rows = match machine {
            None => Some(kasa_remote::shell::log::recent(SHOWN)),
            Some(name) => kasa_remote::shell::log_of(&name, SHOWN).ok().and_then(|v| v["runs"].as_array().cloned()),
        };
        let mut shelf = shelf().lock().unwrap();
        match rows {
            Some(rows) => { shelf.insert(label, Arc::new(rows)); }
            None => { shelf.remove(&label); }
        }
        drop(shelf);
        done();
    });
}

fn run(row: &Value) -> Run {
    let text = |key: &str| row[key].as_str().unwrap_or_default();
    let end = match row.get("code") {
        None => crate::native_strings::text("도는 중").into_owned(),
        Some(Value::Null) => crate::native_strings::text("끊겨서 멈춤").into_owned(),
        Some(code) if code == 0 => crate::native_strings::text("끝남").into_owned(),
        Some(code) => format!("{} {code}", crate::native_strings::text("실패")),
    };
    let at = row["at_ms"].as_u64().and_then(kasa_socket::tell::clock_hm).unwrap_or_default();
    let line = match text("what") {
        "receive" => format!("{} {}", crate::native_strings::text("받음"), text("line")),
        "send" => format!("{} {}", crate::native_strings::text("보냄"), text("line")),
        _ => text("line").to_owned(),
    };
    Run {
        line: line.split_whitespace().collect::<Vec<_>>().join(" "),
        about: [text("who"), text("machine"), &at, &end].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
        failed: row.get("code").is_some_and(|code| code != 0),
    }
}

/// 격리 검증 앱의 본보기.
pub(super) fn fixture(label: &str) {
    let row = |line: &str, who: &str, machine: &str, code: Value| serde_json::json!({ "what": "run", "line": line, "who": who, "machine": machine, "at_ms": 1_798_630_080_000u64, "code": code });
    let rows = vec![row("git status --short", "시오", "회사 맥북", 0.into()), row("cd ~/레포 && cargo test", "나기", "집 맥북", 101.into()), row("dist → ~/Downloads", "", "집 맥북", 0.into())];
    shelf().lock().unwrap().insert(label.to_owned(), Arc::new(rows));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_who_where_when_and_how_it_ended() {
        let row = |code: Value| serde_json::json!({ "what": "run", "line": "cd x &&\n ls", "who": "시오", "machine": "회사 맥북", "code": code });
        let ok = run(&row(0.into()));
        assert_eq!((ok.line.as_str(), ok.about.as_str(), ok.failed), ("cd x && ls", "시오 · 회사 맥북 · 끝남", false));
        assert_eq!((run(&row(101.into())).about.as_str(), run(&row(101.into())).failed), ("시오 · 회사 맥북 · 실패 101", true));
        assert!(run(&row(Value::Null)).failed);
        let mut live = row(0.into());
        live.as_object_mut().unwrap().remove("code");
        assert_eq!(latest(&[run(&row(0.into()))]), "cd x && ls · 시오 · 회사 맥북 · 끝남");
        assert_eq!(latest(&[]), "아직 없어요");
        assert!(!run(&live).failed && run(&live).about.ends_with("도는 중"));
    }
}
