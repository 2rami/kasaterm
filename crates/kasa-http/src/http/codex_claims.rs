//! Codex 가 고친 파일도 잡아 둔다.
//!
//! Codex 는 고치기 전에 물어볼 자리가 없다(훅은 사람이 하나씩 승인해야 하고, 칸마다 설정을 새로 지어 승인이 남지 않는다). 대신
//! 기록에 고친 파일이 절대 경로로 바로 남는다(`FileChange`). 새로 붙은 줄만 1초마다 읽어 그 칸이 잡은 것으로 적는다 — 그러면
//! 물어보고 고치는 칸(claude)은 그 파일을 덮어쓰지 못한다. 이미 남이 잡은 파일이었으면 양쪽에 한 번 알린다. 셸 명령으로 고친 것은 모른다.

use super::claude_hooks::{live_panes, local_board, word};
use super::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kasa_socket::claims::{self, Pane};
use kasa_socket::guidance::Lang;
use serde_json::{Value, json};

const EVERY: Duration = Duration::from_secs(1);

pub(super) async fn watch(backend: Arc<dyn Backend>) {
    let mut watcher = Watcher { since: now_ms(), ..Default::default() };
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let backend = backend.clone();
        // 파일과 git 을 기다린다.
        let Ok(next) = tokio::task::spawn_blocking(move || {
            watcher.step(&*backend);
            watcher
        })
        .await
        else {
            return;
        };
        watcher = next;
    }
}

#[derive(Default)]
struct Watcher {
    /// 이보다 먼저 고친 것은 보지 않는다 — 앱을 켤 때 지난 기록을 다시 알리지 않게.
    since: u64,
    read: HashMap<String, (String, u64)>,
    told: HashSet<(String, PathBuf, String)>,
}

impl Watcher {
    fn step(&mut self, backend: &dyn Backend) {
        let board = local_board();
        let codex: Vec<(&str, &str)> = board
            .iter()
            .filter(|pane| word(pane, "harness") == "codex")
            .map(|pane| (word(&pane["address"], "surface_id"), word(&pane["address"], "session_id")))
            .filter(|(surface, session)| !surface.is_empty() && !session.is_empty())
            .collect();
        self.read.retain(|surface, _| codex.iter().any(|(live, _)| live == surface));
        if codex.is_empty() {
            return;
        }
        let mut live = None;
        for (surface, session) in codex {
            for file in self.fresh(backend, surface) {
                let live = live.get_or_insert_with(live_panes);
                if let Some((claim, holder)) = claims::seize(&file, session, surface, live) {
                    if self.told.insert((surface.to_string(), file.clone(), claim.session)) {
                        let me = live.get(session).cloned().unwrap_or_else(|| Pane { surface: surface.into(), ..Default::default() });
                        tell_both(backend, &file, &me, holder, Lang::from_settings());
                    }
                }
            }
        }
    }

    /// 지난번 뒤로 이 칸이 고친 파일.
    fn fresh(&mut self, backend: &dyn Backend, surface: &str) -> Vec<PathBuf> {
        let (source, offset) = self.read.get(surface).cloned().unwrap_or_default();
        let Ok(chunk) = backend.transcript_live(surface, offset) else { return Vec::new() };
        // 칸이 다른 대화로 옮겨 갔으면 자리는 새 파일의 것이 아니다. 끝 쪽을 다시 받고, 시각으로 지난 것을 거른다.
        let chunk = if source.is_empty() || chunk.source == source { chunk } else { backend.transcript_live(surface, 0).unwrap_or_default() };
        self.read.insert(surface.to_string(), (chunk.source.clone(), chunk.offset));
        changed_files(&chunk.raw, self.since)
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn changed_files(raw: &str, since: u64) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for line in raw.lines().filter(|line| line.contains("\"FileChange\"")) {
        let Ok(event) = serde_json::from_str::<Value>(line) else { continue };
        let item = &event["payload"]["item"];
        let failed = matches!(word(item, "status"), "failed" | "declined" | "in_progress");
        let old = kasa_socket::ultracode::epoch(word(&event, "timestamp")).is_none_or(|at| ((at + 1.0) * 1000.0) < since as f64);
        if word(&event["payload"], "type") != "item_completed" || word(item, "type") != "FileChange" || failed || old {
            continue;
        }
        for file in item["changes"].as_object().into_iter().flat_map(|changes| changes.keys()).map(PathBuf::from) {
            if file.is_absolute() && !files.contains(&file) {
                files.push(file);
            }
        }
    }
    files
}

/// 고친 Codex 에는 말로, 잡고 있던 칸에는 다음 걸음에서 읽을 말과 토스트로 알린다. 잡고 있던 칸은 쉬는 중일 수 있어 깨우지 않는다.
fn tell_both(backend: &dyn Backend, file: &Path, editor: &Pane, holder: &Pane, lang: Lang) {
    eprintln!("[claims] {} 이 고친 {} 은 {} 이 잡고 있다", editor.surface, file.display(), holder.surface);
    let (to_editor, to_holder) = words(file, editor, holder, lang);
    let sent = backend.collab_tell(&json!({ "surface_id": editor.surface, "message_id": kasa_socket::tell::new_message_id(), "body": to_editor }));
    if let Err(error) = sent {
        eprintln!("[claims] {} 에 파일 겹침을 못 알림: {error:#}", editor.surface);
    }
    kasa_students::claude_mod::leave_note(&holder.surface, &to_holder);
    kasa_students::claude_mod::notice(&holder.surface, &to_holder);
}

fn words(file: &Path, editor: &Pane, holder: &Pane, lang: Lang) -> (String, String) {
    let (path, name) = (file.display(), file.file_name().unwrap_or_default().to_string_lossy());
    let (from, held, ask) = (editor.name(), holder.name(), &holder.surface);
    match lang {
        Lang::Ko => (
            format!(
                "방금 고친 '{path}' 은(는) {held}이 먼저 고치고 아직 커밋하지 않은 파일이에요. 두 칸의 변경이 섞였을 수 있으니 이 파일은 더 고치지 \
                 말고 `git diff -- '{path}'` 로 섞인 곳을 확인하세요. 상대의 변경은 되돌리지 말고, 나눌 방법은 `kasaterm-cli tell {ask} '…'` 로 상의하세요."
            ),
            format!("내가 고치고 커밋하지 않은 '{name}' 을(를) {from}도 고쳤어요. 이어서 고치거나 커밋하기 전에 `git diff -- '{path}'` 로 섞인 곳을 확인하세요."),
        ),
        Lang::En => (
            format!(
                "'{path}', which you just changed, was changed first by {held} and is not committed yet. The two panes' changes may be mixed, so stop editing \
                 this file and check it with `git diff -- '{path}'`. Do not revert the other pane's changes. Agree on how to split the work with `kasaterm-cli tell {ask} '…'`."
            ),
            format!("{from} also changed '{name}', which you changed and have not committed. Before you edit or commit it, check what got mixed with `git diff -- '{path}'`."),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(at: &str, status: &str, files: &[&str]) -> String {
        let changes: serde_json::Map<String, Value> = files.iter().map(|file| (file.to_string(), json!({"type": "update", "unified_diff": ""}))).collect();
        json!({"timestamp": at, "type": "event_msg", "payload": {"type": "item_completed", "item": {"type": "FileChange", "status": status, "changes": changes}}}).to_string()
    }

    #[test]
    fn only_finished_changes_made_since_the_app_started_count() {
        let since = kasa_socket::ultracode::epoch("2026-12-30T08:00:00Z").unwrap() as u64 * 1000;
        let raw = [
            change("2026-12-30T07:59:00.000Z", "completed", &["/repo/old.rs"]),
            change("2026-12-30T08:00:05.000Z", "completed", &["/repo/a.rs", "/repo/b.rs"]),
            change("2026-12-30T08:00:06.000Z", "completed", &["/repo/a.rs", "relative.rs"]),
            change("2026-12-30T08:00:07.000Z", "failed", &["/repo/failed.rs"]),
            json!({"timestamp": "2026-12-30T08:00:08.000Z", "payload": {"type": "message", "text": "\"FileChange\" 라는 글"}}).to_string(),
            "{ 끊긴 줄 \"FileChange\"".to_string(),
        ]
        .join("\n");
        assert_eq!(changed_files(&raw, since), [PathBuf::from("/repo/a.rs"), PathBuf::from("/repo/b.rs")]);
    }

    #[test]
    fn both_panes_learn_who_and_how_to_look() {
        let pane = |surface: &str, character: &str| Pane { surface: surface.into(), character: character.into(), title: String::new() };
        for lang in [Lang::Ko, Lang::En] {
            let (editor, holder) = words(Path::new("/repo/a.rs"), &pane("%6", "키리"), &pane("%9", "시오"), lang);
            assert!(editor.contains("시오(%9)") && editor.contains("kasaterm-cli tell %9") && editor.contains("git diff -- '/repo/a.rs'"), "{editor}");
            assert!(holder.contains("키리(%6)") && holder.contains("git diff -- '/repo/a.rs'"), "{holder}");
        }
    }
}
