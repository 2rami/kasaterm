//! 이 기기에서 다른 기기가 돌린 것의 기록. 카사셸은 화면에 칸을 만들지 않아, 남기지 않으면 누가 무엇을 했는지 나중에 가릴 수 없다.
//!
//! 자리는 `~/.config/kasaterm/shell-log.jsonl`(0600). 시작할 때 한 줄, 끝날 때 한 줄이라 도는 중에 앱이 꺼져도 돌린 사실은 남는다.
//! 비밀처럼 보이는 낱말은 가린다.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use kasa_socket::shell_wire::{Start, What};
use serde_json::{json, Value};

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_LINE: usize = 600;

static WRITE: Mutex<()> = Mutex::new(());

fn path() -> Option<PathBuf> {
    beside("KASATERM_SHELL_LOG", "shell-log.jsonl")
}

/// 설정 폴더의 기록 파일 자리. 링크로 보기의 기록(`share`)도 같은 규칙을 쓴다.
pub(crate) fn beside(over: &str, name: &str) -> Option<PathBuf> {
    std::env::var_os(over).map(PathBuf::from).or_else(|| {
        // 격리한 검증 앱이 사람 기록에 섞지 않는다.
        if std::env::var_os("KASATERM_SETTINGS_FILE").is_some() || cfg!(test) { return None; }
        kasa_socket::home_dir().map(|h| h.join(".config/kasaterm").join(name))
    })
}

pub(crate) fn append(path: &Path, line: &Value) {
    let _held = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(path, path.with_extension("1.jsonl"));
    }
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    let mut open = std::fs::OpenOptions::new();
    open.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    if let Err(error) = open.open(path).and_then(|mut f| writeln!(f, "{line}")) {
        eprintln!("[log] {} 에 못 남겼어요: {error}", path.display());
    }
}

pub struct Run {
    id: String,
    path: Option<PathBuf>,
    began: Instant,
}

impl Run {
    pub fn begin(start: &Start, cwd: &Path) -> Self {
        Self::begin_at(path(), start, cwd)
    }

    fn begin_at(path: Option<PathBuf>, start: &Start, cwd: &Path) -> Self {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let (what, line) = match &start.what {
            What::Line(line) => ("run", line.clone()),
            What::Words(words) => ("run", super::quoted(words)),
            What::Unpack { dest, names, .. } => ("receive", format!("{} → {dest}", names.join(" "))),
            What::Pack { paths } => ("send", paths.join(" ")),
        };
        let line = kasa_socket::board::mask_secrets(&line);
        if let Some(path) = &path {
            append(path, &json!({ "id": id, "at_ms": kasa_socket::board::now_ms(), "machine": kasa_socket::board::short(&start.from.machine, 80),
                "who": kasa_socket::board::short(&start.from.who, 80), "what": what, "line": kasa_socket::board::short(&line, MAX_LINE), "cwd": cwd.to_string_lossy() }));
        }
        Self { id, path, began: Instant::now() }
    }

    /// 끊겨서 멈췄으면 코드가 없다.
    pub fn end(self, code: Option<i32>) {
        if let Some(path) = &self.path {
            append(path, &json!({ "id": self.id, "ms": self.began.elapsed().as_millis() as u64, "code": code }));
        }
    }
}

/// 최근 것부터. `code` 가 아예 없으면 아직 돌거나 앱이 도중에 꺼진 것이고, null 이면 부른 쪽이 끊겨 멈춘 것이다.
pub fn recent(limit: usize) -> Vec<Value> {
    path().map(|p| read(&p, limit)).unwrap_or_default()
}

fn read(path: &Path, limit: usize) -> Vec<Value> {
    let lines = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    let text = lines(&path.with_extension("1.jsonl")) + &lines(path);
    let mut ends: HashMap<String, Value> = HashMap::new();
    let mut out = Vec::new();
    for row in text.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let Some(id) = row["id"].as_str().map(str::to_owned) else { continue };
        if row.get("line").is_none() {
            ends.insert(id, row);
            continue;
        }
        let mut run = row;
        if let Some(end) = ends.remove(&id) {
            run["ms"] = end["ms"].clone();
            run["code"] = end["code"].clone();
        }
        out.push(run);
        if out.len() >= limit { break; }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_socket::shell_wire::From;

    #[test]
    fn each_run_leaves_who_what_and_how_it_ended_without_secrets() {
        let dir = std::env::temp_dir().join(format!("kasa-shell-log-{}", uuid::Uuid::new_v4()));
        let path = dir.join("shell-log.jsonl");
        let start = |line: &str| Start { what: What::Line(line.into()), cwd: None, from: From { machine: "회사 맥북".into(), who: "시오".into() } };
        Run::begin_at(Some(path.clone()), &start("git status"), Path::new("/w")).end(Some(0));
        Run::begin_at(Some(path.clone()), &start("curl -H token=abcdefgh12345678 x"), Path::new("/w")).end(None);
        let _running = Run::begin_at(Some(path.clone()), &start("sleep 9"), Path::new("/w"));
        let runs = read(&path, 10);
        assert_eq!(runs.iter().map(|r| r["line"].as_str().unwrap()).collect::<Vec<_>>(), ["sleep 9", "curl -H ••• x", "git status"]);
        assert!(runs[0].get("code").is_none() && runs[1]["code"].is_null() && runs[2]["code"] == 0);
        assert_eq!((runs[2]["machine"].as_str(), runs[2]["who"].as_str()), (Some("회사 맥북"), Some("시오")));
        assert_eq!(read(&path, 1).len(), 1);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
