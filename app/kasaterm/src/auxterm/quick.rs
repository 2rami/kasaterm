//! 빠른 터미널 — 어느 앱에서든 단축키로 여닫는 셸 하나. 방에 속하지 않고, 화면 가장자리에 붙거나 가운데에 뜬다.
//!
//! 창은 별도 터미널 창(`AuxTerminal`)을 그대로 쓰고 `quick` 표시만 다르다. 숨겨도 셸은 계속 돈다. 세션에는 저장하지
//! 않는다 — 앱을 끄면 사라지는 곁다리 셸이다. 어디서나 듣는 키는 단축키 표의 「빠른 터미널」(`quick.toggle`)을 쓴다.

use super::*;
use crate::pane_options::QuickEdge;

impl App {
    fn quick_index(&self) -> Option<usize> {
        self.aux.terminals.iter().position(|t| t.quick)
    }

    pub(crate) fn quick_visible(&self) -> bool {
        self.quick_index().is_some_and(|idx| self.aux.terminals[idx].shown)
    }

    pub(crate) fn toggle_quick_terminal(&mut self, event_loop: &ActiveEventLoop) {
        if self.lite || self.viewer_only || self.tmux.is_some() {
            return;
        }
        match self.quick_index() {
            Some(idx) if self.aux.terminals[idx].shown => self.hide_quick_terminal(true),
            Some(idx) => self.show_quick_terminal(idx),
            None => {
                let pane = match self.spawn_quick_shell() {
                    Ok(pane) => pane,
                    Err(e) => {
                        self.set_toast(format!("빠른 터미널을 열지 못했다: {e}"));
                        return;
                    }
                };
                // 방에 속하지 않는다 — 어느 방 번호도 아닌 값이라 사이드바·별도창 띠에 서지 않는다.
                if let Some(idx) = self.spawn_aux_terminal(pane, usize::MAX, event_loop, None, None, None, super::Kind::Quick) {
                    self.show_quick_terminal(idx);
                }
            }
        }
    }

    fn spawn_quick_shell(&mut self) -> anyhow::Result<String> {
        let id = self.alloc_pane_id();
        let session = crate::pty_holder::start_local(kasa_pty::PtyOptions {
            shell: crate::resolve_default_shell(),
            cwd: crate::resolve_initial_cwd(),
            cols: 100,
            rows: 24,
            env: crate::proxy_env(&id),
            pane_id: id.clone(),
            initial_scrollback: Vec::new(),
        })?;
        self.pump_pty_screens(session.screens.clone(), id.clone(), Arc::downgrade(&session));
        self.insert_pty(id.clone(), session);
        Ok(id)
    }

    fn show_quick_terminal(&mut self, idx: usize) {
        let options = self.pane_options;
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        #[cfg(target_os = "macos")]
        crate::macos_ui::quick_window::show(&t.window, options.quick_screen, options.quick_edge, (options.quick_width, options.quick_height), options.quick_private);
        #[cfg(not(target_os = "macos"))]
        {
            place(&t.window, screen_for(&t.window, self.window.as_deref(), options.quick_screen), options.quick_edge, (options.quick_width, options.quick_height));
            t.window.set_window_level(winit::window::WindowLevel::AlwaysOnTop);
            t.window.set_visible(true);
            t.window.focus_window();
        }
        t.shown = true;
        t.redraw();
        self.refresh_quick_glass();
        self.aux_terminal_resize_pty(idx);
    }

    /// 이 창이 쓸 유리 — 빠른 터미널에 제 투명도를 정했으면 그것이 창 투명도를 이긴다.
    pub(crate) fn terminal_glass(&self, quick: bool) -> crate::window_glass::WindowGlass {
        let own = self.pane_options.quick_transparency;
        if !quick || own == 0 {
            return self.window_glass;
        }
        crate::window_glass::WindowGlass { transparency: own, opaque_inactive: false, ..self.window_glass }
    }

    pub(crate) fn refresh_quick_glass(&mut self) {
        let glass = self.terminal_glass(true);
        if let Some(t) = self.quick_index().and_then(|idx| self.aux.terminals.get_mut(idx)) {
            t.apply_glass(glass, t.focused);
        }
    }

    /// `back` 면 열기 전에 쓰던 앱으로 돌아간다. 다른 창을 눌러 초점을 잃은 때는 그 창이 이미 앞이다.
    pub(crate) fn hide_quick_terminal(&mut self, back: bool) {
        let Some(idx) = self.quick_index() else { return };
        let t = &mut self.aux.terminals[idx];
        t.shown = false;
        #[cfg(target_os = "macos")]
        crate::macos_ui::quick_window::leave(back);
        #[cfg(not(target_os = "macos"))]
        let _ = back;
        t.window.set_visible(false);
    }

    /// 초점을 잃었다. 이 창이 묻는 닫기 확인을 누르러 간 것이면 그대로 둔다.
    pub(super) fn quick_blurred(&mut self, idx: usize) {
        #[cfg(target_os = "macos")]
        if self.aux.terminals.get(idx).is_some_and(|t| t.quick && t.shown && crate::macos_ui::quick_window::settle(&t.window)) {
            return;
        }
        if self.pane_options.quick_hide_on_blur && self.aux.terminals.get(idx).is_some_and(|t| t.quick && t.shown)
            && self.close_confirmation_terminal() != Some(idx)
        {
            self.hide_quick_terminal(false);
        }
    }

    /// 설정에서 자리·크기를 바꾸면 떠 있는 창에 바로 옮긴다.
    pub(crate) fn replace_quick_terminal(&mut self) {
        if let Some(idx) = self.quick_index().filter(|idx| self.aux.terminals[*idx].shown) {
            self.show_quick_terminal(idx);
        }
    }
}

/// 쓸 수 있는 화면(`x, y, w, h`) 안의 창 자리. 붙는 가장자리를 따라서는 가운데에 선다.
pub(crate) fn frame_in(area: (f64, f64, f64, f64), edge: QuickEdge, (width, height): (u8, u8)) -> (f64, f64, f64, f64) {
    let (ax, ay, aw, ah) = area;
    let w = (aw * f64::from(width) / 100.0).clamp(f64::from(super::AUX_MIN_W).min(aw), aw);
    let h = (ah * f64::from(height) / 100.0).clamp(f64::from(super::AUX_MIN_H).min(ah), ah);
    let (mid_x, mid_y) = (ax + (aw - w) / 2.0, ay + (ah - h) / 2.0);
    let (x, y) = match edge {
        QuickEdge::None => (mid_x, mid_y),
        QuickEdge::Top => (mid_x, ay),
        QuickEdge::Bottom => (mid_x, ay + ah - h),
        QuickEdge::Left => (ax, mid_y),
        QuickEdge::Right => (ax + aw - w, mid_y),
    };
    (x.round(), y.round(), w.round(), h.round())
}

/// winit 은 마우스가 어느 화면에 있는지 모른다 — 여기서 「마우스가 있는 화면」은 지난번 연 화면이다.
#[cfg(not(target_os = "macos"))]
fn screen_for(quick: &Window, main: Option<&Window>, on: crate::pane_options::QuickScreen) -> Option<winit::monitor::MonitorHandle> {
    use crate::pane_options::QuickScreen;
    match on {
        QuickScreen::Pointer => pointer_monitor(quick),
        QuickScreen::Window => main.and_then(Window::current_monitor),
        QuickScreen::MenuBar => None,
    }.or_else(|| quick.primary_monitor())
}

/// 숨은 창의 `current_monitor` 는 지난번에 닫은 화면이라 마우스를 따라오지 않는다.
#[cfg(windows)]
fn pointer_monitor(quick: &Window) -> Option<winit::monitor::MonitorHandle> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut at = POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut at) } == 0 { return quick.current_monitor(); }
    quick.available_monitors()
        .find(|m| holds((m.position().x, m.position().y), (m.size().width, m.size().height), (at.x, at.y)))
        .or_else(|| quick.current_monitor())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn pointer_monitor(quick: &Window) -> Option<winit::monitor::MonitorHandle> {
    quick.current_monitor()
}

/// 화면의 오른쪽·아래 끝은 옆 화면의 첫 칸이다.
#[cfg(any(windows, test))]
fn holds(at: (i32, i32), size: (u32, u32), point: (i32, i32)) -> bool {
    let within = |start: i32, len: u32, p: i32| p >= start && i64::from(p) < i64::from(start) + i64::from(len);
    within(at.0, size.0, point.0) && within(at.1, size.1, point.1)
}

#[cfg(not(target_os = "macos"))]
fn place(window: &Window, monitor: Option<winit::monitor::MonitorHandle>, edge: QuickEdge, size: (u8, u8)) {
    let Some(monitor) = monitor else { return };
    let (at, area) = (monitor.position(), monitor.size());
    let (x, y, w, h) = frame_in((f64::from(at.x), f64::from(at.y), f64::from(area.width), f64::from(area.height)), edge, size);
    let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(w as u32, h as u32));
    window.set_outer_position(winit::dpi::PhysicalPosition::new(x as i32, y as i32));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_belongs_to_one_screen_even_left_of_the_main_one() {
        let (left, main) = (((-1920, 200), (1920, 1080)), ((0, 0), (3840, 1600)));
        for (point, on_left, on_main) in [((-1, 300), true, false), ((0, 300), false, true), ((-1920, 200), true, false), ((3840, 10), false, false), ((-5, 100), false, false)] {
            assert_eq!((holds(left.0, left.1, point), holds(main.0, main.1, point)), (on_left, on_main), "{point:?}");
        }
    }

    #[test]
    fn the_window_hugs_its_edge_and_never_leaves_the_screen() {
        let area = (100.0, 40.0, 1400.0, 900.0);
        for (edge, _, _) in QuickEdge::CHOICES {
            for size in [(100, 45), (40, 100), (10, 10), (100, 100)] {
                let (x, y, w, h) = frame_in(area, edge, size);
                assert!(x >= area.0 && y >= area.1 && x + w <= area.0 + area.2 + 0.5 && y + h <= area.1 + area.3 + 0.5, "{edge:?} {size:?}");
                match edge {
                    QuickEdge::Top => assert_eq!(y, area.1),
                    QuickEdge::Bottom => assert_eq!(y + h, area.1 + area.3),
                    QuickEdge::Left => assert_eq!(x, area.0),
                    QuickEdge::Right => assert_eq!(x + w, area.0 + area.2),
                    QuickEdge::None => assert!((x + w / 2.0 - 800.0).abs() <= 1.0),
                }
            }
        }
    }
}
