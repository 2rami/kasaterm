//! 검증 실행에서 이 프로세스의 창 전부(본창·메뉴·팝오버 창)를 창 서버로 찍는다.
//!
//! 앱의 GPU 캡처(`capture --window`·AUTOCAPTURE)는 wgpu 가 그린 것만 읽어 AppKit 부품이 안 찍힌다.
//! 여기서는 창마다 `screencapture -l`(가려져 있어도 그 창 내용)로 찍고, 창 서버가 아는 자리대로 한 장에 겹친다.
//! 시각은 앱 시작 기준이며 따로 도는 스레드가 잰다 — 메뉴가 실행 루프를 세워도 찍힌다.
//!
//! `KASATERM_MACUI_CAPTURE_MS=7000,8500` · `KASATERM_MACUI_CAPTURE_DIR=/tmp/<이름>/`(기본 `$TMPDIR`)
//! → `<DIR>/macui-<ms>.png`(겹친 한 장)과 `<DIR>/macui-<ms>-<층>-<창번호>.png`(창별).
//! `KASATERM_MACUI_CAPTURE_MENU_MS=250` 이면 메뉴가 열릴 때마다 그만큼 뒤에 `macui-menu-<번호>.png`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_graphics::{kCGNullWindowID, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

#[derive(Clone, Copy, Debug)]
struct Win {
    number: u32,
    layer: i64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// 부팅 때 한 번. 검증 실행이 아니거나 시각이 없으면 아무것도 안 한다.
pub(crate) fn start(started: Instant) {
    if !crate::verification_run() {
        return;
    }
    let Ok(spec) = std::env::var("KASATERM_MACUI_CAPTURE_MS") else { return };
    let mut times: Vec<u64> = spec.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    times.sort_unstable();
    let dir = capture_dir();
    std::thread::Builder::new()
        .name("macui-capture".into())
        .spawn(move || {
            for ms in times {
                let at = started + Duration::from_millis(ms);
                if let Some(wait) = at.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                let out = dir.join(format!("macui-{ms}.png"));
                if let Err(e) = shoot(&out) {
                    eprintln!("macui capture: {ms}ms 실패 — {e}");
                }
            }
        })
        .ok();
}

/// 메뉴가 열릴 때마다 `KASATERM_MACUI_CAPTURE_MENU_MS` 뒤에 찍는다(`<DIR>/macui-menu-<번호>.png`).
/// 리그 앱은 앞 앱이 아니라 사람이 다른 앱을 만지면 메뉴가 곧 닫힌다 — 시작 기준 예약보다 이쪽이 안 놓친다.
pub(crate) fn menu_opened() {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    if !crate::verification_run() {
        return;
    }
    let Some(delay) = std::env::var("KASATERM_MACUI_CAPTURE_MENU_MS").ok().and_then(|v| v.parse::<u64>().ok()) else {
        return;
    };
    let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    let out = capture_dir().join(format!("macui-menu-{n}.png"));
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay));
        if let Err(e) = shoot(&out) {
            eprintln!("macui capture: 메뉴 {n} 실패 — {e}");
        }
    });
}

/// 지금 이 프로세스의 창을 찍어 `out` 에 겹친 한 장을, 곁에 창별 파일을 둔다. 찍은 창 수를 돌려준다.
pub(crate) fn shoot(out: &Path) -> Result<usize, String> {
    if !crate::verification_run() {
        return Err("검증 실행에서만 찍는다".into());
    }
    let wins = own_windows();
    if wins.is_empty() {
        return Err("화면에 이 프로세스의 창이 없다".into());
    }
    let stem = out.with_extension("");
    let mut shots = Vec::new();
    for win in &wins {
        let path = PathBuf::from(format!("{}-{}-{}.png", stem.display(), win.layer, win.number));
        let status = crate::proc::command("/usr/sbin/screencapture")
            .args(["-x", "-o", "-l", &win.number.to_string()])
            .arg(&path)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("screencapture -l {} 실패", win.number));
        }
        shots.push((*win, path));
    }
    let count = shots.len();
    // 디버그 빌드의 PNG 풀기·굽기는 몇 초씩 걸린다 — 다음 예약 시각을 밀지 않게 겹치기는 따로 돈다.
    let out = out.to_path_buf();
    std::thread::spawn(move || match compose(&shots, &out) {
        Ok(()) => eprintln!("macui capture: {} ({count} 창)", out.display()),
        Err(e) => eprintln!("macui capture: {} 겹치기 실패 — {e}", out.display()),
    });
    Ok(count)
}

fn capture_dir() -> PathBuf {
    std::env::var_os("KASATERM_MACUI_CAPTURE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// 앞에서 뒤 순서(창 서버 순서) 그대로.
fn own_windows() -> Vec<Win> {
    let pid = i64::from(std::process::id());
    let option = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(option, kCGNullWindowID) else { return Vec::new() };
    // SAFETY: CFArray<CFDictionary> 는 NSArray<NSDictionary> 와 무료 다리(toll-free bridged)다.
    let list: Retained<NSArray<NSDictionary<NSString, AnyObject>>> =
        unsafe { Retained::retain(objc2_core_foundation::CFRetained::as_ptr(&list).as_ptr().cast()) }
            .expect("CFArray");
    let mut out = Vec::new();
    for dict in list.iter() {
        let int = |key: &str| number(&dict, key).map(|n| n.as_i64());
        if int("kCGWindowOwnerPID") != Some(pid) {
            continue;
        }
        let (Some(id), Some(layer)) = (int("kCGWindowNumber"), int("kCGWindowLayer")) else { continue };
        let Some(bounds) = dict.objectForKey(&NSString::from_str("kCGWindowBounds")) else { continue };
        // SAFETY: kCGWindowBounds 는 X·Y·Width·Height 숫자 사전이다.
        let bounds: &NSDictionary<NSString, AnyObject> = unsafe { &*(Retained::as_ptr(&bounds).cast()) };
        let f = |key: &str| number(bounds, key).map(|n| n.as_f64()).unwrap_or(0.0);
        let win = Win { number: id as u32, layer, x: f("X"), y: f("Y"), w: f("Width"), h: f("Height") };
        if win.w >= 2.0 && win.h >= 2.0 {
            out.push(win);
        }
    }
    out
}

fn number(dict: &NSDictionary<NSString, AnyObject>, key: &str) -> Option<Retained<NSNumber>> {
    let value = dict.objectForKey(&NSString::from_str(key))?;
    value.downcast::<NSNumber>().ok()
}

/// 창들이 차지한 자리를 다 덮는 판에, 뒤 창부터 창 서버 자리대로 붙인다. 배율은 가장 큰 창의 px/pt.
fn compose(shots: &[(Win, PathBuf)], out: &Path) -> Result<(), String> {
    if let [(_, only)] = shots {
        return std::fs::copy(only, out).map(drop).map_err(|e| e.to_string());
    }
    let mut images = Vec::new();
    for (win, path) in shots {
        let image = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
        images.push((*win, image));
    }
    let (base, base_size) = images
        .iter()
        .max_by(|a, b| (a.0.w * a.0.h).total_cmp(&(b.0.w * b.0.h)))
        .map(|(win, image)| (*win, image.dimensions()))
        .ok_or("찍은 창이 없다")?;
    let scale = f64::from(base_size.0) / base.w;
    let fits = |win: &Win, size: (u32, u32)| size.0.abs_diff((win.w * scale).round() as u32) <= 2;
    let parents: Vec<(Win, (u32, u32))> =
        images.iter().map(|(win, image)| (*win, image.dimensions())).filter(|(win, size)| fits(win, *size)).collect();
    for (win, image) in images.iter_mut() {
        if fits(win, image.dimensions()) {
            continue;
        }
        // 메뉴 창은 `screencapture -l` 이 제 크기 대신 메뉴를 띄운 창의 크기·자리로 찍을 때가 있다(macOS 26) —
        // 그 창 그림에서 메뉴 몫만 잘라 낸다.
        let Some((parent, _)) = parents.iter().find(|(_, size)| *size == image.dimensions()) else { continue };
        let (w, h) = ((win.w * scale).round() as u32, (win.h * scale).round() as u32);
        let x = ((win.x - parent.x) * scale).round().max(0.0) as u32;
        let y = ((win.y - parent.y) * scale).round().max(0.0) as u32;
        *image = image::imageops::crop_imm(image, x, y, w, h).to_image();
    }
    let left = images.iter().map(|(w, _)| w.x).fold(f64::MAX, f64::min);
    let top = images.iter().map(|(w, _)| w.y).fold(f64::MAX, f64::min);
    let right = images.iter().map(|(w, _)| w.x + w.w).fold(f64::MIN, f64::max);
    let bottom = images.iter().map(|(w, _)| w.y + w.h).fold(f64::MIN, f64::max);
    let width = ((right - left) * scale).round().max(1.0) as u32;
    let height = ((bottom - top) * scale).round().max(1.0) as u32;
    let mut canvas = image::RgbaImage::new(width, height);
    for (win, image) in images.iter().rev() {
        let x = ((win.x - left) * scale).round() as i64;
        let y = ((win.y - top) * scale).round() as i64;
        image::imageops::overlay(&mut canvas, image, x, y);
    }
    canvas.save(out).map_err(|e| e.to_string())
}
