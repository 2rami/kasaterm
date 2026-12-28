//! Windows 의 「유리」 — 바탕화면을 받아 흐리게 만든 그림을 창 맨 밑에 직접 깐다. 정본 규칙은 docs/design.md 「창 바탕」.
//!
//! 시스템 재질(Acrylic·Mica)을 쓰지 않는 까닭: 바탕화면 셸을 explorer 아닌 것으로 바꾼 세션에서는 DWM 이 뒤를 흐리지 않고
//! 단색으로 칠한다. 대신 비치는 것은 늘 바탕화면이다 — 창 뒤에 다른 창이 있어도 그렇다(Mica 와 같다).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 화면 픽셀 이만큼을 한 점으로 줄여 흐린다.
const SHRINK: usize = 8;
const RADIUS: usize = 5;
const SATURATION: f32 = 1.3;
/// 창을 오갈 때마다 새로 받지 않는다.
const FRESH: Duration = Duration::from_secs(2);

/// 흐린 바탕화면과 그것이 놓인 화면 자리(물리 px).
#[derive(PartialEq)]
pub(crate) struct Desktop {
    pub(crate) rect: (i32, i32, u32, u32),
    pub(crate) size: (u32, u32),
    pub(crate) rgba: Vec<u8>,
}

static LATEST: Mutex<Option<Arc<Desktop>>> = Mutex::new(None);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
static ARRIVED: AtomicBool = AtomicBool::new(false);

/// 창 밑의 유리를 앱이 직접 그리는 기기인가. 맥은 시스템 재질을 쓰고, 검증 앱만 그림을 받아 같은 길을 그려 본다.
pub(crate) fn supported() -> bool {
    cfg!(windows) || fixture().is_some()
}

fn fixture() -> Option<std::path::PathBuf> {
    crate::bootstrap::verification_run().then(|| std::env::var_os("KASATERM_TEST_GLASS_DESKTOP").map(Into::into)).flatten()
}

pub(crate) fn latest() -> Option<Arc<Desktop>> {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 새 바탕화면이 왔나 — 물으면 잊는다.
pub(crate) fn arrived() -> bool {
    ARRIVED.swap(false, Ordering::AcqRel)
}

/// 바탕화면을 다시 받는다. 받는 동안 화면은 지난 그림이다.
pub(crate) fn refresh(redraw: impl FnOnce() + Send + 'static) {
    {
        let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if asked.is_some_and(|at| at.elapsed() < FRESH) {
            return;
        }
        *asked = Some(Instant::now());
    }
    let _ = std::thread::Builder::new().name("desktop-glass".into()).spawn(move || {
        let Some((rect, rgba)) = grab() else { return };
        let (size, rgba) = soften(&rgba, (rect.2 as usize, rect.3 as usize));
        let desktop = Desktop { rect, size, rgba };
        let mut latest = LATEST.lock().unwrap_or_else(|e| e.into_inner());
        if latest.as_deref() == Some(&desktop) {
            return;
        }
        *latest = Some(Arc::new(desktop));
        drop(latest);
        ARRIVED.store(true, Ordering::Release);
        redraw();
    });
}

impl Desktop {
    /// 화면의 `origin` 에 놓인 `window` 크기 창 밑에 깔 그림의 자리(0..1). 화면 밖으로 나간 쪽은 끝 색이 이어진다.
    pub(crate) fn under(&self, origin: (i32, i32), window: (f32, f32)) -> ([f32; 2], [f32; 2]) {
        let at = |x: f32, y: f32| [
            ((x - self.rect.0 as f32) / self.rect.2.max(1) as f32).clamp(0.0, 1.0),
            ((y - self.rect.1 as f32) / self.rect.3.max(1) as f32).clamp(0.0, 1.0),
        ];
        let (x, y) = (origin.0 as f32, origin.1 as f32);
        (at(x, y), at(x + window.0, y + window.1))
    }
}

fn soften(rgba: &[u8], (w, h): (usize, usize)) -> ((u32, u32), Vec<u8>) {
    let (sw, sh) = (w.div_ceil(SHRINK).max(1), h.div_ceil(SHRINK).max(1));
    let mut small = vec![[0f32; 3]; sw * sh];
    for sy in 0..sh {
        for sx in 0..sw {
            let (mut sum, mut count) = ([0u32; 3], 0u32);
            for y in (sy * SHRINK)..((sy + 1) * SHRINK).min(h) {
                for x in (sx * SHRINK)..((sx + 1) * SHRINK).min(w) {
                    let at = (y * w + x) * 4;
                    (0..3).for_each(|c| sum[c] += u32::from(rgba[at + c]));
                    count += 1;
                }
            }
            small[sy * sw + sx] = sum.map(|c| c as f32 / count.max(1) as f32);
        }
    }
    for _ in 0..3 {
        small = blur_rows(&small, sw, sh);
        small = blur_rows(&small, sh, sw);
    }
    let bytes = small.iter().flat_map(|px| {
        let grey = px[0] * 0.299 + px[1] * 0.587 + px[2] * 0.114;
        let [r, g, b] = px.map(|c| (grey + (c - grey) * SATURATION).round().clamp(0.0, 255.0) as u8);
        [r, g, b, 255]
    }).collect();
    ((sw as u32, sh as u32), bytes)
}

/// 가로로 고르게 섞고 가로세로를 바꿔 돌려준다 — 두 번 부르면 제 모양이다.
fn blur_rows(px: &[[f32; 3]], w: usize, h: usize) -> Vec<[f32; 3]> {
    let mut out = vec![[0f32; 3]; px.len()];
    let span = (RADIUS * 2 + 1) as f32;
    for y in 0..h {
        let row = &px[y * w..(y + 1) * w];
        let at = |x: isize| row[x.clamp(0, w as isize - 1) as usize];
        let mut sum = [0f32; 3];
        for x in -(RADIUS as isize)..=RADIUS as isize {
            let p = at(x);
            (0..3).for_each(|c| sum[c] += p[c]);
        }
        for x in 0..w {
            out[x * h + y] = sum.map(|c| c / span);
            let (gone, next) = (at(x as isize - RADIUS as isize), at(x as isize + RADIUS as isize + 1));
            (0..3).for_each(|c| sum[c] += next[c] - gone[c]);
        }
    }
    out
}

type Shot = ((i32, i32, u32, u32), Vec<u8>);

#[cfg(not(windows))]
fn grab() -> Option<Shot> {
    let image = image::load_from_memory(&std::fs::read(fixture()?).ok()?).ok()?.to_rgba8();
    Some(((0, 0, image.width(), image.height()), image.into_raw()))
}

#[cfg(windows)]
fn grab() -> Option<Shot> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
        DIB_RGB_COLORS, HDC,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowRect};
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> i32;
    }
    const RENDER_FULL_CONTENT: u32 = 2;
    // SAFETY: 셸 창은 읽기만 한다. DC·비트맵은 이 함수가 만들고 지우며, 비트를 읽는 동안 비트맵은 살아 있다.
    unsafe {
        let shell = GetShellWindow();
        let mut rect = RECT::default();
        if shell.is_invalid() || GetWindowRect(shell, &mut rect).is_err() {
            return None;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let before = SelectObject(dc, bitmap.into());
        let drawn = PrintWindow(shell, dc, RENDER_FULL_CONTENT) != 0;
        let _ = GdiFlush();
        let mut rgba = std::slice::from_raw_parts(bits.cast::<u8>(), w as usize * h as usize * 4).to_vec();
        SelectObject(dc, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        // 셸이 그려 주지 않으면 온통 한 색(검정)이다. 그것을 깔면 유리가 아니라 검은 판이 된다.
        if !drawn || rgba.chunks_exact(4).all(|px| px[..3] == rgba[..3]) {
            return None;
        }
        rgba.chunks_exact_mut(4).for_each(|px| px.swap(0, 2));
        Some(((rect.left, rect.top, w as u32, h as u32), rgba))
    }
}

/// DWM 이 창 뒤를 흐려 주는 세션인가. 셸이 explorer 가 아니면 Acrylic 이 단색이 된다.
#[cfg(windows)]
pub(crate) fn system_blurs() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetShellWindow};
    static BLURS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BLURS.get_or_init(|| {
        let mut name = [0u16; 64];
        // SAFETY: 버퍼 길이를 넘겨 셸 창의 클래스 이름만 읽는다.
        let len = unsafe { GetClassNameW(GetShellWindow(), &mut name) };
        String::from_utf16_lossy(&name[..len.max(0) as usize]) == "Progman"
    })
}

#[cfg(not(windows))]
pub(crate) fn system_blurs() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softening_shrinks_and_spreads_colour_without_changing_a_flat_desktop() {
        let flat = [90u8, 120, 150, 255].repeat(100 * 50);
        let (size, out) = soften(&flat, (100, 50));
        assert_eq!(size, (13, 7), "the last partial block counts");
        let first = out[..4].to_vec();
        assert!(out.chunks_exact(4).all(|px| px.iter().zip(&first).all(|(a, b)| a.abs_diff(*b) <= 1)));

        // 왼쪽 검정, 오른쪽 흰색 — 경계가 넓게 번진다.
        let (w, h) = (400, 40);
        let edge: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0, 0, 0, 255] } else { [255; 4] }).collect();
        let ((sw, _), out) = soften(&edge, (w, h));
        let row: Vec<u8> = out[..sw as usize * 4].chunks_exact(4).map(|px| px[0]).collect();
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "{row:?}");
        assert!(row[0] < 5 && row[sw as usize - 1] > 250 && (100..156).contains(&row[sw as usize / 2]), "{row:?}");
    }

    #[test]
    fn the_part_under_the_window_follows_it_over_every_monitor() {
        // 왼쪽에 보조 화면이 있어 바탕화면이 음수에서 시작한다.
        let desktop = Desktop { rect: (-1000, 0, 3000, 1000), size: (1, 1), rgba: vec![0; 4] };
        assert_eq!(desktop.under((500, 250), (600.0, 500.0)), ([0.5, 0.25], [0.7, 0.75]));
        assert_eq!(desktop.under((1800, 900), (600.0, 500.0)).1, [1.0, 1.0], "off the screen the edge goes on");
    }
}
