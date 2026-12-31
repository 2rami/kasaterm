use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::prefs;

pub const MAX_BODY: usize = 128 * 1024;
const MAX_MACHINES: usize = 128;
const MAX_SETTINGS: usize = 192;

/// Keys a client must ask for by name (header `KEYS_HEADER`, comma separated). Every
/// validator here rejects a whole snapshot that holds a key it does not know, so a key
/// added later is hidden from clients that did not name it, and those keep syncing.
pub const OPT_IN_KEYS: &[&str] = &["weather", "character_picks", "device_names", super::app_icon::KEY, super::choice::KEY, super::order::KEY];
pub const KEYS_HEADER: &str = "x-kasa-sync-keys";

pub fn opt_in_header() -> String {
    OPT_IN_KEYS.iter().copied().chain(prefs::DESKTOP.iter().map(|pref| pref.key)).collect::<Vec<_>>().join(",")
}

/// Hidden until a request names it: the opt-in keys, and any preference the relay only carries.
pub(super) fn asked_for(key: &str) -> bool {
    OPT_IN_KEYS.contains(&key) || !built_in(key)
}

/// The hidden keys a request named.
pub fn accepted_keys(header: Option<&str>) -> Vec<String> {
    header.unwrap_or("").split(',').map(str::trim).take(MAX_SETTINGS)
        .filter(|key| asked_for(key) && (built_in(key) || prefs::carried_name(key)))
        .map(str::to_string).collect()
}

/// What a client may see: hidden keys it did not name are left out.
pub fn visible(mut snapshot: Snapshot, accepted: &[String]) -> Snapshot {
    snapshot.settings.retain(|key, _| !asked_for(key) || accepted.contains(key));
    snapshot
}

/// A client drops settings it does not know before validating, so the next key added
/// on a newer device cannot stop this one from syncing the rest.
pub fn known_only(mut snapshot: Snapshot) -> Snapshot {
    snapshot.settings.retain(|key, _| known_setting(key));
    snapshot
}

fn one_of(v: &Value, allowed: &[&str]) -> bool {
    v.as_str().is_some_and(|s| allowed.contains(&s))
}

const RAIN: &[&str] = &["none", "drizzle", "rain", "downpour"];

fn weather_condition(value: &Value) -> bool {
    one_of(value, &[
            "rain", "drizzle", "heavyRain", "sunShowers", "freezingDrizzle", "freezingRain",
            "nightDrizzle", "clear", "mostlyClear", "partlyCloudy", "mostlyCloudy", "cloudy",
            "clearNight", "mostlyClearNight", "partlyCloudyNight", "sunrise", "sunset", "foggy",
            "haze", "smoky", "blowingDust", "breezy", "windy", "flurries",
            "snow", "heavySnow", "sunFlurries", "blowingSnow", "blizzard", "sleet",
            "wintryMix", "hail", "isolatedThunderstorms", "scatteredThunderstorms", "thunderstorms", "strongStorms",
            "hot", "frigid", "tropicalStorm", "hurricane", "tornado",
    ])
}

fn weather(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.len() <= 18 && o.iter().all(|(key, value)| weather_field(key, value)))
}

/// What every relay in service already accepts inside `weather`. A field added later goes in `WEATHER_EXTRA`.
fn weather_field(key: &str, value: &Value) -> bool {
    match key {
        "enabled" | "by_status" | "ignore_os" => value.is_boolean(),
        "amount" | "busy" | "your_turn" | "resting" => one_of(value, RAIN),
        "condition" => weather_condition(value),
        "beads" => value.is_boolean(),
        "indicators" => value.as_object().is_some_and(|rules| rules.len() <= 8 && rules.iter().all(|(phase, rule)| {
            matches!(phase.as_str(), "working" | "background" | "compacting" | "permission" | "question" | "done" | "idle" | "error")
                && rule.as_object().is_some_and(|o| o.iter().all(|(k, v)| match k.as_str() {
                    "weather" => v.is_null() || weather_condition(v),
                    "edges" => v.as_u64().is_some_and(|n| n <= 15),
                    _ => false,
                }))
        })),
        "style" => one_of(value, &["liquid", "showers"]),
        "wind_dir" => number(value, -1.0, 1.0),
        "wind_strength" => number(value, 0.0, 1.0),
        "target" => one_of(value, &["all_windows", "focused_only", "unfocused_only", "picked_only", "background_only"]),
        // Older apps still send it; nothing reads it since wiping went away.
        "wipe" => one_of(value, &["on_input", "on_focus", "never"]),
        "rewet_secs" => number(value, 30.0, 600.0),
        "effects" => value.as_object().is_some_and(|e| e.len() <= 8 && e.iter().all(|(k, b)| {
            matches!(k.as_str(), "streaks" | "drops" | "mist" | "ripples" | "buttons") && b.is_boolean()
        })),
        _ => false,
    }
}

/// A relay refuses the whole `weather` value over one field it does not know, and so did this device: the first
/// person to pick a weather per device stopped syncing the rest of it, silently. Fields outside `weather_field`
/// travel beside it under a key relays carry without reading.
pub const WEATHER_EXTRA: &str = "weather_extra";

pub(super) fn split_weather(settings: &mut serde_json::Map<String, Value>) {
    let Some(weather) = settings.get_mut("weather").and_then(Value::as_object_mut) else { return };
    let (known, extra): (serde_json::Map<_, _>, serde_json::Map<_, _>) =
        std::mem::take(weather).into_iter().partition(|(key, value)| weather_field(key, value));
    *weather = known;
    if !extra.is_empty() { settings.insert(WEATHER_EXTRA.into(), Value::Object(extra)); }
}

pub(super) fn join_weather(settings: &mut serde_json::Map<String, Value>) {
    let Some(Value::Object(extra)) = settings.remove(WEATHER_EXTRA) else { return };
    let weather = settings.entry("weather").or_insert_with(|| Value::Object(Default::default()));
    if let Some(weather) = weather.as_object_mut() { weather.extend(extra); }
}

/// `{"<theme folder|__base>": ["name", …]}` — who new panes may get, in assignment order.
/// Names only: a theme or name the receiving device lacks is skipped there, not deleted.
fn character_picks(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    o.len() <= 32 && o.iter().all(|(theme, names)| {
        name(&Value::String(theme.clone()), 80) && !theme.is_empty() && theme != "." && theme != ".."
            && names.as_array().is_some_and(|a| a.len() <= 256
                && a.iter().all(|n| text(n, 40) && n.as_str().is_some_and(|s| !s.trim().is_empty())))
    })
}

/// `{"<machine id>": "name"}` — what people call each device on every screen of the account.
/// Display only: routes, roster lookups, aliases, colors and icon keys keep the machine's own label.
fn device_names(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    o.len() <= 64 && o.iter().all(|(id, name)| {
        valid_machine_id(id) && text(name, 40) && name.as_str().is_some_and(|s| !s.trim().is_empty())
    })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub revision: u64,
    pub settings: BTreeMap<String, Value>,
    pub machines: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub expected_revision: u64,
    pub settings: BTreeMap<String, Value>,
    pub machines: BTreeMap<String, Value>,
}

fn text(v: &Value, max: usize) -> bool {
    v.as_str().is_some_and(|s| s.chars().count() <= max && !s.chars().any(char::is_control))
}

fn name(v: &Value, max: usize) -> bool {
    text(v, max) && v.as_str().is_some_and(|s| !s.contains(['/', '\\']) && !s.starts_with('~'))
}

fn token(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 128
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.:#".contains(&c)))
}

fn number(v: &Value, low: f64, high: f64) -> bool {
    v.as_f64().is_some_and(|n| n.is_finite() && (low..=high).contains(&n))
}

fn color(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.strip_prefix('#').is_some_and(|s| {
        matches!(s.len(), 6 | 8) && s.bytes().all(|c| c.is_ascii_hexdigit())
    }))
}

fn preset_icon(v: &Value) -> bool {
    matches!(v.as_str(), Some("auto" | "laptop" | "monitor" | "server" | "smartphone"))
}

fn palette(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    !o.is_empty() && o.len() <= 40 && o.iter().all(|(key, value)| match key.as_str() {
        "slug" | "base" => token(value),
        "label" => text(value, 80),
        "bg" | "fg" | "surface" | "surface_hover" | "surface_active" | "border" | "text"
        | "text_dim" | "text_mute" | "success" | "danger" | "pane_bg" | "header_bg" | "sidebar_bg"
        | "titlebar_bg" | "side_panel_bg" => color(value),
        "ansi" => value.as_array().is_some_and(|a| {
            (16..=256).contains(&a.len()) && a[..16].iter().all(color)
                && a[16..].iter().all(|slot| slot.is_null() || color(slot))
        }),
        _ => false,
    })
}

pub fn valid_setting(key: &str, v: &Value) -> bool {
    match key {
        "language" => matches!(v.as_str(), Some("ko" | "en" | "ja" | "system" | "auto")),
        super::app_icon::KEY => one_of(v, super::app_icon::VARIANTS),
        "mobile_theme_mode" => matches!(v.as_str(), Some("light" | "dark" | "system")),
        "theme" | "theme_system_light" | "theme_system_dark" | "accent" | "shape" | "character_theme"
        | "cursor_shape" | "mouse_cursor" | "tab_position" => token(v),
        "ui_font" => name(v, 128),
        "font_size" => number(v, 9.0, 72.0),
        "min_contrast" => number(v, 1.0, 21.0),
        "cursor_thickness" => number(v, 1.0, 8.0),
        "cursor_color" => color(v) || token(v),
        "status_bar_h" | "pane_footer_h" => number(v, 0.0, 96.0),
        "character_appearance" | "claude_persona" | "sidebar_persona" | "terminal_persona"
        | "file_tree_default" | "pane_footer_default" | "usage_compact" | "sidebar_pulse" => v.is_boolean(),
        "statusbar_hidden" | "statusbar_order" => v.as_array().is_some_and(|a| a.len() <= 40 && a.iter().all(token)),
        "statusbar_separators" => v.is_boolean(),
        "statusbar_colors" | "machine_colors" => v.as_object().is_some_and(|o| o.len() <= 128
            && o.iter().all(|(k, v)| text(&Value::String(k.clone()), 80) && color(v))),
        "device_icons" => v.as_object().is_some_and(|o| o.len() <= 128
            && o.iter().all(|(k, v)| text(&Value::String(k.clone()), 80) && preset_icon(v))),
        "custom_themes" => v.as_array().is_some_and(|a| a.len() <= 24 && a.iter().all(palette)),
        "custom_theme" => palette(v),
        "weather" => weather(v),
        "character_picks" => character_picks(v),
        "device_names" => device_names(v),
        super::choice::KEY => super::choice::valid(v),
        super::order::KEY => super::order::valid(v),
        _ => prefs::find(key).is_some_and(|pref| pref.valid(v)),
    }
}

fn ssh_target(v: &Value) -> bool {
    let Some(s) = v.as_str() else { return false };
    if s.is_empty() || s.len() > 253 || s.starts_with('-') { return false; }
    let host = if let Some((user, host)) = s.rsplit_once('@') {
        if !ssh_user(&Value::String(user.into())) { return false; }
        host
    } else { s };
    if host.is_empty() || host.starts_with('-') { return false; }
    if host.contains(':') {
        host.trim_start_matches('[').trim_end_matches(']').parse::<std::net::IpAddr>().is_ok()
    } else {
        host.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    }
}

fn ssh_user(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.is_empty() && !s.starts_with('-') && s.len() <= 64
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)))
}

fn machine_field(key: &str, value: &Value) -> bool {
    match key {
        "label" => text(value, 80) && value.as_str().is_some_and(|s| !s.trim().is_empty()),
        "ssh" => ssh_target(value),
        "host" => ssh_target(value) && value.as_str().is_some_and(|s| !s.contains('@')),
        "user" => ssh_user(value),
        "machine_id" => token(value),
        "port" => value.as_u64().is_some_and(|n| (1..=65535).contains(&n)),
        "icon" => preset_icon(value),
        "color" => color(value),
        "unresolved" => value.is_boolean(),
        _ => false,
    }
}

pub fn valid_machine(v: &Value) -> bool {
    let Some(o) = v.as_object() else { return false };
    !o.is_empty() && o.len() <= 10 && o.iter().all(|(key, value)| machine_field(key, value))
        && o.get("label").is_some_and(|v| text(v, 80))
        && (o.contains_key("ssh") || o.contains_key("host") || o.contains_key("machine_id"))
}

pub fn valid_machine_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128
        && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.:".contains(&c))
}

pub fn safe_local_settings(local: &Value) -> BTreeMap<String, Value> {
    let mut settings = local.as_object().cloned().unwrap_or_default();
    split_weather(&mut settings);
    settings.into_iter().filter(|(key, value)| valid_setting(key, value)).collect()
}

pub fn safe_local_machine(local: &Value) -> Option<Value> {
    let o = local.as_object()?;
    let clean = Value::Object(o.iter().filter(|(k, v)| machine_field(k, v))
        .map(|(k, v)| (k.clone(), v.clone())).collect());
    valid_machine(&clean).then_some(clean)
}

fn validate_maps(settings: &BTreeMap<String, Value>, machines: &BTreeMap<String, Value>, patch: bool) -> Result<(), String> {
    if settings.len() > MAX_SETTINGS || machines.len() > MAX_MACHINES { return Err("too_many_entries".into()); }
    for (key, value) in settings {
        // A tombstone cannot name a field whose value would never be allowed.
        let fits = match (value.is_null() && patch, built_in(key)) {
            (true, true) => true,
            (true, false) => prefs::carried_name(key),
            (false, true) => valid_setting(key, value),
            // 관문은 새 표시 선호의 뜻을 모른 채로 넘긴다 — 설정을 하나 더할 때마다 관문을 갈지 않게. 뜻은 받는 기기가 제 목록으로 가린다.
            (false, false) => prefs::carried(key, value),
        };
        if !fits { return Err("unsupported_setting".into()); }
    }
    for (id, value) in machines {
        if !valid_machine_id(id) || !(patch && value.is_null() || valid_machine(value)) {
            return Err("invalid_machine".into());
        }
    }
    Ok(())
}

/// 이 기기가 뜻을 아는 설정.
pub fn known_setting(key: &str) -> bool {
    built_in(key) || prefs::find(key).is_some()
}

fn built_in(key: &str) -> bool {
    matches!(key, "language" | "mobile_theme_mode" | "theme" | "theme_system_light" | "theme_system_dark" | "accent" | "shape"
        | "character_theme" | "cursor_shape" | "mouse_cursor" | "tab_position" | "ui_font" | "font_size"
        | "min_contrast" | "cursor_thickness" | "cursor_color" | "status_bar_h" | "pane_footer_h"
        | "character_appearance" | "claude_persona" | "sidebar_persona" | "terminal_persona"
        | "file_tree_default" | "pane_footer_default" | "usage_compact" | "sidebar_pulse"
        | "statusbar_hidden" | "statusbar_order" | "statusbar_separators" | "statusbar_colors"
        | "machine_colors" | "device_icons" | "custom_themes" | "custom_theme" | "weather" | "character_picks"
        | "device_names" | super::app_icon::KEY | super::choice::KEY | super::order::KEY)
}

pub fn validate_snapshot(snapshot: &Snapshot) -> Result<(), String> {
    validate_maps(&snapshot.settings, &snapshot.machines, false)?;
    if serde_json::to_vec(snapshot).map_err(|_| "invalid_snapshot")?.len() > MAX_BODY {
        return Err("snapshot_too_large".into());
    }
    Ok(())
}

pub fn validate_patch(patch: &Patch) -> Result<(), String> {
    validate_maps(&patch.settings, &patch.machines, true)?;
    if serde_json::to_vec(patch).map_err(|_| "invalid_patch")?.len() > MAX_BODY {
        return Err("patch_too_large".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn app_icon_is_an_opt_in_choice_of_bundled_variants() {
        for key in super::super::app_icon::VARIANTS {
            assert!(valid_setting("app_icon", &json!(key)));
        }
        for bad in [json!("../../file.png"), json!("unknown"), json!({"color":"blue"})] {
            assert!(!valid_setting("app_icon", &bad));
        }
        let snapshot = Snapshot { settings: [("app_icon".into(), json!("rain"))].into(), ..Default::default() };
        assert!(!visible(snapshot.clone(), &accepted_keys(None)).settings.contains_key("app_icon"));
        assert_eq!(visible(snapshot, &accepted_keys(Some("app_icon"))).settings["app_icon"], "rain");
    }

    #[test]
    fn weather_syncs_only_to_clients_that_ask_for_it() {
        let good = json!({"enabled":true,"amount":"rain","target":"focused_only","wind_dir":-0.5,"wind_strength":1,
            "effects":{"streaks":false,"drops":true},"wipe":"on_input","rewet_secs":180,"by_status":true,
            "busy":"drizzle","your_turn":"downpour","resting":"none","ignore_os":false});
        assert!(valid_setting("weather", &good));
        assert!(valid_setting("weather", &json!({"style":"showers"})));
        for bad in [json!({"style":"hail"}), json!({"amount":"hail"}), json!({"rewet_secs":5}), json!({"command":"rm"}), json!({"effects":{"x":true}}), json!("on")] {
            assert!(!valid_setting("weather", &bad), "{bad}");
        }
        let mut snapshot = Snapshot::default();
        snapshot.settings.insert("theme".into(), json!("graphite"));
        snapshot.settings.insert("weather".into(), good);
        let old = visible(snapshot.clone(), &accepted_keys(None));
        assert!(!old.settings.contains_key("weather") && old.settings.contains_key("theme"));
        let new = visible(snapshot, &accepted_keys(Some(&opt_in_header())));
        assert!(new.settings.contains_key("weather"));
    }

    #[test]
    fn student_picks_sync_only_as_names_and_only_to_clients_that_ask() {
        let picks = json!({"__base":["아사히","나래"], "meadow":["노을"], "지운테마":[]});
        assert!(valid_setting("character_picks", &picks));
        assert!(valid_setting("character_picks", &json!({})), "no picks means everyone");
        for bad in [json!({"../x":["아사히"]}), json!({"a/b":["아사히"]}), json!({"~":["아사히"]}), json!({"..":[]}),
            json!({"__base":"아사히"}), json!({"__base":[1]}), json!({"__base":[" "]}), json!({"__base":["a\nb"]}),
            json!({"__base":["가".repeat(41)]}), json!(["아사히"])] {
            assert!(!valid_setting("character_picks", &bad), "{bad}");
        }
        let local = json!({"character_picks": picks.clone(), "character_theme":"meadow"});
        assert_eq!(safe_local_settings(&local).len(), 2);
        let mut snapshot = Snapshot::default();
        snapshot.settings.insert("character_picks".into(), picks);
        assert!(!visible(snapshot.clone(), &accepted_keys(None)).settings.contains_key("character_picks"));
        assert!(visible(snapshot, &accepted_keys(Some(&opt_in_header()))).settings.contains_key("character_picks"));
    }

    #[test]
    fn device_names_bind_to_machine_ids_and_only_reach_clients_that_ask() {
        let names = json!({"4af3d95d64374ea3bd":"본진", "mac-book.1":"회사 맥북"});
        assert!(valid_setting("device_names", &names));
        assert!(valid_setting("device_names", &json!({})), "no names means every device keeps its own");
        for bad in [json!({"../x":"본진"}), json!({"a/b":"본진"}), json!({"":"본진"}), json!({"id":""}),
            json!({"id":"  "}), json!({"id":"a\nb"}), json!({"id":"가".repeat(41)}), json!({"id":1}), json!(["본진"])] {
            assert!(!valid_setting("device_names", &bad), "{bad}");
        }
        let mut snapshot = Snapshot::default();
        snapshot.settings.insert("device_names".into(), names);
        assert!(!visible(snapshot.clone(), &accepted_keys(None)).settings.contains_key("device_names"));
        assert!(visible(snapshot, &accepted_keys(Some("device_names"))).settings.contains_key("device_names"));
    }

    #[test]
    fn a_relay_carries_named_preferences_it_does_not_know_and_hides_them_from_the_rest() {
        let patch = |key: &str, value: Value| Patch { settings: [(key.into(), value)].into(), ..Default::default() };
        assert_eq!(validate_patch(&patch("added_next_year", json!("row"))), Ok(()));
        assert_eq!(validate_patch(&patch("added_next_year", json!(null))), Ok(()));
        for (key, value) in [("device_token", json!("x")), ("default_cwd", json!("x")), ("added_next_year", json!("/Users/x")), ("theme", json!("a b"))] {
            assert!(validate_patch(&patch(key, value)).is_err(), "{key}");
        }
        let snapshot = Snapshot { settings: [("theme".into(), json!("ink")), ("added_next_year".into(), json!("row"))].into(), ..Default::default() };
        assert_eq!(visible(snapshot.clone(), &accepted_keys(None)).settings.len(), 1);
        assert_eq!(visible(snapshot, &accepted_keys(Some("weather, added_next_year"))).settings["added_next_year"], "row");
        assert!(accepted_keys(Some("theme,device_token,BAD KEY")).is_empty());
    }

    #[test]
    fn a_client_ignores_settings_it_does_not_know() {
        let mut snapshot = Snapshot::default();
        snapshot.settings.insert("theme".into(), json!("graphite"));
        snapshot.settings.insert("added_next_year".into(), json!(1));
        let kept = known_only(snapshot);
        assert!(validate_snapshot(&kept).is_ok());
        assert_eq!(kept.settings.len(), 1);
    }

    #[test]
    fn every_opt_in_key_survives_on_the_clients_that_ask_for_it() {
        // A key the sender validates but the receiver drops as unknown never reaches another device.
        for key in OPT_IN_KEYS {
            assert!(known_setting(key), "{key}");
        }
        let order = super::super::order::value(&[("00000000-0000-0000-0000-000000000001".into(), "10000000-0000-0000-0000-000000000001".into())]);
        let mut snapshot = Snapshot::default();
        snapshot.settings.insert(super::super::order::KEY.into(), order.clone());
        let got = known_only(visible(snapshot, &accepted_keys(Some(&opt_in_header()))));
        assert_eq!(got.settings.get(super::super::order::KEY), Some(&order));
    }

    #[test]
    fn secrets_commands_paths_and_update_preferences_never_leave_local_settings() {
        let local = json!({"theme":"graphite", "font_size":14, "character_appearance":false,
            "gemini_api_key":"secret", "password":"secret", "default_shell":"/bin/zsh",
            "ui_font":"/tmp/font.ttf", "default_cwd":"/private", "shim_inject":true,
            "update_channel":"preview", "automatic_update_on_quit":false,
            "feedback_draft":"private text", "device_icons":{"mini":"file:/secret.svg"}});
        let got = safe_local_settings(&local);
        assert_eq!(got.keys().map(String::as_str).collect::<Vec<_>>(), ["character_appearance", "font_size", "theme"]);
        let machine = safe_local_machine(&json!({"label":"Mini", "ssh":"user@example.com", "port":22,
            "base":"http://127.0.0.1:9999", "key":"/private/key", "roots":{"/a":"/b"},
            "home":true, "restart_approvals":true, "ProxyCommand":"echo secret"})).unwrap();
        assert_eq!(machine, json!({"label":"Mini", "ssh":"user@example.com", "port":22}));
    }

    #[test]
    fn remote_values_and_tombstones_cannot_escape_the_same_allowlist() {
        for (key, value) in [("password", json!(null)), ("ui_font", json!("../key")),
            ("custom_themes", json!([{"slug":"test","token":"secret"}]))] {
            let patch = Patch { settings: [(key.into(), value)].into(), ..Default::default() };
            assert!(validate_patch(&patch).is_err());
        }
        assert!(!valid_machine(&json!({"label":"bad", "ssh":"-oProxyCommand=bad"})));
        assert!(!valid_machine(&json!({"label":"bad", "ssh":"user:password@host"})));
        assert!(!valid_machine(&json!({"label":"bad", "ssh":"host", "key":"secret"})));
        assert!(!valid_machine_id("../../another-account"));
    }

    #[test]
    fn custom_palette_accepts_sparse_extended_slots() {
        let mut slots = vec![json!("#445566"); 16];
        slots.extend([Value::Null, json!("#112233")]);
        assert!(valid_setting("custom_theme", &json!({"ansi": slots})));
        slots[0] = Value::Null;
        assert!(!valid_setting("custom_theme", &json!({"ansi": slots})));
    }

    #[test]
    fn custom_palette_and_explicit_safe_deletion_round_trip() {
        let patch = Patch { settings: [("theme".into(), Value::Null),
            ("custom_themes".into(), json!([{"slug":"my-palette", "label":"Custom", "base":"graphite",
                "pane_bg":"#112233", "header_bg":"#223344", "sidebar_bg":"#334455",
                "titlebar_bg":"#445566", "side_panel_bg":"#556677"}]))].into(),
            ..Default::default() };
        assert_eq!(validate_patch(&patch), Ok(()));
        let round_trip: Patch = serde_json::from_value(serde_json::to_value(&patch).unwrap()).unwrap();
        assert_eq!(round_trip.settings["custom_themes"][0]["titlebar_bg"], "#445566");
        assert_eq!(round_trip.settings["custom_themes"][0]["side_panel_bg"], "#556677");
        assert!(serde_json::from_value::<Patch>(json!({"expected_revision":0,"settings":{},"machines":{},"account":"other"})).is_err());
    }
}
