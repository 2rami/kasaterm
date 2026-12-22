use winit::keyboard::{KeyCode, ModifiersState as Mods, NamedKey, PhysicalKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shortcut {
    Named(NamedKey),
    PreviousMatch,
    Settings,
    NewRoom,
    ReopenPane,
    CloseTab,
    SplitColumns,
    SplitRows,
    RefreshRenderer,
    ReloadPage,
    Image(crate::ImageBtn),
}

#[derive(Clone, Copy)]
struct Binding {
    key: KeyCode,
    required: Mods,
    excluded: Mods,
}

impl Shortcut {
    pub(crate) const ESCAPE: NamedKey = NamedKey::Escape;
    pub(crate) const FIND_STEP: NamedKey = NamedKey::Enter;
    pub(crate) const PREVIOUS_PAGE: NamedKey = NamedKey::ArrowLeft;
    pub(crate) const NEXT_PAGE: NamedKey = NamedKey::ArrowRight;
    pub(crate) const PLAY_PAUSE: NamedKey = NamedKey::Space;

    fn binding(self, mac: bool) -> Option<Binding> {
        use KeyCode::{Comma, KeyD, KeyE, KeyR, KeyT, KeyW};
        let host = host_modifiers(mac);
        let alternate = alternate_modifier(mac);
        let (key, extra, excluded) = match self {
            Self::Settings => (Comma, Mods::empty(), Mods::empty()),
            Self::NewRoom => (KeyT, Mods::empty(), alternate),
            Self::ReopenPane => (KeyT, alternate, Mods::empty()),
            Self::CloseTab => (KeyW, Mods::empty(), Mods::empty()),
            Self::SplitColumns => (KeyD, Mods::empty(), alternate),
            Self::SplitRows if mac => (KeyD, alternate, Mods::empty()),
            Self::SplitRows => (KeyE, Mods::empty(), Mods::empty()),
            Self::RefreshRenderer => (KeyR, Mods::SHIFT, Mods::empty()),
            Self::ReloadPage if mac => (KeyR, Mods::empty(), Mods::CONTROL | Mods::ALT | Mods::SHIFT),
            Self::ReloadPage => return None,
            Self::Named(_) | Self::PreviousMatch | Self::Image(_) => return None,
        };
        Some(Binding { key, required: host | extra, excluded })
    }

    pub(crate) fn matches(self, key: PhysicalKey, modifiers: Mods) -> bool {
        if let Some(custom) = self.action().and_then(crate::app_actions::custom) {
            let PhysicalKey::Code(code) = key else { return false };
            return custom.is_some() && crate::lua_config::chord_of(code, modifiers) == custom;
        }
        self.matches_on(key, modifiers, cfg!(target_os = "macos"))
    }

    fn matches_on(self, key: PhysicalKey, modifiers: Mods, mac: bool) -> bool {
        let Some(binding) = self.binding(mac) else { return false };
        key == PhysicalKey::Code(binding.key) && modifiers.contains(binding.required)
            && !modifiers.intersects(binding.excluded)
    }

    pub(crate) fn split(key: PhysicalKey, modifiers: Mods) -> Option<kasa_pty::SplitDir> {
        use kasa_pty::SplitDir::{Horizontal, Vertical};
        let mac = cfg!(target_os = "macos");
        if !modifiers.contains(host_modifiers(mac)) { return None; }
        if Self::SplitColumns.matches(key, modifiers) {
            Some(Horizontal)
        } else if Self::SplitRows.matches(key, modifiers)
            || (mac && key == PhysicalKey::Code(KeyCode::KeyE))
            || (!mac && key == PhysicalKey::Code(KeyCode::KeyD) && modifiers.alt_key())
        {
            Some(Vertical)
        } else {
            None
        }
    }

    pub(crate) fn web_key(self, mac: bool) -> String {
        self.binding(mac).map_or_else(String::new, |binding| format!("{:?}", binding.key))
    }

    pub(crate) fn label(self) -> String {
        self.label_on(cfg!(target_os = "macos"))
    }

    /// 앱 동작 표(`app_actions`)의 이름 — 사람이 고친 키를 툴팁과 키 처리가 함께 본다.
    fn action(self) -> Option<&'static str> {
        Some(match self {
            Self::SplitColumns => "pane.split.right",
            Self::SplitRows => "pane.split.down",
            Self::NewRoom => "room.new",
            Self::ReopenPane => "pane.reopen",
            Self::CloseTab => "tab.close",
            Self::Settings => "settings.toggle",
            Self::RefreshRenderer => "renderer.refresh",
            _ => return None,
        })
    }

    fn label_on(self, mac: bool) -> String {
        if let Some(action) = self.action() {
            let custom = crate::app_actions::custom(action);
            let now = match &custom {
                Some(chord) => chord.clone(),
                None => self.binding(mac).and_then(|b| crate::lua_config::chord_of(b.key, b.required)),
            };
            if let Some(label) = crate::lua_config::shortcut_label(action, now, mac) {
                return label;
            }
            if let Some(chord) = custom {
                return chord.map(|chord| chord.label(mac)).unwrap_or_default();
            }
        }
        let Some(Binding { key, required, .. }) = self.binding(mac) else {
            return match self {
                Self::Named(NamedKey::ArrowLeft) => "←".into(),
                Self::Named(NamedKey::ArrowRight) => "→".into(),
                Self::Named(key) => format!("{key:?}"),
                Self::PreviousMatch => format!("{}{:?}", if mac { "⇧" } else { "Shift+" }, Self::FIND_STEP),
                Self::Image(button) => button.key().into(),
                _ => String::new(),
            };
        };
        let mut label = String::new();
        for (modifier, symbol, name) in [
            (Mods::CONTROL, "⌃", "Ctrl+"),
            (Mods::ALT, "⌥", "Alt+"),
            (Mods::SHIFT, "⇧", "Shift+"),
            (Mods::SUPER, "⌘", "Win+"),
        ] {
            if required.contains(modifier) {
                label.push_str(if mac { symbol } else { name });
            }
        }
        if key == KeyCode::Comma {
            label.push(',');
        } else {
            let code = format!("{key:?}");
            label.push_str(code.strip_prefix("Key").unwrap_or(&code));
        }
        label
    }
}

pub(crate) fn host_modifiers(mac: bool) -> Mods {
    if mac { Mods::SUPER } else { Mods::CONTROL | Mods::SHIFT }
}

pub(crate) fn alternate_modifier(mac: bool) -> Mods {
    if mac { Mods::SHIFT } else { Mods::ALT }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::{Comma, KeyD, KeyE, KeyR, KeyT, KeyW};
    use Shortcut::{CloseTab, NewRoom, RefreshRenderer, ReopenPane, Settings, SplitRows, SplitColumns};

    #[test]
    fn displayed_chords_match_the_keys_dispatched_on_each_platform() {
        for (shortcut, mac, code, mods, label) in [
            (Settings, true, Comma, Mods::SUPER, "⌘,"),
            (Settings, false, Comma, Mods::CONTROL | Mods::SHIFT, "Ctrl+Shift+,"),
            (NewRoom, true, KeyT, Mods::SUPER, "⌘T"),
            (ReopenPane, true, KeyT, Mods::SUPER | Mods::SHIFT, "⇧⌘T"),
            (NewRoom, false, KeyT, Mods::CONTROL | Mods::SHIFT, "Ctrl+Shift+T"),
            (ReopenPane, false, KeyT, Mods::CONTROL | Mods::ALT | Mods::SHIFT, "Ctrl+Alt+Shift+T"),
            (CloseTab, true, KeyW, Mods::SUPER, "⌘W"),
            (CloseTab, false, KeyW, Mods::CONTROL | Mods::SHIFT, "Ctrl+Shift+W"),
            (SplitColumns, true, KeyD, Mods::SUPER, "⌘D"),
            (SplitRows, true, KeyD, Mods::SUPER | Mods::SHIFT, "⇧⌘D"),
            (SplitColumns, false, KeyD, Mods::CONTROL | Mods::SHIFT, "Ctrl+Shift+D"),
            (SplitRows, false, KeyE, Mods::CONTROL | Mods::SHIFT, "Ctrl+Shift+E"),
            (Shortcut::ReloadPage, true, KeyR, Mods::SUPER, "⌘R"),
            (RefreshRenderer, true, KeyR, Mods::SUPER | Mods::SHIFT, "⇧⌘R"),
            (RefreshRenderer, false, KeyR, Mods::CONTROL | Mods::SHIFT, "Ctrl+Shift+R"),
        ] {
            assert_eq!(shortcut.label_on(mac), label);
            assert!(shortcut.matches_on(PhysicalKey::Code(code), mods, mac));
            assert!(!shortcut.matches_on(PhysicalKey::Code(code), Mods::empty(), mac));
        }
        assert!(!NewRoom.matches_on(PhysicalKey::Code(KeyT), Mods::SUPER | Mods::SHIFT, true));
        assert!(!NewRoom.matches_on(PhysicalKey::Code(KeyT), Mods::CONTROL | Mods::SHIFT | Mods::ALT, false));
        assert!(!SplitColumns.matches_on(PhysicalKey::Code(KeyD), Mods::SUPER | Mods::SHIFT, true));
        assert!(!Shortcut::ReloadPage.matches_on(PhysicalKey::Code(KeyR), Mods::SUPER | Mods::SHIFT, true));
        assert_eq!(Shortcut::ReloadPage.web_key(false), "");
        for button in [crate::ImageBtn::ZoomOut, crate::ImageBtn::ZoomIn, crate::ImageBtn::Rotate, crate::ImageBtn::Reset] {
            let key = Shortcut::Image(button).label_on(true);
            assert_eq!(crate::ImageBtn::from_key(&key), Some(button));
        }
    }
}
