use crate::{App, gpu::GpuRenderer, socket};
use serde::{Deserialize, Serialize};
use winit::window::{Window, WindowAttributes};

const KEY: &str = "window_glass";
/// 맥 재질 위에 얹는 칸 밖 팔레트 색의 불투명도(0..=255) — 테마 색으로 물들일 때와 재질을 그대로 둘 때.
const MATERIAL_TINT: [u8; 2] = [89, 217];
static TINTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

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

impl WindowGlass {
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
            // 맥 재질은 창 투명도와 배타다 — 투명도를 켠 사람은 칸 뒤로 바탕화면을 보려는 것이다.
            #[cfg(target_os = "macos")]
            let changed = {
                let want = self.pane_options.window_material && self.window_glass.transparency == 0 && !crate::macos_ui::material::reduce_transparency();
                let was = gpu.window_material();
                let on = want && crate::macos_ui::material::show(true) && gpu.set_window_material(true);
                if !on {
                    crate::macos_ui::material::show(false);
                    gpu.set_window_material(false);
                }
                changed || was != on
            };
            if changed {
                self.chrome_dirty = true;
                gpu.window.request_redraw();
            }
        }
    }
}

/// 맥 재질 위에 칠할 팔레트 색 — 빛깔은 지키고 뒤만 살짝 비치게 불투명도를 낮춘다.
pub(crate) fn over_material(color: [u8; 4]) -> [u8; 4] {
    let tint = MATERIAL_TINT[usize::from(TINTED.load(std::sync::atomic::Ordering::Relaxed))];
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
    let kind = if blur == 0 {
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
