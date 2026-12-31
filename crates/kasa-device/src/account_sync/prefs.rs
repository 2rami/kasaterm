//! 표시 선호 — 사이드바·칸·터미널처럼 사람의 취향이라 어느 기기에서나 같아야 하는 값.
//!
//! 관문은 이 목록을 모른다. 이름을 댄 기기끼리만 넘겨 주고(`carried`), 뜻과 범위는 받는 기기가 여기서 가린다.
//! 알림·창 투명도·화면 배율·빠른 터미널 자리는 기기의 화면과 자리에 달린 값이라 싣지 않는다.

use serde_json::Value;

/// 기기마다 끌 수 있는 묶음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group { Look, Work, Layout, Terminal }

impl Group {
    pub const ALL: [Group; 4] = [Self::Look, Self::Work, Self::Layout, Self::Terminal];

    pub fn id(self) -> &'static str {
        match self { Self::Look => "look", Self::Work => "work", Self::Layout => "layout", Self::Terminal => "terminal" }
    }

    /// 어느 묶음에도 안 드는 값(언어·기기 이름·계정 차례)은 늘 맞춘다.
    pub fn of(key: &str) -> Option<Self> {
        match key {
            "weather" => Some(Self::Work),
            "theme" | "theme_system_light" | "theme_system_dark" | "accent" | "shape" | "ui_font" | "min_contrast"
            | "custom_themes" | "custom_theme" | super::app_icon::KEY => Some(Self::Look),
            "tab_position" | "file_tree_default" | "pane_footer_default" | "pane_footer_h" | "status_bar_h" | "usage_compact"
            | "sidebar_pulse" | "statusbar_hidden" | "statusbar_order" | "statusbar_separators" | "statusbar_colors" => Some(Self::Layout),
            "font_size" | "cursor_shape" | "cursor_thickness" | "cursor_color" | "mouse_cursor" => Some(Self::Terminal),
            _ => find(key).map(|pref| pref.group),
        }
    }
}

/// 이 기기만 따로 쓰는 묶음. 이 목록은 기기 밖으로 안 나간다.
pub const OFF_KEY: &str = "sync_off";

pub fn off(settings: &Value) -> Vec<Group> {
    let ids = settings[OFF_KEY].as_array();
    Group::ALL.into_iter().filter(|group| ids.is_some_and(|ids| ids.iter().any(|id| id == group.id()))).collect()
}

/// 묶음 하나를 맞추거나 이 기기만 따로 쓴다. 다시 맞추면 계정에 있는 값을 따른다.
pub fn set_shared(path: &std::path::Path, group: Group, shared: bool) -> Result<(), String> {
    super::local::edit_json(path, serde_json::json!({}), |settings| {
        let mut own = off(settings);
        own.retain(|other| *other != group);
        if !shared { own.push(group); }
        let object = settings.as_object_mut().ok_or("settings must be an object")?;
        if own.is_empty() { object.remove(OFF_KEY); }
        else { object.insert(OFF_KEY.into(), own.iter().map(|group| group.id()).collect()); }
        if shared && group == Group::Look { super::app_icon::forget_pending(object); }
        Ok(())
    })?;
    super::poke();
    Ok(())
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Flag,
    Number(f64, f64),
    Word,
    Words,
    Color,
    /// 하단바·맨 아래 사용량이 보일 칸 — `{"claude": ["session", …]}`.
    Fields,
    /// `weather` 에 뒤에 생긴 칸들(`schema::WEATHER_EXTRA`).
    Rest,
}

pub struct Pref { pub key: &'static str, pub group: Group, kind: Kind }

const fn pref(key: &'static str, group: Group, kind: Kind) -> Pref { Pref { key, group, kind } }

use Group::{Layout, Terminal, Work};
use Kind::{Color, Fields, Flag, Number, Rest, Word, Words};

pub const DESKTOP: &[Pref] = &[
    pref(super::schema::WEATHER_EXTRA, Work, Rest),
    pref("sidebar_menu_order", Layout, Words),
    pref("sidebar_menu_hidden", Layout, Words),
    pref("sidebar_menu_bottom", Layout, Words),
    pref("sidebar_device_view", Layout, Word),
    pref("sidebar_rooms", Layout, Word),
    pref("sidebar_usage", Layout, Flag),
    pref("device_tint", Layout, Word),
    pref("device_tint_depth", Layout, Number(0.0, 100.0)),
    pref("device_tint_pane", Layout, Number(0.0, 100.0)),
    pref("device_tint_light", Layout, Number(0.0, 100.0)),
    pref("sidebar_swipe", Layout, Word),
    pref("sidebar_text_size", Layout, Word),
    pref("toolbar_mode", Layout, Word),
    pref("activity_group", Layout, Word),
    pref("activity_idle", Layout, Flag),
    pref("statusbar_usage_fields", Layout, Fields),
    pref("statusbar_all_accounts", Layout, Flag),
    pref("tab_icons", Layout, Number(0.0, 5.0)),
    pref("tab_icons_color", Layout, Word),
    pref("tabs_fill", Layout, Flag),
    pref("prefer_generated_titles", Layout, Flag),
    pref("animation_style", Layout, Word),
    pref("floating_corner", Layout, Word),
    pref("notice_position", Layout, Word),
    pref("pane_header", Layout, Word),
    pref("pane_padding_x", Layout, Number(0.0, 32.0)),
    pref("pane_padding_y", Layout, Number(0.0, 32.0)),
    pref("pane_padding_fill", Layout, Word),
    pref("pane_padding_fill_header", Layout, Flag),
    pref("pane_focus_highlight", Layout, Flag),
    pref("pane_focus_color", Layout, Word),
    pref("pane_focus_palette_index", Layout, Number(0.0, 15.0)),
    pref("pane_focus_opacity", Layout, Number(0.0, 100.0)),
    pref("pane_inactive_dim", Layout, Number(0.0, 100.0)),
    pref("pane_inactive_surface_dim", Layout, Number(0.0, 100.0)),
    pref("pane_autobalance", Layout, Flag),
    pref("pane_focus_follows_mouse", Layout, Flag),
    pref("last_tab_action", Layout, Word),
    pref("closed_pane_grace_secs", Layout, Number(0.0, 300.0)),
    pref("line_height", Terminal, Number(80.0, 180.0)),
    pref("letter_spacing", Terminal, Number(-2.0, 8.0)),
    pref("terminal_ligatures", Terminal, Flag),
    pref("font_render_styles", Terminal, Word),
    pref("font_synthetic_bold", Terminal, Flag),
    pref("font_synthetic_italic", Terminal, Flag),
    pref("bold_bright_ansi", Terminal, Flag),
    pref("use_extended_theme_palette", Terminal, Flag),
    pref("force_theme_palette_for_text", Terminal, Flag),
    pref("cursor_blink_speed", Terminal, Word),
    pref("cursor_blink_interval_ms", Terminal, Number(100.0, 3000.0)),
    pref("cursor_rounded", Terminal, Flag),
    pref("cursor_force_style", Terminal, Flag),
    pref("cursor_smooth_movement", Terminal, Flag),
    pref("cursor_effect", Terminal, Word),
    pref("smooth_scroll", Terminal, Flag),
    pref("selection_foreground", Terminal, Color),
    pref("selection_background", Terminal, Color),
    pref("selection_rounded", Terminal, Flag),
    pref("copy_on_selection", Terminal, Flag),
    pref("copy_flash", Terminal, Flag),
    pref("pinch_zoom", Terminal, Flag),
];

pub fn find(key: &str) -> Option<&'static Pref> { DESKTOP.iter().find(|pref| pref.key == key) }

fn word(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 40
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
}

fn words(value: &Value) -> bool { value.as_array().is_some_and(|a| a.len() <= 40 && a.iter().all(word)) }

impl Pref {
    pub fn valid(&self, value: &Value) -> bool {
        match self.kind {
            Flag => value.is_boolean(),
            Number(low, high) => value.as_f64().is_some_and(|n| n.is_finite() && (low..=high).contains(&n)),
            Word => word(value),
            Words => words(value),
            Color => value.as_str().and_then(|s| s.strip_prefix('#'))
                .is_some_and(|s| matches!(s.len(), 6 | 8) && s.bytes().all(|b| b.is_ascii_hexdigit())),
            Rest => value.is_object() && carried(self.key, value),
            Fields => value.as_object().is_some_and(|o| o.len() <= 8
                && o.iter().all(|(name, fields)| word(&Value::String(name.clone())) && words(fields))),
        }
    }
}

const MAX_CARRIED: usize = 4 * 1024;
/// 실수로라도 이런 이름이 실리면 관문이 받지 않는다. 기기 쪽 목록이 첫 문이고 이것은 둘째 문이다.
const NEVER: &[&str] = &["token", "secret", "password", "passwd", "credential", "api_key", "private", "command", "shell", "cwd", "path", "env"];

pub fn carried_name(key: &str) -> bool {
    !key.is_empty() && key.len() <= 48
        && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !NEVER.iter().any(|word| key.contains(word))
}

/// 관문이 뜻을 모른 채 넘겨도 되는 모양인가 — 이름이 표시 선호답고, 값이 작고 얕고, 경로나 여러 줄 글이 아니다.
pub fn carried(key: &str, value: &Value) -> bool {
    fn shallow(value: &Value, depth: u8) -> bool {
        match value {
            Value::Null => false,
            Value::Bool(_) => true,
            Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
            Value::String(s) => s.chars().count() <= 80 && !s.chars().any(char::is_control) && !s.contains(['/', '\\', '~']),
            Value::Array(a) => depth > 0 && a.len() <= 64 && a.iter().all(|v| shallow(v, depth - 1)),
            Value::Object(o) => depth > 0 && o.len() <= 32
                && o.iter().all(|(k, v)| shallow(&Value::String(k.clone()), 0) && shallow(v, depth - 1)),
        }
    }
    carried_name(key) && shallow(value, 3) && serde_json::to_vec(value).is_ok_and(|bytes| bytes.len() <= MAX_CARRIED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_preference_can_travel_through_a_relay_that_does_not_know_it() {
        for pref in DESKTOP {
            assert!(carried_name(pref.key), "{}", pref.key);
            let value = match pref.kind {
                Flag => json!(true),
                Number(low, _) => json!(low),
                Word => json!("row"),
                Words => json!(["find", "new-room"]),
                Color => json!("#112233"),
                Fields => json!({"claude": ["session", "weekly"]}),
                Rest => json!({"devices": {"id:4af3d95d": "clearNight", "작업실 PC": "foggy"}, "behind": false}),
            };
            assert!(pref.valid(&value) && carried(pref.key, &value), "{}", pref.key);
            // 뒤에 생길 칸까지 넘겨야 하는 자리라 뜻은 날씨 설정이 읽을 때 가린다.
            if !matches!(pref.kind, Rest) { assert!(!pref.valid(&json!({"x": {"y": 1}})), "{}", pref.key); }
        }
    }

    #[test]
    fn a_relay_carries_only_small_shallow_display_values() {
        assert!(carried("phone_rooms", &json!({"menu": {"order": ["find"], "hidden": []}, "device_row": true})));
        for (key, value) in [
            ("api_key", json!("x")), ("device_token", json!("x")), ("default_shell", json!("zsh")), ("default_cwd", json!("x")),
            ("UPPER", json!(1)), ("a.b", json!(1)), ("", json!(1)),
            ("phone_rooms", json!("/Users/someone")), ("phone_rooms", json!("~/x")), ("phone_rooms", json!("a\nb")),
            ("phone_rooms", json!("x".repeat(81))), ("phone_rooms", json!([[[[1]]]])), ("phone_rooms", json!(null)),
            ("phone_rooms", json!((0..65).collect::<Vec<_>>())),
        ] {
            assert!(!carried(key, &value), "{key} {value}");
        }
    }

    #[test]
    fn groups_cover_what_people_see_and_leave_identity_always_synced() {
        assert_eq!(Group::of("app_icon"), Some(Group::Look));
        assert_eq!(Group::of("weather"), Some(Group::Work));
        assert_eq!(Group::of("sidebar_menu_order"), Some(Group::Layout));
        assert_eq!(Group::of("cursor_effect"), Some(Group::Terminal));
        for key in ["language", "device_names", "character_picks", super::super::choice::KEY] { assert_eq!(Group::of(key), None, "{key}"); }
        assert_eq!(off(&json!({"sync_off": ["terminal", "unknown", "look"]})), [Group::Look, Group::Terminal]);
        assert!(off(&json!({})).is_empty());
    }
}
