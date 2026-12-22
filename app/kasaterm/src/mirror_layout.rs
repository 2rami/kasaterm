//! 방 배치 채널의 GUI 쪽 — 원본이면 이 기계의 트리를 싣고, 거울이면 받은 트리를 보기 창에
//! 그대로 앉힌다(`kasa_wire::layout_feed`·`layout_watch`). 좌표에서 트리를 되짓는
//! `sync_remote_view_layouts` 는 채널이 없는 이전 버전 원본용으로만 남는다.
use super::*;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

/// 원본 트리에서 이쪽이 비추는 칸만 남기고 번호를 이쪽 leaf 로 바꾼다. 못 비추는 칸(원본의
/// 거울, 아직 못 앉힌 새 칸)은 빠지고 그 형제가 자리를 채운다.
fn project(
    tree: &kasa_pty::PtyLayout,
    map: &mut impl FnMut(&str) -> Option<String>,
) -> Option<kasa_pty::PtyLayout> {
    match tree {
        kasa_pty::PtyLayout::Leaf { pane_id } => map(pane_id).map(kasa_pty::PtyLayout::single),
        kasa_pty::PtyLayout::Split { dir, ratio, a, b } => match (project(a, map), project(b, map)) {
            (Some(a), Some(b)) => Some(kasa_pty::PtyLayout::Split {
                dir: *dir,
                ratio: *ratio,
                a: Box::new(a),
                b: Box::new(b),
            }),
            (one, None) | (None, one) => one,
        },
    }
}

/// 모양·축·leaf 가 같고 비율이 사실상 같다.
fn same_layout(a: &kasa_pty::PtyLayout, b: &kasa_pty::PtyLayout) -> bool {
    use kasa_pty::PtyLayout::{Leaf, Split};
    match (a, b) {
        (Leaf { pane_id: x }, Leaf { pane_id: y }) => x == y,
        (Split { dir: d1, ratio: r1, a: a1, b: b1 }, Split { dir: d2, ratio: r2, a: a2, b: b2 }) => {
            d1 == d2 && (r1 - r2).abs() < 0.0005 && same_layout(a1, a2) && same_layout(b1, b2)
        }
        _ => false,
    }
}

/// leaf 에 든 PTY 번호들 — 탭을 빼낸 자리는 leaf 번호와 PTY 번호가 다르다.
pub(crate) fn leaf_ptys(ws: &Workspace, leaf: &str) -> Vec<String> {
    let ids: Vec<String> = ws.panes.get(leaf)
        .map(|pane| pane.tabs.iter().filter_map(|tab| {
            tab.pid.clone().or_else(|| tab.term().is_some().then(|| leaf.to_string()))
        }).collect())
        .unwrap_or_default();
    if ids.is_empty() { vec![leaf.to_string()] } else { ids }
}

/// 원본 leaf 에 든 PTY 번호들. 옛 원본이 `members` 를 비웠으면 leaf 번호 하나.
fn source_ptys<'a>(room: &'a kasa_wire::layout_feed::Room, leaf: &'a str) -> Vec<&'a str> {
    match room.members.get(leaf) {
        Some(ids) if !ids.is_empty() => ids.iter().map(String::as_str).collect(),
        _ => vec![leaf],
    }
}

type ViewTabs = HashMap<String, (String, String)>;

fn ordered_view_groups(
    room: &kasa_wire::layout_feed::Room,
    viewers: &ViewTabs,
) -> Option<Vec<(String, Vec<String>)>> {
    let mut groups = Vec::new();
    let mut seen = HashSet::new();
    for leaf in room.tree.leaves() {
        let ids = source_ptys(room, leaf).into_iter().filter_map(|id| {
            viewers.get(id).filter(|_| seen.insert(id)).map(|(_, pid)| pid.clone())
        }).collect::<Vec<_>>();
        if !ids.is_empty() {
            groups.push((leaf.to_string(), ids));
        }
    }
    (seen.len() == viewers.len()).then_some(groups)
}

thread_local! {
    /// 창마다 마지막으로 맞춘 `(받은 배치, 이쪽 구성)` 지문. 같으면 다시 안 맞춘다 — 이쪽에서
    /// 옮긴 것이 원본에 닿기 전에 옛 배치로 되돌리지 않게.
    static APPLIED: std::cell::RefCell<HashMap<usize, u64>> = Default::default();
}

/// 다음 맞추기가 받은 배치를 지문과 상관없이 다시 앉히게 한다 — 이쪽에서 칸을 옮기거나 미리보기를
/// 거둔 뒤에는 같은 배치라도 정본으로 다시 맞춰야 한다.
pub(crate) fn forget_applied_views() {
    APPLIED.with(|a| a.borrow_mut().clear());
}

impl App {
    /// 원본 쪽: 방마다 트리를 채널에 싣는다. 바뀐 것만 나가니 매 루프 부른다 — 분할선 끌기처럼
    /// `publish_pty_layout` 을 안 거치는 변경도 여기서 잡힌다.
    pub(crate) fn publish_layout_feed(&self) {
        if self.tmux.is_some() {
            return;
        }
        let ws = self.ws.lock().unwrap();
        let rooms = self.windows.iter().enumerate().filter_map(|(window, slot)| {
            let tree = if window == self.active_window { self.pty_layout.as_ref() } else { slot.as_ref() }?;
            let members = tree.leaves().into_iter()
                .map(|leaf| (leaf.to_string(), leaf_ptys(&ws, leaf)))
                .collect();
            Some(kasa_wire::layout_feed::Room { window, tree: tree.clone(), members })
        }).collect();
        drop(ws);
        kasa_wire::layout_feed::publish(rooms);
    }

    /// 보기 창과 그 기계의 base.
    fn view_window_bases(&self) -> Vec<(usize, String)> {
        (0..self.windows.len()).filter_map(|i| {
            let (label, _) = self.remote_view_of_window(i)?;
            Some((i, kasa_device::machines::find(&label)?.base))
        }).collect()
    }

    /// 보기 창이 있는 기계에만 채널을 붙여 둔다.
    pub(crate) fn watch_view_machines(&self) {
        if self.tmux.is_some() {
            return;
        }
        let mut bases: Vec<String> = self.view_window_bases().into_iter().map(|(_, base)| base).collect();
        bases.sort();
        bases.dedup();
        kasa_remote::layout_watch::retain(&bases);
    }

    /// 채널에 새 배치가 왔으면 맞춘다 — 매 루프.
    pub(crate) fn poll_layout_watch(&mut self) {
        static SEEN: AtomicU64 = AtomicU64::new(u64::MAX);
        let now = kasa_remote::layout_watch::generation();
        if SEEN.swap(now, Ordering::Relaxed) != now {
            self.apply_remote_view_trees();
        }
    }

    /// 보기 창마다 원본 방 트리를 앉힌다. 채널이 산 기계의 창 번호를 돌려준다 — 좌표
    /// 폴링은 그 창을 건너뛴다.
    pub(crate) fn apply_remote_view_trees(&mut self) -> HashSet<usize> {
        let mut live = HashSet::new();
        let (mut changed_active, mut changed_any) = (false, false);
        for (i, base) in self.view_window_bases() {
            if !kasa_remote::layout_watch::is_live(&base) {
                continue;
            }
            live.insert(i);
            let Some((stamp, rooms)) = kasa_remote::layout_watch::settled(&base) else { continue };
            if self.apply_view_tab_groups(i, &base, &rooms) {
                changed_any = true;
                changed_active |= i == self.active_window;
            }
            let Some((fresh, shape)) = self.project_source_room(i, &base, &rooms) else { continue };
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (stamp, shape).hash(&mut hasher);
            let print = hasher.finish();
            if APPLIED.with(|a| a.borrow_mut().insert(i, print)) == Some(print) {
                continue;
            }
            let tree = if i == self.active_window { self.pty_layout.as_mut() }
                else { self.windows.get_mut(i).and_then(Option::as_mut) };
            let Some(tree) = tree else { continue };
            if same_layout(tree, &fresh) {
                continue;
            }
            *tree = fresh;
            changed_any = true;
            changed_active |= i == self.active_window;
        }
        if changed_active {
            let leaves = self.window_leaves(self.active_window);
            if self.zoomed_pane.as_ref().is_some_and(|z| !leaves.contains(z)) {
                self.zoomed_pane = None;
            }
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.handoff_ime_to_active_surface();
        }
        if changed_any {
            self.publish_pty_layout();
            self.session_touched = true;
            self.chrome_dirty = true;
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        live
    }

    fn apply_view_tab_groups(&mut self, window: usize, base: &str, rooms: &[kasa_wire::layout_feed::Room]) -> bool {
        let leaves = self.window_leaves(window);
        let Some(current) = ({
            let ws = self.ws.lock().unwrap();
            leaves.iter().map(|leaf| {
                let tabs = &ws.panes.get(leaf)?.tabs;
                Some((leaf.clone(), tabs.iter().map(|tab| tab.pid.as_ref().unwrap_or(leaf).clone()).collect::<Vec<_>>()))
            }).collect::<Option<HashMap<_, _>>>()
        }) else { return false };
        let mut viewers = ViewTabs::new();
        let mut owners = HashMap::new();
        for (outer, pids) in &current {
            for pid in pids {
                let Some(info) = kasa_remote::remote::remote_info(pid) else { return false };
                if !info.view || !kasa_device::machines::same_machine_bases(&info.base, base)
                    || viewers.insert(info.remote_id, (outer.clone(), pid.clone())).is_some() {
                    return false;
                }
                owners.insert(pid.clone(), outer.clone());
            }
        }
        if viewers.len() < 2 { return false; }
        let mut matches = rooms.iter().filter_map(|room| ordered_view_groups(room, &viewers).map(|groups| (room, groups)));
        let Some((room, groups)) = matches.next() else { return false };
        if matches.next().is_some() { return false; }
        if current.len() == groups.len() && groups.iter().all(|(_, pids)| {
            current.get(&owners[&pids[0]]) == Some(pids)
        }) {
            return false;
        }

        let mut used = HashSet::new();
        let mut projected = HashMap::new();
        let mut plan = Vec::new();
        for (source_leaf, pids) in groups {
            let preferred = viewers.get(&source_leaf).filter(|(_, pid)| pids.contains(pid))
                .map(|(outer, _)| outer);
            let outer = preferred.into_iter().chain(pids.iter().map(|pid| &owners[pid]))
                .find(|outer| !used.contains(*outer)).cloned()
                .unwrap_or_else(|| self.alloc_pane_id());
            used.insert(outer.clone());
            projected.insert(source_leaf, outer.clone());
            plan.push((outer, pids));
        }
        let Some(tree) = project(&room.tree, &mut |leaf| projected.get(leaf).cloned()) else { return false };
        let active = window == self.active_window;
        {
            let mut ws = self.ws.lock().unwrap();
            let focus_pid = ws.active_pane.as_ref().filter(|leaf| current.contains_key(*leaf))
                .map(|leaf| ws.active_tab_pid(leaf));
            let mut original = HashMap::new();
            let mut tabs = HashMap::new();
            let mut selected = HashSet::new();
            for leaf in leaves {
                let mut pane = ws.panes.remove(&leaf).unwrap();
                let old_tabs = std::mem::take(&mut pane.tabs);
                if let Some(pid) = current[&leaf].get(pane.active_tab) {
                    selected.insert(pid.clone());
                }
                for (pid, mut tab) in current[&leaf].iter().cloned().zip(old_tabs) {
                    tab.pid = Some(pid.clone());
                    tabs.insert(pid, tab);
                }
                original.insert(leaf, pane);
            }
            for (outer, pids) in plan {
                let mut pane = original.remove(&outer).unwrap_or_default();
                let keep = pids.iter().position(|pid| Some(pid) == focus_pid.as_ref());
                if active && keep.is_some() {
                    ws.active_pane = Some(outer.clone());
                }
                pane.active_tab = keep.or_else(|| pids.iter().position(|pid| selected.contains(pid))).unwrap_or(0);
                pane.tabs = pids.into_iter().map(|pid| tabs.remove(&pid).unwrap()).collect();
                pane.dirty = true;
                ws.panes.insert(outer, pane);
            }
            ws.rebuild_pid_map();
        }
        if active {
            self.pty_layout = Some(tree);
        } else {
            self.windows[window] = Some(tree);
        }
        true
    }

    /// `i` 번 보기 창에 앉힐 트리와, 그 판정에 쓴 이쪽 구성. 이쪽 leaf 가 원본 방 하나에
    /// 한 번씩 다 들어맞을 때만 — 연결 중인 새 칸(아직 원격 번호가 없다)이 있으면 기다린다.
    fn project_source_room(
        &self,
        i: usize,
        base: &str,
        rooms: &[kasa_wire::layout_feed::Room],
    ) -> Option<(kasa_pty::PtyLayout, Vec<(String, Vec<String>)>)> {
        let leaves = self.window_leaves(i);
        // 원격 조회는 ws 를 놓고 한다 — 링크 잠금과 순서가 엇갈리지 않게.
        let per_leaf: Vec<(String, Vec<String>)> = {
            let ws = self.ws.lock().unwrap();
            leaves.iter().map(|leaf| (leaf.clone(), leaf_ptys(&ws, leaf))).collect()
        };
        let mut owner: HashMap<String, String> = HashMap::new();
        let mut shape = Vec::with_capacity(per_leaf.len());
        for (leaf, ids) in per_leaf {
            let remote: Vec<String> = ids.iter()
                .filter_map(|id| kasa_remote::remote::remote_info(id))
                .filter(|info| kasa_device::machines::same_machine_bases(&info.base, base))
                .map(|info| info.remote_id)
                .collect();
            for id in &remote {
                owner.insert(id.clone(), leaf.clone());
            }
            shape.push((leaf, remote));
        }
        let touches = |room: &kasa_wire::layout_feed::Room| room.tree.leaves().iter()
            .any(|leaf| source_ptys(room, leaf).iter().any(|id| owner.contains_key(*id)));
        let mut hits = rooms.iter().filter(|room| touches(room));
        let room = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        let mut used: HashSet<String> = HashSet::new();
        let mut twice = false;
        let fresh = project(&room.tree, &mut |leaf| {
            let local = source_ptys(room, leaf).iter().find_map(|id| owner.get(*id)).cloned()?;
            twice |= !used.insert(local.clone());
            Some(local)
        })?;
        // 지문은 순서와 무관하게 — 이쪽에서 자리만 바꾼 것은 원본이 답할 때까지 둔다.
        shape.sort();
        (!twice && used.len() == leaves.len()).then_some((fresh, shape))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_pty::{PtyLayout, SplitDir};

    fn split(dir: SplitDir, ratio: f32, a: PtyLayout, b: PtyLayout) -> PtyLayout {
        PtyLayout::Split { dir, ratio, a: Box::new(a), b: Box::new(b) }
    }

    #[test]
    fn project_keeps_source_axis_and_drops_unmirrored_cells() {
        // 원본: 위가 %1|%2, 아래가 %3 — 가로선부터 자른 모양. 좌표로는 세로선부터 되짓던 것.
        let source = split(
            SplitDir::Vertical, 0.6,
            split(SplitDir::Horizontal, 0.3, PtyLayout::single("%1"), PtyLayout::single("%2")),
            PtyLayout::single("%3"),
        );
        let map = HashMap::from([("%1", "%10"), ("%2", "%20"), ("%3", "%30")]);
        let got = project(&source, &mut |id| map.get(id).map(|s| s.to_string())).unwrap();
        let want = split(
            SplitDir::Vertical, 0.6,
            split(SplitDir::Horizontal, 0.3, PtyLayout::single("%10"), PtyLayout::single("%20")),
            PtyLayout::single("%30"),
        );
        assert!(same_layout(&got, &want));
        // %2 를 안 비추면 %1 이 그 줄을 채운다.
        let partial = project(&source, &mut |id| (id != "%2").then(|| map[id].to_string())).unwrap();
        let want = split(SplitDir::Vertical, 0.6, PtyLayout::single("%10"), PtyLayout::single("%30"));
        assert!(same_layout(&partial, &want));
        assert!(project(&source, &mut |_| None).is_none());
    }

    #[test]
    fn tab_groups_follow_origin_order_even_when_the_outer_id_becomes_a_tab() {
        let room = kasa_wire::layout_feed::Room {
            window: 1,
            tree: PtyLayout::single("%1"),
            members: [("%1".into(), vec!["%3".into(), "%1".into(), "%2".into()])].into(),
        };
        let viewers = [
            ("%1".into(), ("%10".into(), "%10".into())),
            ("%2".into(), ("%10".into(), "%20".into())),
            ("%3".into(), ("%30".into(), "%30".into())),
        ].into();
        assert_eq!(ordered_view_groups(&room, &viewers), Some(vec![
            ("%1".into(), vec!["%30".into(), "%10".into(), "%20".into()]),
        ]));
        let mut split_room = room;
        split_room.tree = split(SplitDir::Vertical, 0.5, PtyLayout::single("%3"), PtyLayout::single("%1"));
        split_room.members.insert("%1".into(), vec!["%2".into(), "%1".into()]);
        assert_eq!(ordered_view_groups(&split_room, &viewers), Some(vec![
            ("%3".into(), vec!["%30".into()]),
            ("%1".into(), vec!["%20".into(), "%10".into()]),
        ]));
        split_room.tree = PtyLayout::single("%1");
        assert_eq!(ordered_view_groups(&split_room, &viewers), None);
    }

    #[test]
    fn same_layout_ignores_float_noise_but_not_axis() {
        let a = split(SplitDir::Horizontal, 0.5, PtyLayout::single("%1"), PtyLayout::single("%2"));
        let b = split(SplitDir::Horizontal, 0.5001, PtyLayout::single("%1"), PtyLayout::single("%2"));
        let c = split(SplitDir::Vertical, 0.5, PtyLayout::single("%1"), PtyLayout::single("%2"));
        assert!(same_layout(&a, &b));
        assert!(!same_layout(&a, &c));
    }
}
