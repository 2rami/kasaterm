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
/// 칸이 이보다 더 비치면 글을 못 읽는다.
pub(crate) const MAX_THROUGH: u8 = 80;
/// 지금 본창의 칸이 비치는 정도(0..=[`MAX_THROUGH`]).
static THROUGH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// 창 유리. `transparency` 는 유리가 칸까지 비치는 정도다.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub(crate) struct WindowGlass {
    pub transparency: u8,
    pub opaque_inactive: bool,
}

/// 창 바탕 두 가지. 칸까지 비치는 창을 「투명」으로 따로 고르던 때는 유리와 무엇이 다른지 이름으로 알 수 없었다(2026-12-28).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backdrop {
    Solid,
    /// 뒤가 흐리게 비친다 — 맥은 시스템 재질, Windows 는 앱이 그린다(`desktop_glass`).
    Glass,
}

impl Backdrop {
    pub(crate) const CHOICES: [(Self, &'static str); 2] = [(Self::Solid, "불투명"), (Self::Glass, "유리")];

    /// 예전 「투명」은 유리를 끈 채 투명도만 적었다 — 그것도 유리다.
    pub(crate) fn of(glass: WindowGlass, material: bool) -> Self {
        if material || glass.transparency > 0 { Self::Glass } else { Self::Solid }
    }
}

impl WindowGlass {
    pub fn load() -> Self {
        let value = socket::read_settings();
        let mut glass: Self = value
            .get(KEY)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        glass.transparency = glass.transparency.min(MAX_THROUGH);
        glass
    }

    /// 본창 표면이 쓸 값 — 맥과 Windows 의 본창은 유리를 표면 밑에 깔아 표면 자체는 비치지 않는다.
    pub fn of_main_surface(self) -> Self {
        if cfg!(any(target_os = "macos", windows)) { Self::default() } else { self }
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
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Effect {
    transparency: u8,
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
        gpu.set_see_through(next.transparency);
        if transparent != (previous.transparency > 0) {
            gpu.window.set_transparent(transparent);
            set_blur(&gpu.window, transparent);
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
            let glass = Backdrop::of(self.window_glass, self.pane_options.window_material) == Backdrop::Glass;
            let changed = Effect::apply(gpu, self.window_glass.of_main_surface(), focused);
            let painted = crate::desktop_glass::supported();
            let changed = changed | (painted && {
                if glass && (focused || crate::desktop_glass::latest().is_none()) {
                    let proxy = self.proxy.clone();
                    crate::desktop_glass::refresh(move || { let _ = proxy.send_event(crate::UserEvent::Redraw); });
                }
                let on = glass && crate::desktop_glass::latest().is_some();
                PAINTED.store(on, std::sync::atomic::Ordering::Relaxed);
                let was = gpu.window_material();
                gpu.set_painted_glass(on);
                was != on
            });
            #[cfg(target_os = "macos")]
            let changed = {
                let want = !painted && glass && !crate::macos_ui::material::reduce_transparency();
                let was = gpu.window_material();
                let on = want && crate::macos_ui::material::show(true) && gpu.set_window_material(true);
                if !on {
                    crate::macos_ui::material::show(false);
                    gpu.set_window_material(false);
                }
                changed || (!painted && was != on)
            };
            let covered = !gpu.window_material() || (self.window_glass.opaque_inactive && !focused);
            let through = if covered { 0 } else { self.window_glass.transparency };
            let changed = changed | (THROUGH.swap(through, std::sync::atomic::Ordering::Relaxed) != through);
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
    let (painted, tinted) = (PAINTED.load(Relaxed), TINTED.load(Relaxed));
    let tint = if painted { PAINTED_TINT } else { MATERIAL_TINT }[usize::from(tinted)];
    // 재질의 회색이 절반 섞이면 기기 색이 죽어 칸과 다른 색으로 보인다 — 물든 바탕은 고른 진하기만큼 더 덮는다.
    let lift = crate::theme::tint_depth_of(color).filter(|_| tinted).map_or(0, |depth| u16::from(depth) / if painted { 2 } else { 1 });
    let tint = (u16::from(tint) + lift).min(245) as u8;
    [color[0], color[1], color[2], (u16::from(color[3]) * u16::from(tint) / 255) as u8]
}

/// 유리 위에 놓인 칸 바탕 — 비치는 만큼 옅게.
pub(crate) fn pane_ground(color: [u8; 4]) -> [u8; 4] {
    let through = u16::from(THROUGH.load(std::sync::atomic::Ordering::Relaxed));
    [color[0], color[1], color[2], (u16::from(color[3]) * (100 - through) / 100) as u8]
}

/// 유리가 칸까지 비치나.
pub(crate) fn panes_clear() -> bool {
    THROUGH.load(std::sync::atomic::Ordering::Relaxed) > 0
}

#[cfg(target_os = "macos")]
fn set_blur(window: &Window, on: bool) {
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
    // winit's stock radius.
    let radius = if on { 80 } else { 0 };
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
fn set_blur(window: &Window, on: bool) {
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
    let kind = if !on || !crate::desktop_glass::system_blurs() {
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
fn set_blur(_: &Window, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_saved_as_clear_is_glass_that_reaches_the_panes() {
        // 예전 「투명」이 적은 모양 — 없앤 항목은 읽고 흘린다.
        let old: WindowGlass = serde_json::from_value(serde_json::json!({"transparency": 20, "blur": 46, "brightness": 100, "opaque_inactive": false})).unwrap();
        assert_eq!(old, WindowGlass { transparency: 20, opaque_inactive: false });
        assert_eq!(Backdrop::of(old, false), Backdrop::Glass);
        assert_eq!(Backdrop::of(WindowGlass::default(), true), Backdrop::Glass);
        assert_eq!(Backdrop::of(WindowGlass::default(), false), Backdrop::Solid);
    }

    #[test]
    fn a_window_in_the_back_can_cover_its_panes() {
        let mut glass = WindowGlass { transparency: 40, opaque_inactive: false };
        assert_eq!(glass.effective(false).transparency, 40);
        glass.opaque_inactive = true;
        assert!(glass.effective(false) == Effect::default());
        assert_eq!(glass.effective(true).transparency, 40);
        assert!(WindowGlass::default().effective(true) == Effect::default());
    }
}
