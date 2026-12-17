//! 방째 닫기의 되살리기 — 칸마다 닫힘 기록을 남기고 방 배치를 함께 묶어 두었다가, 하나를 되살리면 그 방을 다시 세운다.
//!
//! 예전 방 닫기는 기록 없이 프로세스를 바로 놓아, 실수로 닫은 방의 학생·명령을 되찾을 길이 없었다(폰 「방 닫기 ·
//! 되돌리기」, 2026-12-17). 칸 닫기와 같은 유예(`closed_pane_grace`)·같은 스택을 써서 ⌘⇧T·되살리기 목록·폰 되돌리기가
//! 한 길로 방을 돌려받는다.
use super::*;

impl App {
    /// 사람이 닫는 방 닫기(사이드바·확인 카드·소켓·폰). 이사·빈 셸 정리처럼 칸이 다른 데로 갔거나 기록이 따로 있는 닫기는
    /// `close_window` 그대로다.
    pub(crate) fn close_room_undoable(&mut self, idx: usize) -> Result<()> {
        if self.lite || self.tmux.is_some() || self.internal_room_kind_at(idx).is_some() {
            return self.close_window(idx);
        }
        // 거절될 닫기면 기록부터 남기지 않는다 — 방은 그대로인데 칸 입력만 막힌다.
        anyhow::ensure!(idx < self.windows.len(), "no such window: {idx}");
        anyhow::ensure!(self.user_room_count() > 1, "cannot close the last user window");
        let layout = if idx == self.active_window { self.pty_layout.clone() } else { self.windows[idx].clone() };
        let Some(layout) = layout else { return self.close_window(idx) };
        let room = Arc::new(crate::ClosedRoom {
            key: crate::ClosedPane::next_ui_id(),
            layout: layout.clone(),
            name: self.window_name_override.get(&idx).cloned(),
            index: idx,
        });
        let before: HashSet<u64> = self.closed_panes.iter().map(|c| c.ui_id).collect();
        let leaves: Vec<String> = layout.leaves().into_iter().map(str::to_owned).collect();
        for leaf in &leaves {
            self.record_closed_pane(leaf, true, false, None);
        }
        let mut kept = HashSet::new();
        for c in self.closed_panes.iter_mut().filter(|c| !before.contains(&c.ui_id)) {
            c.room = Some(room.clone());
            kept.insert(c.pane_id.clone());
        }
        for leaf in leaves.iter().filter(|leaf| kept.contains(*leaf)) {
            self.close_grace_input(leaf, true);
            self.pane_opener.remove(leaf);
        }
        self.remove_window(idx, &kept)
    }

    /// 같은 방 기록을 모두 모아 닫을 때의 배치로 방을 세운다. 유예 안이면 그 프로세스를 다시 붙이고, 지났으면 기록으로 새로 띄운다.
    pub(super) fn reopen_room(&mut self, room: Arc<crate::ClosedRoom>, first: crate::ClosedPane) {
        let mut records = vec![first];
        let mut i = 0;
        while i < self.closed_panes.len() {
            if self.closed_panes[i].room.as_ref().is_some_and(|r| r.key == room.key) {
                records.push(self.closed_panes.remove(i));
            } else {
                i += 1;
            }
        }
        if self.internal_room_active_any() && !self.return_from_active_internal_room() {
            self.closed_panes.extend(records);
            return;
        }
        let (tree, placed) = self.revive_room_leaves(&room.layout, records);
        let (Some(tree), Some(focus)) = (tree, placed.first().cloned()) else {
            self.set_toast("방을 되살리지 못했어요. 닫힘 기록은 보관했어요".into());
            return;
        };
        self.prepare_new_window();
        let at = self.active_window;
        self.pty_layout = Some(tree);
        if let Some(name) = &room.name {
            self.window_name_override.insert(at, name.clone());
        }
        {
            let mut ws = self.ws.lock().unwrap();
            for id in &placed {
                if let Some(pane) = ws.panes.get_mut(id) {
                    pane.dirty = true;
                }
            }
            ws.active_pane = Some(focus);
        }
        if room.index < at {
            self.reorder_window(at, room.index);
        }
        self.handoff_ime_to_active_surface();
        self.session_touched = true;
        self.chrome_dirty = true;
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 방 배치의 leaf 마다 칸을 되살린다. 못 살린 칸의 기록은 방에서 떼어 홀로 돌려놓는다.
    fn revive_room_leaves(
        &mut self,
        layout: &kasa_pty::PtyLayout,
        mut records: Vec<crate::ClosedPane>,
    ) -> (Option<kasa_pty::PtyLayout>, Vec<String>) {
        let (cols, rows) = self.window_cells();
        let mut revived = Vec::new();
        for leaf in layout.leaves().into_iter().map(str::to_owned) {
            let id = match records.iter().position(|c| c.pane_id == leaf).map(|at| records.remove(at)) {
                Some(c) if c.alive && self.pty.contains_key(&c.pane_id) => {
                    self.close_grace_input(&c.pane_id, false);
                    Some(c.pane_id)
                }
                Some(mut c) => self.restore_leaf(&c.rec, cols, rows, None).or_else(|| {
                    c.room = None;
                    self.closed_panes.push(c);
                    None
                }),
                None => None,
            };
            revived.push((leaf, id));
        }
        for mut c in records {
            c.room = None;
            self.closed_panes.push(c);
        }
        let placed = revived.iter().filter_map(|(_, id)| id.clone()).collect();
        (rebuild_room_layout(layout, &revived), placed)
    }
}

/// 닫을 때의 배치에 되살린 번호를 끼운다(못 살린 leaf 는 뺀다). 다 못 살렸으면 None.
/// 새로 띄운 칸이 아직 안 거친 leaf 의 옛 번호를 물려받을 수 있어, 자리 이름부터 갈아 두고 바꾼다 — 그냥 바꾸면 엉뚱한 leaf 가 바뀐다.
fn rebuild_room_layout(layout: &kasa_pty::PtyLayout, revived: &[(String, Option<String>)]) -> Option<kasa_pty::PtyLayout> {
    let mut tree = layout.clone();
    let slot = |n: usize| format!("\u{0}room-slot-{n}");
    for (n, (leaf, _)) in revived.iter().enumerate() {
        tree.replace_leaf(leaf, kasa_pty::PtyLayout::single(slot(n)));
    }
    let mut alive = 0;
    for (n, (_, id)) in revived.iter().enumerate() {
        match id {
            Some(id) => {
                tree.replace_leaf(&slot(n), kasa_pty::PtyLayout::single(id.clone()));
                alive += 1;
            }
            None if tree.leaves().len() > 1 => {
                tree.remove_leaf(&slot(n));
            }
            None => return None,
        }
    }
    (alive > 0).then_some(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_pty::{PtyLayout, SplitDir};

    fn split(a: PtyLayout, b: PtyLayout) -> PtyLayout {
        PtyLayout::Split { dir: SplitDir::Horizontal, ratio: 0.5, a: Box::new(a), b: Box::new(b) }
    }

    #[test]
    fn a_reused_number_lands_in_its_own_slot() {
        let room = split(PtyLayout::single("%1"), split(PtyLayout::single("%2"), PtyLayout::single("%3")));
        let revived = [("%1".into(), Some("%3".into())), ("%2".into(), None), ("%3".into(), Some("%7".into()))];
        let tree = rebuild_room_layout(&room, &revived).unwrap();
        assert_eq!(tree.leaves(), ["%3", "%7"], "the dead leaf drops and %1's new %3 is not renamed again");
    }

    #[test]
    fn nothing_revived_means_no_room() {
        let room = split(PtyLayout::single("%1"), PtyLayout::single("%2"));
        assert!(rebuild_room_layout(&room, &[("%1".into(), None), ("%2".into(), None)]).is_none());
        let lone = PtyLayout::single("%4");
        assert_eq!(rebuild_room_layout(&lone, &[("%4".into(), Some("%4".into()))]).unwrap().leaves(), ["%4"]);
    }
}
