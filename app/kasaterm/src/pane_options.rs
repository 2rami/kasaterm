use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::{App, ImeFocus, TITLE_HEIGHT, WINDOW_PADDING, socket, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Header {
    Handle,
    Always,
    Hover,
    Hidden,
}

static HEADER: AtomicU8 = AtomicU8::new(Header::Handle as u8);

impl Header {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 4] = [
        (Self::Always, "bar", "항상"),
        (Self::Hover, "hover", "마우스를 올릴 때"),
        (Self::Hidden, "hidden", "숨김"),
        (Self::Handle, "handle", "점 세 개"),
    ];

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        Self::CHOICES.iter().find(|(_, key, _)| *key == id).map(|(header, _, _)| *header)
    }

    pub(crate) fn id(self) -> &'static str {
        choice_id(self, &Self::CHOICES)
    }

    pub(crate) fn current() -> Self {
        match HEADER.load(Ordering::Relaxed) {
            1 => Self::Always,
            2 => Self::Hover,
            3 => Self::Hidden,
            _ => Self::Handle,
        }
    }

    pub(crate) fn set(self) -> bool {
        HEADER.swap(self as u8, Ordering::Relaxed) != self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FocusColor {
    Automatic,
    Accent,
    Palette,
    Text,
}

impl FocusColor {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 4] = [
        (Self::Automatic, "auto", "자동"),
        (Self::Accent, "accent", "강조색"),
        (Self::Palette, "palette", "팔레트"),
        (Self::Text, "text", "글자색"),
    ];

    pub(crate) fn color(self, palette_index: u8) -> Option<[u8; 4]> {
        match self {
            Self::Automatic => None,
            Self::Accent => Some(theme::accent()),
            Self::Palette => {
                let [r, g, b] = theme::ansi16(palette_index.into());
                Some([r, g, b, 255])
            }
            Self::Text => Some(theme::fg()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LastTab {
    Default,
    CloseRoom,
    KeepRoom,
}

impl LastTab {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::Default, "default", "기본"),
        (Self::CloseRoom, "close_room", "방 닫기"),
        (Self::KeepRoom, "keep_room", "방 남기기"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaneOptions {
    pub padding_x: u8,
    pub padding_y: u8,
    pub highlight: bool,
    pub focus_color: FocusColor,
    pub focus_palette_index: u8,
    pub focus_opacity: u8,
    pub inactive_dim: u8,
    pub autobalance: bool,
    pub focus_follows_mouse: bool,
    pub last_tab: LastTab,
    pub close_grace: u16,
    pub tab_icons_color: bool,
    pub tabs_fill: bool,
}

impl PaneOptions {
    pub(crate) const COMFORTABLE: (u8, u8) = (6, 0);
    pub(crate) const COMPACT: (u8, u8) = (2, 0);
    pub(crate) const MAX_PADDING: u8 = 32;
    pub(crate) const MAX_GRACE: u16 = 300;

    pub(crate) fn load(settings: &Value) -> Self {
        let number = |key: &str, default: u64, max: u64| {
            settings[key].as_u64().unwrap_or(default).min(max)
        };
        let toggle = |key: &str, default| settings[key].as_bool().unwrap_or(default);
        Self {
            padding_x: number("pane_padding_x", Self::COMFORTABLE.0.into(), Self::MAX_PADDING.into()) as u8,
            padding_y: number("pane_padding_y", Self::COMFORTABLE.1.into(), Self::MAX_PADDING.into()) as u8,
            highlight: toggle("pane_focus_highlight", true),
            focus_color: read_choice(settings, "pane_focus_color", &FocusColor::CHOICES),
            focus_palette_index: number("pane_focus_palette_index", 4, 15) as u8,
            focus_opacity: number("pane_focus_opacity", 100, 100) as u8,
            inactive_dim: number("pane_inactive_dim", 30, 100) as u8,
            autobalance: toggle("pane_autobalance", true),
            focus_follows_mouse: toggle("pane_focus_follows_mouse", false),
            last_tab: read_choice(settings, "last_tab_action", &LastTab::CHOICES),
            close_grace: number("closed_pane_grace_secs", 10, Self::MAX_GRACE.into()) as u16,
            tab_icons_color: toggle("tab_icons_color", false),
            tabs_fill: toggle("tabs_fill", false),
        }
    }

    pub(crate) fn padding(self) -> (f32, f32) {
        (self.padding_x.into(), self.padding_y.into())
    }
}

fn read_choice<T: Copy>(settings: &Value, key: &str, choices: &[(T, &str, &str)]) -> T {
    let id = settings[key].as_str();
    choices.iter().find(|(_, key, _)| Some(*key) == id).unwrap_or(&choices[0]).0
}

fn choice_id<'a, T: PartialEq>(value: T, choices: &[(T, &'a str, &str)]) -> &'a str {
    choices.iter().find(|(item, _, _)| *item == value).unwrap().1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    PaddingX(u8),
    PaddingY(u8),
    Density(u8, u8),
    Highlight(bool),
    FocusColor(FocusColor),
    FocusPaletteIndex(u8),
    FocusOpacity(u8),
    InactiveDim(u8),
    Autobalance(bool),
    FocusFollowsMouse(bool),
    LastTab(LastTab),
    CloseGrace(u16),
    TabIconsColor(bool),
    TabsFill(bool),
}

impl App {
    pub(crate) fn apply_pane_option(&mut self, option: Change) {
        use Change::*;

        let (key, value) = match option {
            PaddingX(px) => ("pane_padding_x", json!(px)),
            PaddingY(px) => ("pane_padding_y", json!(px)),
            Density(x, y) => {
                if let Some(path) = socket::settings_file_path() {
                    let _ = kasa_device::account_sync::local::edit_json(&path, json!({}), |settings| {
                        let settings = settings.as_object_mut().ok_or("settings is not an object")?;
                        settings.insert("pane_padding_x".into(), json!(x));
                        settings.insert("pane_padding_y".into(), json!(y));
                        Ok(())
                    });
                }
                self.reload_pane_options(&socket::read_settings());
                return;
            }
            Highlight(on) => ("pane_focus_highlight", json!(on)),
            FocusColor(color) => ("pane_focus_color", json!(choice_id(color, &self::FocusColor::CHOICES))),
            FocusPaletteIndex(index) => ("pane_focus_palette_index", json!(index)),
            FocusOpacity(percent) => ("pane_focus_opacity", json!(percent)),
            InactiveDim(percent) => ("pane_inactive_dim", json!(percent)),
            Autobalance(on) => ("pane_autobalance", json!(on)),
            FocusFollowsMouse(on) => ("pane_focus_follows_mouse", json!(on)),
            LastTab(action) => ("last_tab_action", json!(choice_id(action, &self::LastTab::CHOICES))),
            CloseGrace(secs) => ("closed_pane_grace_secs", json!(secs)),
            TabIconsColor(on) => ("tab_icons_color", json!(on)),
            TabsFill(on) => ("tabs_fill", json!(on)),
        };
        socket::write_setting(key, value);
        self.reload_pane_options(&socket::read_settings());
    }

    pub(crate) fn reload_pane_options(&mut self, settings: &Value) {
        let next = PaneOptions::load(settings);
        let padding_changed = next.padding() != self.pane_options.padding();
        self.pane_options = next;
        let header = Header::from_id(settings["pane_header"].as_str().unwrap_or("")).unwrap_or(Header::Handle);
        let header_changed = header.set();
        if header_changed {
            self.handle_menu = None;
        }
        if padding_changed || header_changed {
            let (cols, rows) = self.window_cells();
            self.resize_backend(cols, rows);
            self.update_aux_terminal_padding();
        }
        self.repaint_all();
    }

    pub(crate) fn focus_hovered_pane(&mut self) {
        if !self.pane_options.focus_follows_mouse || !self.window_focused
            || !self.pressed_pointer_buttons.is_empty() || self.header_drag.is_some() || self.tab_drag.is_some()
            || self.win_tab_drag.is_some() || self.mouse_forward_pane.is_some() || self.drag_anchor.is_some()
            || self.in_preedit || !self.preedit.is_empty()
            || self.ime_focus.as_ref().is_some_and(|focus| !matches!(focus, ImeFocus::Pane(_)))
            || self.main_pointer_modal() || self.internal_room_active_any()
            || self.handle_menu.is_some() || self.statusbar.popover.is_some() || self.account_menu
            || self.file_tree.ctx_menu.is_some() || self.sidebar_menu.is_some()
            || self.info.pane_menu.is_some() || self.info.machine_menu.is_some()
            || self.shell_picker.is_open()
            || self.side_column_covers_workspace()
        {
            return;
        }
        if self.pty_layout.as_ref().is_none_or(|tree| tree.leaves().len() < 2) {
            return;
        }
        let (x, y) = self.cursor_px;
        let left = WINDOW_PADDING + self.effective_sidebar_w();
        let (cols, rows) = self.window_cells();
        let hit = self.effective_leaf_rects(cols, rows).into_iter().find(|(_, cx, cy, cw, ch)| {
            let bx = left + f32::from(*cx) * self.cell.w;
            let by = TITLE_HEIGHT + f32::from(*cy) * self.cell.h;
            x >= bx && x < bx + f32::from(*cw) * self.cell.w
                && y >= by && y < by + f32::from(*ch) * self.cell.h
        });
        if let Some((pane, ..)) = hit {
            if self.ws.lock().unwrap().active_pane.as_deref() != Some(pane.as_str()) {
                self.focus_pane(&pane);
            }
        }
    }

    pub(crate) fn closed_pane_grace(&self) -> Duration {
        let seconds = std::env::var("KASATERM_CLOSED_GRACE_SECS")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|s| *s > 0)
            .unwrap_or(self.pane_options.close_grace.into());
        Duration::from_secs(seconds.min(PaneOptions::MAX_GRACE.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_settings_keep_previous_defaults_and_bound_dimensions() {
        let defaults = PaneOptions::load(&json!({}));
        assert_eq!(defaults.padding(), (6.0, 0.0));
        assert_eq!(defaults.inactive_dim, 30);
        assert_eq!(defaults.close_grace, 10);
        assert!(defaults.autobalance);
        assert_eq!(Header::from_id("handle"), Some(Header::Handle));
        assert_eq!(Header::from_id("bar"), Some(Header::Always));

        let custom = PaneOptions::load(&json!({
            "pane_padding_x": 1000, "pane_padding_y": 8,
            "pane_focus_color": "palette", "pane_inactive_dim": -1,
            "last_tab_action": "keep_room", "closed_pane_grace_secs": 0,
        }));
        assert_eq!(custom.padding(), (32.0, 8.0));
        assert_eq!(custom.focus_color, FocusColor::Palette);
        assert_eq!(custom.inactive_dim, 30);
        assert_eq!(custom.last_tab, LastTab::KeepRoom);
        assert_eq!(custom.close_grace, 0);
    }
}
