//! `kasa.bind` 의 키 글자(`"cmd+shift+d"`)와 묶을 수 있는 앱 동작 이름.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// 소문자 낱말: `"d"`, `"1"`, `","`, `"left"`, `"f5"`, `"enter"`.
    pub key: String,
}

const NAMED: &[&str] = &[
    "left", "right", "up", "down", "enter", "tab", "space", "escape", "backspace", "delete",
    "home", "end", "pageup", "pagedown",
];
const PUNCT: &[&str] = &[",", ".", "/", ";", "'", "[", "]", "\\", "-", "=", "`"];

/// `mod` 는 그 기기의 앱 단축키 수식(맥 ⌘, 그 밖 Ctrl+Shift)이다 — 한 파일을 여러 기기가 같이 쓴다.
pub fn parse_chord(text: &str, mac: bool) -> Result<Chord, String> {
    let lower = text.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Err("키가 비었다".into());
    }
    let (mods, key) = match lower.strip_suffix('+') {
        // `cmd++` 처럼 + 자체를 묶는 글자는 `=` 로 쓰게 한다(같은 물리 키다).
        Some(_) => return Err(format!("'{text}': + 키는 \"=\" 로 적어 주세요")),
        None => match lower.rsplit_once('+') {
            Some((mods, key)) => (mods, key),
            None => ("", lower.as_str()),
        },
    };
    let mut chord = Chord { cmd: false, ctrl: false, alt: false, shift: false, key: String::new() };
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        match m {
            "cmd" | "command" | "super" | "win" => chord.cmd = true,
            "ctrl" | "control" => chord.ctrl = true,
            "alt" | "opt" | "option" => chord.alt = true,
            "shift" => chord.shift = true,
            "mod" if mac => chord.cmd = true,
            "mod" => (chord.ctrl, chord.shift) = (true, true),
            other => return Err(format!("'{text}': 모르는 수식 키 '{other}'(cmd·ctrl·alt·shift·mod)")),
        }
    }
    chord.key = match key {
        "return" => "enter".into(),
        "esc" => "escape".into(),
        "pgup" => "pageup".into(),
        "pgdn" => "pagedown".into(),
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => k.into(),
        k if PUNCT.contains(&k) || NAMED.contains(&k) => k.into(),
        k if k.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=20).contains(&n)) => k.into(),
        other => return Err(format!("'{text}': 모르는 키 '{other}'")),
    };
    // 글자 키를 수식 없이 묶으면 그 글자를 칠 수 없게 된다.
    let types_text = chord.key.len() == 1 || chord.key == "space";
    if types_text && !(chord.cmd || chord.ctrl || chord.alt) {
        return Err(format!("'{text}': 글자 키는 cmd·ctrl·alt 중 하나와 함께 묶어 주세요"));
    }
    Ok(chord)
}

impl Chord {
    /// 툴팁·목록에 쓰는 글자. 앱 단축키 표(`shortcuts.rs`)와 같은 순서·기호다.
    pub fn label(&self, mac: bool) -> String {
        let mut out = String::new();
        for (on, symbol, name) in [
            (self.ctrl, "⌃", "Ctrl+"),
            (self.alt, "⌥", "Alt+"),
            (self.shift, "⇧", "Shift+"),
            (self.cmd, "⌘", "Win+"),
        ] {
            if on {
                out.push_str(if mac { symbol } else { name });
            }
        }
        out.push_str(&match self.key.as_str() {
            "left" => "←".into(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            k if k.len() == 1 => k.to_ascii_uppercase(),
            k => {
                let mut c = k.chars();
                c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
            }
        });
        out
    }
}

/// 이름으로 묶을 수 있는 앱 동작. 인자 검사는 불러올 때 해서 오류가 줄 번호와 함께 나온다.
pub const ACTIONS: &[&str] = &[
    "pane.split",
    "pane.reopen",
    "pane.next",
    "pane.previous",
    "pane.focus",
    "pane.swap",
    "tab.close",
    "room.new",
    "room.goto",
    "settings.toggle",
    "renderer.refresh",
    "config.reload",
    "room.next",
    "room.previous",
    "room.rename",
    "room.close",
    "tab.new",
    "tab.next",
    "tab.previous",
    "pane.split.auto",
    "pane.zoom",
    "pane.balance",
    "pane.close",
    "palette.places",
    "palette.commands",
    "find.open",
    "find.next",
    "find.previous",
    "pane.float",
    "float.minimize_all",
    "float.restore_all",
    "window.fullscreen",
    "view.sidebar",
    "view.activity",
    "view.info",
    "view.files",
    "memory.open",
    "quick.toggle",
    "app.toggle",
];

pub fn check_action(name: &str, args: &Value) -> Result<(), String> {
    if !ACTIONS.contains(&name) {
        return Err(format!("모르는 동작 '{name}'"));
    }
    let text = |k: &str| args.get(k).and_then(Value::as_str);
    match name {
        "pane.split" => match text("direction") {
            None | Some("right" | "down") => Ok(()),
            Some(d) => Err(format!("pane.split: direction 은 right·down, 받은 값 '{d}'")),
        },
        "pane.focus" | "pane.swap" => match text("direction") {
            Some("left" | "right" | "up" | "down") => Ok(()),
            _ => Err(format!("{name}: direction 은 left·right·up·down")),
        },
        "room.goto" => match args.get("index").and_then(Value::as_u64) {
            Some(1..=9) => Ok(()),
            _ => Err("room.goto: index 는 1~9".into()),
        },
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_aliases_and_labels_like_the_shortcut_table() {
        let c = parse_chord("Cmd+Shift+D", true).unwrap();
        assert_eq!((c.cmd, c.shift, c.key.as_str()), (true, true, "d"));
        assert_eq!(c.label(true), "⇧⌘D");
        assert_eq!(parse_chord("mod+t", false).unwrap().label(false), "Ctrl+Shift+T");
        assert_eq!(parse_chord("mod+t", true).unwrap().label(true), "⌘T");
        assert_eq!(parse_chord("opt+left", true).unwrap().label(true), "⌥←");
        assert_eq!(parse_chord("ctrl+esc", true).unwrap().key, "escape");
        assert_eq!(parse_chord("f5", true).unwrap().label(false), "F5");
        assert_eq!(parse_chord("cmd+,", true).unwrap().key, ",");
    }

    #[test]
    fn refuses_bare_letters_unknown_keys_and_modifiers() {
        assert!(parse_chord("d", true).is_err());
        assert!(parse_chord("shift+d", true).is_err());
        assert!(parse_chord("cmd+space", true).is_ok());
        assert!(parse_chord("hyper+d", true).is_err());
        assert!(parse_chord("cmd+banana", true).is_err());
        assert!(parse_chord("cmd++", true).is_err());
        assert!(parse_chord("", true).is_err());
    }

    #[test]
    fn checks_action_arguments() {
        assert!(check_action("pane.split", &json!({"direction": "down"})).is_ok());
        assert!(check_action("pane.split", &json!({"direction": "up"})).is_err());
        assert!(check_action("pane.focus", &json!({})).is_err());
        assert!(check_action("room.goto", &json!({"index": 3})).is_ok());
        assert!(check_action("room.goto", &json!({"index": 0})).is_err());
        assert!(check_action("pane.fly", &json!({})).is_err());
    }
}
