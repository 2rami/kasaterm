//! The settings scene has its own OS window, renderer and input surface.

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::{gpu, theme, App, ImeFocus, SettingsAction, SettingsCat, UserEvent};

const DEFAULT_SIZE: LogicalSize<f64> = LogicalSize::new(880.0, 640.0);
const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(600.0, 420.0);

#[derive(Default)]
struct Input {
    modifiers: ModifiersState,
    composer: kasa_ime::Composer,
    focus: Option<ImeFocus>,
    preedit: String,
    composing: bool,
    ime_active: bool,
}

impl Input {
    fn swap_with(&mut self, app: &mut App) {
        std::mem::swap(&mut self.modifiers, &mut app.modifiers);
        std::mem::swap(&mut self.composer, &mut app.hangul);
        std::mem::swap(&mut self.focus, &mut app.ime_focus);
        std::mem::swap(&mut self.preedit, &mut app.preedit);
        std::mem::swap(&mut self.composing, &mut app.in_preedit);
        std::mem::swap(&mut self.ime_active, &mut app.ime_active);
    }
}

pub(crate) struct SettingsWindow {
    /// 맥 AppKit 껍데기. 창보다 먼저 놓아 위임자를 끊는다.
    #[cfg(target_os = "macos")]
    shell: Option<crate::macos_ui::settings::Shell>,
    pub(crate) gpu: gpu::GpuRenderer,
    window: Arc<Window>,
    input: Input,
    pointer: Option<PhysicalPosition<f64>>,
    focused: bool,
    theme: winit::window::Theme,
    last_input_at: Instant,
    frame_save_due: Option<Instant>,
}

impl SettingsWindow {
    fn cursor(&self, scale: f32) -> (f32, f32) {
        self.pointer
            .map_or((-1.0, -1.0), |p| (p.x as f32 / scale, p.y as f32 / scale))
    }

    pub(crate) fn reflow_terminal_sample(&mut self, zoom: f32, font_size: f32) {
        let scale = self.scale(zoom);
        self.gpu.set_scale(scale);
        self.gpu.set_font_size(font_size);
        self.window.request_redraw();
    }

    fn scale(&self, zoom: f32) -> f32 {
        self.window.scale_factor() as f32 * zoom
    }
}

impl App {
    pub(crate) fn request_settings_window(&self, category: Option<SettingsCat>) {
        let _ = self
            .proxy
            .send_event(UserEvent::OpenSettings(category, None));
    }

    pub(crate) fn open_settings_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        category: Option<SettingsCat>,
        student: Option<String>,
    ) -> bool {
        let category = if self.lite {
            Some(SettingsCat::Appearance)
        } else if student.is_some() {
            Some(SettingsCat::Students)
        } else {
            category
        };
        if self.settings_window.is_none() {
            let (size, position) = crate::socket::read_settings_window_frame();
            let size = size.map_or(DEFAULT_SIZE, |(w, h)| {
                LogicalSize::new(w.max(MIN_SIZE.width), h.max(MIN_SIZE.height))
            });
            let mut attrs = WindowAttributes::default()
                .with_title(crate::native_strings::text("설정").into_owned())
                .with_inner_size(size)
                .with_min_inner_size(MIN_SIZE)
                .with_theme(Some(theme::window_theme()))
                .with_active(!crate::background_launch());
            #[cfg(target_os = "macos")]
            {
                use winit::platform::macos::WindowAttributesExtMacOS;
                attrs = attrs
                    .with_title_hidden(true)
                    .with_titlebar_transparent(true)
                    .with_fullsize_content_view(true);
            }
            if let Some((x, y)) = position {
                let pos = PhysicalPosition::new(x, y);
                if event_loop.available_monitors().any(|monitor| {
                    let start = monitor.position();
                    let size = monitor.size();
                    (start.x..start.x.saturating_add(size.width as i32)).contains(&x)
                        && (start.y..start.y.saturating_add(size.height as i32)).contains(&y)
                }) {
                    attrs = attrs.with_position(pos);
                }
            }
            let result = crate::auxwin::create_untabbed(event_loop, attrs)
                .map(Arc::new)
                .map_err(anyhow::Error::from)
                .and_then(|window| Ok((gpu::GpuRenderer::new(window.clone(), self.font_size)?, window)));
            let (gpu, window) = match result {
                Ok(created) => created,
                Err(error) => {
                    eprintln!("[settings] window creation failed: {error:#}");
                    self.set_toast("설정 창을 열 수 없어요".into());
                    return false;
                }
            };
            window.set_ime_allowed(cfg!(not(target_os = "macos")));
            self.settings_window = Some(SettingsWindow {
                #[cfg(target_os = "macos")]
                shell: crate::macos_ui::settings::Shell::install(&window),
                gpu,
                window,
                input: Input::default(),
                pointer: None,
                focused: false,
                theme: theme::window_theme(),
                last_input_at: Instant::now(),
                frame_save_due: None,
            });
        }
        if let Some(category) = category {
            self.with_settings_window_input(Self::native_settings_blur);
            self.settings_scene.open_category(category);
        }
        self.settings_scene.refresh_cache();
        self.refresh_native_settings_dynamic_cache();
        self.refresh_native_settings_media_cache();
        if let Some(name) = student {
            self.settings_apply(SettingsAction::SelectStudent(name));
        }
        if let Some(view) = &self.settings_window {
            view.window.set_visible(true);
            view.window.set_minimized(false);
            if !crate::background_launch() {
                view.window.focus_window();
            }
        }
        self.chrome_dirty = true;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        self.render_settings_window();
        true
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn mac_settings_shell(&mut self) -> Option<&mut crate::macos_ui::settings::Shell> {
        self.settings_window.as_mut()?.shell.as_mut()
    }

    fn settings_shell_on(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.settings_window.as_ref().is_some_and(|view| view.shell.is_some());
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// 맥 AppKit 글 칸이 글자를 받는 중이면 메뉴의 복사·붙여넣기를 그 칸에 넘긴다. 넘겼으면 `true`.
    /// ⌘C·⌘V 는 앱 메뉴의 자체 항목이라 그냥 두면 wgpu 설정 입력이 가로챈다.
    pub(crate) fn settings_native_edit(&mut self, paste: bool) -> bool {
        #[cfg(target_os = "macos")]
        if self.mac_settings_shell().is_some_and(|shell| shell.editing_text()) {
            return if paste { crate::macos_open::send_paste_action() } else { crate::macos_open::send_copy_action() };
        }
        let _ = paste;
        false
    }

    pub(crate) fn settings_window_handle(&self) -> Option<&Arc<Window>> {
        self.settings_window
            .as_ref()
            .map(|view| &view.window)
    }

    pub(crate) fn settings_window_scale(&self) -> Option<f32> {
        Some(self.settings_window.as_ref()?.scale(self.ui_zoom))
    }

    pub(crate) fn settings_window_cursor(&self) -> (f32, f32) {
        self.settings_window
            .as_ref()
            .map_or((-1.0, -1.0), |view| view.cursor(view.scale(self.ui_zoom)))
    }

    pub(crate) fn capture_settings_window(&mut self, path: String) {
        // GPU 프레임에는 AppKit 부품이 안 찍힌다 — 껍데기가 있으면 창 서버로 이 창을 찍는다.
        #[cfg(target_os = "macos")]
        if let Some(number) = self.mac_settings_shell().map(|shell| shell.window_number()) {
            match crate::proc::command("/usr/sbin/screencapture")
                .args(["-x", "-o", "-l", &number.to_string(), &path])
                .status()
            {
                Ok(status) if status.success() => eprintln!("[settings] captured window {number} → {path}"),
                other => eprintln!("[settings] window capture failed: {other:?}"),
            }
            return;
        }
        if let Some(view) = self.settings_window.as_mut() {
            view.gpu.capture_next = Some(path);
            view.window.request_redraw();
        }
    }

    pub(crate) fn settings_tooltip_deadline(&self) -> Option<Instant> {
        self.settings_window.as_ref()?.gpu.icon_tooltips.deadline()
    }

    pub(crate) fn settings_window_id(&self) -> Option<WindowId> {
        self.settings_window.as_ref().map(|view| view.window.id())
    }

    pub(crate) fn settings_window_open(&self) -> bool {
        self.settings_window.is_some()
    }

    pub(crate) fn settings_window_focused(&self) -> bool {
        self.settings_window
            .as_ref()
            .is_some_and(|view| view.focused)
    }

    pub(crate) fn with_settings_window_input<T>(
        &mut self,
        action: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        let mut input = std::mem::take(&mut self.settings_window.as_mut()?.input);
        input.swap_with(self);
        let result = action(self);
        input.swap_with(self);
        if let Some(view) = self.settings_window.as_mut() {
            view.input = input;
        }
        Some(result)
    }

    pub(crate) fn settings_request_redraw(&self) {
        if let Some(window) = self.settings_paint_window() {
            window.request_redraw();
        }
    }

    pub(crate) fn settings_paint_window(&self) -> Option<&Window> {
        if self.settings_scene.first_run() {
            self.window.as_deref()
        } else {
            self.settings_window
                .as_ref()
                .map(|view| view.window.as_ref())
        }
    }

    pub(crate) fn save_settings_window_frame(&self) {
        let Some(view) = &self.settings_window else {
            return;
        };
        if view.window.is_minimized() == Some(true) || view.window.is_maximized() {
            return;
        }
        let size = view
            .window
            .inner_size()
            .to_logical::<f64>(view.window.scale_factor());
        if size.width <= 0.0 || size.height <= 0.0 {
            return;
        }
        let pos = view.window.outer_position().ok().map(|p| (p.x, p.y));
        crate::socket::write_settings_window_frame((size.width, size.height), pos);
    }

    pub(crate) fn settings_frame_deadline(&self) -> Option<Instant> {
        self.settings_window.as_ref()?.frame_save_due
    }

    pub(crate) fn settings_caret_deadline(&self, now: Instant) -> Option<Instant> {
        let view = self.settings_window.as_ref().filter(|view| view.focused)?;
        self.settings_input?;
        crate::terminal_preferences::blink_phase(crate::BLINK_HALF_PERIOD_MS as u32, now, view.last_input_at).1
    }

    pub(crate) fn tick_settings_window(&mut self) {
        if let Some(view) = self.settings_window.as_mut() {
            if view.gpu.icon_tooltips.advance(Instant::now()) {
                view.window.request_redraw();
            }
        }
        if self
            .settings_frame_deadline()
            .is_some_and(|due| due <= Instant::now())
        {
            self.save_settings_window_frame();
            if let Some(view) = self.settings_window.as_mut() {
                view.frame_save_due = None;
            }
        }
    }

    // The caller holds this window's composer so pending text is saved to its field.
    pub(crate) fn close_settings_window(&mut self) -> bool {
        if self.settings_window.is_none() {
            return false;
        }
        self.save_settings_window_frame();
        self.native_settings_blur();
        self.settings_scene.leave();
        if self.settings_account_confirm() {
            self.account_switch_confirm = None;
        }
        self.machine_edit.take_if(|edit| edit.deleting);
        self.phone_setup = None;
        self.home_pick = None;
        // 붙은 시트를 먼저 뗀다 — 창이 사라진 뒤에는 시트를 끝낼 부모가 없다.
        #[cfg(target_os = "macos")]
        {
            self.mac_confirm_sync();
            self.mac_sheet_sync();
        }
        self.settings_window = None;
        self.chrome_dirty = true;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        true
    }

    /// AppKit 껍데기에서 ⌘F 는 사이드바 검색 칸으로 간다 — wgpu 검색 칸은 그리지 않는다.
    fn settings_shell_find(&mut self, event: &winit::event::KeyEvent) -> bool {
        #[cfg(target_os = "macos")]
        if event.state == ElementState::Pressed
            && self.modifiers.super_key()
            && matches!(&event.logical_key, Key::Character(key) if key.eq_ignore_ascii_case("f"))
        {
            if let Some(shell) = self.mac_settings_shell() {
                shell.focus_search();
                return true;
            }
        }
        let _ = event;
        false
    }

    pub(crate) fn settings_account_confirm(&self) -> bool {
        self.account_switch_confirm
            .as_ref()
            .is_some_and(|p| p.surface == crate::session::ConfirmSurface::Settings)
    }

    pub(crate) fn machine_removal(&self) -> Option<&crate::native_settings::devices::Editor> {
        self.machine_edit.as_ref().filter(|edit| edit.deleting)
    }

    /// 설정 창 위에 확인이 떠 있어 그 뒤가 눌리지 않는 동안.
    pub(crate) fn settings_modal(&self) -> bool {
        self.settings_account_confirm() || self.machine_removal().is_some()
    }

    pub(crate) fn settings_window_event(&mut self, event: WindowEvent) {
        let Some(view) = self.settings_window.as_mut() else {
            return;
        };
        let window = view.window.clone();
        let scale = view.scale(self.ui_zoom);
        if matches!(
            event,
            WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::Ime(_)
        ) {
            view.last_input_at = Instant::now();
        }
        match event {
            WindowEvent::RedrawRequested => self.render_settings_window(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                view.frame_save_due = Some(Instant::now() + Duration::from_secs(1));
                gpu::ensure_view_fills_window(&window);
                gpu::ensure_layer_scale_matches(&window);
                gpu::with_disabled_layer_actions(|| self.render_settings_window());
            }
            WindowEvent::Moved(_) => {
                view.frame_save_due = Some(Instant::now() + Duration::from_secs(1));
            }
            WindowEvent::CloseRequested => {
                self.with_settings_window_input(Self::close_settings_window);
            }
            WindowEvent::Focused(focused) => {
                view.focused = focused;
                if !focused {
                    view.input.modifiers = ModifiersState::empty();
                }
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(mods) => view.input.modifiers = mods.state(),
            WindowEvent::CursorMoved { position, .. } => {
                view.pointer = Some(position);
                let (x, y) = view.cursor(scale);
                view.gpu
                    .icon_tooltips
                    .pointer_changed((x, y), Instant::now());
                let cursor = if self.settings_modal() {
                    winit::window::CursorIcon::Default
                } else {
                    self.native_settings_drag_move(x, y);
                    self.native_settings_cursor(x, y)
                };
                window.set_cursor(cursor);
                window.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                view.pointer = None;
                view.gpu.icon_tooltips.dismiss();
                window.request_redraw();
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let (x, y) = view.cursor(scale);
                if cfg!(target_os = "macos")
                    && !self.settings_shell_on()
                    && state == ElementState::Pressed
                    && (0.0..32.0).contains(&(y * self.ui_zoom))
                {
                    let _ = window.drag_window();
                    return;
                }
                self.with_settings_window_input(|app| {
                    if app.settings_modal() {
                        if state == ElementState::Pressed {
                            if let Some(button) =
                                app.account_switch_confirm.as_ref().and_then(|p| {
                                    p.rects
                                        .iter()
                                        .find(|(_, (rx, ry, rw, rh))| {
                                            x >= *rx && y >= *ry && x < rx + rw && y < ry + rh
                                        })
                                        .map(|(button, _)| *button)
                                })
                            {
                                app.account_switch_pick(button);
                            }
                            let removal = app.machine_removal().and_then(|edit| {
                                edit.rects.iter()
                                    .find(|(_, (rx, ry, rw, rh))| x >= *rx && y >= *ry && x < rx + rw && y < ry + rh)
                                    .map(|(button, _)| *button)
                            });
                            if let Some(button) = removal {
                                app.machine_removal_pick(button);
                            }
                        }
                    } else if state == ElementState::Pressed {
                        app.native_settings_click(x, y);
                    } else if !app.native_settings_finish_range() {
                        app.native_settings_end_drag();
                    }
                });
                window.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let cursor = view.cursor(scale);
                if !self.settings_modal() {
                    self.native_settings_wheel(delta, cursor);
                }
                window.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.with_settings_window_input(|app| {
                    use crate::shortcuts::Shortcut;
                    if event.state == ElementState::Pressed
                        && !event.repeat
                        && (Shortcut::Settings.matches(event.physical_key, app.modifiers)
                            || Shortcut::CloseTab.matches(event.physical_key, app.modifiers))
                    {
                        app.close_settings_window();
                    } else if app.settings_shell_find(&event) {
                    } else if app.machine_removal().is_some() {
                        // Enter 도 취소다 — 목록에서 치던 Enter 가 기기를 지우면 안 된다.
                        if event.state == ElementState::Pressed && !event.repeat
                            && matches!(event.logical_key, Key::Named(NamedKey::Escape | NamedKey::Enter))
                        {
                            app.machine_removal_pick(crate::native_settings::devices::RemoveBtn::Cancel);
                        }
                    } else if app.settings_modal() {
                        if event.state == ElementState::Pressed && !event.repeat {
                            if let Key::Named(NamedKey::Escape | NamedKey::Enter) =
                                event.logical_key
                            {
                                use crate::session::AccountSwitchBtn;
                                app.account_switch_pick(
                                    if event.logical_key == Key::Named(NamedKey::Enter) {
                                        AccountSwitchBtn::Switch
                                    } else {
                                        AccountSwitchBtn::Cancel
                                    },
                                );
                            }
                        }
                    } else {
                        app.native_settings_key(&event);
                    }
                });
                window.request_redraw();
            }
            WindowEvent::Ime(ime) => {
                if !self.settings_modal() {
                    self.with_settings_window_input(|app| app.native_settings_ime(ime));
                }
                window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if !self.settings_modal() {
                    self.with_settings_window_input(|app| app.native_settings_drop(path));
                }
                window.request_redraw();
            }
            _ => {}
        }
    }

    pub(crate) fn render_settings_window(&mut self) {
        let Some(view) = self.settings_window.as_ref() else {
            return;
        };
        let scale = view.scale(self.ui_zoom);
        let size = view.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
        let cursor = view.cursor(scale);
        let caret_on =
            view.focused && crate::chrome::cursor_blink_since(view.last_input_at, Instant::now());
        let titlebar = if cfg!(target_os = "macos") {
            32.0 / self.ui_zoom
        } else {
            0.0
        };
        #[cfg(target_os = "macos")]
        let zoom = f64::from(self.ui_zoom);
        #[cfg(target_os = "macos")]
        let logical = |(x, y, w, h): (f64, f64, f64, f64)| ((x / zoom) as f32, (y / zoom) as f32, (w / zoom) as f32, (h / zoom) as f32);
        #[cfg(target_os = "macos")]
        let body = view.shell.as_ref().map(|shell| logical(shell.body()));
        #[cfg(target_os = "macos")]
        let canvases: Vec<_> = view
            .shell
            .as_ref()
            .map(|shell| shell.canvases().into_iter().map(|(id, at, clip)| (id, logical(at), logical(clip))).collect())
            .unwrap_or_default();
        #[cfg(not(target_os = "macos"))]
        let body: Option<crate::native_settings::Rect> = None;
        self.drain_home_account_toasts();
        let Some(snapshot) = self
            .with_settings_window_input(|app| {
                app.native_settings_snapshot(body.unwrap_or((0.0, 0.0, w, h)), cursor, caret_on, if body.is_some() { 0.0 } else { titlebar })
            })
            .flatten()
        else {
            return;
        };
        #[cfg(target_os = "macos")]
        let (snapshot, appkit) = {
            let mut snapshot = snapshot;
            let appkit = body.map(|_| crate::native_settings::appkit_frame(&snapshot));
            if let Some(frame) = appkit.as_ref() {
                snapshot.appkit_shell = true;
                snapshot.appkit_body = frame.page.is_some();
                snapshot.appkit_canvases = canvases;
            }
            (snapshot, appkit)
        };

        let view = self.settings_window.as_mut().unwrap();
        let theme = theme::window_theme();
        if theme != view.theme {
            view.theme = theme;
            view.window.set_theme(Some(theme));
        }
        let g = &mut view.gpu;
        if (g.config.width, g.config.height) != (size.width, size.height) {
            g.resize(size.width, size.height);
        }
        if g.scale() != scale {
            g.set_scale(scale);
            g.set_font_size(self.font_size);
        }
        g.maintain_atlas();
        g.clear_chrome();
        let output = crate::native_settings::paint(g, &snapshot);
        // 맥은 두 확인 모두 이 창의 시트로 뜬다(`popover_confirm.rs`) — AppKit 폼이 이 그림을 덮는다.
        if !cfg!(target_os = "macos") {
            if let Some(pending) = self
                .account_switch_confirm
                .as_mut()
                .filter(|p| p.surface == crate::session::ConfirmSurface::Settings)
            {
                pending.rects = crate::render::paint_account_switch_confirm(g, (w, h), cursor, pending);
            }
            if let Some(edit) = self.machine_edit.as_mut().filter(|edit| edit.deleting) {
                edit.rects = crate::render::paint_machine_removal(g, (w, h), cursor, edit);
            }
        }
        Self::paint_icon_tooltip(g, cursor, (w, h));
        if let Err(error) = g.render(&[], scale, 0.0, true) {
            eprintln!("[settings] redraw failed: {error:#}");
        }
        #[cfg(target_os = "macos")]
        crate::macos_ui::tooltip::sync(&view.window, g);
        if g.atlas_needs_another_frame() {
            view.window.request_redraw();
        }
        #[cfg(target_os = "macos")]
        if let (Some(frame), Some(shell)) = (appkit, view.shell.as_mut()) {
            // 폼을 새로 세워 비워 둔 자리가 옮겨졌으면 한 번 더 그려 그 자리를 따라간다.
            if shell.sync(frame) {
                view.window.request_redraw();
            }
        }
        self.finish_native_settings_paint(output);
    }
}
