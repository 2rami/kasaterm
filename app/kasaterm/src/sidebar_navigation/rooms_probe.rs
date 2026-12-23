//! 방 줄·내 차례·보기 스위치·기기 줄을 실제 이벤트 경로로 눌러 본다. 켜려면 `KASATERM_AUTOROOMS_DIR` 와 `KASATERM_MACHINES='[]'`.
use super::*;

const MANY: usize = 9;

impl App {
    pub(super) fn run_pending_sidebar_rooms_probe(&mut self, event_loop: &ActiveEventLoop) {
        if !crate::verification_run() || !std::env::var("KASATERM_MACHINES").is_ok_and(|s| s == "[]") { return; }
        let Ok(folder) = std::env::var("KASATERM_AUTOROOMS_DIR") else { return };
        static STEP: std::sync::OnceLock<std::sync::Mutex<(Instant, usize)>> = std::sync::OnceLock::new();
        let mut step = STEP.get_or_init(|| std::sync::Mutex::new((Instant::now(), 0))).lock().unwrap();
        self.info.machines_col.machines = (1..=if step.1 > 8 { MANY } else { 2 })
            .map(|n| device_probe::fixture_split(&format!("기기 {n}"), 3, 2)).collect();
        self.info.machines_col.last_refresh = Some(Instant::now());
        if step.1 > 10 || step.0.elapsed().as_millis() < if step.1 == 0 { 6500 } else { 700 } { return; }
        let Some(window) = self.window.as_ref().map(|w| w.id()) else { return };
        let root = std::path::Path::new(&folder);
        let _ = std::fs::create_dir_all(root);
        let device_id = winit::event::DeviceId::dummy();
        let paint = |app: &mut Self| { app.chrome_dirty = true; app.render_frame(); app.settle_sidebar_motion(); app.chrome_dirty = true; app.render_frame(); };
        let move_to = |app: &mut Self, r: Rect| {
            let scale = app.effective_scale();
            let position = winit::dpi::PhysicalPosition::new(((r.0 + r.2 * 0.5) * scale) as f64, ((r.1 + r.3 * 0.5) * scale) as f64);
            app.window_event(event_loop, window, WindowEvent::CursorMoved { device_id, position });
        };
        let click = |app: &mut Self, r: Option<Rect>| {
            let Some(r) = r else { return false };
            move_to(app, r);
            paint(app);
            for state in [ElementState::Pressed, ElementState::Released] {
                app.window_event(event_loop, window, WindowEvent::MouseInput { device_id, state, button: MouseButton::Left });
            }
            paint(app);
            true
        };
        let card = |app: &Self, i: usize| app.window_tab_rects.iter().find(|(w, _)| *w == i).map(|(_, r)| *r);
        // 방 이름 자리 — 얼굴과 오른쪽 단추 사이.
        let name = |app: &Self, i: usize| card(app, i).map(|r| (r.0 + 70.0, r.1 + 12.0, 8.0, 8.0));
        let fold = |app: &Self, i: usize| card(app, i).and_then(|r| app.window_expand_rect(i, r));
        let hit_of = |app: &Self, want: &dyn Fn(&Action) -> bool| app.info.navigation.hits.iter().find(|(a, _)| want(a)).map(|(_, r)| *r);
        let mut checks = serde_json::Map::new();
        let mut check = |name: &str, ok: bool| { checks.insert(name.to_string(), serde_json::json!(ok)); };
        let stage = step.1;
        match stage {
            0 => {
                self.sidebar_visible = true;
                self.sidebar_w_logical = 240.0;
                self.sidebar_list_body = false;
                let _ = self.split_active_pane(kasa_pty::SplitDir::Horizontal);
                self.new_window();
                let _ = self.split_active_pane(kasa_pty::SplitDir::Vertical);
                paint(self);
                check("only_the_active_room_is_open", self.room_open(1) && !self.room_open(0));
                check("folded_room_is_one_row", card(self, 0).is_some_and(|r| r.3 == SIDEBAR_TAB_H));
                check("open_room_shows_its_cells", self.sidebar_mini_rects.iter().filter(|(i, ..)| *i == 1).count() == 2);
                check("folded_room_has_no_cells_to_click", !self.sidebar_mini_rects.iter().any(|(i, ..)| *i == 0));
            }
            1 => {
                click(self, fold(self, 0));
                check("chevron_opens_without_going_there", self.room_open(0) && self.active_window == 1);
                check("both_rooms_show_cells", [0, 1].iter().all(|i| self.sidebar_mini_rects.iter().any(|(w, ..)| w == i)));
            }
            2 => {
                click(self, fold(self, 0));
                check("chevron_folds_again", !self.room_open(0));
                click(self, name(self, 0));
                check("row_goes_to_the_room", self.active_window == 0);
                check("rooms_trade_places", self.room_open(0) && !self.room_open(1));
            }
            3 => {
                click(self, fold(self, 0));
                check("active_room_folds_by_hand", !self.room_open(0) && self.active_window == 0);
                click(self, fold(self, 0));
                check("and_opens_again", self.room_open(0));
            }
            4 => {
                click(self, hit_of(self, &|a| matches!(a, Action::Body(true))));
                check("switch_to_list", self.sidebar_list_body && self.sidebar_row_rects.iter().any(|(i, ..)| *i == 0));
                check("list_is_saved", socket::read_settings()["sidebar_body"] == "list");
            }
            5 => {
                click(self, hit_of(self, &|a| matches!(a, Action::Body(false))));
                check("switch_back_to_map", !self.sidebar_list_body && !self.sidebar_mini_rects.is_empty());
                let (before, active) = (self.windows.len(), self.active_window);
                click(self, self.sidebar_new_room_rect());
                check("plus_makes_a_room", self.windows.len() == before + 1 && self.active_window != active);
            }
            6 => {
                // 보는 칸이 아닌 부르는 칸이 맨 위에 서고, 누르면 그 칸으로 간다.
                let call = self.info.navigation.hits.iter().find_map(|(a, r)| match a {
                    Action::GoTo(activity::Goto::Local(pane)) => Some((pane.clone(), *r)),
                    _ => None,
                });
                check("calls_come_first", call.as_ref().is_some_and(|(_, r)| card(self, 0).is_none_or(|c| r.1 + r.3 <= c.1)));
                if let Some((pane, r)) = call {
                    click(self, Some(r));
                    check("call_goes_to_its_cell", self.target_pane().as_deref() == Some(pane.as_str()));
                }
            }
            7 => {
                let active = self.active_window;
                let other = (0..self.windows.len()).find(|i| *i != active && self.room_foldable(*i));
                self.info.navigation.cell_drag = Some(CellDrag { label: "기기 1".into(), room: String::new(), window: Some(0),
                    pane: "%device-probe-0".into(), start: (0.0, 0.0), active: true });
                if let Some(r) = other.and_then(|i| name(self, i)) { self.cursor_px = (r.0, r.1); }
                self.chrome_dirty = true;
                self.render_frame();
                check("resting_on_a_room_waits", other.is_some_and(|i| !self.room_open(i)));
            }
            8 => {
                self.chrome_dirty = true;
                self.render_frame();
                check("resting_room_springs_open", !self.info.navigation.sprung.is_empty() && self.info.navigation.room_cards.peeked_local.len() == 1);
                self.info.navigation.cell_drag = None;
                paint(self);
                check("it_folds_after_the_drag", self.info.navigation.room_cards.peeked_local.is_empty());
            }
            9 => {
                paint(self);
                let tabs = self.info.navigation.device_tabs.clone();
                check("circles_overflow_in_one_row", tabs.len() <= MANY && tabs.iter().all(|(_, r)| r.1 == tabs[0].1.1));
                move_to(self, tabs[0].1);
                self.handle_wheel(MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, -400.0)));
                paint(self);
                check("wheel_slides_the_row", self.info.navigation.device_scroll > 0.0 && self.sidebar_scroll_px == 0.0);
                let last = format!("기기 {MANY}");
                check("last_device_reached", self.info.navigation.device_tabs.last().is_some_and(|(k, _)| *k == last));
                self.open_sidebar_device("기기 1");
                paint(self);
                let full = |r: &Rect| r.2 >= 53.0;
                check("picked_device_slides_into_view", self.info.navigation.device_tabs.iter().any(|(k, r)| k == "기기 1" && full(r)));
                self.open_sidebar_device("");
                paint(self);
            }
            _ => {
                self.open_sidebar_device("기기 1");
                paint(self);
                check("remote_rooms_are_rows", self.info.navigation.hits.iter()
                    .filter(|(a, _)| matches!(a, Action::Open { focus: None, .. })).count() == 3);
                let head = hit_of(self, &|a| matches!(a, Action::Open { focus: None, .. }));
                if let Some(r) = head { move_to(self, r); }
                paint(self);
                click(self, hit_of(self, &|a| matches!(a, Action::Room(..))));
                check("remote_room_peeks_open", hit_of(self, &|a| matches!(a, Action::Open { focus: Some(_), .. })).is_some());
            }
        }
        let _ = std::fs::write(root.join(format!("{stage:02}.json")), serde_json::json!({ "checks": checks }).to_string());
        self.chrome_dirty = true;
        if let Some(g) = &mut self.gpu { g.capture_next = Some(root.join(format!("{stage:02}.png")).to_string_lossy().into_owned()); }
        self.render_frame();
        step.0 = Instant::now();
        step.1 += 1;
    }
}
