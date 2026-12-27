use crate::{App, gpu::GpuRenderer, socket};
use serde::{Deserialize, Serialize};
use winit::window::{Window, WindowAttributes};

const KEY: &str = "window_glass";
/// 맥 재질 위에 얹는 칸 밖 팔레트 색의 불투명도(0..=255) — 재질을 그대로 둘 때와 테마 색으로 물들일 때.
/// 물들일 때 85%로 덮던 때는 불투명과 구분되지 않아 「유리」를 눌러도 아무것도 안 바뀐 것처럼 보였다(2026-12-25).
const MATERIAL_TINT: [u8; 2] = [38, 140];
/// 앱이 그린 유리 위에서는 더 짙게 얹는다 — 시스템 재질처럼 밝기를 눌러 주지 않아, 밝은 바탕화면이 글자를 묻는다.
const PAINTED_TINT: [u8; 2] = [158, 192];
static TINTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static PAINTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn set_tinted(on: bool) {
    TINTED.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub(crate) const MAX_BLUR: u8 = 100;
pub(crate) const MAX_BRIGHTNESS: u8 = 200;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub(crate) struct WindowGlass {
    pub transparency: u8,
    pub blur: u8,
    pub brightness: u8,
    pub opaque_inactive: bool,
}

impl Default for WindowGlass {
    fn default() -> Self {
        Self {
            transparency: 0,
            blur: 0,
            brightness: 100,
            opaque_inactive: false,
        }
    }
}

/// 창 바탕 세 가지 — 재질과 투명도는 함께 켜지지 않아 설정에서는 하나를 고르는 것으로 보인다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backdrop {
    Solid,
    /// 뒤가 흐리게 비치는 칸 밖 — 맥은 시스템 재질, Windows 는 앱이 그린다(`desktop_glass`).
    Material,
    Clear,
}

impl Backdrop {
    pub(crate) const CHOICES: &'static [(Self, &'static str)] = if cfg!(any(target_os = "macos", windows)) {
        &[(Self::Solid, "불투명"), (Self::Material, "유리"), (Self::Clear, "투명")]
    } else {
        &[(Self::Solid, "불투명"), (Self::Clear, "투명")]
    };

    pub(crate) fn of(glass: WindowGlass, material: bool) -> Self {
        if glass.transparency > 0 {
            Self::Clear
        } else if material && cfg!(any(target_os = "macos", windows)) {
            Self::Material
        } else {
            Self::Solid
        }
    }
}

impl WindowGlass {
    /// 투명을 처음 고를 때의 정도.
    pub(crate) const FIRST_TRANSPARENCY: u8 = 20;
    /// 투명 안에서 고르는 가장 낮은 값 — 0 은 불투명이라 따로 고른다.
    pub(crate) const MIN_TRANSPARENCY: u8 = 5;

    pub fn load() -> Self {
        let value = socket::read_settings();
        let mut glass: Self = value
            .get(KEY)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        glass.transparency = glass.transparency.min(100);
        glass.blur = glass.blur.min(MAX_BLUR);
        glass.brightness = glass.brightness.min(MAX_BRIGHTNESS);
        glass
    }

    pub fn wants_composition(self) -> bool {
        cfg!(windows) && self.transparency > 0
    }

    pub fn attributes(self, attrs: WindowAttributes) -> WindowAttributes {
        #[cfg(windows)]
        if self.wants_composition() {
            use winit::platform::windows::WindowAttributesExtWindows;
            return attrs.with_no_redirection_bitmap(true);
        }
        let _ = self;
        attrs
    }

    fn effective(self, focused: bool) -> Effect {
        if self.transparency == 0 || (!focused && self.opaque_inactive) {
            return Effect::default();
        }
        Effect {
            transparency: self.transparency,
            blur: self.blur,
            brightness_shift: self.brightness as i16 - 100,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Effect {
    transparency: u8,
    blur: u8,
    brightness_shift: i16,
}

impl Effect {
    pub(crate) fn apply(gpu: &mut GpuRenderer, glass: WindowGlass, focused: bool) -> bool {
        let next = glass.effective(focused);
        #[cfg(target_os = "macos")]
        let next = if next.transparency > 0
            && objc2_app_kit::NSWorkspace::sharedWorkspace()
                .accessibilityDisplayShouldReduceTransparency()
        {
            Effect::default()
        } else {
            next
        };
        let previous = gpu.window_effect;
        if previous == next || !gpu.supports_window_alpha() {
            return false;
        }
        let transparent = next.transparency > 0;
        gpu.set_backdrop_tint(next.transparency, next.brightness_shift);
        if transparent != (previous.transparency > 0) {
            gpu.window.set_transparent(transparent);
        }
        if next.blur != previous.blur {
            set_blur(&gpu.window, next.blur);
        }
        gpu.window_effect = next;
        true
    }
}

impl App {
    pub(crate) fn set_window_glass(&mut self, glass: WindowGlass) {
        if glass == self.window_glass {
            return;
        }
        self.window_glass = glass;
        socket::write_setting(
            KEY,
            serde_json::to_value(glass).expect("serializable window appearance"),
        );
        let focused = self.window.as_ref().is_some_and(|w| w.has_focus());
        self.refresh_main_glass(focused);
        for terminal in &mut self.aux.terminals {
            terminal.apply_glass(glass, terminal.window.has_focus());
        }
        self.refresh_quick_glass();
    }

    pub(crate) fn refresh_main_glass(&mut self, focused: bool) {
        if let Some(gpu) = &mut self.gpu {
            let changed = Effect::apply(gpu, self.window_glass, focused);
            let painted = crate::desktop_glass::supported();
            let changed = changed | (painted && {
                let want = self.pane_options.window_material && self.window_glass.transparency == 0;
                if want && (focused || crate::desktop_glass::latest().is_none()) {
                    let proxy = self.proxy.clone();
                    crate::desktop_glass::refresh(move || { let _ = proxy.send_event(crate::UserEvent::Redraw); });
                }
                let on = want && crate::desktop_glass::latest().is_some();
                PAINTED.store(on, std::sync::atomic::Ordering::Relaxed);
                let was = gpu.window_material();
                gpu.set_painted_glass(on);
                was != on
            });
            // 맥 재질은 창 투명도와 배타다 — 투명도를 켠 사람은 칸 뒤로 바탕화면을 보려는 것이다.
            #[cfg(target_os = "macos")]
            let changed = {
                let want = !painted && self.pane_options.window_material && self.window_glass.transparency == 0 && !crate::macos_ui::material::reduce_transparency();
                let was = gpu.window_material();
                let on = want && crate::macos_ui::material::show(true) && gpu.set_window_material(true);
                if !on {
                    crate::macos_ui::material::show(false);
                    gpu.set_window_material(false);
                }
                changed || (!painted && was != on)
            };
            if changed {
                self.chrome_dirty = true;
                gpu.window.request_redraw();
            }
        }
    }
}

/// 유리 위에 칠할 팔레트 색 — 빛깔은 지키고 뒤만 살짝 비치게 불투명도를 낮춘다.
pub(crate) fn over_material(color: [u8; 4]) -> [u8; 4] {
    use std::sync::atomic::Ordering::Relaxed;
    let tint = if PAINTED.load(Relaxed) { PAINTED_TINT } else { MATERIAL_TINT }[usize::from(TINTED.load(Relaxed))];
    [color[0], color[1], color[2], (u16::from(color[3]) * u16::from(tint) / 255) as u8]
}

#[cfg(target_os = "macos")]
fn set_blur(window: &Window, blur: u8) {
    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::OnceLock;

    type Connection = unsafe extern "C" fn() -> i32;
    type Blur = unsafe extern "C" fn(i32, i32, i32) -> i32;
    static API: OnceLock<Option<(Connection, Blur)>> = OnceLock::new();
    // winit 0.30 uses this compositor API at a fixed radius. Resolve it
    // dynamically here for variable, untinted blur and fall back to clear
    // transparency if the WindowServer no longer accepts it.
    let Some((connection, set_radius)) = API.get_or_init(|| unsafe {
        let connection = libc::dlsym(libc::RTLD_DEFAULT, c"CGSMainConnectionID".as_ptr());
        let set_radius = libc::dlsym(
            libc::RTLD_DEFAULT,
            c"CGSSetWindowBackgroundBlurRadius".as_ptr(),
        );
        if connection.is_null() || set_radius.is_null() {
            return None;
        }
        Some((
            std::mem::transmute::<*mut libc::c_void, Connection>(connection),
            std::mem::transmute::<*mut libc::c_void, Blur>(set_radius),
        ))
    }) else {
        return;
    };
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // The winit view is alive and the event loop owns AppKit calls.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(window) = view.window() else { return };
    let number = window.windowNumber() as i32;
    // 50% is winit's stock radius (80).
    let radius = i32::from(blur) * 160 / i32::from(MAX_BLUR);
    unsafe {
        let connection = connection();
        let status = set_radius(connection, number, radius);
        if status != 0 && radius != 0 {
            eprintln!("[window] backdrop blur rejected ({status}); clearing the blur radius");
            let _ = set_radius(connection, number, 0);
        }
    }
}

#[cfg(windows)]
fn set_blur(window: &Window, blur: u8) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DwmSetWindowAttribute,
    };
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    let kind = if blur == 0 || !crate::desktop_glass::system_blurs() {
        DWMSBT_NONE
    } else {
        DWMSBT_TRANSIENTWINDOW
    };
    // Older builds reject this attribute. The swapchain still composites
    // with pixel alpha, so the window retains clear transparency.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&kind as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
    };
}

#[cfg(not(any(target_os = "macos", windows)))]
fn set_blur(_: &Window, _: u8) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparency_hides_the_material_so_the_page_shows_one_choice() {
        let clear = WindowGlass { transparency: 20, ..Default::default() };
        assert_eq!(Backdrop::of(clear, true), Backdrop::Clear);
        assert_eq!(Backdrop::of(WindowGlass::default(), false), Backdrop::Solid);
        #[cfg(any(target_os = "macos", windows))]
        assert_eq!(Backdrop::of(WindowGlass::default(), true), Backdrop::Material);
    }

    #[test]
    fn zero_and_inactive_glass_disable_blur() {
        let mut glass = WindowGlass {
            blur: 50,
            ..WindowGlass::default()
        };
        assert!(glass.effective(true) == Effect::default());
        glass.transparency = 40;
        assert_eq!(glass.effective(false).blur, 50);
        glass.opaque_inactive = true;
        assert!(glass.effective(false) == Effect::default());
        assert_eq!(glass.effective(true).transparency, 40);
    }
}
