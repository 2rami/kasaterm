//! 앱 쪽 Lua(`docs/lua.md`). 설정 폴더의 `init.lua` 는 `kasa_lua::Config` 스레드가 들고, 여기서는
//! 그 결과를 GUI 에 붙인다: 묶은 키는 키 처리 맨 앞에서 가로채고(단축키 표 툴팁도 같은 표를 읽는다),
//! `kasa.set` 은 설정 화면과 같은 액션 길(`settings_web_action`)로 넣는다. `kasaterm-cli do` 스크립트도 여기서 돈다.

use crate::{App, UserEvent};
use kasa_lua::{Binding, Chord, Report, Target};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;
use winit::event::KeyEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState as Mods, PhysicalKey};

static CONFIG: OnceLock<kasa_lua::Config> = OnceLock::new();
static SCRIPTS: OnceLock<kasa_lua::Scripts> = OnceLock::new();
static KEYMAP: RwLock<Vec<Binding>> = RwLock::new(Vec::new());
static OWNED: RwLock<Vec<Owned>> = RwLock::new(Vec::new());

/// 설정 화면에 「init.lua에서 정함」으로 보일 값.
struct Owned {
    page: Page,
    name: &'static str,
    value: String,
}

struct Host {
    backend: Arc<dyn kasa_socket::Backend>,
    proxy: EventLoopProxy<UserEvent>,
}

impl kasa_lua::Host for Host {
    fn call(&self, method: &str, params: Value) -> Result<Value, kasa_lua::CallError> {
        let reply = kasa_socket::methods::dispatch(
            &*self.backend,
            kasa_socket::Request { id: json!("lua"), method: method.into(), params },
        );
        match (reply.ok, reply.error) {
            (true, _) => Ok(reply.result.unwrap_or(Value::Null)),
            (false, Some(e)) => Err(kasa_lua::CallError { code: e.code, message: e.message }),
            (false, None) => Err(kasa_lua::CallError { code: -32603, message: format!("{method} 실패") }),
        }
    }

    fn cli(&self, args: &[String]) -> Result<Value, String> {
        let bin = crate::pane_shims::locate_cmux_compat_binary().ok_or("함께 실린 kasaterm-cli 를 못 찾았다")?;
        // 앱이 어느 칸에서 떠 있었든 그 칸 이름으로 부르지 않는다 — 소켓만 이 앱 것을 쓴다.
        let mut child = crate::proc::command(&bin)
            .args(args)
            .env_remove("KASATERM_PANE_ID")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("kasaterm-cli 실행: {e}"))?;
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if started.elapsed() > Duration::from_secs(120) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("kasaterm-cli {} 가 2분 안에 안 끝났다", args.first().map_or("", String::as_str)));
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let read = |pipe: Option<&mut dyn std::io::Read>| {
            let mut text = String::new();
            if let Some(p) = pipe {
                let _ = p.read_to_string(&mut text);
            }
            text
        };
        let stdout = read(child.stdout.as_mut().map(|p| p as &mut dyn std::io::Read));
        let stderr = read(child.stderr.as_mut().map(|p| p as &mut dyn std::io::Read));
        // 파이프로 부르면 CLI 는 마지막 줄에 소켓 답(`{"ok":…,"result":…}`)을 찍는다.
        let wire = stdout.lines().rev().find_map(|l| serde_json::from_str::<Value>(l.trim()).ok());
        Ok(json!({
            "ok": status.success(),
            "code": status.code(),
            "stdout": stdout,
            "stderr": stderr,
            "result": wire.as_ref().and_then(|w| w.get("result")).cloned(),
        }))
    }

    fn toast(&self, text: &str) {
        let _ = self.proxy.send_event(UserEvent::LuaToast(text.to_string()));
    }
}

fn config_dir() -> Option<std::path::PathBuf> {
    crate::socket::settings_file_path()?.parent().map(std::path::Path::to_path_buf)
}

/// 소켓 백엔드가 선 뒤 한 번. init.lua 를 불러오고 그 결과를 GUI 에 붙인다.
pub(crate) fn start(backend: Arc<dyn kasa_socket::Backend>, proxy: EventLoopProxy<UserEvent>) {
    let Some(dir) = config_dir() else { return };
    let host: Arc<dyn kasa_lua::Host> = Arc::new(Host { backend, proxy: proxy.clone() });
    let _ = SCRIPTS.set(kasa_lua::Scripts::new(host.clone(), dir.clone()));
    let apply = Box::new(move |report: Report| {
        let (tx, rx) = std::sync::mpsc::channel();
        if proxy.send_event(UserEvent::LuaConfig(Box::new(report.clone()), tx)).is_err() {
            return report;
        }
        rx.recv_timeout(Duration::from_secs(10)).unwrap_or(report)
    });
    let _ = CONFIG.set(kasa_lua::Config::start(host, dir, apply));
}

/// `Backend::lua` — `config.reload`·`lua.run`·`lua.poll`·`lua.stop`.
pub(crate) fn socket(method: &str, params: &Value) -> anyhow::Result<Value> {
    let scripts = || SCRIPTS.get().ok_or_else(|| anyhow::anyhow!("Lua 가 아직 준비되지 않았다"));
    let id = || params["id"].as_u64().ok_or_else(|| anyhow::anyhow!("{method}: id 가 필요하다"));
    match method {
        "config.reload" => {
            let config = CONFIG.get().ok_or_else(|| anyhow::anyhow!("Lua 가 아직 준비되지 않았다"))?;
            Ok(config.reload(Duration::from_secs(20)).map_err(anyhow::Error::msg)?.to_json())
        }
        "lua.run" => {
            let source = params["source"].as_str().ok_or_else(|| anyhow::anyhow!("lua.run: source 가 필요하다"))?;
            let id = scripts()?.run(kasa_lua::RunRequest {
                source: source.into(),
                name: params["name"].as_str().unwrap_or("script").into(),
                args: params.get("args").cloned().filter(Value::is_object).unwrap_or_else(|| json!({})),
                machine: params["machine"].as_str().map(str::to_string),
                here: params["here"].as_str().map(str::to_string),
                max_life: params["for_ms"].as_u64().map(Duration::from_millis),
            }).map_err(anyhow::Error::msg)?;
            Ok(json!({ "id": id }))
        }
        "lua.poll" => {
            // 소켓 연결 하나를 오래 붙들지 않는다 — CLI 가 다시 묻는다.
            let wait = Duration::from_millis(params["wait_ms"].as_u64().unwrap_or(1000).min(25_000));
            let since = params["since"].as_u64().unwrap_or(0) as usize;
            scripts()?.poll(id()?, since, wait).map_err(anyhow::Error::msg)
        }
        "lua.stop" => Ok(json!({ "stopped": scripts()?.stop(id()?) })),
        _ => anyhow::bail!("{method}: 모르는 메서드"),
    }
}

fn key_name(code: KeyCode) -> Option<String> {
    use KeyCode::*;
    let name = match code {
        ArrowLeft => "left",
        ArrowRight => "right",
        ArrowUp => "up",
        ArrowDown => "down",
        Enter | NumpadEnter => "enter",
        Tab => "tab",
        Space => "space",
        Escape => "escape",
        Backspace => "backspace",
        Delete => "delete",
        Home => "home",
        End => "end",
        PageUp => "pageup",
        PageDown => "pagedown",
        Comma => ",",
        Period => ".",
        Slash => "/",
        Semicolon => ";",
        Quote => "'",
        BracketLeft => "[",
        BracketRight => "]",
        Backslash => "\\",
        Minus => "-",
        Equal => "=",
        Backquote => "`",
        other => {
            let debug = format!("{other:?}");
            let rest = debug.strip_prefix("Key").or_else(|| debug.strip_prefix("Digit"));
            return match rest {
                Some(r) if r.len() == 1 => Some(r.to_ascii_lowercase()),
                _ => debug.strip_prefix('F').filter(|n| n.parse::<u8>().is_ok()).map(|n| format!("f{n}")),
            };
        }
    };
    Some(name.into())
}

pub(crate) fn chord_of(code: KeyCode, mods: Mods) -> Option<Chord> {
    Some(Chord {
        cmd: mods.super_key(),
        ctrl: mods.control_key(),
        alt: mods.alt_key(),
        shift: mods.shift_key(),
        key: key_name(code)?,
    })
}

fn lookup(key: PhysicalKey, mods: Mods) -> Option<Binding> {
    let PhysicalKey::Code(code) = key else { return None };
    let chord = chord_of(code, mods)?;
    KEYMAP.read().ok()?.iter().find(|b| b.chord == chord).cloned()
}

/// 단축키 표의 툴팁 글자. 사람이 그 동작을 다른 키에 묶었으면 그 키, 기본 키를 다른 데 썼으면 빈 글자,
/// 아니면 None(기본 표대로).
pub(crate) fn shortcut_label(action: (&str, Option<&str>), default: Option<Chord>, mac: bool) -> Option<String> {
    label_from(&KEYMAP.read().ok()?, action, default, mac)
}

fn label_from(map: &[Binding], action: (&str, Option<&str>), default: Option<Chord>, mac: bool) -> Option<String> {
    let mine = map.iter().find(|b| match &b.target {
        Target::Action { name, args } => {
            let dir = args.get("direction").and_then(Value::as_str);
            name == action.0 && action.1.is_none_or(|want| dir.unwrap_or("right") == want)
        }
        Target::Function { .. } => false,
    });
    if let Some(b) = mine {
        return Some(b.chord.label(mac));
    }
    default.filter(|d| map.iter().any(|b| &b.chord == d)).map(|_| String::new())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Appearance,
    Claude,
    Machines,
}

#[derive(Clone, Copy)]
enum Arg {
    Id,
    Bool,
}

/// `kasa.set` 이 받는 키 → 설정 화면 액션. 값 검사는 그 액션이 HTTP 에 하던 그대로 한다.
const SETTINGS: &[(&str, &str, Arg, Option<&str>, Page, &str)] = &[
    ("theme", "theme-mode", Arg::Id, Some("theme"), Page::Appearance, "테마"),
    ("theme.accent", "accent", Arg::Id, Some("accent"), Page::Appearance, "강조색"),
    ("theme.shape", "shape", Arg::Id, Some("shape"), Page::Appearance, "모서리 모양"),
    ("theme.min_contrast", "min-contrast", Arg::Id, None, Page::Appearance, "최소 대비"),
    ("font.ui", "ui-font", Arg::Id, Some("ui_font"), Page::Appearance, "화면 글꼴"),
    ("cursor.shape", "cursor-shape", Arg::Id, Some("cursor_shape"), Page::Appearance, "커서 모양"),
    ("cursor.thickness", "cursor-thickness", Arg::Id, Some("cursor_thickness"), Page::Appearance, "커서 두께"),
    ("mouse.cursor", "mouse-cursor", Arg::Id, Some("mouse_cursor"), Page::Appearance, "마우스 포인터"),
    ("tabs.position", "tab-position", Arg::Id, Some("tab_position"), Page::Appearance, "탭 위치"),
    ("pane.header", "pane-header", Arg::Id, Some("pane_header"), Page::Appearance, "칸 머리"),
    ("cwd", "cwd-mode", Arg::Id, Some("default_cwd"), Page::General, "시작 폴더"),
    ("shell", "shell-preset", Arg::Id, Some("default_shell"), Page::General, "셸"),
    ("editor.autosave_ms", "autosave-delay", Arg::Id, Some("editor_autosave_ms"), Page::General, "편집기 자동 저장"),
    ("file_open.mode", "file-open-mode", Arg::Id, Some("file_open_mode"), Page::General, "파일 열기"),
    ("agent.preferred", "preferred-agent", Arg::Id, None, Page::Claude, "기본 에이전트"),
    ("summon.mix", "summon-mix", Arg::Bool, None, Page::Claude, "섞어 부르기"),
    ("lid_away", "lid-away-enabled", Arg::Bool, Some("lid_away"), Page::Machines, "덮어도 마저 하기"),
    ("lid_away.minutes", "lid-away-minutes", Arg::Id, Some("lid_away_minutes"), Page::Machines, "덮인 뒤 최대 시간"),
];

fn setting_keys() -> String {
    SETTINGS.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")
}

struct Plan {
    action: &'static str,
    id: String,
    label: Option<String>,
    json_key: Option<&'static str>,
    page: Page,
    name: &'static str,
}

fn plan(key: &str, value: &Value) -> Result<Option<Plan>, String> {
    let Some(&(_, action, arg, json_key, page, name)) = SETTINGS.iter().find(|s| s.0 == key) else { return Ok(None) };
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => return Err(format!("kasa.set: '{key}' 에 {other} 은(는) 쓸 수 없다")),
    };
    let (action, id, label) = match (key, arg) {
        (_, Arg::Bool) if !value.is_boolean() => return Err(format!("kasa.set: '{key}' 는 true·false")),
        (_, Arg::Bool) => (action, String::new(), Some(text)),
        // 시작 폴더는 last·home 이 아니면 그 경로다(설정 화면의 「직접 고르기」).
        ("cwd", _) if !matches!(text.as_str(), "last" | "home") => ("cwd-path", String::new(), Some(text)),
        ("shell", _) if !matches!(text.as_str(), "" | "/bin/zsh" | "/bin/bash") => ("shell-custom", String::new(), Some(text)),
        _ => (action, text, None),
    };
    Ok(Some(Plan { action, id, label, json_key, page, name }))
}

/// 설정 화면 맨 위 한 줄. 이 쪽에 init.lua 가 정한 값이 없으면 None.
pub(crate) fn settings_note(cat: crate::SettingsCat) -> Option<String> {
    use crate::SettingsCat as C;
    let page = match cat {
        C::General | C::Shell => Page::General,
        C::Appearance | C::Statusbar | C::Weather => Page::Appearance,
        C::Claude => Page::Claude,
        C::Machines => Page::Machines,
        _ => return None,
    };
    let owned = OWNED.read().ok()?;
    let parts: Vec<String> = owned.iter().filter(|o| o.page == page).map(|o| format!("{} {}", o.name, o.value)).collect();
    (!parts.is_empty()).then(|| format!(
        "init.lua에서 정함 — {}. 여기서 바꿔도 init.lua 를 다시 불러오면 그 값으로 돌아간다.",
        parts.join(" · ")
    ))
}

impl App {
    /// 불러온 결과를 붙인다. 못 돈 파일이면 앞 묶음·설정을 그대로 두고 오류만 알린다.
    pub(crate) fn apply_lua_report(&mut self, mut report: Report) -> Report {
        if !report.fatal {
            let mut owned = Vec::new();
            let mut kept = Vec::new();
            let current = crate::socket::read_settings();
            for setting in std::mem::take(&mut report.settings) {
                match plan(&setting.key, &setting.value) {
                    Ok(Some(p)) => {
                        let same = p.json_key.is_some_and(|k| current.get(k) == Some(&setting.value));
                        let applied = if same { Ok(true) } else { self.settings_web_action(p.action, &p.id, p.label.as_deref()) };
                        match applied {
                            Ok(_) => {
                                owned.push(Owned {
                                    page: p.page,
                                    name: p.name,
                                    value: setting.value.as_str().map_or_else(|| setting.value.to_string(), str::to_string),
                                });
                                kept.push(setting);
                            }
                            Err(why) => report.problems.push(kasa_lua::Problem::error(&setting.source, format!("kasa.set: {} — {why}", setting.key))),
                        }
                    }
                    Ok(None) => report.problems.push(kasa_lua::Problem::warning(&setting.source, format!(
                        "kasa.set: 모르는 설정 '{}'(이 판이 아는 것: {})", setting.key, setting_keys()
                    ))),
                    Err(why) => report.problems.push(kasa_lua::Problem::error(&setting.source, why)),
                }
            }
            report.settings = kept;
            if let Ok(mut map) = KEYMAP.write() {
                *map = report.bindings.clone();
            }
            if let Ok(mut o) = OWNED.write() {
                *o = owned;
            }
            self.settings_scene.refresh_cache();
            self.chrome_dirty = true;
        }
        for p in &report.problems {
            eprintln!("[init.lua] {}{}", if p.error { "" } else { "경고 " }, p.text);
        }
        let errors: Vec<&kasa_lua::Problem> = report.errors().collect();
        if let Some(first) = errors.first() {
            let more = if errors.len() > 1 { format!(" 외 {}건", errors.len() - 1) } else { String::new() };
            let kept = if report.fatal { " — 앞 설정을 그대로 둔다" } else { "" };
            self.set_toast(format!("{}{more}{kept}", first.text));
        }
        report
    }

    /// 묶은 키면 여기서 끝낸다. GUI 는 Lua 를 기다리지 않는다 — 함수 묶음은 Lua 스레드로 보내기만 한다.
    pub(crate) fn lua_key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) -> bool {
        // 설정 방의 글 칸·첫 실행 화면은 키를 제 입력으로 쓴다.
        if !event.state.is_pressed() || self.onboarding_takes_keys() || (self.settings_room_active() && self.settings_input.is_some()) {
            return false;
        }
        let Some(binding) = lookup(event.physical_key, self.modifiers) else { return false };
        if event.repeat {
            return true;
        }
        match binding.target {
            Target::Action { name, args } => self.run_lua_action(event_loop, &name, &args),
            Target::Function { id } => {
                if let Some(config) = CONFIG.get() {
                    config.fire(id, json!({ "pane": self.target_pane(), "key": binding.key }));
                }
            }
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        true
    }

    fn run_lua_action(&mut self, event_loop: &ActiveEventLoop, name: &str, args: &Value) {
        let dir = args.get("direction").and_then(Value::as_str);
        let focus = || match dir {
            Some("left") => Some(crate::FocusDir::Left),
            Some("right") => Some(crate::FocusDir::Right),
            Some("up") => Some(crate::FocusDir::Up),
            Some("down") => Some(crate::FocusDir::Down),
            _ => None,
        };
        match name {
            "pane.split" => {
                let split = if dir == Some("down") { kasa_pty::SplitDir::Vertical } else { kasa_pty::SplitDir::Horizontal };
                if let Err(e) = self.request_shell_split(split) {
                    self.set_toast(format!("나누지 못했다: {e}"));
                }
            }
            "pane.reopen" if self.tmux.is_none() => self.reopen_closed_pane(),
            "pane.next" => self.cycle_focus(1),
            "pane.previous" => self.cycle_focus(-1),
            "pane.focus" => {
                if let Some(d) = focus() {
                    self.focus_dir(d);
                }
            }
            "pane.swap" => {
                if let Some(d) = focus() {
                    self.swap_dir(d);
                }
            }
            "tab.close" => self.close_focused_tab(),
            "room.new" if self.tmux.is_none() => self.request_new_window(),
            "room.goto" => {
                if let Some(n) = args.get("index").and_then(Value::as_u64) {
                    self.goto_room_number(n.saturating_sub(1) as usize);
                }
            }
            "settings.toggle" => self.toggle_settings_web(event_loop, None),
            "renderer.refresh" => self.refresh_renderer(),
            // 다시 불러오기는 GUI 에 결과를 붙이러 돌아온다 — 여기서 기다리면 서로 기다린다.
            "config.reload" => {
                let _ = std::thread::Builder::new().name("kasa-lua-reload".into()).spawn(|| {
                    if let Some(config) = CONFIG.get() {
                        let _ = config.reload(Duration::from_secs(20));
                    }
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winit_keys_map_to_the_chord_names_lua_parses() {
        for (code, mods, text) in [
            (KeyCode::KeyD, Mods::SUPER | Mods::SHIFT, "cmd+shift+d"),
            (KeyCode::Digit1, Mods::CONTROL, "ctrl+1"),
            (KeyCode::Comma, Mods::SUPER, "cmd+,"),
            (KeyCode::ArrowLeft, Mods::SUPER | Mods::ALT, "cmd+alt+left"),
            (KeyCode::F5, Mods::empty(), "f5"),
            (KeyCode::Backslash, Mods::CONTROL, "ctrl+\\"),
        ] {
            assert_eq!(chord_of(code, mods), Some(kasa_lua::parse_chord(text, true).unwrap()), "{text}");
        }
        assert_eq!(chord_of(KeyCode::KeyD, Mods::SUPER).unwrap().label(true), "⌘D");
    }

    #[test]
    fn tooltips_follow_user_bindings() {
        let bind = |key: &str, target: Target| Binding {
            key: key.into(), chord: kasa_lua::parse_chord(key, true).unwrap(), target, desc: None, source: "init.lua:1".into(),
        };
        let split = |dir: Option<&str>| Target::Action {
            name: "pane.split".into(),
            args: dir.map_or(json!({}), |d| json!({ "direction": d })),
        };
        let cmd_d = chord_of(KeyCode::KeyD, Mods::SUPER);
        let map = vec![bind("cmd+shift+\\", split(Some("down"))), bind("cmd+j", split(None))];
        assert_eq!(label_from(&map, ("pane.split", Some("down")), None, true).as_deref(), Some("⇧⌘\\"));
        assert_eq!(label_from(&map, ("pane.split", Some("right")), cmd_d.clone(), true).as_deref(), Some("⌘J"));
        let taken = vec![bind("cmd+d", Target::Function { id: 1 })];
        assert_eq!(label_from(&taken, ("pane.split", Some("right")), cmd_d.clone(), true).as_deref(), Some(""));
        assert_eq!(label_from(&[], ("pane.split", Some("right")), cmd_d, true), None);
    }

    #[test]
    fn settings_map_to_the_web_actions_and_reject_wrong_types() {
        let p = plan("cursor.shape", &json!("bar")).unwrap().unwrap();
        assert_eq!((p.action, p.id.as_str(), p.label), ("cursor-shape", "bar", None));
        let p = plan("cwd", &json!("/tmp/x")).unwrap().unwrap();
        assert_eq!((p.action, p.label.as_deref()), ("cwd-path", Some("/tmp/x")));
        let p = plan("cwd", &json!("home")).unwrap().unwrap();
        assert_eq!((p.action, p.id.as_str()), ("cwd-mode", "home"));
        let p = plan("summon.mix", &json!(true)).unwrap().unwrap();
        assert_eq!((p.action, p.label.as_deref()), ("summon-mix", Some("true")));
        assert!(plan("summon.mix", &json!("yes")).is_err());
        assert!(plan("cursor.shape", &json!({"a": 1})).is_err());
        assert!(plan("no.such", &json!(1)).unwrap().is_none());
        assert_eq!(plan("editor.autosave_ms", &json!(3000)).unwrap().unwrap().id, "3000");
    }

    #[test]
    fn settings_table_actions_exist_in_the_web_action_switch() {
        let source = include_str!("settings.rs");
        for (key, action, ..) in SETTINGS {
            assert!(source.contains(&format!("\"{action}\"")), "{key} → {action} 가 settings_web_action 에 없다");
        }
        for extra in ["cwd-path", "shell-custom"] {
            assert!(source.contains(&format!("\"{extra}\"")));
        }
        let docs = include_str!("../../../docs/lua.md");
        for (key, ..) in SETTINGS {
            assert!(docs.contains(&format!("`{key}`")), "docs/lua.md 에 설정 {key} 가 없다");
        }
    }
}
