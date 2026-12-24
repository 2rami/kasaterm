//! 어느 앱에서든 듣는 키. Carbon 의 등록 단축키는 그 키만 받아 손쉬운 사용·입력 모니터링 허락이 필요 없다.

use std::cell::RefCell;
use std::ffi::c_void;

use super::bus;

#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: HotKeyId, target: *mut c_void, options: u32, out: *mut *mut c_void) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    fn GetEventParameter(event: *mut c_void, name: u32, kind: u32, actual: *mut u32, size: usize, actual_size: *mut usize, out: *mut c_void) -> i32;
    fn InstallEventHandler(target: *mut c_void, handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
        count: usize, list: *const EventTypeSpec, data: *mut c_void, out: *mut *mut c_void) -> i32;
}

/// `cmdKey`·`shiftKey`·`optionKey`·`controlKey`.
const CMD: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

struct Held {
    key: *mut c_void,
    chord: kasa_lua::Chord,
}

/// 어디서나 듣는 동작들. 자리 번호가 등록 번호이자 버스의 `tag` 다.
pub(crate) const ACTIONS: [&str; 3] = [crate::app_actions::QUICK, crate::app_actions::SUMMON, crate::app_actions::MEMO];

thread_local! {
    static HELD: RefCell<[Option<Held>; ACTIONS.len()]> = const { RefCell::new([const { None }; ACTIONS.len()]) };
}

extern "C" fn pressed(_next: *mut c_void, event: *mut c_void, _data: *mut c_void) -> i32 {
    let mut id = HotKeyId { signature: 0, id: 0 };
    // SAFETY: Carbon 이 처리기에 넘긴 사건이고, 받는 자리는 요청한 꼴(`typeEventHotKeyID`)과 같은 크기다.
    let status = unsafe {
        GetEventParameter(event, u32::from_be_bytes(*b"----"), u32::from_be_bytes(*b"hkid"), std::ptr::null_mut(),
            std::mem::size_of::<HotKeyId>(), std::ptr::null_mut(), (&raw mut id).cast())
    };
    if status == 0 {
        bus::post(bus::Event { owner: bus::Owner::HotKey, tag: id.id as _, kind: bus::Kind::Action });
    }
    0
}

/// `ACTIONS[slot]` 의 키를 바꿔 건다. 다른 앱이 이미 쥔 키라 못 걸면 `false`. 글자만이거나 키가 없으면 풀기만 한다.
pub(crate) fn hold(slot: usize, chord: Option<kasa_lua::Chord>) -> bool {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    HELD.with(|held| {
        let held = &mut held.borrow_mut()[slot];
        if held.as_ref().map(|h| &h.chord) == chord.as_ref() {
            return true;
        }
        if let Some(old) = held.take() {
            // SAFETY: 아래에서 받은 손잡이를 한 번만 푼다.
            unsafe { UnregisterEventHotKey(old.key) };
        }
        let Some(chord) = chord else { return true };
        let Some(code) = super::settings::key_code(&chord.key) else { return false };
        let modifiers = [(chord.cmd, CMD), (chord.shift, SHIFT), (chord.alt, OPTION), (chord.ctrl, CONTROL)]
            .into_iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
        let mut key = std::ptr::null_mut();
        // SAFETY: Carbon 이 부르는 처리기는 정적 함수이고, 등록은 메인 스레드의 앱 이벤트 표적에 한다.
        let status = unsafe {
            let target = GetApplicationEventTarget();
            INSTALLED.call_once(|| {
                let kind = EventTypeSpec { class: u32::from_be_bytes(*b"keyb"), kind: 5 };
                InstallEventHandler(target, pressed, 1, &kind, std::ptr::null_mut(), std::ptr::null_mut());
            });
            RegisterEventHotKey(u32::from(code), modifiers, HotKeyId { signature: u32::from_be_bytes(*b"kasa"), id: slot as u32 }, target, 0, &mut key)
        };
        if status != 0 || key.is_null() {
            return false;
        }
        *held = Some(Held { key, chord });
        true
    })
}
