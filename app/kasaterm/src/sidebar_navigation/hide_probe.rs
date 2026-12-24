use super::*;

const ON: &str = "검증 켜진 기기";
const OFF: &str = "검증 끊긴 기기";

fn machines() -> Vec<state::MachinesColMachine> {
    let on = device_probe::fixture_split(ON, 1, 3);
    let mut off = device_probe::fixture(OFF, 1);
    off.online = false;
    off.ago_secs = Some(7200);
    off.link.reason = "응답 없음".into();
    vec![on, off]
}

impl App {
    /// 격리 리그에서 다른 기기 숨기기를 실제 우클릭·메뉴 클릭으로 끝까지 밟는다 — 기기 숨기기·다시 보이기,
    /// 다른 기기 칸 숨기기·다시 보이기. 단계마다 JSON·캡처를 남긴다.
    pub(super) fn run_pending_sidebar_hide_probe(&mut self, event_loop: &ActiveEventLoop) {
        if !crate::verification_run() || !std::env::var("KASATERM_MACHINES").is_ok_and(|s| s == "[]") { return; }
        let Ok(folder) = std::env::var("KASATERM_AUTOHIDE_DIR") else { return };
        static STEP: std::sync::OnceLock<std::sync::Mutex<(Instant, usize, Vec<(String, Option<u32>)>)>> = std::sync::OnceLock::new();
        let mut step = STEP.get_or_init(|| std::sync::Mutex::new((Instant::now(), 0, Vec::new()))).lock().unwrap();
        self.info.machines_col.machines = machines();
        self.info.machines_col.last_refresh = Some(Instant::now());
        if step.1 > 11 || step.0.elapsed().as_millis() < if step.1 == 0 { 6500 } else { 900 } { return; }
        let Some(window) = self.window.as_ref().map(|w| w.id()) else { return };
        let restored = std::env::var_os("KASATERM_HIDE_RESTORE").is_some();
        let root = std::path::Path::new(&folder);
        let _ = std::fs::create_dir_all(root);
        let processes = |app: &Self| {
            let mut ids: Vec<_> = app.pty.iter().map(|(id, p)| (id.clone(), p.shell_pid())).collect();
            ids.sort();
            ids
        };
        let move_to = |app: &mut Self, point: (f32, f32)| {
            let scale = app.effective_scale();
            app.window_event(event_loop, window, WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new((point.0 * scale) as f64, (point.1 * scale) as f64),
            });
        };
        let click = |app: &mut Self, rect: Rect, button| {
            move_to(app, (rect.0 + rect.2 / 2.0, rect.1 + rect.3 / 2.0));
            for state in [ElementState::Pressed, ElementState::Released] {
                app.window_event(event_loop, window, WindowEvent::MouseInput { device_id: winit::event::DeviceId::dummy(), state, button });
            }
            app.chrome_dirty = true;
            app.render_frame();
        };
        let head = |app: &Self, label: &str| app.info.navigation.device_tabs.iter().find(|(k, _)| k == label).map(|(_, r)| *r);
        let hit_of = |app: &Self, want: &dyn Fn(&Action) -> bool| app.info.navigation.hits.iter().find(|(a, _)| want(a)).map(|(_, r)| *r);
        let menu_hide = |app: &Self| app.info.machines_col.btn_rects.iter()
            .find_map(|(b, r)| matches!(b, state::MachinesColBtn::HideDevice { .. }).then_some(*r));
        let shown = |app: &Self| devices::tab_keys(&app.info.navigation, &app.info.machines_col.machines);
        let cell = |app: &Self| hit_of(app, &|a| matches!(a, Action::Open { label, focus: Some(f), .. } if label == ON && f == "%device-probe-0"));
        let room_items = |app: &Self| app.info.navigation.room_menu_rects.iter().map(|(a, _)| *a).collect::<Vec<_>>();
        let mut checks = serde_json::Map::new();
        let mut check = |name: &str, ok: bool| { checks.insert(name.to_string(), serde_json::json!(ok)); };
        let stage = step.1;
        match stage {
            0 => {
                self.sidebar_visible = true;
                self.sidebar_w_logical = std::env::var("KASATERM_AUTOHIDE_WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(260.0);
                self.sidebar_list_body = false;
                self.info.navigation.list_rooms.default_list = false;
                self.chrome_dirty = true;
                self.render_frame();
                step.2 = processes(self);
                if restored {
                    check("restored_off_hidden", !shown(self).contains(&OFF.to_string()) && shown(self).contains(&ON.to_string()));
                    check("restored_entry", hit_of(self, &|a| matches!(a, Action::HiddenDevices)).is_some());
                    step.1 = 11;
                } else {
                    check("both_devices_shown", shown(self) == ["", ON, OFF]);
                }
            }
            1 => {
                let r = head(self, ON);
                check("on_head_visible", r.is_some());
                if let Some(r) = r { click(self, (r.0 + 8.0, r.1 + 8.0, 2.0, 2.0), MouseButton::Right); }
                check("right_click_opens_device_menu", self.info.machine_menu.as_ref().is_some_and(|m| m.2 == ON));
                // 맥은 다음 장에서 메뉴를 시스템 메뉴로 바꿔 가져가므로 같은 장에서 누른다.
                let item = menu_hide(self);
                check("device_menu_has_hide", item.is_some());
                if let Some(r) = item { click(self, r, MouseButton::Left); }
            }
            2 => {
                check("on_hidden", !shown(self).contains(&ON.to_string()));
                check("on_rooms_gone", hit_of(self, &|a| matches!(a, Action::Open { label, .. } if label == ON)).is_none());
                check("entry_shown", hit_of(self, &|a| matches!(a, Action::HiddenDevices)).is_some());
                check("saved_on", socket::read_settings()["sidebar_hidden_devices"].as_array()
                    .is_some_and(|keys| keys.iter().any(|k| k.as_str() == Some(ON))));
                check("machine_rows_kept", self.info.machines_col.machines.iter().any(|m| m.label == ON && m.remote.len() == 3));
            }
            3 => {
                self.open_sidebar_device(OFF);
                self.render_frame();
                let menu = hit_of(self, &|a| matches!(a, Action::Menu(l) if l == OFF));
                check("off_menu_button_visible", menu.is_some());
                if let Some(r) = menu { click(self, r, MouseButton::Left); }
                check("ellipsis_opens_device_menu", self.info.machine_menu.as_ref().is_some_and(|m| m.2 == OFF));
                let item = menu_hide(self);
                check("offline_menu_has_hide", item.is_some());
                if let Some(r) = item { click(self, r, MouseButton::Left); }
            }
            4 => {
                check("off_hidden", shown(self) == [""]);
                if let Some(r) = hit_of(self, &|a| matches!(a, Action::HiddenDevices)) { click(self, r, MouseButton::Left); }
                check("list_open_both", [ON, OFF].iter().all(|l| hit_of(self, &|a| matches!(a, Action::ShowHiddenDevice(x) if x == l)).is_some()));
            }
            5 => {
                if let Some(r) = hit_of(self, &|a| matches!(a, Action::ShowHiddenDevice(x) if x == ON)) { click(self, r, MouseButton::Left); }
                check("on_back", shown(self) == ["", ON]);
                check("off_still_hidden", self.info.navigation.hidden_devices.contains(OFF));
                check("saved_only_off", socket::read_settings()["sidebar_hidden_devices"] == serde_json::json!([OFF]));
            }
            6 => {
                self.open_sidebar_device(ON);
                self.info.navigation.room_cards.keep_open(RoomId::Remote(room_key(ON, Some(0), "")), true);
                self.render_frame();
                self.settle_sidebar_motion();
                self.render_frame();
                let r = cell(self);
                check("cell_visible", r.is_some());
                if let Some(r) = r { click(self, r, MouseButton::Right); }
                let items = room_items(self);
                check("cell_menu_close_and_hide", items == [RoomMenuAction::ClosePane, RoomMenuAction::HidePane]);
                if let Some(r) = self.info.navigation.room_menu_rects.iter().find_map(|(a, r)| (*a == RoomMenuAction::HidePane).then_some(*r)) {
                    click(self, r, MouseButton::Left);
                }
            }
            7 => {
                check("cell_hidden_saved", !self.info.navigation.room_cards.hidden_cells().is_empty());
                check("tail_row_present", cell(self).is_some_and(|r| r.3 <= 40.0));
                check("other_cell_still_in_map", hit_of(self, &|a| matches!(a, Action::Open { label, focus: Some(f), .. } if label == ON && f == "%device-probe-1")).is_some());
            }
            8 => {
                let saved = self.session_state_json().unwrap_or_default();
                check("session_saves_hidden_cell", saved["sessions"][self.active_session]["sidebar_room_cards"]["remote_hidden_cells"]
                    .as_array().is_some_and(|s| s.len() == 1));
                if let Some(r) = cell(self) { click(self, r, MouseButton::Right); }
                check("hidden_cell_menu_show_only", room_items(self) == [RoomMenuAction::ShowPane]);
                if let Some(r) = self.info.navigation.room_menu_rects.iter().find_map(|(a, r)| (*a == RoomMenuAction::ShowPane).then_some(*r)) {
                    click(self, r, MouseButton::Left);
                }
            }
            9 => {
                check("cell_back", self.info.navigation.room_cards.hidden_cells().is_empty());
                check("processes_preserved", processes(self) == step.2);
                check("no_remote_sessions_created", self.pty.keys().all(|id| !kasa_remote::remote::is_remote_pane(id)));
                step.1 = 11;
            }
            _ => {}
        }
        let _ = std::fs::write(root.join(format!("{stage:02}.json")), serde_json::json!({"checks": checks, "shown": shown(self)}).to_string());
        if !matches!(stage, 1 | 3 | 6 | 8) { move_to(self, (self.tab_strip_w() + 40.0, self.sidebar_content_top() + 20.0)); }
        self.chrome_dirty = true;
        if let Some(g) = &mut self.gpu { g.capture_next = Some(root.join(format!("{stage:02}.png")).to_string_lossy().into_owned()); }
        self.render_frame();
        step.0 = Instant::now();
        step.1 += 1;
    }
}
