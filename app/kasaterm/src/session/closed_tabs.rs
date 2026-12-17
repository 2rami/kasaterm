//! 탭 닫기의 되살리기 — 닫는 탭을 숨긴 칸으로 떼어 칸 닫기와 같은 기록·유예(`closed_pane_grace`)를 태우고, 되살리면 원래
//! 칸의 그 자리 탭으로 돌려놓는다.
//!
//! 예전 탭 닫기는 기록 없이 PTY 를 바로 놓아, 칸·방과 달리 실수로 닫은 탭의 학생·명령을 되찾을 길이 없었다(폰 「탭 닫기 ·
//! 되돌리기」, 2026-12-17). 숨긴 칸으로 떼는 것은 칸 닫기의 유예·만료·⌘⇧T·되살리기 목록이 칸 번호 = PTY 번호를 전제로
//! 짜여 있어서다 — 탭만을 위한 두 번째 길을 만들지 않는다.
use super::*;

impl App {
    /// 사람이 닫는 탭 닫기. 셸 없는 탭(미리보기·웹)·거울·라이트·칸의 마지막 탭은 `close_tab` 그대로다.
    pub(crate) fn close_tab_undoable(&mut self, outer: &str, idx: usize) {
        let Some(pid) = self.undoable_tab(outer, idx) else { return self.close_tab(outer, idx) };
        let window = self.window_of_pane(outer).unwrap_or(self.active_window);
        let focus = self.ws.lock().unwrap().active_pane.clone();
        let Some((hidden, Some(home))) = self.lift_tab_into_own_pane(outer, idx) else {
            return self.close_tab(outer, idx);
        };
        debug_assert_eq!(hidden, pid);
        self.ws.lock().unwrap().active_pane =
            Some(focus.filter(|f| f != outer && *f != hidden).unwrap_or_else(|| home.clone()));
        let before: HashSet<u64> = self.closed_panes.iter().map(|c| c.ui_id).collect();
        self.record_closed_pane(&hidden, true, false, None);
        match self.closed_panes.iter_mut().find(|c| !before.contains(&c.ui_id)) {
            Some(record) => {
                record.tab_home = Some((home.clone(), idx));
                record.neighbor = Some(home);
                record.window = window;
                self.close_grace_input(&hidden, true);
                self.notify_source_closed(&hidden);
                self.cancel_restore_pane(&hidden);
            }
            None => self.kill_hidden_pane(&hidden),
        }
        self.settle_tab_change();
    }

    /// 탭 기록이면 돌아갈 칸에 탭으로 되살린다. 그 칸이 사라졌으면 기록을 그대로 돌려줘 칸 되살리기(이웃 옆)로 넘긴다.
    pub(super) fn reopen_tab(&mut self, c: crate::ClosedPane) -> Option<crate::ClosedPane> {
        let Some((home, at)) = c.tab_home.clone() else { return Some(c) };
        let has_home = self.ws.lock().unwrap().panes.get(&home).is_some_and(|p| !p.tabs.is_empty());
        let Some(window) = self.window_of_pane(&home).filter(|_| has_home) else { return Some(c) };
        let id = if c.alive && self.pty.contains_key(&c.pane_id) {
            self.close_grace_input(&c.pane_id, false);
            c.pane_id.clone()
        } else {
            let (cols, rows) = self.window_cells();
            let Some(id) = self.restore_leaf(&c.rec, cols, rows, None) else {
                self.closed_panes.push(c);
                self.set_toast("되살리지 못했어요. 닫힘 기록은 보관했어요".into());
                return None;
            };
            id
        };
        if window != self.active_window && window < self.windows.len() {
            self.switch_window(window);
        }
        {
            let mut ws = self.ws.lock().unwrap();
            let tabs = adoptable_tabs(ws.panes.remove(&id).map(|p| p.tabs).unwrap_or_default(), &id);
            if let Some(dst) = ws.panes.get_mut(&home) {
                for (n, tab) in tabs.into_iter().enumerate() {
                    crate::pane_tabs::insert_tab_at(dst, tab, at + n);
                }
            }
            ws.rebuild_pid_map();
            ws.active_pane = Some(home.clone());
        }
        self.settle_tab_change();
        eprintln!("[reopen] {} → {home} 탭 되살림", c.pane_id);
        None
    }

    /// 닫힘 기록으로 뗄 수 있는 탭이면 그 PTY 번호. 떼어 낸 칸의 번호가 PTY 번호와 같아야 기록·유예가 그 PTY 를 가리킨다.
    fn undoable_tab(&self, outer: &str, idx: usize) -> Option<String> {
        if self.lite {
            return None;
        }
        let pid = {
            let ws = self.ws.lock().unwrap();
            let tab = ws.panes.get(outer).filter(|p| p.tabs.len() > 1)?.tabs.get(idx).filter(|t| t.term().is_some())?;
            match &tab.pid {
                Some(pid) => pid.clone(),
                None if idx == 0 => outer.to_string(),
                None => return None,
            }
        };
        let names_cell = idx == 0 && pid == outer;
        ((names_cell || self.leaf_id_free(&pid)) && self.can_record_close(&pid)).then_some(pid)
    }

    fn settle_tab_change(&mut self) {
        self.handoff_ime_to_active_surface();
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        self.session_touched = true;
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

/// 되살린 칸의 탭들을 다른 칸에 옮겨 심을 꼴로. 갓 띄운 PTY 는 첫 화면 전이라 칸 항목이 없을 수 있고, 첫 탭은 번호 없이
/// 칸 번호로 PTY 를 가리키기도 한다 — 옮긴 뒤엔 칸 번호가 달라지므로 PTY 번호를 탭에 박는다.
fn adoptable_tabs(mut tabs: Vec<crate::PaneTab>, id: &str) -> Vec<crate::PaneTab> {
    if tabs.is_empty() {
        tabs.push(crate::PaneTab::default());
    }
    for tab in tabs.iter_mut().filter(|t| t.pid.is_none() && t.term().is_some()) {
        tab.pid = Some(id.to_string());
    }
    tabs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_pty_without_a_cell_becomes_its_own_tab() {
        let tabs = adoptable_tabs(Vec::new(), "%7");
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].pid.as_deref(), Some("%7"));
    }

    #[test]
    fn an_unnamed_shell_tab_keeps_pointing_at_its_pty_after_moving() {
        let named = crate::PaneTab { pid: Some("%3".into()), ..Default::default() };
        let tabs = adoptable_tabs(vec![crate::PaneTab::default(), named], "%7");
        assert_eq!(tabs[0].pid.as_deref(), Some("%7"));
        assert_eq!(tabs[1].pid.as_deref(), Some("%3"));
    }
}
