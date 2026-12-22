mod login_item;

pub(crate) use login_item::{LoginItem, status as login_status};

use serde_json::{Value, json};

use crate::{App, socket, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    LoginItem(bool),
    ShowWindow(bool),
    AutomaticDownload(bool),
    Icon(Icon),
    #[cfg(target_os = "macos")]
    IconLocation(IconLocation),
}

/// 원본 아이콘을 바탕으로 따로 그린 그림들 — 계절·날씨·옷을 바꾼 것과 어두운·단색·강조색.
/// 그림은 `assets/AppIcon-variants/` 의 512px JPEG 이고, 모양(둥근 네모의 알파)은 원본 아이콘에서 가져온다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Icon {
    #[default]
    Original,
    Dark,
    Night,
    Rain,
    RainNight,
    Snow,
    Sakura,
    Sunset,
    Raincoat,
    Winter,
    Summer,
    Hoodie,
    Pajama,
    Monochrome,
    Accent,
}

impl Icon {
    pub(crate) const ALL: [Self; 15] = [Self::Original, Self::Dark, Self::Night, Self::Rain, Self::RainNight, Self::Snow, Self::Sakura, Self::Sunset, Self::Raincoat, Self::Winter, Self::Summer, Self::Hoodie, Self::Pajama, Self::Monochrome, Self::Accent];

    pub(crate) fn from_key(key: Option<&str>) -> Self {
        Self::ALL.into_iter().find(|icon| Some(icon.key()) == key).unwrap_or_default()
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Original => "기본",
            Self::Dark => "어두운",
            Self::Night => "밤",
            Self::Rain => "비",
            Self::RainNight => "비 오는 밤",
            Self::Snow => "눈",
            Self::Sakura => "벚꽃",
            Self::Sunset => "노을",
            Self::Raincoat => "우비",
            Self::Winter => "겨울옷",
            Self::Summer => "여름",
            Self::Hoodie => "후드티",
            Self::Pajama => "잠옷",
            Self::Monochrome => "단색",
            Self::Accent => "강조색",
        }
    }

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Dark => "dark",
            Self::Night => "night",
            Self::Rain => "rain",
            Self::RainNight => "rain_night",
            Self::Snow => "snow",
            Self::Sakura => "sakura",
            Self::Sunset => "sunset",
            Self::Raincoat => "raincoat",
            Self::Winter => "winter",
            Self::Summer => "summer",
            Self::Hoodie => "hoodie",
            Self::Pajama => "pajama",
            Self::Monochrome => "monochrome",
            Self::Accent => "accent",
        }
    }

    /// AppKit 이 쓰는 그림 — Dock 아이콘과 맥 새 버전 알림이 같은 그림을 쓴다.
    #[cfg(target_os = "macos")]
    pub(crate) fn ns_image(self, accent: [u8; 4]) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
        ns_image_from(&self.pixels(accent))
    }

    /// Dock 은 실행 중에 받은 그림을 칸 끝까지 그린다. 번들 아이콘은 macOS 격자(1024 중 824)로 줄여 그려지므로
    /// 같은 여백을 둬야 바꾼 아이콘이 다른 앱보다 커 보이지 않는다.
    #[cfg(target_os = "macos")]
    fn dock_pixels(self, accent: [u8; 4]) -> image::RgbaImage {
        let art = self.pixels(accent);
        let side = art.width();
        let body = side * 824 / 1024;
        let art = image::imageops::resize(&art, body, body, image::imageops::FilterType::Lanczos3);
        let mut canvas = image::RgbaImage::new(side, side);
        let inset = i64::from((side - body) / 2);
        image::imageops::overlay(&mut canvas, &art, inset, inset);
        canvas
    }

    /// 이 아이콘을 `(x, y)` 에 `size` 정사각으로 — 강조색 아이콘은 지금 강조색으로 다시 굽는다.
    pub(crate) fn queue_image(self, g: &mut crate::gpu::GpuRenderer, x: f32, y: f32, size: f32) {
        let accent = crate::theme::accent();
        let key = if self == Icon::Accent {
            format!("app-icon-accent:{:02x}{:02x}{:02x}", accent[0], accent[1], accent[2])
        } else {
            format!("app-icon:{}", self.key())
        };
        if !g.has_image(&key) {
            if self == Icon::Accent {
                g.drop_images_with_prefix("app-icon-accent:");
            }
            // 512px 그림을 작은 타일에 그대로 올리면 GPU 축소가 선을 깨뜨린다 — 미리 면적 평균으로 줄인다.
            let pixels = image::imageops::thumbnail(&self.pixels(accent), 128, 128);
            g.upload_image(&key, pixels.as_raw(), pixels.width(), pixels.height());
        }
        g.queue_image_above(&key, x, y, size, size);
    }

    fn painting(self) -> Option<&'static [u8]> {
        Some(match self {
            Self::Original => return None,
            Self::Dark => include_bytes!("../../../assets/AppIcon-variants/dark.jpg"),
            Self::Night => include_bytes!("../../../assets/AppIcon-variants/night.jpg"),
            Self::Rain => include_bytes!("../../../assets/AppIcon-variants/rain.jpg"),
            Self::RainNight => include_bytes!("../../../assets/AppIcon-variants/rain_night.jpg"),
            Self::Snow => include_bytes!("../../../assets/AppIcon-variants/snow.jpg"),
            Self::Sakura => include_bytes!("../../../assets/AppIcon-variants/sakura.jpg"),
            Self::Sunset => include_bytes!("../../../assets/AppIcon-variants/sunset.jpg"),
            Self::Raincoat => include_bytes!("../../../assets/AppIcon-variants/raincoat.jpg"),
            Self::Winter => include_bytes!("../../../assets/AppIcon-variants/winter.jpg"),
            Self::Summer => include_bytes!("../../../assets/AppIcon-variants/summer.jpg"),
            Self::Hoodie => include_bytes!("../../../assets/AppIcon-variants/hoodie.jpg"),
            Self::Pajama => include_bytes!("../../../assets/AppIcon-variants/pajama.jpg"),
            Self::Monochrome => include_bytes!("../../../assets/AppIcon-variants/monochrome.jpg"),
            Self::Accent => include_bytes!("../../../assets/AppIcon-variants/accent.jpg"),
        })
    }

    pub(crate) fn pixels(self, accent: [u8; 4]) -> image::RgbaImage {
        use image::{ImageFormat, RgbaImage};
        use std::sync::LazyLock;

        static ORIGINAL: LazyLock<RgbaImage> = LazyLock::new(|| {
            image::load_from_memory_with_format(
                include_bytes!("../../../assets/AppIcon.iconset/icon_512x512.png"),
                ImageFormat::Png,
            )
            .expect("valid bundled Kasaterm icon")
            .into_rgba8()
        });

        let Some(painting) = self.painting() else { return ORIGINAL.clone() };
        let mut icon = image::load_from_memory_with_format(painting, ImageFormat::Jpeg)
            .expect("valid bundled Kasaterm icon variant")
            .into_rgba8();
        // JPEG 에는 알파가 없어 모양은 원본에서 받는다. 그림은 원본과 같은 구도로 그렸다.
        for (pixel, shape) in icon.pixels_mut().zip(ORIGINAL.pixels()) {
            pixel.0[3] = shape.0[3];
        }
        if self == Self::Accent {
            tint_to(&mut icon, accent);
        }
        icon
    }
}

#[cfg(target_os = "macos")]
fn ns_image_from(pixels: &image::RgbaImage) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    let mut png = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut png, image::ImageFormat::Png).ok()?;
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &objc2_foundation::NSData::with_bytes(png.get_ref()))
}

/// 강조색 그림은 한 가지 파랑으로 진하고 옅은 칠을 나눠 그렸다. 회색을 물들이면 그 칠 구조가 뭉개지므로
/// 색상만 강조색으로 돌리고 채도는 강조색이 그 파랑보다 옅은 만큼만 줄인다 — 밝기는 그대로 둔다.
fn tint_to(icon: &mut image::RgbaImage, accent: [u8; 4]) {
    const PAINTED: [u8; 3] = [0x4f, 0x7d, 0xf3];
    let (_, painted_s, _) = crate::settings::rgb_to_hsv(PAINTED);
    let (hue, accent_s, _) = crate::settings::rgb_to_hsv([accent[0], accent[1], accent[2]]);
    let scale = (accent_s / painted_s).min(1.0);
    for pixel in icon.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let (_, s, v) = crate::settings::rgb_to_hsv([r, g, b]);
        let [r, g, b] = crate::settings::hsv_to_rgb(hue, s * scale, v);
        pixel.0 = [r, g, b, a];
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
            icon: Icon::from_key(settings["app_icon"].as_str()),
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
        let edit = |entries: &[(&str, Value)], removed: &[&str]| {
            let failed = || crate::native_strings::text("앱 설정을 저장하지 못했어요").into_owned();
            let path = socket::settings_file_path().ok_or_else(failed)?;
            kasa_device::account_sync::local::edit_json(&path, json!({}), |settings| {
                let settings = settings.as_object_mut().ok_or_else(failed)?;
                for (key, value) in entries {
                    settings.insert((*key).into(), value.clone());
                }
                for key in removed {
                    settings.remove(*key);
                }
                Ok(())
            })
            .map_err(|_| failed())
        };
        let save = |entries: &[(&str, Value)]| edit(entries, &[]);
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
            Change::AutomaticDownload(automatic) => {
                // 옛 채널 키는 이제 아무도 읽지 않는다(`UpdatePolicy::resolve`) — 남겨 두면 헷갈리기만 해서 함께 걷는다.
                edit(&[("automatic_update_on_quit", json!(automatic))], &["update_channel"])?;
                // Revoking consent has to stop new automatic actions on the
                // current feed too. Enabling them waits for the next session.
                if !automatic {
                    crate::update_card::set_automatic(false);
                }
            }
            Change::Icon(icon) => {
                let failed = || crate::native_strings::text("앱 설정을 저장하지 못했어요").into_owned();
                let path = socket::settings_file_path().ok_or_else(failed)?;
                kasa_device::account_sync::app_icon::choose(&path, icon.key()).map_err(|_| failed())?;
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
            use objc2::MainThreadMarker;
            use objc2_app_kit::NSApplication;

            let Some(mtm) = MainThreadMarker::new() else { return };
            let native_icon = if icon == Icon::Original {
                None
            } else {
                let Some(native) = ns_image_from(&icon.dock_pixels(accent)) else { return };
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

    #[cfg(target_os = "macos")]
    #[test]
    fn dock_icon_keeps_the_macos_grid_margin() {
        let dock = Icon::Snow.dock_pixels([0; 4]);
        assert_eq!(dock.dimensions(), (512, 512));
        let (x, y, w, h) = (0..dock.width())
            .flat_map(|x| (0..dock.height()).map(move |y| (x, y)))
            .filter(|&(x, y)| dock.get_pixel(x, y)[3] > 0)
            .fold((u32::MAX, u32::MAX, 0, 0), |(x0, y0, x1, y1), (x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)));
        assert!((49..=51).contains(&x) && (49..=51).contains(&y), "inset {x},{y}");
        assert!((460..=462).contains(&w) && (460..=462).contains(&h), "far edge {w},{h}");
    }

    #[test]
    fn icon_variants_keep_the_original_shape_and_use_the_accent() {
        let base = Icon::Original.pixels([0; 4]);
        for icon in Icon::ALL.into_iter().skip(1) {
            let variant = icon.pixels([144, 58, 201, 255]);
            assert_eq!(variant.dimensions(), base.dimensions(), "{icon:?}");
            assert_ne!(variant, base, "{icon:?}");
            assert!(variant.pixels().zip(base.pixels()).all(|(a, b)| a[3] == b[3]), "{icon:?}");
        }
        assert_ne!(Icon::Accent.pixels([22, 80, 110, 255]), Icon::Accent.pixels([155, 40, 13, 255]));
        let keys: std::collections::HashSet<_> = Icon::ALL.iter().map(|icon| icon.key()).collect();
        assert_eq!(keys.len(), Icon::ALL.len());
        assert_eq!(Icon::ALL.map(Icon::key).as_slice(), kasa_device::account_sync::app_icon::VARIANTS);
    }

    #[test]
    fn accent_icon_turns_to_the_accent_hue() {
        let icon = Icon::Accent.pixels([200, 40, 60, 255]);
        let (r, g, b) = icon.pixels().filter(|p| p[3] == 255).fold((0u64, 0u64, 0u64), |(r, g, b), p| {
            (r + u64::from(p[0]), g + u64::from(p[1]), b + u64::from(p[2]))
        });
        assert!(r > b && r > g, "붉은 강조색이면 그림도 붉어야 한다: {r} {g} {b}");
        let gray = Icon::Accent.pixels([128, 128, 128, 255]);
        assert!(gray.pixels().all(|p| p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1), "회색 강조색이면 회색 그림");
    }
}
