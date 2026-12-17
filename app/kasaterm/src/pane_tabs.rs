use super::*;
use anyhow::Context;
use kasa_socket::backend::TabPlacement;

type TabRect = (String, usize, (f32, f32, f32, f32));

fn strip_slot(rects: &[TabRect], (x, y): (f32, f32)) -> Option<(&str, usize)> {
    let across: Vec<_> = rects.iter().filter(|(_, _, (_, top, _, height))| {
        y >= *top && y < top + height
    }).collect();
    let (pane, _, _) = across.iter().copied().find(|(_, _, (left, _, width, _))| {
        x >= *left && x < left + width
    }).or_else(|| across.windows(2).find(|pair| {
        let [(prev, _, (left, _, width, _)), (next, _, (right, ..))] = pair else { return false };
        prev == next && x >= left + width && x < *right
    }).map(|pair| pair[0]))?;
    rects.iter().filter(|(id, _, _)| id == pane)
        .map(|(_, index, (left, _, width, _))| (*index, x >= left + width / 2.0))
        .find_map(|(index, passed)| (!passed).then_some((pane.as_str(), index)))
        .or_else(|| rects.iter().rev().find(|(id, _, _)| id == pane)
            .map(|(_, index, _)| (pane.as_str(), index + 1)))
}

pub(crate) fn insert_tab_at(dst: &mut PaneState, tab: PaneTab, slot: usize) {
    let slot = slot.min(dst.tabs.len());
    dst.tabs.insert(slot, tab);
    dst.active_tab = slot;
    dst.dirty = true;
}

impl App {
    pub(crate) fn tab_strip_slot(&self) -> Option<(String, usize)> {
        strip_slot(&self.pane_tab_rects, self.cursor_px)
            .map(|(pane, slot)| (pane.to_string(), slot))
    }

    /// 그 탭의 PTY 번호. 첫 탭은 번호를 따로 안 들기도 한다 — 그때는 칸 번호가 곧 그 PTY 다.
    pub(crate) fn tab_pty(&self, outer: &str, index: usize) -> Option<String> {
        let ws = self.ws.lock().unwrap();
        ws.panes.get(outer)?.tabs.get(index).map(|tab| tab.pid.clone().unwrap_or_else(|| outer.to_string()))
    }

    pub(crate) fn restore_tab_drag_layout(&mut self) {
        self.drag_live_applied = None;
        if let Some(original) = self.drag_orig_layout.take() {
            self.pty_layout = Some(original);
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
        }
    }

    pub(crate) fn commit_tab_drop(&mut self, src: &str, from: usize, dst: &str, slot: Option<usize>) {
        self.restore_tab_drag_layout();
        if self.remote_view_of_window(self.active_window).is_some() {
            let pid = |outer: &str, index: usize| self.tab_pty(outer, index);
            let endpoints = pid(src, from).zip(slot.and_then(|at| pid(dst, at)).or_else(|| pid(dst, 0)))
                .map(|(source, anchor)| (source, anchor, slot.is_none_or(|at| pid(dst, at).is_none())));
            if let Some((source, anchor, append)) = endpoints {
                if source == anchor && !append {
                    let _ = self.reveal_pane_tab(&source);
                    return;
                }
                match self.queue_origin_tabs(std::slice::from_ref(&source), &anchor, append) {
                    Ok(()) => {
                        let _ = self.reveal_pane_tab(&source);
                        return;
                    }
                    Err(error) => self.set_toast(format!("탭을 놓지 못했어요 — {error}")),
                }
            } else {
                self.set_toast("탭을 놓지 못했어요 — 탭이나 놓을 칸이 사라졌어요".into());
            }
            return;
        }
        if let Err(error) = self.apply_tab_slot(src, from, dst, slot, true) {
            self.set_toast(format!("탭을 놓지 못했어요 — {error}"));
        }
    }

    /// 거울 방에서 탭을 칸 옆에 놓았다 — 원본 기기에서 그 탭을 꺼내 그 칸의 그 방향에 세운다. 제 칸 옆이면
    /// 남는 탭을 겨눈다: 들어낼 탭 자신을 겨누면 원본이 「자기 옆」이라 거절한다.
    pub(crate) fn lift_origin_tab(&mut self, outer: &str, index: usize, target: &str, zone: DropZone) {
        let source = self.tab_pty(outer, index);
        let tabs = self.ws.lock().unwrap().panes.get(target).map_or(0, |pane| pane.tabs.len());
        let anchor = (0..tabs).filter_map(|i| self.tab_pty(target, i)).find(|pid| Some(pid) != source.as_ref());
        let (Some(source), Some(anchor)) = (source, anchor) else {
            self.set_toast("탭을 꺼내지 못했어요 — 탭이나 놓을 칸이 사라졌어요".into());
            return;
        };
        let (source, anchor) = (self.drag_endpoint_for_pid(&source), self.drag_endpoint_for_pid(&anchor));
        self.route_tab_lift(source, anchor, zone);
    }

    /// 거울 방에서 칸을 통째로 다른 칸 가운데에 놓았다 — 원본에서 그 칸의 탭을 차례로 대상 칸 끝에 붙인다.
    pub(crate) fn merge_origin_pane(&mut self, src: &str, dst: &str) {
        let tabs = self.ws.lock().unwrap().panes.get(src).map_or(0, |pane| pane.tabs.len());
        let sources: Vec<String> = (0..tabs).filter_map(|index| self.tab_pty(src, index)).collect();
        let result = match self.tab_pty(dst, 0) {
            Some(anchor) if !sources.is_empty() => self.queue_origin_tabs(&sources, &anchor, true),
            _ => Err(anyhow::anyhow!("칸이 사라졌어요")),
        };
        if let Err(error) = result {
            self.set_toast(format!("칸을 탭으로 합치지 못했어요 — {error}"));
        }
    }

    /// 원본 기기에서 탭들을 차례로 `anchor` 앞(또는 그 칸 끝)에 놓는다. 하나라도 거절되면 거기서 멈추고 알린다.
    fn queue_origin_tabs(&self, sources: &[String], anchor: &str, append: bool) -> Result<()> {
        let anchor_info = kasa_remote::remote::remote_info(anchor).context("도착 탭의 연결을 확인하고 있어요")?;
        let anchor_key = kasa_remote::remote::remote_surface_key(anchor).context("도착 탭을 확인하고 있어요")?;
        let placements = sources.iter().map(|source| {
            let source_info = kasa_remote::remote::remote_info(source).context("출발 탭의 연결을 확인하고 있어요")?;
            if !source_info.view || !anchor_info.view
                || !kasa_device::machines::same_machine_bases(&source_info.base, &anchor_info.base) {
                anyhow::bail!("같은 원본 기기의 탭에 놓아 주세요");
            }
            Ok(TabPlacement {
                source: source_info.remote_id,
                source_key: kasa_remote::remote::remote_surface_key(source).context("출발 탭을 확인하고 있어요")?,
                anchor: anchor_info.remote_id.clone(),
                anchor_key: anchor_key.clone(),
                append,
            })
        }).collect::<Result<Vec<_>>>()?;
        let base = anchor_info.base;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = placements.into_iter().try_for_each(|placement| {
                serde_json::to_value(placement).map_err(anyhow::Error::from)
                    .and_then(|params| kasa_remote::remote::remote_cmd(&base, "surface.place_tab", params))
                    .map(drop)
            });
            match result {
                Ok(()) => kasa_device::machines::poke(),
                Err(error) => {
                    let _ = proxy.send_event(UserEvent::SocketToast(format!("원격 탭을 놓지 못했어요 — {error}")));
                }
            }
        });
        Ok(())
    }

    pub(crate) fn place_origin_tab(&mut self, placement: &TabPlacement) -> Result<()> {
        let valid = |pid: &str, key: &str| {
            self.pty.contains_key(pid) && !kasa_remote::remote::is_remote_pane(pid)
                && kasa_collab::surface_keys::get(pid).as_deref() == Some(key)
        };
        if !valid(&placement.source, &placement.source_key)
            || !valid(&placement.anchor, &placement.anchor_key) {
            anyhow::bail!("원본 탭이 바뀌었어요. 다시 끌어 주세요");
        }
        let ((source, from), (anchor, at)) = {
            let ws = self.ws.lock().unwrap();
            let find = |pid: &str| {
                let outer = ws.outer_for_pty(pid)?;
                let index = ws.panes.get(&outer)?.tabs.iter().position(|tab| {
                    tab.pid.as_deref().unwrap_or(&outer) == pid
                })?;
                Some((outer, index))
            };
            find(&placement.source).zip(find(&placement.anchor))
                .context("원본 배치에서 탭을 찾지 못했어요")?
        };
        self.apply_tab_slot(&source, from, &anchor, (!placement.append).then_some(at), false)
    }

    fn apply_tab_slot(&mut self, src: &str, from: usize, dst: &str, slot: Option<usize>, select: bool) -> Result<()> {
        self.ensure_user_mutation_target(src, crate::internal_room::InternalMutation::Merge)?;
        self.ensure_user_mutation_target(dst, crate::internal_room::InternalMutation::Merge)?;
        let room = self.window_of_pane(src).context("출발 칸이 사라졌어요")?;
        if self.window_of_pane(dst) != Some(room) {
            anyhow::bail!("도착 칸의 방이 바뀌었어요");
        }
        let empty = {
            let mut ws = self.ws.lock().unwrap();
            let dst_len = ws.panes.get(dst).context("도착 칸이 사라졌어요")?.tabs.len();
            let at = slot.unwrap_or(dst_len).min(dst_len);
            let source = ws.panes.get_mut(src).context("출발 칸이 사라졌어요")?;
            if from >= source.tabs.len() {
                anyhow::bail!("출발 탭이 사라졌어요");
            }
            let mut tab = source.tabs.remove(from);
            if src == dst {
                insert_tab_at(source, tab, at - usize::from(at > from));
                false
            } else {
                source.active_tab = (source.active_tab - usize::from(from < source.active_tab))
                    .min(source.tabs.len().saturating_sub(1));
                source.dirty = true;
                let empty = source.tabs.is_empty();
                if tab.pid.is_none() && tab.term().is_some() && self.pty.contains_key(src) {
                    tab.pid = Some(src.to_string());
                }
                let dest = ws.panes.get_mut(dst).unwrap();
                insert_tab_at(dest, tab, at);
                ws.rebuild_pid_map();
                empty
            }
        };
        if empty {
            if room == self.active_window {
                self.collapse_layout_only(src);
            } else {
                if let Some(tree) = self.windows.get_mut(room).and_then(Option::as_mut) {
                    tree.remove_leaf(src);
                }
                self.ws.lock().unwrap().panes.remove(src);
            }
        }
        if room == self.active_window {
            if select {
                self.ws.lock().unwrap().active_pane = Some(dst.to_string());
            }
            self.handoff_ime_to_active_surface();
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
        }
        self.publish_pty_layout();
        self.publish_layout_feed();
        self.session_touched = true;
        self.chrome_dirty = true;
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_strip_uses_tab_midpoints_with_overflow() {
        let rects = [
            ("%1".into(), 2, (40.0, 10.0, 20.0, 18.0)),
            ("%1".into(), 3, (62.0, 10.0, 20.0, 18.0)),
            ("%2".into(), 0, (120.0, 10.0, 30.0, 18.0)),
        ];
        assert_eq!(strip_slot(&rects, (42.0, 13.0)), Some(("%1", 2)));
        assert_eq!(strip_slot(&rects, (56.0, 13.0)), Some(("%1", 3)));
        assert_eq!(strip_slot(&rects, (61.0, 13.0)), Some(("%1", 3)));
        assert_eq!(strip_slot(&rects, (100.0, 13.0)), None);
        assert_eq!(strip_slot(&rects, (77.0, 13.0)), Some(("%1", 4)));
        assert_eq!(strip_slot(&rects, (125.0, 13.0)), Some(("%2", 0)));
        assert_eq!(strip_slot(&rects, (125.0, 35.0)), None);
    }
}
