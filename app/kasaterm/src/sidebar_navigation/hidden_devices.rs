//! 숨긴 기기 — 기기 메뉴 「기기 숨기기」가 사이드바에서 그 기기 절을 통째로 치우고, 기기 목록 끝
//! 「숨긴 기기 N」에서 다시 보인다(방의 「숨긴 방 N」과 같은 결). 화면에서만 치운다 — 거울 연결·원본
//! 칸·그 기기의 작업, 방 번호·단축키는 그대로다.
//!
//! 이 기기의 settings.json `sidebar_hidden_devices` 에 둔다(기기 순서·접힘과 같은 자리). 계정으로
//! 맞추지 않는다 — 기기마다 보이는 「다른 기기」가 다르고, 한 기기에서 치운 것이 다른 화면에서 사라지면
//! 그 화면에서는 왜 없는지 알 길이 없다.

use super::*;
use super::room_cards::{HiddenEntry, HIDDEN_ROW};

pub(super) fn height(nav: &NavigationState, machines: &[state::MachinesColMachine]) -> f32 {
    let count = machines.iter().filter(|m| nav.hidden_devices.contains(&m.label)).count();
    if count == 0 { 0.0 } else { HIDDEN_GAP + HIDDEN_ROW * (1 + if nav.hidden_devices_open { count } else { 0 }) as f32 }
}

/// 기기 묶음 테두리와 붙지 않게 띄운다.
const HIDDEN_GAP: f32 = 4.0;

pub(super) fn draw(g: &mut gpu::GpuRenderer, hits: &mut Vec<(Action, Rect)>, open: bool, hidden: &std::collections::BTreeSet<String>,
    machines: &[state::MachinesColMachine], cursor: (f32, f32), width: f32, y: f32, view: Rect) {
    let entries: Vec<HiddenEntry> = machines.iter().filter(|m| hidden.contains(&m.label)).map(|m| HiddenEntry {
        name: crate::render::pane_identity::device_name(&m.label),
        icon: Some(crate::device_icons::icon(&m.label)),
        action: Action::ShowHiddenDevice(m.label.clone()),
    }).collect();
    room_cards::draw_hidden_list(g, hits, &format!("숨긴 기기 {}", entries.len()), open, Action::HiddenDevices,
        &entries, cursor, width, y + HIDDEN_GAP, view);
}

impl App {
    pub(crate) fn hide_sidebar_device(&mut self, label: &str) {
        if label.is_empty() { return; }
        self.info.navigation.hidden_devices.insert(label.to_string());
        self.sidebar_hidden_devices_changed(true);
    }

    pub(super) fn show_sidebar_device(&mut self, label: &str) {
        self.info.navigation.hidden_devices.remove(label);
        self.sidebar_hidden_devices_changed(true);
    }

    pub(super) fn toggle_hidden_sidebar_devices(&mut self) {
        let nav = &mut self.info.navigation;
        nav.hidden_devices_open = !nav.hidden_devices_open;
        self.sidebar_hidden_devices_changed(false);
    }

    fn sidebar_hidden_devices_changed(&mut self, save: bool) {
        if save {
            socket::write_setting("sidebar_hidden_devices",
                serde_json::json!(self.info.navigation.hidden_devices.iter().collect::<Vec<_>>()));
        }
        self.close_freeze.thaw();
        if let Some(window) = &self.window {
            let height = window.inner_size().height as f32 / self.effective_scale();
            self.sidebar_scroll_px = self.sidebar_scroll_px.clamp(0.0, self.sidebar_max_scroll(height));
        }
        self.chrome_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(label: &str) -> state::MachinesColMachine {
        let mut m = device_probe::fixture(label, 2);
        m.online = label != "off";
        m
    }

    #[test]
    fn hidden_devices_leave_the_layout_but_keep_room_numbering_and_saved_choice() {
        let settings = serde_json::json!({"sidebar_hidden_devices": ["mini", "gone"]});
        let mut info = state::InfoState { navigation: NavigationState::from_settings(&settings), ..Default::default() };
        info.machines_col.machines = vec![machine("mini"), machine("off"), machine("pc")];
        let keys: Vec<_> = devices::sections(&info, crate::SIDEBAR_W, 0.0).into_iter().map(|s| s.key).collect();
        assert_eq!(keys, ["", "off", "pc"]);
        assert_eq!(section_labels(&info), ["mini", "off", "pc"]);
        // 명부에 없는 기기는 세지 않되 기억은 남긴다 — 다시 붙으면 숨은 채로 돌아온다.
        assert_eq!(height(&info.navigation, &info.machines_col.machines), HIDDEN_GAP + HIDDEN_ROW);
        assert!(info.navigation.hidden_devices.contains("gone"));
        info.navigation.hidden_devices_open = true;
        info.navigation.hidden_devices.insert("off".into());
        assert_eq!(height(&info.navigation, &info.machines_col.machines), HIDDEN_GAP + HIDDEN_ROW * 3.0);
        let keys: Vec<_> = devices::sections(&info, crate::SIDEBAR_W, 0.0).into_iter().map(|s| s.key).collect();
        assert_eq!(keys, ["", "pc"]);
        info.navigation.hidden_devices.clear();
        assert_eq!(height(&info.navigation, &info.machines_col.machines), 0.0);
    }
}
