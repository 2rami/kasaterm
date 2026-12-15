mod login_item;

pub(crate) use login_item::{LoginItem, status as login_status};

use serde_json::{Value, json};

use crate::{App, socket, theme, version};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    LoginItem(bool),
    ShowWindow(bool),
    Channel(version::Channel),
    AutomaticDownload(bool),
    Icon(Icon),
    #[cfg(target_os = "macos")]
    IconLocation(IconLocation),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Icon {
    #[default]
    Original,
    Dark,
    Monochrome,
    Accent,
}

impl Icon {
    pub(crate) const ALL: [Self; 4] = [Self::Original, Self::Dark, Self::Monochrome, Self::Accent];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Original => "기본",
            Self::Dark => "어두운",
            Self::Monochrome => "단색",
            Self::Accent => "강조색",
        }
    }

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Dark => "dark",
            Self::Monochrome => "monochrome",
            Self::Accent => "accent",
        }
    }

    pub(crate) fn pixels(self, accent: [u8; 4]) -> image::RgbaImage {
        use image::{ImageFormat, RgbaImage};
        use std::sync::LazyLock;

        static ORIGINAL: LazyLock<RgbaImage> = LazyLock::new(|| {
            image::load_from_memory_with_format(
                include_bytes!("../../../assets/AppIcon.iconset/icon_256x256.png"),
                ImageFormat::Png,
            )
            .expect("valid bundled Kasaterm icon")
            .into_rgba8()
        });

        let mut icon = ORIGINAL.clone();
        if self == Self::Original {
            return icon;
        }
        for pixel in icon.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let gray = ((u32::from(r) * 54 + u32::from(g) * 183 + u32::from(b) * 19) / 256) as u8;
            let rgb = match self {
                Self::Dark => {
                    let shade = (u16::from(gray) * 3 / 4) as u8;
                    [224 - shade, 232 - shade, 252 - shade]
                }
                Self::Monochrome => [gray; 3],
                Self::Accent => {
                    let tint = u16::from(gray);
                    std::array::from_fn(|i| {
                        let mid = u16::from(accent[i]);
                        if tint < 128 {
                            (mid * tint / 128) as u8
                        } else {
                            (mid + (255 - mid) * (tint - 128) / 127) as u8
                        }
                    })
                }
                Self::Original => unreachable!(),
            };
            pixel.0 = [rgb[0], rgb[1], rgb[2], a];
        }
        icon
    }
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum IconLocation {
    #[default]
    Both,
    Dock,
    MenuBar,
}

#[cfg(target_os = "macos")]
impl IconLocation {
    pub(crate) const ALL: [Self; 3] = [Self::Both, Self::Dock, Self::MenuBar];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Both => "Dock과 메뉴 막대",
            Self::Dock => "Dock만",
            Self::MenuBar => "메뉴 막대만",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Dock => "dock",
            Self::MenuBar => "menu_bar",
        }
    }

    fn apply(self) -> bool {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let policy = if self == Self::MenuBar {
            NSApplicationActivationPolicy::Accessory
        } else {
            NSApplicationActivationPolicy::Regular
        };
        let app = NSApplication::sharedApplication(mtm);
        // AppKit returns false when this policy is already active.
        app.activationPolicy() == policy || app.setActivationPolicy(policy)
    }
}

pub(crate) struct State {
    pub(crate) show_window: bool,
    pub(crate) icon: Icon,
    #[cfg(target_os = "macos")]
    pub(crate) icon_location: IconLocation,
    applied_icon: Option<(Icon, [u8; 4])>,
}

impl State {
    pub(crate) fn read(settings: &Value) -> Self {
        Self {
            show_window: settings["show_window_on_launch"].as_bool().unwrap_or(true),
            icon: Icon::ALL.into_iter()
                .find(|icon| Some(icon.key()) == settings["app_icon"].as_str())
                .unwrap_or_default(),
            #[cfg(target_os = "macos")]
            icon_location: IconLocation::ALL.into_iter()
                .find(|location| Some(location.key()) == settings["app_icon_location"].as_str())
                .unwrap_or_default(),
            applied_icon: None,
        }
    }
}

impl App {
    pub(crate) fn apply_general_setting(&mut self, change: Change) {
        if let Err(error) = self.change_general_setting(change) {
            self.set_toast(error);
        }
    }

    fn change_general_setting(&mut self, change: Change) -> Result<(), String> {
        let save = |entries: &[(&str, Value)]| {
            let failed = || crate::native_strings::text("앱 설정을 저장하지 못했어요").into_owned();
            let path = socket::settings_file_path().ok_or_else(failed)?;
            kasa_device::account_sync::local::edit_json(&path, json!({}), |settings| {
                let settings = settings.as_object_mut().ok_or_else(failed)?;
                for (key, value) in entries {
                    settings.insert((*key).into(), value.clone());
                }
                Ok(())
            })
            .map_err(|_| failed())
        };
        match change {
            Change::LoginItem(enabled) => {
                let before = login_item::status();
                login_item::set_enabled(enabled)?;
                if let Err(error) = save(&[("open_at_login", json!(enabled))]) {
                    let _ = login_item::set_enabled(before.requested());
                    return Err(error);
                }
            }
            Change::ShowWindow(show) => {
                save(&[("show_window_on_launch", json!(show))])?;
                self.general.show_window = show;
            }
            Change::Channel(_) | Change::AutomaticDownload(_) => {
                let prefs = version::UpdateSettings::read(&socket::read_settings());
                let (channel, automatic) = match change {
                    Change::Channel(channel) if prefs.launcher.is_none() => {
                        (channel, channel == version::Channel::Preview && prefs.policy.automatic)
                    }
                    Change::AutomaticDownload(automatic) if prefs.policy.channel == version::Channel::Preview => {
                        (prefs.policy.channel, automatic)
                    }
                    _ => return Ok(()),
                };
                save(&[
                    ("update_channel", json!(channel.key())),
                    ("automatic_update_on_quit", json!(automatic)),
                ])?;
                // Revoking consent has to stop new automatic actions on the
                // current feed too. Enabling them waits for the next session.
                if !automatic {
                    crate::update_card::set_automatic(false);
                }
            }
            Change::Icon(icon) => {
                save(&[("app_icon", json!(icon.key()))])?;
                self.general.icon = icon;
                self.sync_application_icon();
            }
            #[cfg(target_os = "macos")]
            Change::IconLocation(location) => {
                let before = self.general.icon_location;
                if !crate::background_launch() && !self.apply_icon_location(location) {
                    self.apply_icon_location(before);
                    return Err(crate::native_strings::text("아이콘 표시 위치를 바꾸지 못했어요").into_owned());
                }
                if let Err(error) = save(&[("app_icon_location", json!(location.key()))]) {
                    if !crate::background_launch() {
                        self.apply_icon_location(before);
                    }
                    return Err(error);
                }
                self.general.icon_location = location;
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn apply_icon_location(&mut self, location: IconLocation) -> bool {
        if location == IconLocation::MenuBar && self.tray.is_none() {
            return false;
        }
        if location != IconLocation::Dock {
            if let Some(tray) = self.tray.as_mut() {
                if !tray.set_icon_enabled(true) {
                    return false;
                }
            }
        }
        location.apply() && self.tray.as_mut().is_none_or(|tray| {
            tray.set_icon_enabled(location != IconLocation::Dock)
        })
    }

    pub(crate) fn sync_application_icon(&mut self) {
        if self.viewer_only || self.lite {
            return;
        }
        let icon = self.general.icon;
        let accent = if icon == Icon::Accent { theme::accent() } else { [0; 4] };
        if self.general.applied_icon == Some((icon, accent)) {
            return;
        }

        #[cfg(target_os = "macos")]
        {
            use objc2::{AnyThread, MainThreadMarker};
            use objc2_app_kit::{NSApplication, NSImage};
            use objc2_foundation::NSData;

            let Some(mtm) = MainThreadMarker::new() else { return };
            let native_icon = if icon == Icon::Original {
                None
            } else {
                let mut png = std::io::Cursor::new(Vec::new());
                if icon.pixels(accent).write_to(&mut png, image::ImageFormat::Png).is_err() {
                    return;
                }
                let Some(native) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png.get_ref())) else {
                    return;
                };
                Some(native)
            };
            // NSApplication owns the running Dock icon without altering signed resources.
            unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(native_icon.as_deref()) };
        }
        #[cfg(not(target_os = "macos"))]
        {
            let Some(window) = self.window.as_ref() else { return };
            let native_icon = if icon == Icon::Original {
                None
            } else {
                let pixels = icon.pixels(accent);
                let (width, height) = pixels.dimensions();
                winit::window::Icon::from_rgba(pixels.into_raw(), width, height).ok()
            };
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows;
                window.set_taskbar_icon(native_icon.clone());
            }
            window.set_window_icon(native_icon);
        }
        self.general.applied_icon = Some((icon, accent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_unknown_preferences_use_the_existing_startup_and_icon() {
        for saved in [json!({}), json!({"show_window_on_launch": "off", "app_icon": "unknown"})] {
            let state = State::read(&saved);
            assert!(state.show_window);
            assert_eq!(state.icon, Icon::Original);
            #[cfg(target_os = "macos")]
            assert_eq!(state.icon_location, IconLocation::Both);
        }
        let hidden = State::read(&json!({"show_window_on_launch": false, "app_icon": "monochrome"}));
        assert!(!hidden.show_window);
        assert_eq!(hidden.icon, Icon::Monochrome);
    }

    #[test]
    fn icon_variants_keep_the_original_shape_and_use_the_accent() {
        let base = Icon::Original.pixels([0; 4]);
        for icon in [Icon::Dark, Icon::Monochrome, Icon::Accent] {
            let variant = icon.pixels([144, 58, 201, 255]);
            assert_eq!(variant.dimensions(), base.dimensions());
            assert_ne!(variant, base);
            assert!(variant.pixels().zip(base.pixels()).all(|(a, b)| a[3] == b[3]));
        }
        assert_ne!(Icon::Accent.pixels([22, 80, 110, 255]), Icon::Accent.pixels([155, 40, 13, 255]));
    }
}
