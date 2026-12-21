//! 옛 내부 방(보드·설정·공유방) 기록 건너뛰기와 사용자 칸 변형의 기준 칸.
//!
//! PTY 없는 내부 방은 모두 걷었다(공유방은 2026-12-21, 디자인을 마친 뒤 다시 짓는다). 옛 세션 파일에 그 방이
//! 남아 있으면 사용자 방으로 되살리지 않고 건너뛴다.

use super::*;

const LEGACY_ROOMS: [(&str, &str); 3] = [
    ("board", "\0kasaterm-board"),
    ("settings", "\0kasaterm-settings"),
    ("shared_rooms", "\0kasaterm-shared-rooms"),
];

pub(crate) fn is_saved_window(node: &serde_json::Value) -> bool {
    node.get("leaf").is_some_and(|leaf| {
        let saved = leaf.get("internal").and_then(|value| value.as_str());
        let pane = leaf.get("pane_id").and_then(|value| value.as_str());
        LEGACY_ROOMS.iter().any(|&(name, id)| saved == Some(name) || pane == Some(id))
    })
}

impl App {
    /// 분할·탭·이사 같은 변형의 기준 칸 — 준 칸(PTY id 면 그것을 품은 칸), 없으면 지금 칸.
    pub(crate) fn resolve_user_mutation_anchor(&self, requested: Option<&str>) -> anyhow::Result<String> {
        let ws = self.ws.lock().unwrap();
        let resolve = |pane: &str| {
            if ws.panes.contains_key(pane) {
                Some(pane.to_string())
            } else {
                ws.outer_for_pty(pane)
            }
        };
        requested
            .and_then(resolve)
            .or_else(|| {
                ws.active_pane
                    .as_deref()
                    .map(|pane| ws.outer_for_pty(pane).unwrap_or_else(|| pane.to_string()))
            })
            .ok_or_else(|| anyhow::anyhow!("기준 pane 이 없다"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_internal_markers_are_ignored_by_name_or_pane_id() {
        for (name, pane) in LEGACY_ROOMS {
            assert!(is_saved_window(&serde_json::json!({"leaf": {"internal": name}})));
            assert!(is_saved_window(&serde_json::json!({"leaf": {"pane_id": pane}})));
        }
        assert!(!is_saved_window(&serde_json::json!({
            "leaf": { "pane_id": "%1" }
        })));
        assert!(!is_saved_window(&serde_json::json!({
            "leaf": { "cwd": "/repo", "was_claude": false }
        })));
    }
}
