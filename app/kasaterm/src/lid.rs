//! 맥북 덮개와 화면 — 닫혔나, 화면이 잠들었나. 메모의 「덮을 때」 알림과 저절로 다시 켜기가 본다.
//! 리그는 `KASATERM_LID_PROBE` 파일의 `closed`·`asleep` 로 흉내 낸다.

use std::ffi::{c_char, c_void};

/// 덮개가 닫혔거나(외부 화면 없이) 화면이 잠들었나 — 새 버전으로 저절로 다시 켜지 않는 때다. 그 사이 다시 켜진 앱은
/// 그릴 화면이 없어 열었을 때 칸이 멈춰 보인다(다른 터미널 Rex 1.0 이 같은 까닭으로 막았다).
pub(crate) fn screen_away() -> bool {
    if let Some(path) = std::env::var_os("KASATERM_LID_PROBE").filter(|v| !v.is_empty()) {
        return std::fs::read_to_string(path).is_ok_and(|s| matches!(s.trim(), "closed" | "asleep"));
    }
    shut() || display_asleep()
}

pub(crate) fn exists() -> bool {
    closed().is_some()
}

/// 덮개를 닫았다 — 바깥 화면에 꽂아 닫고 쓰는 중은 아니다.
pub(crate) fn shut() -> bool {
    closed() == Some(true) && !external_display()
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
    fn IORegistryEntryCreateCFProperty(entry: u32, key: *const c_void, allocator: *const c_void, options: u32) -> *const c_void;
    fn IOObjectRelease(object: u32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32) -> *const c_void;
    fn CFRelease(cf: *const c_void);
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(b: *const c_void) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayIsBuiltin(display: u32) -> u32;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
}

const UTF8: u32 = 0x0800_0100;

/// 덮개가 닫혔나. 덮개 없는 맥은 `None`.
fn closed() -> Option<bool> {
    if let Some(path) = std::env::var_os("KASATERM_LID_PROBE").filter(|v| !v.is_empty()) {
        return Some(std::fs::read_to_string(path).is_ok_and(|s| s.trim() == "closed"));
    }
    unsafe {
        let root = IOServiceGetMatchingService(0, IOServiceMatching(c"IOPMrootDomain".as_ptr()));
        if root == 0 {
            return None;
        }
        let key = CFStringCreateWithCString(std::ptr::null(), c"AppleClamshellState".as_ptr(), UTF8);
        let value = IORegistryEntryCreateCFProperty(root, key, std::ptr::null(), 0);
        IOObjectRelease(root);
        CFRelease(key);
        if value.is_null() {
            return None;
        }
        let closed = CFGetTypeID(value) == CFBooleanGetTypeID() && CFBooleanGetValue(value) != 0;
        CFRelease(value);
        Some(closed)
    }
}

/// 주 화면이 잠들었나(화면 보호기 뒤 꺼짐·덮개).
fn display_asleep() -> bool {
    unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
}

/// 외부 모니터를 꽂고 덮은 채 쓰는 자리 — 사람이 앞에 있다.
fn external_display() -> bool {
    if std::env::var_os("KASATERM_LID_PROBE").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    let mut ids = [0u32; 16];
    let mut count = 0u32;
    // Online 목록은 뽑은 뒤 잠든 모니터도 남겨 가방 속 덮개를 책상으로 오판한다.
    if unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) } != 0 {
        return false;
    }
    ids[..count as usize].iter().any(|id| unsafe { CGDisplayIsBuiltin(*id) } == 0)
}
