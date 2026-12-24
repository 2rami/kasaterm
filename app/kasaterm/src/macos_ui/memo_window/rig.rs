//! 검증 실행이 메모 창을 사람 손처럼 만진다 — `KASATERM_AUTOMEMO="4000:new;5000:type:불 끄기;6000:key:cmd+a;7000:press:alarm"`.
//! 시각은 앱 시작 기준 ms, 과녁은 맨 마지막에 만든 메모다. 열린 메뉴의 항목은 `KASATERM_MACUI_MENU_PICK` 으로 고른다.

use std::sync::{Mutex, Once};
use std::time::Duration;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::{NSPoint, NSString};

use super::*;

static DUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// 저장소를 맞출 때마다 밀린 걸음을 밟는다.
pub(super) fn step() {
    static SCHEDULED: Once = Once::new();
    if !crate::verification_run() {
        return;
    }
    SCHEDULED.call_once(|| {
        let Ok(script) = std::env::var("KASATERM_AUTOMEMO") else { return };
        std::thread::spawn(move || {
            for (ms, step) in script.split(';').filter_map(|step| step.split_once(':')) {
                let at = crate::macos_ui::boot_instant() + Duration::from_millis(ms.trim().parse().unwrap_or(0));
                std::thread::sleep(at.saturating_duration_since(std::time::Instant::now()));
                DUE.lock().unwrap().push(step.to_string());
                crate::memo::nudge();
            }
        });
    });
    let due = std::mem::take(&mut *DUE.lock().unwrap());
    for step in due {
        eprintln!("memo rig: {step}");
        run(&step);
    }
}

fn run(step: &str) {
    match step {
        "new" => return create(None),
        // 본창을 트레이로 닫은 것과 같다 — 메모는 남아야 한다.
        "hide" => return NSApplication::sharedApplication(MainThreadMarker::new().expect("메인 스레드")).hide(None),
        _ => {}
    }
    let Some(sheet) = sheets().into_iter().max_by_key(|sheet| sheet.id()) else { return };
    let parts = sheet.parts();
    match step.split_once(':') {
        Some(("type", text)) => {
            let text = NSString::from_str(&text.replace("\\n", "\n"));
            // SAFETY: NSText 의 `insertText:` 는 글자열 하나를 받는다.
            unsafe { let _: () = msg_send![&*parts.text, insertText: &*text]; }
        }
        Some(("press", name)) => {
            let button = match name {
                "new" => &parts.icons[0],
                "more" => &parts.icons[1],
                "close" => &parts.icons[2],
                "alarm" => &parts.alarm,
                _ => &parts.done,
            };
            // SAFETY: 누른 것과 같은 동작을 부른다.
            unsafe { button.performClick(None) };
        }
        Some(("key", chord)) => key(&parts.panel, chord),
        _ => eprintln!("memo rig: 모르는 걸음 {step}"),
    }
}

fn key(panel: &NSWindow, chord: &str) {
    let name = chord.rsplit('+').next().unwrap_or(chord);
    let mut flags = NSEventModifierFlags::empty();
    if chord.contains("cmd+") { flags |= NSEventModifierFlags::Command; }
    if chord.contains("shift+") { flags |= NSEventModifierFlags::Shift; }
    let code = crate::macos_ui::settings::key_code(name).unwrap_or(0);
    let text = NSString::from_str(if name == "enter" { "\r" } else { name });
    let event: Option<Retained<NSEvent>> = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, NSPoint::ZERO, flags, 0.0, panel.windowNumber(), None, &text, &text, false, code,
    );
    if let Some(event) = event {
        NSApplication::sharedApplication(panel.mtm()).sendEvent(&event);
    }
}
