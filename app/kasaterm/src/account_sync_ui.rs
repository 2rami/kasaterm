use super::*;

fn editing_synced_setting(input: Option<SettingsInput>, device_name_edit: bool) -> bool {
    device_name_edit || input.is_some_and(|field| !matches!(field,
        SettingsInput::Search | SettingsInput::MachineLabel | SettingsInput::MachineAddress))
}

impl App {
    pub(crate) fn register_account_sync(&self) {
        let proxy = self.proxy.clone();
        kasa_device::account_sync::set_apply_hook(Arc::new(move |request| {
            // Off the GUI thread: the keychain read behind the workbench proof is a child process.
            crate::session::observe_workbench_identity();
            let (tx, rx) = std::sync::mpsc::channel();
            proxy.send_event(UserEvent::AccountSyncApply(request, tx)).map_err(|_| "app closed".to_string())?;
            rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(|_| "app sync apply timed out".to_string())?
        }));
        // 금고 열쇠가 있는 기기에서만 일한다 — 사람이 설정에서 금고를 만들거나 등록해야 생긴다.
        kasa_device::login_vault::spawn();
        // 북마크·탭 동기화도 같은 금고 열쇠의 갈래로, 사람이 설정에서 켠 것만 한다.
        kasa_device::browser_sync::spawn(crate::render::pane_identity::local_device_name);
    }

    pub(crate) fn show_terminal_text(&mut self, text: terminal_text::Preferences) {
        if let Some(view) = self.settings_window.as_mut() {
            view.gpu.apply_terminal_text(text.clone());
        }
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.apply_terminal_text(text);
        }
    }

    fn reload_terminal_text(&mut self, settings: &serde_json::Value) {
        let text = terminal_text::Preferences::from_settings(settings);
        if self.gpu.as_ref().is_none_or(|gpu| gpu.terminal_text == text) { return; }
        for terminal in &mut self.aux.terminals { terminal.gpu.set_ligatures(text.ligatures); }
        self.show_terminal_text(text);
    }

    pub(crate) fn apply_account_sync(&mut self, request: kasa_device::account_sync::PendingApply) -> Result<(), String> {
        // Search is local-only; connection drafts compare their saved entry on commit.
        // Leaving either open must not stall account synchronization indefinitely.
        if editing_synced_setting(self.settings_input, self.device_name_edit.is_some()) {
            return Err("settings edit in progress".into());
        }
        let refresh = request.changes_runtime();
        let students = ["character_theme", "character_picks"].iter().any(|key| request.changes_setting(key));
        let names = request.changes_setting("device_names");
        kasa_device::account_sync::apply_pending(request)?;
        if !refresh { return Ok(()); }
        let settings = socket::read_settings();
        let persona = self.set_claude_persona;
        self.set_claude_persona = socket::read_claude_persona();
        self.set_file_tree_default = socket::read_file_tree_default();
        self.set_status_h = socket::read_status_h();
        self.set_statusbar = statusbar_config::Prefs::from_settings(&settings);
        self.weather.settings = crate::weather::WeatherState::load(settings.get("weather"));
        self.weather_settings_changed();
        self.place_tabs(socket::read_tab_position());
        self.reload_pane_options(&settings);
        self.reload_shortcuts(&settings);
        self.cursor_shape = socket::read_cursor_shape();
        self.cursor_thickness = socket::read_cursor_thickness();
        self.terminal_prefs = terminal_preferences::Prefs::from_settings(&settings);
        self.mouse_cursor = socket::read_mouse_cursor();
        self.reload_terminal_text(&settings);
        self.font_size = socket::read_font_size();
        theme::apply_from_settings_read_only();
        self.general.icon = crate::app_general::Icon::from_key(settings["app_icon"].as_str());
        self.sync_application_icon();
        if persona != self.set_claude_persona { self.regen_pane_shims(); }
        // Before the settings cache reloads: it reads the roster and theme cards through these.
        if students { self.reload_student_choices(); }
        if names { crate::render::pane_identity::reload_device_colors(); }
        self.settings_scene.refresh_cache();
        self.refresh_native_settings_dynamic_cache();
        self.reload_native_settings_media_cache();
        self.apply_effective_scale();
        self.repaint_all();
        if let Some(window) = &self.window { window.request_redraw(); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_search_and_connection_drafts_do_not_pause_account_sync() {
        for input in [None, Some(SettingsInput::Search), Some(SettingsInput::MachineLabel), Some(SettingsInput::MachineAddress)] {
            assert!(!editing_synced_setting(input, false));
        }
        assert!(editing_synced_setting(Some(SettingsInput::DeviceName), false));
        assert!(editing_synced_setting(Some(SettingsInput::DeviceAccountPassword), false));
        assert!(editing_synced_setting(Some(SettingsInput::CwdPath), false));
        assert!(editing_synced_setting(None, true));
    }
}
