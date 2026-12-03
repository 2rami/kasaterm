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

fn insert_tab_at(dst: &mut PaneState, tab: PaneTab, slot: usize) {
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
            let endpoints = {
                let ws = self.ws.lock().unwrap();
                let pid = |outer: &str, index: usize| {
                    ws.panes.get(outer)?.tabs.get(index)
                        .map(|tab| tab.pid.clone().unwrap_or_else(|| outer.to_string()))
                };
                pid(src, from).zip(slot.and_then(|at| pid(dst, at)).or_else(|| pid(dst, 0)))
                    .map(|(source, anchor)| (source, anchor, slot.is_none_or(|at| pid(dst, at).is_none())))
            };
            if let Some((source, anchor, append)) = endpoints {
                if source == anchor && !append {
                    let _ = self.reveal_pane_tab(&source);
                    return;
                }
                match self.queue_origin_tab(&source, &anchor, append) {
                    Ok(()) => {
                        let _ = self.reveal_pane_tab(&source);
                        return;
                    }
                    Err(error) => self.set_toast(format!("탭을 놓지 못했어요 — {error}")),
                }
            }
            return;
        }
        if let Err(error) = self.apply_tab_slot(src, from, dst, slot, true) {
            self.set_toast(format!("탭을 놓지 못했어요 — {error}"));
        }
    }

    fn queue_origin_tab(&self, source: &str, anchor: &str, append: bool) -> Result<()> {
        let source_info = kasa_remote::remote::remote_info(source).context("출발 탭의 연결을 확인하고 있어요")?;
        let anchor_info = kasa_remote::remote::remote_info(anchor).context("도착 탭의 연결을 확인하고 있어요")?;
        if !source_info.view || !anchor_info.view
            || !kasa_device::machines::same_machine_bases(&source_info.base, &anchor_info.base) {
            anyhow::bail!("같은 원본 기기의 탭에 놓아 주세요");
        }
        let placement = TabPlacement {
            source: source_info.remote_id,
            source_key: kasa_remote::remote::remote_surface_key(source).context("출발 탭을 확인하고 있어요")?,
            anchor: anchor_info.remote_id,
            anchor_key: kasa_remote::remote::remote_surface_key(anchor).context("도착 탭을 확인하고 있어요")?,
            append,
        };
        let base = source_info.base;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = serde_json::to_value(placement).map_err(anyhow::Error::from)
                .and_then(|params| kasa_remote::remote::remote_cmd(&base, "surface.place_tab", params));
            match result {
                Ok(_) => kasa_device::machines::poke(),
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
        self.ensure_user_mutation_target(src, crate::settings_room::SettingsMutation::Merge)?;
        self.ensure_user_mutation_target(dst, crate::settings_room::SettingsMutation::Merge)?;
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
