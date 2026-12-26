//! 거울 칸이 무엇이고 무엇으로 보이나 — 한 곳의 판정. 정본 규칙은 `docs/mirror-render.md`.
//!
//! PC 거울은 Claude·코덱스도 원본 TUI 글자판(풀스크린으로 보기)으로 시작한다. 사람이 ⋮ 로 그려서 보기
//! (`chat_view`)를 고른 칸만 칸마다 기억해 기록에서 다시 그린다(셸은 늘 원본 격자).
//! 원본 격자를 보는 칸은 뷰어 크기로 원본 PTY 를 잡고, 안 보거나 그려서 보기를 고르면 놓는다.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MirrorKind {
    /// Claude·코덱스 — 대화 보기를 선택할 수 있다.
    Chat,
    /// 원본 격자 그대로 — 셸·전체 화면 프로그램·판정 모름.
    Grid,
}

/// 거울 칸들을 다시 살피는 간격 — 학생이 거울 칸에서 막 뜬 것을 이만큼 안에 잡는다.
pub(crate) const CHECK_EVERY: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Default)]
pub(crate) struct MirrorViews {
    checked: Option<Instant>,
    /// 지난 판정 때 보던 방. 방·기기를 바꾸면 다음 박자를 기다리지 않고 바로 판정한다.
    room: Option<usize>,
    pub(crate) hold: crate::mirror_follow::ViewHold,
    /// 이 기기 칸 중 다른 기기 거울이 크기를 쥔 것 — 거울의 비켜 섬과 같은 계기로 되찾는다.
    pub(crate) source: crate::mirror_follow::ViewHold,
    pub(crate) pointer: crate::mirror_follow::WindowPointer,
}

impl MirrorViews {
    /// 다른 기기에 크기를 내준 칸이 하나라도 보이나 — 없으면 포인터를 볼 까닭이 없다.
    pub(crate) fn anything_yielded(&self) -> bool {
        self.hold.any_yielded() || self.source.any_yielded()
    }

    /// 막 보기 시작한 칸을 잡을 다음 판정 시각.
    pub(crate) fn settle_deadline(&self, now: Instant) -> Option<Instant> {
        self.hold.settling(now).then(|| self.checked.unwrap_or(now) + crate::mirror_follow::SETTLE_TICK)
    }

    /// 멈춰 있는 포인터로 크기를 되찾을 다음 시각.
    pub(crate) fn pointer_deadline(&self, window_focused: bool, now: Instant) -> Option<Instant> {
        [&self.hold, &self.source].into_iter().filter_map(|hold| hold.pointer_deadline(&self.pointer, window_focused, now)).min()
    }
}

fn needs_source(kind: MirrorKind, chat: bool, known: bool) -> bool {
    match kind {
        MirrorKind::Chat => !chat,
        MirrorKind::Grid => known,
    }
}

impl App {
    /// `surface` 는 거울 링크가 걸린 탭 pid. 거울이 아니면 `Grid`.
    pub(crate) fn mirror_kind(&self, surface: &str) -> MirrorKind {
        if !kasa_remote::remote::is_view_pane(surface) {
            return MirrorKind::Grid;
        }
        match kasa_remote::remote::cached_agent_running(surface) {
            Some(true) => MirrorKind::Chat,
            _ => MirrorKind::Grid,
        }
    }

    /// 이 거울을 다시 그릴 수 없나 — 그럴 때만 보는 동안 원본 격자를 이 칸 크기로 잡는다. 기록을 못 받아
    /// 그려서 보기가 진짜 화면으로 물러선 칸도 원본 격자를 본다.
    pub(crate) fn mirror_needs_source(&self, id: &str, tab: &str) -> bool {
        let drawn = self.chat_view_on(id) && !self.chat_view_failed(id);
        needs_source(self.mirror_kind(tab), drawn, kasa_remote::remote::cached_agent_running(tab).is_some())
    }

    /// 보이는 거울 탭과 그중 원본 크기를 잡아야 하는 것.
    pub(crate) fn mirror_view_sets(&self) -> (HashSet<String>, HashSet<String>) {
        let visible = self.visible_pane_ids();
        let ws = self.ws.lock().unwrap();
        let mut seen = HashSet::new();
        let mut want = HashSet::new();
        for id in visible.iter().filter(|id| ws.panes.contains_key(*id)) {
            let tab = ws.active_tab_pid(id);
            if !kasa_remote::remote::is_view_pane(&tab) {
                continue;
            }
            if self.mirror_needs_source(id, &tab) {
                want.insert(tab.clone());
            }
            seen.insert(tab);
        }
        (seen, want)
    }

    /// 원본 TUI를 보는 거울만 뷰어 크기를 빌려 원본 앱이 그 폭으로 다시 그리게 한다.
    pub(crate) fn pump_mirror_views(&mut self) {
        let now = Instant::now();
        let moved = self.mirror_views.room.replace(self.active_window) != Some(self.active_window);
        let every = if self.mirror_views.hold.settling(now) { crate::mirror_follow::SETTLE_TICK } else { CHECK_EVERY };
        if !moved && self.mirror_views.checked.is_some_and(|t| now.duration_since(t) < every) {
            return;
        }
        self.mirror_views.checked = Some(now);
        if moved && self.window_focused {
            self.reclaim_visible_mirrors("room");
        }
        let (seen, want) = self.mirror_view_sets();
        let focused = self.target_surface();
        self.mirror_views.hold.step(&seen, &want, focused.as_deref(), now);
        let (local, taken) = self.source_view_sets();
        self.mirror_views.source.step_source(&local, &taken, now);
        #[cfg(target_os = "macos")]
        crate::macos_ui::hover::set_wanted(self.mirror_views.anything_yielded());
    }

    /// 보이는 이 기기 칸과 그중 다른 기기 거울이 크기를 쥔 것.
    pub(crate) fn source_view_sets(&self) -> (HashSet<String>, HashSet<String>) {
        let visible = self.visible_pane_ids();
        let ws = self.ws.lock().unwrap();
        let mut seen = HashSet::new();
        let mut taken = HashSet::new();
        for id in visible.iter().filter(|id| ws.panes.contains_key(*id)) {
            let tab = ws.active_tab_pid(id);
            if kasa_remote::remote::is_view_pane(&tab) {
                continue;
            }
            if self.pty.get(&tab).is_some_and(|s| s.has_viewer_size_control()) {
                taken.insert(tab.clone());
            }
            seen.insert(tab);
        }
        (seen, taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_mirrors_take_source_size_until_a_reconstructed_view_is_chosen() {
        for kind in [MirrorKind::Chat, MirrorKind::Grid] {
            assert!(needs_source(kind, false, true));
        }
        assert!(!needs_source(MirrorKind::Chat, true, true));
        assert!(needs_source(MirrorKind::Grid, true, true), "셸 거울은 대화 보기를 켜도 원본 격자다");
        assert!(!needs_source(MirrorKind::Grid, false, false));
    }
}
