//! 방 접고 펴기·새 방·기기 줄을 실제 이벤트 경로로 눌러 본다. 켜려면 `KASATERM_AUTOROOMS_DIR` 와 `KASATERM_MACHINES='[]'`.
use super::*;

const MANY: usize = 9;

impl App {
    pub(super) fn run_pending_sidebar_rooms_probe(&mut self, event_loop: &ActiveEventLoop) {
        if !crate::verification_run() || !std::env::var("KASATERM_MACHINES").is_ok_and(|s| s == "[]") { return; }
        let Ok(folder) = std::env::var("KASATERM_AUTOROOMS_DIR") else { return };
        static STEP: std::sync::OnceLock<std::sync::Mutex<(Instant, usize)>> = std::sync::OnceLock::new();
        let mut step = STEP.get_or_init(|| std::sync::Mutex::new((Instant::now(), 0))).lock().unwrap();
        self.info.machines_col.machines = (1..=if step.1 > 6 { MANY } else { 2 })
            .map(|n| device_probe::fixture_split(&format!("기기 {n}"), 3, 2)).collect();
        self.info.machines_col.last_refresh = Some(Instant::now());
        if step.1 > 8 || step.0.elapsed().as_millis() < if step.1 == 0 { 6500 } else { 700 } { return; }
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
                self.pane_options.rooms_fold = true;
                self.pane_options.device_row = true;
                self.sidebar_w_logical = 240.0;
                let _ = self.split_active_pane(kasa_pty::SplitDir::Horizontal);
                self.new_window();
                let _ = self.split_active_pane(kasa_pty::SplitDir::Vertical);
                paint(self);
                check("visited_rooms_stay_open", self.room_open(1) && self.room_open(0));
                check("open_rooms_show_their_cells", [0, 1].iter().all(|i| self.sidebar_mini_rects.iter().filter(|(w, ..)| w == i).count() == 2));
            }
            1 => {
                click(self, fold(self, 0));
                check("chevron_folds_without_going_there", !self.room_open(0) && self.active_window == 1);
                check("folded_room_is_one_row", card(self, 0).is_some_and(|r| r.3 == SIDEBAR_TAB_H));
                check("folded_room_has_no_cells_to_click", !self.sidebar_mini_rects.iter().any(|(i, ..)| *i == 0));
            }
            2 => {
                click(self, name(self, 0));
                check("name_goes_to_the_room", self.active_window == 0);
                check("hand_folded_room_opens_by_chevron", click(self, (!self.room_open(0)).then(|| fold(self, 0)).flatten()) || self.room_open(0));
                check("both_rooms_open", self.room_open(0) && self.room_open(1));
                // 다른 방의 둘째 칸을 누르면 그 방으로 가고 초점도 그 칸이다.
                let second = self.sidebar_mini_rects.iter().filter(|(w, ..)| *w == 1).nth(1).map(|(_, pane, r)| (pane.clone(), *r));
                check("cell_in_another_room_takes_the_focus", click(self, second.as_ref().map(|(_, r)| *r)) && self.active_window == 1
                    && self.ws.lock().unwrap().active_pane == second.map(|(pane, _)| pane));
                self.room_rename.last_click = None;
                click(self, name(self, 0));
                check("name_folds_an_open_room_without_going_there", !self.room_open(0) && self.active_window == 1);
                self.room_rename.last_click = None;
                click(self, name(self, 0));
                check("name_unfolds_it_and_goes_there", self.room_open(0) && self.active_window == 0);
                self.room_rename.last_click = None;
                click(self, name(self, 0));
                check("name_folds_the_viewed_room", !self.room_open(0) && self.active_window == 0);
                self.room_rename.last_click = None;
                click(self, name(self, 0));
                check("and_unfolds_it_again", self.room_open(0));
                self.room_rename.last_click = None;
                click(self, name(self, 0));
                check("the_first_press_folds", !self.room_open(0));
                // 누름 사이에 장면을 여러 번 그려 느린 기계에서는 두 번 누르기 시간을 넘긴다.
                if let Some((_, at)) = &mut self.room_rename.last_click { *at = Instant::now(); }
                let title = name(self, 0);
                if let Some(r) = title { self.window_strip_click(r.0, r.1); }
                check("twice_quickly_starts_renaming", self.room_rename.editing.is_some());
                check("and_leaves_the_fold_alone", self.room_open(0));
                self.cancel_room_rename();
                paint(self);
            }
            3 => {
                click(self, fold(self, 0));
                check("active_room_folds_by_hand", !self.room_open(0) && self.active_window == 0);
                self.pane_options.rooms_fold = false;
                paint(self);
                check("without_folding_every_room_is_open", self.room_open(0) && fold(self, 0).is_none());
                // 탭이 여럿인 칸 — 옆으로 쓸면 칸만 넘어가고, 눌러야 그 탭이 열린다.
                let pane = self.ws.lock().unwrap().active_pane.clone().unwrap();
                let made = self.spawn_new_tab(&pane, false).expect("a second tab");
                self.focus_surface(&pane);
                paint(self);
                let cell = self.sidebar_mini_rects.iter().find(|(_, id, _)| *id == pane).map(|(_, _, r)| *r);
                let front = |app: &Self| { let ws = app.ws.lock().unwrap(); let cell = &ws.panes[&pane]; cell.tabs[cell.active_tab].pid.clone() };
                let swipe = |app: &mut Self, dx: f64| {
                    app.window_event(event_loop, window, WindowEvent::MouseWheel { device_id,
                        delta: MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(dx, 0.0)), phase: winit::event::TouchPhase::Started });
                    paint(app);
                };
                if let Some(r) = cell { move_to(self, r); }
                let device = |app: &Self| devices::shown_device(&app.info.navigation, &app.info.machines_col.machines).to_string();
                let before = device(self);
                swipe(self, -400.0);
                check("swiping_a_cell_shows_the_tab_behind", self.info.navigation.pages.peeked(&pane).as_deref() == Some(made.as_str()));
                check("and_leaves_the_pane_and_the_device_alone", front(self).as_deref() == Some(pane.as_str()) && device(self) == before);
                swipe(self, 400.0);
                check("swiping_back_returns", self.info.navigation.pages.peeked(&pane).is_none());
                let dots = self.info.navigation.pages.dots_of(&pane);
                click(self, dots);
                let turned = self.info.navigation.pages.peeked(&pane);
                click(self, cell.map(|r| (r.0 + r.2 - 16.0, r.1 + r.3 - 9.0, 4.0, 4.0)));
                check("pressing_the_hopping_face_turns_on", turned.is_some() && self.info.navigation.pages.peeked(&pane).is_none());
                click(self, dots);
                check("pressing_the_dots_turns_too", self.info.navigation.pages.peeked(&pane).as_deref() == Some(made.as_str()));
                click(self, cell.map(|r| (r.0 + 8.0, r.1 + 6.0, 16.0, 16.0)));
                check("pressing_the_cell_opens_the_tab_in_view", front(self).as_deref() == Some(made.as_str()) && self.info.navigation.pages.peeked(&pane).is_none());
                self.pane_options.rooms_fold = true;
                paint(self);
            }
            4 => {
                let (before, active) = (self.windows.len(), self.active_window);
                click(self, hit_of(self, &|a| matches!(a, Action::NewLocalRoom)));
                check("plus_makes_a_room", self.windows.len() == before + 1 && self.active_window != active);
                let bell = self.sidebar_tool_rect(crate::sidebar_menu::Item::Bell);
                check("bell_sits_in_the_bottom_row", bell.is_some_and(|r| r.1 > self.sidebar_content_top() + 200.0));
                click(self, bell);
                check("bell_opens_the_notices", matches!(self.statusbar.popover, Some((state::StatusbarPopover::Notes, _))));
                self.statusbar.popover = None;
                paint(self);
                use crate::sidebar_menu::{Edit, Item, Place};
                let right = |app: &mut Self, r: Option<Rect>| {
                    let Some(r) = r else { return Vec::new() };
                    move_to(app, r);
                    app.window_event(event_loop, app.window.as_ref().unwrap().id(), WindowEvent::MouseInput {
                        device_id: winit::event::DeviceId::dummy(), state: ElementState::Pressed, button: MouseButton::Right });
                    let menu = app.info.navigation.room_menu.take();
                    menu.as_ref().map(|menu| room_menu_items(&app.info.navigation, menu).into_iter().map(|line| (line.action, line.label)).collect()).unwrap_or_default()
                };
                let menu = right(self, bell);
                check("right_click_on_a_button_opens_its_menu", menu.iter().any(|(_, label)| label == "알림 숨기기") && menu.last().is_some_and(|(_, label)| label == "알림 설정…"));
                let blank = RoomMenu { x: 0.0, y: 0.0, label: String::new(), window: None, room: String::new(), key: String::new(), pane: None, cell: None, tool: None };
                self.run_room_menu_action(blank.clone(), Some(RoomMenuAction::Menu(Edit::Put(Item::Bell, Place::Off))));
                paint(self);
                check("hiding_takes_the_button_away", self.sidebar_tool_rect(Item::Bell).is_none());
                let find = self.sidebar_tool_rect(Item::Find);
                let menu = right(self, find);
                let back = menu.iter().find(|(_, label)| label == "알림 꺼내기").map(|(action, _)| *action);
                self.run_room_menu_action(blank, back);
                paint(self);
                check("another_button_brings_it_back", self.sidebar_tool_rect(Item::Bell).is_some());
                let row = self.info.navigation.tools.rows.last().copied();
                let menu = right(self, row.map(|r| (r.0 + r.2 * 0.5, r.1 + r.3 * 0.5, 1.0, 1.0)));
                check("empty_row_reaches_the_settings", menu.last().is_some_and(|(_, label)| label == "사이드바 설정…"));
                // 메뉴를 바꾸면 설정 파일을 다시 읽어, 메모리에만 켜 둔 방 접기와 기기 줄이 풀린다.
                self.pane_options.rooms_fold = true;
                self.pane_options.device_row = true;
                paint(self);
            }
            5 => {
                let active = self.active_window;
                let other = (0..self.windows.len()).find(|i| *i != active && fold(self, *i).is_some());
                if let Some(i) = other.filter(|i| self.room_open(*i)) { click(self, fold(self, i)); }
                self.info.navigation.cell_drag = Some(CellDrag { label: "기기 1".into(), room: String::new(), window: Some(0),
                    pane: "%device-probe-0".into(), start: (0.0, 0.0), active: true });
                if let Some(r) = other.and_then(|i| name(self, i)) { self.cursor_px = (r.0, r.1); }
                self.chrome_dirty = true;
                self.render_frame();
                check("resting_on_a_room_waits", other.is_some_and(|i| !self.room_open(i)));
            }
            6 => {
                self.chrome_dirty = true;
                self.render_frame();
                check("resting_room_springs_open", self.info.navigation.room_cards.sprung.len() == 1);
                self.info.navigation.cell_drag = None;
                paint(self);
                check("it_folds_after_the_drag", self.info.navigation.room_cards.sprung.is_empty());
            }
            7 => {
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
                let title = self.info.navigation.hits.iter().filter(|(a, _)| matches!(a, Action::Room(..))).map(|(_, r)| *r).find(|r| r.2 > 40.0);
                click(self, title);
                check("remote_name_folds_it", title.is_some() && hit_of(self, &|a| matches!(a, Action::Open { focus: Some(_), .. })).is_none());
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
