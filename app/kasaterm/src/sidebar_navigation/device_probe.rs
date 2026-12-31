use super::*;

const A: &str = "검증 A";
const B: &str = "검증 B";

pub(super) fn fixture(label: &str, count: usize) -> state::MachinesColMachine {
    state::MachinesColMachine {
        label: label.into(), online: true, ago_secs: Some(0), outdated: false,
        mirrored: Vec::new(), closed: 0, web_shells: Vec::new(), link: Default::default(),
        remote: (0..count).map(|n| state::MachinesColRow {
            background: false, behind: None, done_until_ms: None,
            pane: String::new(), remote_id: format!("%device-probe-{n}"), remote_cwd: "/workspace/probe".into(),
            name: String::new(), title: format!("작업 {}", n + 1), status: "idle".into(),
            room: format!("검증 방 {}", n + 1), closed: false, rect: Some([0.0, 0.0, 1.0, 1.0]), window: Some(n as u64),
            tab_of: None, ask: None, attention_kind: None, error: None, program: None, surface_key: None,
        }).collect(),
    }
}

/// 방마다 칸이 `cells` 개 나란히 선 기기 — 배치도는 칸이 둘 이상인 방에만 있다.
pub(super) fn fixture_split(label: &str, rooms: usize, cells: usize) -> state::MachinesColMachine {
    let mut machine = fixture(label, rooms * cells);
    for (n, row) in machine.remote.iter_mut().enumerate() {
        let (room, k) = (n / cells, n % cells);
        row.window = Some(room as u64);
        row.room = format!("검증 방 {}", room + 1);
        row.rect = Some([k as f32 / cells as f32, 0.0, 1.0 / cells as f32, 1.0]);
    }
    machine
}

impl App {
    /// 기기 탭을 실제 이벤트 경로로 눌러 보고 끈다. 켜려면 `KASATERM_AUTODEVICEORDER_DIR` 와 `KASATERM_MACHINES='[]'`.
    pub(super) fn run_pending_sidebar_device_probe(&mut self, event_loop: &ActiveEventLoop) {
        if !crate::verification_run() || !std::env::var("KASATERM_MACHINES").is_ok_and(|s| s == "[]") { return; }
        let Ok(folder) = std::env::var("KASATERM_AUTODEVICEORDER_DIR") else { return };
        static STEP: std::sync::OnceLock<std::sync::Mutex<(Instant, usize)>> = std::sync::OnceLock::new();
        let mut step = STEP.get_or_init(|| std::sync::Mutex::new((Instant::now(), 0))).lock().unwrap();
        let restored = std::env::var_os("KASATERM_DEVICEORDER_RESTORE").is_some();
        self.info.machines_col.machines = vec![fixture(A, 1), fixture(B, 8)];
        self.info.machines_col.last_refresh = Some(Instant::now());
        if step.1 >= 8 || step.0.elapsed().as_millis() < if step.1 == 0 { 6500 } else { 800 } { return; }
        let Some(window) = self.window.as_ref().map(|w| w.id()) else { return };
        let root = std::path::Path::new(&folder);
        let _ = std::fs::create_dir_all(root);
        let move_to = |app: &mut Self, point: (f32, f32)| {
            let scale = app.effective_scale();
            app.window_event(event_loop, window, WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new((point.0 * scale) as f64, (point.1 * scale) as f64),
            });
        };
        let button = |app: &mut Self, state| app.window_event(event_loop, window, WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(), state, button: MouseButton::Left,
        });
        let tab = |app: &Self, label: &str| app.info.navigation.device_tabs.iter()
            .find(|(key, _)| key == label).map(|(_, r)| (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0));
        let paint = |app: &mut Self| { app.chrome_dirty = true; app.render_frame(); };
        let order = |app: &Self| devices::tab_keys(&app.info.navigation, &app.info.machines_col.machines);
        let shown = |app: &Self| devices::shown_device(&app.info.navigation, &app.info.machines_col.machines).to_string();
        let remote_room = |app: &Self, want: &str| app.info.navigation.hits.iter()
            .any(|(a, _)| matches!(a, Action::Open { label, .. } if label == want));
        let mut checks = serde_json::Map::new();
        let mut check = |name: &str, ok: bool| { checks.insert(name.to_string(), serde_json::json!(ok)); };
        let stage = step.1;
        match stage {
            0 => {
                self.sidebar_visible = true;
                self.pane_options.device_row = true;
                if let Some(width) = std::env::var("KASATERM_DEVICEORDER_WIDTH").ok().and_then(|s| s.parse::<f32>().ok()) {
                    self.sidebar_w_logical = width.clamp(124.0, 520.0);
                }
                paint(self);
                if restored {
                    check("restored_order", order(self) == [B, "", A]);
                    check("restored_device", shown(self) == B && remote_room(self, B));
                    step.1 = 7;
                } else {
                    check("initial_order", order(self) == ["", A, B]);
                    check("only_local_rooms", !self.window_tab_rects.is_empty() && !remote_room(self, A) && !remote_room(self, B));
                    check("rooms_start_below_tabs", self.info.navigation.device_tabs.iter().all(|(_, r)| r.1 + r.3 <= self.sidebar_content_top()));
                }
            }
            1 => {
                if let Some(at) = tab(self, B) {
                    move_to(self, at);
                    button(self, ElementState::Pressed);
                    button(self, ElementState::Released);
                }
                paint(self);
                check("tab_opens_device", shown(self) == B && remote_room(self, B) && !remote_room(self, A));
                check("local_rooms_take_no_clicks", self.window_tab_rects.is_empty());
                check("saved_device", socket::read_settings()["sidebar_device"] == B);
                let numbers = |app: &Self, want: &str| app.info.navigation.room_numbers.iter().filter(|(label, ..)| label == want).map(|(.., n)| *n).collect::<Vec<_>>();
                check("each_device_counts_its_rooms_from_one", numbers(self, A) == [0] && numbers(self, B) == (0..8).collect::<Vec<_>>());
                use winit::keyboard::{KeyCode, ModifiersState};
                let press = |app: &mut Self, held: ModifiersState, code: KeyCode| {
                    let before = std::mem::replace(&mut app.modifiers, held);
                    let taken = app.device_number_key(code, false);
                    app.modifiers = before;
                    taken
                };
                check("option_number_goes_to_that_device", press(self, ModifiersState::ALT, KeyCode::Digit1) && shown(self).is_empty());
                check("a_missing_device_leaves_the_key_to_the_pane", !press(self, ModifiersState::ALT, KeyCode::Digit9) && shown(self).is_empty());
                check("other_keys_are_not_taken", !press(self, ModifiersState::empty(), KeyCode::Digit3) && !press(self, ModifiersState::ALT | ModifiersState::SHIFT, KeyCode::Digit3));
                check("and_back", press(self, ModifiersState::ALT, KeyCode::Digit3) && shown(self) == B);
                paint(self);
            }
            2 => {
                if let (Some(from), Some(to)) = (tab(self, B), tab(self, "")) {
                    move_to(self, from);
                    button(self, ElementState::Pressed);
                    move_to(self, (to.0 - 8.0, to.1));
                    check("drag_captured", self.info.navigation.device_drag.as_ref().is_some_and(|d| d.active));
                    paint(self);
                    button(self, ElementState::Released);
                }
                paint(self);
                check("tab_moved_first", order(self) == [B, "", A] && shown(self) == B);
            }
            3 => {
                for leave in [true, false] {
                    if let Some(at) = tab(self, A) {
                        move_to(self, at);
                        button(self, ElementState::Pressed);
                        move_to(self, if leave { (self.tab_strip_w() + 200.0, at.1 + 300.0) } else { (at.0 - 30.0, at.1) });
                        if !leave {
                            self.window_event(event_loop, window, WindowEvent::Focused(false));
                            self.window_event(event_loop, window, WindowEvent::Focused(true));
                        }
                        button(self, ElementState::Released);
                    }
                    check(if leave { "outside_drop_cancels" } else { "focus_loss_cancels" },
                        order(self) == [B, "", A] && self.info.navigation.device_drag.is_none());
                }
            }
            4 => {
                self.info.navigation.cell_drag = Some(CellDrag { label: B.into(), room: String::new(), window: Some(0),
                    pane: "%device-probe-0".into(), start: (0.0, 0.0), active: true });
                if let Some(at) = tab(self, A) { self.cursor_px = at; }
                paint(self);
                check("resting_tab_waits", shown(self) == B);
            }
            5 => {
                paint(self);
                check("resting_tab_springs_open", shown(self) == A && remote_room(self, A));
                self.info.navigation.cell_drag = None;
                self.new_window();
                paint(self);
                check("new_room_brings_its_device", shown(self).is_empty() && !self.window_tab_rects.is_empty());
                check("look_only_is_not_saved", socket::read_settings()["sidebar_device"] == B);
            }
            6 => {
                use winit::event::{MouseScrollDelta, TouchPhase};
                let roll = |app: &mut Self, at: (f32, f32), delta: MouseScrollDelta, phase| {
                    move_to(app, at);
                    app.window_event(event_loop, window, WindowEvent::MouseWheel { device_id: winit::event::DeviceId::dummy(), delta, phase });
                };
                let fingers = |x: f64, y: f64| MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(x, y));
                let list = (self.tab_strip_w() * 0.5, self.sidebar_content_top() + 60.0);
                roll(self, list, fingers(0.0, -80.0), TouchPhase::Started);
                check("vertical_roll_stays", shown(self).is_empty());
                roll(self, list, fingers(-80.0, 0.0), TouchPhase::Started);
                roll(self, list, fingers(-80.0, 0.0), TouchPhase::Moved);
                check("swipe_goes_to_the_next_device_once", shown(self) == A && self.sidebar_visible);
                check("new_list_comes_from_the_right", self.info.navigation.device_turned() > 0.0 && self.motion_running());
                roll(self, list, fingers(-80.0, 0.0), TouchPhase::Started);
                check("last_device_is_the_end", shown(self) == A);
                roll(self, list, fingers(80.0, 0.0), TouchPhase::Started);
                check("swipe_back", shown(self).is_empty());
                paint(self);
                if let Some(at) = tab(self, "") {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    roll(self, at, MouseScrollDelta::LineDelta(0.0, -1.0), TouchPhase::Moved);
                }
                check("mouse_wheel_on_the_row", shown(self) == A);
                self.run_app_action(event_loop, "device.previous");
                self.run_app_action(event_loop, "device.previous");
                check("key_goes_back", shown(self) == B && socket::read_settings()["sidebar_device"] == B);
                self.goto_sidebar_device(8);
                check("missing_number_does_nothing", shown(self) == B);
                self.goto_sidebar_device(1);
                check("number_key", shown(self).is_empty());
                self.goto_sidebar_device(0);
                paint(self);
            }
            _ => {
                let loaded = NavigationState::from_settings(&socket::read_settings());
                check("saved_order", loaded.device_order.keys == [B, "", A]);
                check("no_remote_sessions_created", self.pty.keys().all(|id| !kasa_remote::remote::is_remote_pane(id)));
            }
        }
        let _ = std::fs::write(root.join(format!("{stage:02}.json")), serde_json::json!({"checks": checks, "order": order(self), "shown": shown(self)}).to_string());
        if stage != 4 { move_to(self, (self.tab_strip_w() + 40.0, self.sidebar_content_top() + 20.0)); }
        self.chrome_dirty = true;
        if let Some(g) = &mut self.gpu { g.capture_next = Some(root.join(format!("{stage:02}.png")).to_string_lossy().into_owned()); }
        self.render_frame();
        step.0 = Instant::now();
        step.1 += 1;
    }
}
