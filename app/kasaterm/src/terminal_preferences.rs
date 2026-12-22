use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;
use kasa_bridge::screen::CursorStyle;
use kasa_gridview::overlay::Selection;
use kasa_gridview::trail::Trail;

pub(crate) const BLINK_SPEEDS: [(&str, &str, u32); 5] = [
    ("off", "끔", 0), ("slow", "느리게", 800), ("normal", "보통", 530),
    ("fast", "빠르게", 300), ("custom", "직접 지정", 0),
];
pub(crate) const BLINK_INTERVAL: std::ops::RangeInclusive<u32> = 100..=3000;
pub(crate) const COPY_FLASH: Duration = Duration::from_millis(180);
const BLINK_PAUSE: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SelectionColor {
    Foreground,
    Background,
}

impl SelectionColor {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Foreground => "selection_foreground",
            Self::Background => "selection_background",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OptionAsAlt {
    Left,
    Right,
    Both,
    #[default]
    None,
}

impl OptionAsAlt {
    pub(crate) const CHOICES: [(Self, &str, &str); 4] = [
        (Self::Left, "left", "왼쪽"), (Self::Right, "right", "오른쪽"),
        (Self::Both, "both", "둘 다"), (Self::None, "none", "안 함"),
    ];

    #[cfg(target_os = "macos")]
    pub(crate) fn matches(self, alt: bool, left: bool, right: bool) -> bool {
        alt && match self {
            Self::Left => left,
            Self::Right => right,
            Self::Both => true,
            Self::None => false,
        }
    }
}

pub(crate) const CURSOR_EFFECTS: [(Trail, &str, &str); 5] = [
    (Trail::Off, "off", "없음"),
    (Trail::Afterimage, "afterimage", "잔상"),
    (Trail::Comet, "comet", "혜성"),
    (Trail::Embers, "embers", "불티"),
    (Trail::Ripple, "ripple", "물결"),
];

#[derive(Clone, Copy)]
pub(crate) struct Prefs {
    pub blink_speed: &'static str,
    pub blink_interval: u32,
    pub cursor_rounded: bool,
    pub cursor_force_style: bool,
    pub cursor_smooth: bool,
    pub cursor_effect: Trail,
    /// 스크롤백을 줄 단위로 건너뛰지 않고 미끄러지듯 옮긴다.
    pub smooth_scroll: bool,
    /// 색을 Display P3 로 읽는다. 끄면 sRGB.
    pub wide_color: bool,
    pub selection_fg: Option<[u8; 3]>,
    pub selection_bg: Option<[u8; 3]>,
    pub selection_rounded: bool,
    pub copy_on_selection: bool,
    pub copy_flash: bool,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub option_as_alt: OptionAsAlt,
}

impl Prefs {
    pub(crate) fn from_settings(settings: &Value) -> Self {
        let flag = |key, default| settings[key].as_bool().unwrap_or(default);
        let color = |key: &str| settings[key].as_str().and_then(crate::theme::parse_hex);
        Self {
            blink_speed: BLINK_SPEEDS.iter().find(|(key, _, _)| settings["cursor_blink_speed"].as_str() == Some(key))
                .map_or("normal", |(key, _, _)| key),
            blink_interval: settings["cursor_blink_interval_ms"].as_u64()
                .map(|ms| u32::try_from(ms).unwrap_or(u32::MAX).clamp(*BLINK_INTERVAL.start(), *BLINK_INTERVAL.end()))
                .unwrap_or(530),
            cursor_rounded: flag("cursor_rounded", false),
            cursor_force_style: flag("cursor_force_style", true),
            cursor_smooth: flag("cursor_smooth_movement", false),
            cursor_effect: CURSOR_EFFECTS.iter().find(|(_, key, _)| settings["cursor_effect"].as_str() == Some(key))
                .map_or(Trail::Off, |(effect, _, _)| *effect),
            wide_color: flag("display_p3", true),
            smooth_scroll: flag("smooth_scroll", true),
            selection_fg: color("selection_foreground"),
            selection_bg: color("selection_background"),
            selection_rounded: flag("selection_rounded", false),
            copy_on_selection: flag("copy_on_selection", true),
            copy_flash: flag("copy_flash", false),
            option_as_alt: OptionAsAlt::CHOICES.iter().find(|(_, key, _)| settings["option_as_alt"].as_str() == Some(key))
                .map_or(OptionAsAlt::None, |(choice, _, _)| *choice),
        }
    }

    pub(crate) fn cursor_shape(self, configured: crate::cursor::CursorShape, requested: Option<CursorStyle>) -> crate::cursor::CursorShape {
        use crate::cursor::CursorShape;
        match requested.filter(|_| !self.cursor_force_style) {
            Some(CursorStyle::Block) => CursorShape::Block,
            Some(CursorStyle::Beam) => CursorShape::Bar,
            Some(CursorStyle::Underline) => CursorShape::Underline,
            Some(CursorStyle::HollowBlock) => CursorShape::Frame,
            None => configured,
        }
    }

    pub(crate) fn blink_period(self) -> u32 {
        if self.blink_speed == "custom" { return self.blink_interval; }
        BLINK_SPEEDS.iter().find(|(key, _, _)| *key == self.blink_speed).map_or(530, |(_, _, ms)| *ms)
    }

    pub(crate) fn blink(self, now: Instant, last_input: Instant) -> (bool, Option<Instant>) {
        blink_phase(self.blink_period(), now, last_input)
    }

    pub(crate) fn selection_color(self, field: SelectionColor) -> Option<[u8; 3]> {
        match field {
            SelectionColor::Foreground => self.selection_fg,
            SelectionColor::Background => self.selection_bg,
        }
    }

    pub(crate) fn selection_style(self) -> kasa_gridview::overlay::SelectionStyle {
        let rgb = |[r, g, b]: [u8; 3]| [r, g, b, 255];
        let background = self.selection_bg.map_or_else(crate::theme::surface_active, rgb);
        kasa_gridview::overlay::SelectionStyle {
            foreground: Some(self.selection_fg.map_or_else(crate::cells::default_fg, rgb)),
            background,
            rounded: self.selection_rounded,
        }
    }
}

pub(crate) fn blink_phase(period_ms: u32, now: Instant, last_input: Instant) -> (bool, Option<Instant>) {
    let period = u128::from(period_ms);
    if period == 0 || std::env::var_os("KASATERM_NOBLINK").is_some() {
        return (true, None);
    }
    let since = now.saturating_duration_since(last_input);
    let elapsed = since.saturating_sub(BLINK_PAUSE);
    let phase = elapsed.as_millis() / period;
    let next = last_input + BLINK_PAUSE + Duration::from_millis(((phase + 1) * period) as u64);
    (phase % 2 == 0, Some(next))
}

#[derive(Default)]
pub(crate) struct BlinkClock {
    sender: Option<mpsc::Sender<Option<Instant>>>,
    armed: Option<Instant>,
}

impl BlinkClock {
    pub(crate) fn start(&mut self, proxy: winit::event_loop::EventLoopProxy<crate::UserEvent>) {
        let (sender, receiver) = mpsc::channel::<Option<Instant>>();
        self.sender = Some(sender);
        // Keep the idle loop in Wait so macOS does not defer PTY echo behind
        // a coalesced window timer. Only an actual blink deadline wakes it.
        std::thread::spawn(move || {
            while let Ok(mut next) = receiver.recv() {
                while let Some(at) = next {
                    match receiver.recv_timeout(at.saturating_duration_since(Instant::now())) {
                        Ok(updated) => next = updated,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if proxy.send_event(crate::UserEvent::Redraw).is_err() { return; }
                            break;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        });
    }

    pub(crate) fn arm(&mut self, next: Option<Instant>) {
        if self.armed == next { return; }
        self.armed = next;
        if let Some(sender) = &self.sender {
            let _ = sender.send(next);
        }
    }
}

#[derive(Default)]
pub(crate) struct Effects {
    pub blink_clock: BlinkClock,
    pub flash: Option<(String, Selection, Instant)>,
    pub cursor: kasa_gridview::cursor::CursorMotion,
    pub trail: kasa_gridview::trail::TrailMotion,
    pub trail_owner: (Option<String>, (f32, f32, f32)),
    pub cursor_owner: Option<String>,
    pub cursor_grid: (f32, f32, f32),
}

#[cfg(target_os = "macos")]
impl crate::App {
    pub(crate) fn update_option_sides(&mut self, modifiers: &winit::event::Modifiers) {
        use winit::keyboard::ModifiersKeyState::Pressed;
        self.option_sides = (modifiers.lalt_state() == Pressed, modifiers.ralt_state() == Pressed);
    }

    pub(crate) fn option_meta_bytes(&self, event: &winit::event::KeyEvent) -> Option<Vec<u8>> {
        use winit::keyboard::Key;
        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
        let mods = self.modifiers;
        let (left, right) = self.option_sides;
        if mods.super_key() || mods.control_key() || !self.terminal_prefs.option_as_alt.matches(mods.alt_key(), left, right) {
            return None;
        }
        let Key::Character(base) = event.key_without_modifiers() else { return None };
        let text = native_option_base(event).unwrap_or_else(|| {
            if mods.shift_key() { base.to_uppercase() } else { base.to_string() }
        });
        meta_text(&text, event.physical_key, mods.shift_key())
    }
}

#[cfg(target_os = "macos")]
fn native_option_base(event: &winit::event::KeyEvent) -> Option<String> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSEventType};

    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    let native = app.currentEvent()?;
    if native.r#type() != NSEventType::KeyDown
        || !native.modifierFlags().contains(NSEventModifierFlags::Option)
        || native.characters().map(|text| text.to_string()).as_deref() != event.text.as_deref()
    {
        return None;
    }
    // AppKit knows the input source and Shift level, including shifted
    // punctuation. Use the modifierless winit key if the event was injected.
    native.charactersIgnoringModifiers().map(|text| text.to_string()).filter(|text| !text.is_empty())
}

#[cfg(target_os = "macos")]
fn meta_text(text: &str, key: winit::keyboard::PhysicalKey, shift: bool) -> Option<Vec<u8>> {
    if text.is_empty() || text.chars().any(char::is_control) { return None; }
    // Shell Meta-letter bindings use the physical Latin key during Korean
    // input, just as the terminal's Ctrl-letter bindings do.
    if text.chars().any(crate::is_hangul_codepoint) {
        if let winit::keyboard::PhysicalKey::Code(key) = key {
            if let Some(control) = crate::auxterm::ctrl_byte(key) {
                return Some(vec![0x1b, control + if shift { b'A' - 1 } else { b'a' - 1 }]);
            }
        }
    }
    let mut bytes = vec![0x1b];
    bytes.extend_from_slice(text.as_bytes());
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_settings_keep_the_current_cursor_and_copy_on_selection() {
        let prefs = Prefs::from_settings(&serde_json::json!({}));
        assert_eq!(prefs.blink_period(), 530);
        assert!(prefs.cursor_force_style);
        assert!(prefs.copy_on_selection);
        assert_eq!(prefs.option_as_alt, OptionAsAlt::None);
        assert!(!prefs.copy_flash);
    }

    #[test]
    fn custom_cursor_blink_is_bounded_and_off_has_no_deadline() {
        let prefs = Prefs::from_settings(&serde_json::json!({
            "cursor_blink_speed": "custom", "cursor_blink_interval_ms": 1,
            "cursor_force_style": false,
        }));
        assert_eq!(prefs.blink_period(), *BLINK_INTERVAL.start());
        let configured = crate::cursor::CursorShape::Underline;
        assert_eq!(prefs.cursor_shape(configured, None), configured);
        assert_eq!(prefs.cursor_shape(configured, Some(CursorStyle::Beam)), crate::cursor::CursorShape::Bar);
        let off = Prefs::from_settings(&serde_json::json!({"cursor_blink_speed": "off"}));
        let now = Instant::now();
        assert_eq!(off.blink(now, now), (true, None));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_configured_option_keys_request_meta() {
        for (mode, left, right) in [
            (OptionAsAlt::Left, true, false), (OptionAsAlt::Right, false, true),
            (OptionAsAlt::Both, true, true), (OptionAsAlt::None, false, false),
        ] {
            assert_eq!(mode.matches(true, true, false), left);
            assert_eq!(mode.matches(true, false, true), right);
            assert!(!mode.matches(false, true, true));
        }
        use winit::keyboard::{KeyCode, PhysicalKey};
        let f = PhysicalKey::Code(KeyCode::KeyF);
        assert_eq!(meta_text("X", f, true).as_deref(), Some(&b"\x1bX"[..]));
        assert_eq!(meta_text("ㄹ", f, false).as_deref(), Some(&b"\x1bf"[..]));
        assert_eq!(meta_text("ㄹ", f, true).as_deref(), Some(&b"\x1bF"[..]));
        assert_eq!(meta_text("", f, false), None);
        assert_eq!(meta_text("\r", f, false), None);
    }
}
