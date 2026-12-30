//! 칸 명부 — 폴더마다 「이 칸이 이 대화를 돌린다」를 적어 둔 파일(`agent-roster/<폴더>.json`).
//!
//! 대화 연결은 앱의 기억에만 있어 앱을 다시 켜면 사라진다. 그때 떠 있는 claude 는 다시 인사하지 않으므로, 같은 폴더에서
//! 여럿이 돌면 어느 대화가 어느 칸 것인지 이 파일로만 가른다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

const KEEP: f64 = 30.0 * 86_400.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    pane_id: String,
    session_id: String,
    cwd: String,
    ts: f64,
    /// 닫힌 칸 — 지우지 않고 복구 목록에서만 뺀다.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
}

type Entries = BTreeMap<String, Entry>;

fn folder() -> Result<PathBuf> {
    let root = crate::isolated_collab_root()
        .or_else(|| crate::home_dir().map(|home| home.join(".config/kasaterm")))
        .context("홈 폴더를 찾지 못했다")?;
    Ok(root.join("agent-roster"))
}

fn file_name(cwd: &str) -> String {
    let split: &[char] = if cfg!(windows) { &['/', '.', '\\', ':'] } else { &['/', '.'] };
    format!("{}.json", cwd.replace(split, "-"))
}

fn load(path: &Path) -> Entries {
    let entries: BTreeMap<String, serde_json::Value> =
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    entries.into_iter().filter_map(|(pane, entry)| Some((pane, serde_json::from_value(entry).ok()?))).collect()
}

fn update(path: &Path, change: impl FnOnce(&mut Entries) -> bool) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::File::options().create(true).append(true).open(path.with_extension("json.lock"))?;
    lock.lock()?;
    let mut entries = load(path);
    if change(&mut entries) {
        let fresh = path.with_extension("json.tmp");
        std::fs::write(&fresh, serde_json::to_vec(&entries)?)?;
        std::fs::rename(&fresh, path)?;
    }
    Ok(())
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// 이 칸이 지금 이 대화를 돌린다. `alive` 가 아니라는 칸의 옛 기록은 닫힌 것으로 둔다.
pub fn record(pane: &str, session: &str, cwd: &str, alive: impl Fn(&str) -> bool) -> Result<()> {
    record_in(&folder()?, pane, session, cwd, alive)
}

fn record_in(folder: &Path, pane: &str, session: &str, cwd: &str, alive: impl Fn(&str) -> bool) -> Result<()> {
    update(&folder.join(file_name(cwd)), |entries| {
        entries.retain(|_, entry| now() - entry.ts < KEEP);
        for (other, entry) in entries.iter_mut() {
            entry.archived |= !alive(other);
        }
        let entry = Entry { pane_id: pane.into(), session_id: session.into(), cwd: cwd.into(), ts: now(), archived: false };
        entries.insert(pane.into(), entry);
        true
    })
}

/// 닫은 칸 — 어느 폴더에 적혔든 복구 목록에서 뺀다.
pub fn archive(pane: &str) -> Result<()> {
    archive_in(&folder()?, pane)
}

fn archive_in(folder: &Path, pane: &str) -> Result<()> {
    let Ok(files) = std::fs::read_dir(folder) else { return Ok(()) };
    for path in files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|e| e == "json")) {
        if load(&path).get(pane).is_some_and(|entry| !entry.archived) {
            update(&path, |entries| entries.get_mut(pane).is_some_and(|entry| !std::mem::replace(&mut entry.archived, true)))?;
        }
    }
    Ok(())
}

/// 이 폴더에서 이 칸이 돌리는 대화.
pub fn session(pane: &str, cwd: &Path) -> Option<String> {
    session_in(&folder().ok()?, pane, &cwd.to_string_lossy())
}

fn session_in(folder: &Path, pane: &str, cwd: &str) -> Option<String> {
    load(&folder.join(file_name(cwd))).remove(pane).filter(|entry| !entry.archived).map(|entry| entry.session_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_keeps_its_latest_conversation_until_it_closes() {
        let dir = std::env::temp_dir().join(format!("kt-roster-{}-{}", std::process::id(), now()));
        let find = |pane: &str| session_in(&dir, pane, "/repo/a.b");
        record_in(&dir, "%1", "one", "/repo/a.b", |_| true).unwrap();
        record_in(&dir, "%2", "two", "/repo/a.b", |_| true).unwrap();
        record_in(&dir, "%1", "three", "/repo/a.b", |_| true).unwrap();
        assert_eq!((find("%1").as_deref(), find("%2").as_deref()), (Some("three"), Some("two")));
        assert_eq!(session_in(&dir, "%1", "/repo/other"), None);
        archive_in(&dir, "%1").unwrap();
        assert_eq!(find("%1"), None);
        record_in(&dir, "%3", "four", "/repo/a.b", |pane| pane != "%2").unwrap();
        assert_eq!(find("%2"), None, "이미 없는 칸의 기록은 되살리지 않는다");
        record_in(&dir, "%1", "three", "/repo/a.b", |_| true).unwrap();
        assert_eq!(find("%1").as_deref(), Some("three"), "이어 켠 칸은 다시 살아난다");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn records_written_by_the_old_hook_are_still_read() {
        let dir = std::env::temp_dir().join(format!("kt-roster-old-{}-{}", std::process::id(), now()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("-repo.json"), format!(r#"{{"%4": {{"pane_id": "%4", "session_id": "s", "cwd": "/repo", "ts": {}}}, "%5": 1}}"#, now())).unwrap();
        assert_eq!(session_in(&dir, "%4", "/repo").as_deref(), Some("s"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
