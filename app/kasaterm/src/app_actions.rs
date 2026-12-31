//! 앱 동작 표 — 메뉴 막대·「단축키」 설정·키 처리·툴팁·init.lua 가 같은 이름과 같은 키를 읽는다.
//! 사람이 고친 키는 settings.json `shortcuts`(동작 이름 → 키 글자, 빈 글자면 키 없음)에 둔다.

use std::collections::BTreeMap;
use std::sync::RwLock;

use kasa_lua::Chord;
use serde_json::{Value, json};
use winit::event::KeyEvent;
use winit::event_loop::ActiveEventLoop;

use crate::pane_options::Header;
use crate::{App, FocusDir, SettingsAction, SettingsCat, socket};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group { Room, Tab, Pane, Window, View, App }

impl Group {
    pub(crate) const ALL: [(Self, &'static str); 6] = [
        (Self::Room, "방"),
        (Self::Tab, "탭"),
        (Self::Pane, "칸"),
        (Self::Window, "창"),
        (Self::View, "보기"),
        (Self::App, "앱"),
    ];
}

pub(crate) struct Action {
    pub id: &'static str,
    pub label: &'static str,
    pub group: Group,
    mac: &'static str,
    other: &'static str,
    /// 기본 키는 원래 키 처리(`input.rs`·`handler.rs`)가 맡는다 — 확인 창·이름 칸·웹 칸이 먼저 받을 차례가 거기 있다.
    native: bool,
}

const fn native(id: &'static str, label: &'static str, group: Group, mac: &'static str, other: &'static str) -> Action {
    Action { id, label, group, mac, other, native: true }
}
const fn act(id: &'static str, label: &'static str, group: Group, mac: &'static str) -> Action {
    Action { id, label, group, mac, other: "", native: false }
}

pub(crate) const ACTIONS: &[Action] = &[
    Action { id: "palette.places", label: "방과 칸으로 가기", group: Group::App, mac: "cmd+p", other: "", native: false },
    Action { id: "palette.commands", label: "명령 찾기", group: Group::App, mac: "shift+cmd+p", other: "ctrl+shift+p", native: false },
    native("room.new", "새 방", Group::Room, "cmd+t", "ctrl+shift+t"),
    act("room.next", "다음 방", Group::Room, ""),
    act("room.previous", "앞 방", Group::Room, ""),
    Action { id: "device.next", label: "다음 기기", group: Group::Room, mac: "ctrl+cmd+right", other: "ctrl+alt+right", native: false },
    Action { id: "device.previous", label: "앞 기기", group: Group::Room, mac: "ctrl+cmd+left", other: "ctrl+alt+left", native: false },
    act("room.rename", "방 이름 바꾸기", Group::Room, ""),
    act("room.close", "방 닫기", Group::Room, ""),
    act("tab.new", "새 탭", Group::Tab, "alt+cmd+t"),
    act("tab.next", "다음 탭", Group::Tab, "ctrl+tab"),
    act("tab.previous", "앞 탭", Group::Tab, "ctrl+shift+tab"),
    native("tab.close", "탭 닫기", Group::Tab, "cmd+w", "ctrl+shift+w"),
    native("pane.split.right", "오른쪽으로 나누기", Group::Pane, "cmd+d", "ctrl+shift+d"),
    native("pane.split.down", "아래로 나누기", Group::Pane, "shift+cmd+d", "ctrl+shift+e"),
    act("pane.split.auto", "알맞은 쪽으로 나누기", Group::Pane, "cmd+enter"),
    act("pane.zoom", "칸 확대", Group::Pane, "shift+cmd+enter"),
    act("pane.balance", "칸 크기 고르게", Group::Pane, ""),
    native("pane.reopen", "닫은 것 다시 열기", Group::Pane, "shift+cmd+t", "ctrl+alt+shift+t"),
    act("pane.close", "칸 닫기", Group::Pane, "alt+cmd+w"),
    native("pane.next", "다음 칸", Group::Pane, "cmd+]", "ctrl+shift+]"),
    native("pane.previous", "앞 칸", Group::Pane, "cmd+[", "ctrl+shift+["),
    native("pane.focus.left", "왼쪽 칸으로", Group::Pane, "alt+cmd+left", ""),
    native("pane.focus.right", "오른쪽 칸으로", Group::Pane, "alt+cmd+right", ""),
    native("pane.focus.up", "위 칸으로", Group::Pane, "alt+cmd+up", ""),
    native("pane.focus.down", "아래 칸으로", Group::Pane, "alt+cmd+down", ""),
    native("pane.swap.left", "왼쪽 칸과 바꾸기", Group::Pane, "alt+shift+cmd+left", "ctrl+alt+shift+left"),
    native("pane.swap.right", "오른쪽 칸과 바꾸기", Group::Pane, "alt+shift+cmd+right", "ctrl+alt+shift+right"),
    native("pane.swap.up", "위 칸과 바꾸기", Group::Pane, "alt+shift+cmd+up", "ctrl+alt+shift+up"),
    native("pane.swap.down", "아래 칸과 바꾸기", Group::Pane, "alt+shift+cmd+down", "ctrl+alt+shift+down"),
    native("find.open", "찾기", Group::Pane, "cmd+f", "ctrl+shift+f"),
    act("find.next", "다음 찾기", Group::Pane, "cmd+g"),
    act("find.previous", "이전 찾기", Group::Pane, "shift+cmd+g"),
    act("pane.float", "떠 있는 창으로 떼기", Group::Window, "alt+cmd+enter"),
    act("float.minimize_all", "떠 있는 창 모두 접기", Group::Window, "alt+shift+cmd+enter"),
    act("float.restore_all", "접은 창 모두 펴기", Group::Window, ""),
    act("window.fullscreen", "전체 화면", Group::Window, "ctrl+cmd+f"),
    act("view.sidebar", "사이드바", Group::View, "cmd+/"),
    act("view.activity", "활동 보기", Group::View, "cmd+."),
    act("view.files", "파일 트리", Group::View, ""),
    #[cfg(target_os = "macos")]
    act("view.toolbar", "도구 막대", Group::View, ""),
    act("view.place.left", "사이드바 왼쪽", Group::View, ""),
    act("view.place.right", "사이드바 오른쪽", Group::View, ""),
    act("view.place.top", "사이드바 대신 위에 탭", Group::View, ""),
    act("view.look.system", "밝기 시스템 따라가기", Group::View, ""),
    act("view.look.light", "밝게", Group::View, ""),
    act("view.look.dark", "어둡게", Group::View, ""),
    act("view.header.bar", "칸 머리 항상", Group::View, ""),
    act("view.header.hover", "칸 머리 올릴 때만", Group::View, ""),
    act("view.header.hidden", "칸 머리 숨김", Group::View, ""),
    act("view.header.handle", "칸 머리 나눴을 때만", Group::View, ""),
    native("view.bigger", "화면 크게", Group::View, "cmd+=", ""),
    native("view.smaller", "화면 작게", Group::View, "cmd+-", ""),
    native("view.actual", "화면 원래 크기", Group::View, "cmd+0", ""),
    native("pane.bigger", "칸 글자 크게", Group::View, "alt+cmd+=", ""),
    native("pane.smaller", "칸 글자 작게", Group::View, "alt+cmd+-", ""),
    native("pane.actual", "칸 글자 원래 크기", Group::View, "alt+cmd+0", ""),
    native("renderer.refresh", "화면 새로고침", Group::View, "shift+cmd+r", "ctrl+shift+r"),
    act(QUICK, "빠른 터미널", Group::App, ""),
    act(SUMMON, "앱 보이기·숨기기", Group::App, ""),
    native("settings.toggle", "설정", Group::App, "cmd+,", "ctrl+shift+,"),
    act("settings.themes", "테마 고르기", Group::App, ""),
    act("settings.shortcuts", "단축키", Group::App, ""),
    #[cfg(target_os = "macos")]
    act(MEMO, "새 메모", Group::App, ""),
    #[cfg(target_os = "macos")]
    act("memo.front", "메모 모두 앞으로", Group::App, ""),
    #[cfg(target_os = "macos")]
    act("memo.close_all", "메모 모두 닫기", Group::App, ""),
    act("memory.open", "메모리 열기", Group::App, "shift+cmd+m"),
    act("update.check", "업데이트 확인", Group::App, ""),
    act("version.copy", "버전 정보 복사", Group::App, ""),
    act("config.reload", "init.lua 다시 불러오기", Group::App, ""),
];

/// 이 동작의 키는 다른 앱을 쓰는 동안에도 듣는다(맥, `macos_ui::hotkey`).
pub(crate) const QUICK: &str = "quick.toggle";
/// 뒤에 있으면 앞으로 부르고, 앞에 있으면 숨긴다. 이것도 어디서나 듣는다.
pub(crate) const SUMMON: &str = "app.toggle";
/// 다른 앱을 쓰다가도 바로 적게, 이것도 어디서나 듣는다.
#[cfg(target_os = "macos")]
pub(crate) const MEMO: &str = "memo.new";

/// `None` 이면 사람이 키를 뗐다.
static CUSTOM: RwLock<BTreeMap<String, Option<Chord>>> = RwLock::new(BTreeMap::new());

pub(crate) fn find(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

impl Action {
    /// 지금 배치에서 고를 것이 있는 명령인가 — 칸 머리는 머리가 제목 띠를 겸하는 배치에서 늘 서 있다.
    pub(crate) fn offered(&self) -> bool {
        !(crate::rex_band() && self.id.starts_with("view.header."))
    }

    /// 「단축키」 쪽에 세우나. 빠른 터미널은 키를 정해 쓰던 사람에게만 보인다.
    pub(crate) fn listed(&self) -> bool {
        self.offered() && (self.id != QUICK || chord(QUICK).is_some())
    }

    fn default_chord(&self) -> Option<Chord> {
        let mac = cfg!(target_os = "macos");
        kasa_lua::parse_chord(if mac { self.mac } else { self.other }, mac).ok()
    }
}

fn parse(settings: &Value) -> BTreeMap<String, Option<Chord>> {
    let mac = cfg!(target_os = "macos");
    settings["shortcuts"].as_object().into_iter().flatten()
        .filter(|(id, _)| find(id).is_some())
        .filter_map(|(id, text)| match text.as_str()? {
            "" => Some((id.clone(), None)),
            text => kasa_lua::parse_chord(text, mac).ok().map(|chord| (id.clone(), Some(chord))),
        })
        .collect()
}

pub(crate) fn load(settings: &Value) {
    if let Ok(mut custom) = CUSTOM.write() {
        *custom = parse(settings);
    }
}

fn effective(custom: &BTreeMap<String, Option<Chord>>, action: &Action) -> Option<Chord> {
    custom.get(action.id).cloned().unwrap_or_else(|| action.default_chord())
}

/// 지금 이 동작의 키 — init.lua 가 같은 키에 다른 것을 묶었는지는 보지 않는다.
pub(crate) fn chord(id: &str) -> Option<Chord> {
    effective(&*CUSTOM.read().ok()?, find(id)?)
}

/// 사람이 고친 키(`Some(None)` 은 뗀 것). 안 고쳤으면 `None` — 원래 키 표를 따른다.
pub(crate) fn custom(id: &str) -> Option<Option<Chord>> {
    CUSTOM.read().ok()?.get(id).cloned()
}

#[derive(Debug, PartialEq, Eq)]
enum Pressed {
    Run(&'static str),
    /// 다른 키로 옮긴 동작의 옛 기본 키 — 아무 일도 하지 않는다.
    Dead,
    Pass,
}

fn resolve(custom: &BTreeMap<String, Option<Chord>>, chord: &Chord) -> Pressed {
    if let Some(action) = ACTIONS.iter().find(|a| effective(custom, a).as_ref() == Some(chord)) {
        return if action.native && !custom.contains_key(action.id) { Pressed::Pass } else { Pressed::Run(action.id) };
    }
    let moved = ACTIONS.iter().any(|a| custom.contains_key(a.id) && a.default_chord().as_ref() == Some(chord));
    if moved { Pressed::Dead } else { Pressed::Pass }
}

/// 설정 화면의 키 글자(`shift+cmd+d`). `parse_chord` 가 그대로 되읽는다.
pub(crate) fn chord_text(chord: &Chord) -> String {
    let mut out = String::new();
    for (on, name) in [(chord.ctrl, "ctrl+"), (chord.alt, "alt+"), (chord.shift, "shift+"), (chord.cmd, "cmd+")] {
        if on {
            out.push_str(name);
        }
    }
    out + &chord.key
}

/// 새 키를 넣은 표. 같은 키를 쥐고 있던 동작에서는 떼어 내고 그 이름을 돌려준다.
fn assign(custom: &BTreeMap<String, Option<Chord>>, id: &str, to: Option<Option<Chord>>) -> (BTreeMap<String, Option<Chord>>, Option<&'static str>) {
    let mut next = custom.clone();
    let Some(action) = find(id) else { return (next, None) };
    match to {
        Some(chord) if chord != action.default_chord() => { next.insert(id.into(), chord); }
        _ => { next.remove(id); }
    }
    let mine = effective(&next, action);
    let loser = ACTIONS.iter().find(|a| a.id != id && mine.is_some() && effective(&next, a) == mine);
    if let Some(loser) = loser {
        next.insert(loser.id.into(), None);
    }
    (next, loser.map(|a| a.label))
}

impl App {
    /// `None` = 기본 키로, `Some("")` = 키 떼기.
    pub(crate) fn set_shortcut(&mut self, id: &str, text: Option<&str>) {
        let mac = cfg!(target_os = "macos");
        let to = match text {
            None => None,
            Some("") => Some(None),
            Some(text) => match kasa_lua::parse_chord(text, mac) {
                Ok(chord) => Some(Some(chord)),
                Err(_) => {
                    self.set_toast(if mac { "글자 키는 ⌘·⌃·⌥ 중 하나와 함께 눌러 주세요" } else { "글자 키는 Ctrl·Alt 중 하나와 함께 눌러 주세요" }.into());
                    return;
                }
            },
        };
        let now = CUSTOM.read().map(|c| c.clone()).unwrap_or_default();
        let (next, loser) = assign(&now, id, to);
        let saved: serde_json::Map<String, Value> = next.iter()
            .map(|(id, chord)| (id.clone(), json!(chord.as_ref().map(chord_text).unwrap_or_default())))
            .collect();
        socket::write_setting("shortcuts", Value::Object(saved));
        self.reload_shortcuts(&socket::read_settings());
        if let Some(loser) = loser {
            self.set_toast(format!("「{loser}」에 있던 키를 가져왔어요"));
        }
    }

    pub(crate) fn reload_shortcuts(&mut self, settings: &Value) {
        load(settings);
        self.hold_global_key();
        self.chrome_dirty = true;
    }

    pub(crate) fn hold_global_key(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.lite && !self.viewer_only {
            // 하나가 막혀도 나머지는 건다.
            let held = crate::macos_ui::hotkey::ACTIONS.iter().enumerate()
                .filter(|(slot, id)| !crate::macos_ui::hotkey::hold(*slot, chord(id))).count();
            if held > 0 {
                self.set_toast("그 키는 다른 앱이 쓰고 있어 카사텀 안에서만 들어요".into());
            }
        }
    }

    /// 표에만 있는 키와 사람이 옮긴 키. 원래 자리에 있는 기본 키는 넘긴다.
    pub(crate) fn action_key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) -> bool {
        if !event.state.is_pressed() || self.lite || self.viewer_only || self.onboarding_takes_keys() {
            return false;
        }
        let winit::keyboard::PhysicalKey::Code(code) = event.physical_key else { return false };
        let Some(chord) = crate::lua_config::chord_of(code, self.modifiers) else { return false };
        let pressed = match CUSTOM.read() {
            Ok(custom) => resolve(&custom, &chord),
            Err(_) => return false,
        };
        match pressed {
            Pressed::Pass => return self.device_number_key(code, event.repeat),
            Pressed::Dead => {}
            Pressed::Run(id) => {
                let steps = ["pane.focus.", "pane.next", "pane.previous", "tab.next", "tab.previous", "room.next", "room.previous", "device.", "view.bigger", "view.smaller", "pane.bigger", "pane.smaller", "find.next", "find.previous"];
                if !event.repeat || steps.iter().any(|step| id.starts_with(step)) {
                    self.run_app_action(event_loop, id);
                }
            }
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
        true
    }

    pub(crate) fn run_app_action(&mut self, event_loop: &ActiveEventLoop, id: &str) {
        self.chrome_dirty = true;
        let dir = || match id.rsplit('.').next() {
            Some("left") => FocusDir::Left,
            Some("right") => FocusDir::Right,
            Some("up") => FocusDir::Up,
            _ => FocusDir::Down,
        };
        match id {
            "room.new" if self.tmux.is_none() => self.request_new_window(),
            "room.next" => self.step_room(1),
            "room.previous" => self.step_room(-1),
            "device.next" => self.step_sidebar_device(1),
            "device.previous" => self.step_sidebar_device(-1),
            "room.rename" => self.begin_room_rename(self.active_window),
            "room.close" => self.confirm_or_close_session(self.active_window),
            "tab.new" => {
                if let Some(pane) = self.target_pane() {
                    if let Err(e) = self.request_shell_tab(&pane) {
                        self.set_toast(format!("탭을 열지 못했다: {e}"));
                    }
                }
            }
            "tab.next" => self.step_tab(1),
            "tab.previous" => self.step_tab(-1),
            "tab.close" => self.close_focused_tab(),
            "pane.split.right" => self.split_or_say(kasa_pty::SplitDir::Horizontal),
            "pane.split.down" => self.split_or_say(kasa_pty::SplitDir::Vertical),
            "pane.split.auto" => {
                let wide = self.target_pane().is_none_or(|pane| self.pane_is_wide(&pane));
                self.split_or_say(if wide { kasa_pty::SplitDir::Horizontal } else { kasa_pty::SplitDir::Vertical });
            }
            "pane.zoom" => {
                if let Some(pane) = self.target_pane() {
                    self.toggle_pane_zoom(&pane);
                }
            }
            "pane.balance" => self.balance_room(self.active_window),
            "pane.reopen" if self.tmux.is_none() => self.reopen_closed_pane(),
            "pane.close" => {
                if let Some(pane) = self.target_pane() {
                    self.confirm_or_close_pane(&pane);
                }
            }
            "pane.next" => self.cycle_focus(1),
            "pane.previous" => self.cycle_focus(-1),
            "palette.places" => self.toggle_palette(crate::palette::Mode::Places),
            "palette.commands" => self.toggle_palette(crate::palette::Mode::Commands),
            "find.open" => self.open_find(),
            // 팔레트는 찾기의 글 칸을 함께 쓴다 — 거기서 「다음」은 고른 줄을 돌리는 Enter 라 넘기지 않는다.
            "find.next" | "find.previous" if self.palette.is_some() => {}
            "find.next" => self.web_find_step(false),
            "find.previous" => self.web_find_step(true),
            "pane.float" => {
                if let Some(pane) = self.target_pane() {
                    self.undock_active_tab_of(&pane, event_loop);
                }
            }
            "float.minimize_all" => (0..self.aux.terminals.len()).for_each(|i| self.minimize_floating(i)),
            "float.restore_all" => (0..self.aux.terminals.len()).for_each(|i| self.restore_floating(i)),
            "window.fullscreen" => {
                if let Some(window) = &self.window {
                    let on = window.fullscreen().is_some();
                    window.set_fullscreen((!on).then_some(winit::window::Fullscreen::Borderless(None)));
                }
            }
            "view.sidebar" => self.toggle_sidebar(),
            "view.activity" => self.toggle_activity(),
            "view.files" => self.toggle_file_tree(),
            "view.toolbar" => self.toggle_band(),
            "view.place.left" => self.settings_apply(SettingsAction::TabPosition("side")),
            "view.place.right" => self.settings_apply(SettingsAction::TabPosition("right")),
            "view.place.top" => self.settings_apply(SettingsAction::TabPosition("top")),
            "view.look.system" => self.settings_apply(SettingsAction::ThemeMode("system".into())),
            "view.look.light" => self.settings_apply(SettingsAction::ThemeMode(crate::theme::system_slot_theme(true))),
            "view.look.dark" => self.settings_apply(SettingsAction::ThemeMode(crate::theme::system_slot_theme(false))),
            "view.bigger" => self.change_ui_zoom(0.1),
            "view.smaller" => self.change_ui_zoom(-0.1),
            "view.actual" => self.reset_ui_zoom(),
            "pane.bigger" => self.change_pane_font(0.1),
            "pane.smaller" => self.change_pane_font(-0.1),
            "pane.actual" => self.reset_pane_font(),
            "renderer.refresh" => self.refresh_renderer(),
            "settings.toggle" => { self.open_settings_window(event_loop, None, None); }
            "settings.themes" => { self.open_settings_window(event_loop, Some(SettingsCat::Appearance), None); }
            "settings.shortcuts" => { self.open_settings_window(event_loop, Some(SettingsCat::Shortcuts), None); }
            "memory.open" => self.open_memory_workspace(event_loop),
            #[cfg(target_os = "macos")]
            MEMO => crate::macos_ui::memo_window::create(None),
            #[cfg(target_os = "macos")]
            "memo.front" => crate::macos_ui::memo_window::bring_all_to_front(),
            #[cfg(target_os = "macos")]
            "memo.close_all" => crate::macos_ui::memo_window::close_all(),
            QUICK => self.toggle_quick_terminal(event_loop),
            SUMMON if self.in_front() => self.hide_main_window(),
            SUMMON => self.show_main_window(),
            "update.check" => {
                crate::update_card::set_asked();
                self.check_for_updates_now();
            }
            "version.copy" => {
                let text = format!("kasaterm {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
                if arboard::Clipboard::new().and_then(|mut board| board.set_text(text)).is_ok() {
                    self.set_toast("버전 정보를 복사했어요".into());
                }
            }
            "config.reload" => crate::lua_config::reload_later(),
            _ if id.starts_with("pane.focus.") => self.focus_dir(dir()),
            _ if id.starts_with("pane.swap.") => self.swap_dir(dir()),
            _ => {
                if let Some(header) = id.strip_prefix("view.header.").and_then(Header::from_id) {
                    self.settings_apply(SettingsAction::PaneHeader(header));
                }
            }
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// 메뉴 앞에 체크가 붙을 동작인가 — 켜고 끄는 것과 여럿 중 하나를 고르는 것만.
    pub(crate) fn action_on(&self, id: &str) -> bool {
        let theme = crate::theme::theme_name();
        let place = if self.tabs_on_top { "top" } else if self.sidebar_right { "right" } else { "left" };
        match id {
            QUICK => self.quick_visible(),
            "view.sidebar" => self.sidebar_visible,
            "view.activity" => self.activity.on && self.sidebar_visible,
            "view.files" => self.file_tree.visible,
            "view.toolbar" => crate::band::now() == crate::band::Band::Shown,
            "pane.zoom" => self.live_zoom().is_some(),
            "view.look.system" => theme == "system",
            "view.look.light" => theme != "system" && crate::theme::current_is_light(),
            "view.look.dark" => theme != "system" && !crate::theme::current_is_light(),
            _ => id.strip_prefix("view.place.").is_some_and(|p| p == place)
                || id.strip_prefix("view.header.").is_some_and(|h| h == Header::current().id()),
        }
    }

    fn split_or_say(&mut self, dir: kasa_pty::SplitDir) {
        if let Err(e) = self.request_shell_split(dir) {
            self.set_toast(format!("나누지 못했다: {e}"));
        }
    }

    /// 격자 한 칸은 세로가 가로의 두 배쯤이다.
    fn pane_is_wide(&self, pane: &str) -> bool {
        let (cols, rows) = self.window_cells();
        let outer = self.ws.lock().unwrap().outer_for_pty(pane).unwrap_or_else(|| pane.to_string());
        self.pty_layout.as_ref().and_then(|tree| tree.leaf_rects(cols, rows).into_iter().find(|leaf| leaf.0 == outer))
            .is_none_or(|(_, _, _, w, h)| w >= h.saturating_mul(2))
    }

    fn step_tab(&mut self, by: isize) {
        let Some(pane) = self.target_pane() else { return };
        let next = {
            let ws = self.ws.lock().unwrap();
            let outer = ws.outer_for_pty(&pane).unwrap_or(pane);
            ws.panes.get(&outer).filter(|p| p.tabs.len() > 1)
                .map(|p| (outer.clone(), (p.active_tab as isize + by).rem_euclid(p.tabs.len() as isize) as usize))
        };
        if let Some((outer, index)) = next {
            self.tab_list_choose(&outer, index);
        }
    }

    /// ⌥1…9(그 외 OS 는 Alt+숫자) — 기기 줄의 그 번째 기기로. 방 번호(⌘)·칸 번호(⌃)와 같은 결이다. 그 번째 기기가 없으면 칸으로 보낸다.
    /// ⌥⌘숫자(Ctrl+Alt+숫자)도 같다.
    pub(crate) fn device_number_key(&mut self, code: winit::keyboard::KeyCode, repeat: bool) -> bool {
        let m = self.modifiers;
        let (paired, stray) = if cfg!(target_os = "macos") { (m.super_key(), m.control_key()) } else { (m.control_key(), m.super_key()) };
        let Some(index) = crate::input::room_digit(code).filter(|_| m.alt_key() && !stray && !m.shift_key()) else { return false };
        if !paired && index >= self.sidebar_device_count() { return false; }
        if !repeat { self.goto_sidebar_device(index); }
        true
    }

    fn step_room(&mut self, by: isize) {
        let rooms = self.local_room_navigation();
        let Some(at) = rooms.iter().position(|room| *room == self.active_window) else { return };
        self.goto_room(rooms[(at as isize + by).rem_euclid(rooms.len() as isize) as usize]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Chord {
        kasa_lua::parse_chord(text, true).unwrap()
    }

    #[test]
    fn names_and_default_keys_are_unique_and_parse() {
        for (i, a) in ACTIONS.iter().enumerate() {
            for (text, mac) in [(a.mac, true), (a.other, false)] {
                assert!(text.is_empty() || kasa_lua::parse_chord(text, mac).is_ok(), "{} {text}", a.id);
                assert!(text.is_empty() || !ACTIONS[..i].iter().any(|b| (if mac { b.mac } else { b.other }) == text), "{} {text}", a.id);
            }
            assert!(!ACTIONS[..i].iter().any(|b| b.id == a.id || b.label == a.label), "{}", a.id);
        }
    }

    #[test]
    fn every_lua_action_has_a_row() {
        for name in kasa_lua::ACTIONS {
            let id = match *name {
                "pane.split" | "pane.focus" | "pane.swap" => format!("{name}.right"),
                "room.goto" => continue,
                other => other.into(),
            };
            assert!(find(&id).is_some(), "{id}");
        }
    }

    #[test]
    fn stored_keys_survive_a_round_trip_and_ignore_nonsense() {
        let custom = parse(&json!({"shortcuts": {"pane.zoom": "ctrl+alt+shift+cmd+z", "view.sidebar": "", "nope": "cmd+k", "tab.new": "x"}}));
        assert_eq!(custom.len(), 2);
        assert_eq!(chord_text(custom["pane.zoom"].as_ref().unwrap()), "ctrl+alt+shift+cmd+z");
        assert_eq!(custom["view.sidebar"], None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn moved_keys_run_and_their_old_place_goes_quiet() {
        let none = BTreeMap::new();
        assert_eq!(resolve(&none, &key("cmd+d")), Pressed::Pass);
        assert_eq!(resolve(&none, &key("cmd+/")), Pressed::Run("view.sidebar"));
        let (moved, loser) = assign(&none, "pane.split.right", Some(Some(key("cmd+j"))));
        assert_eq!(loser, None);
        assert_eq!(resolve(&moved, &key("cmd+j")), Pressed::Run("pane.split.right"));
        assert_eq!(resolve(&moved, &key("cmd+d")), Pressed::Dead);
        let (taken, loser) = assign(&moved, "view.sidebar", Some(Some(key("cmd+t"))));
        assert_eq!(loser, Some("새 방"));
        assert_eq!(resolve(&taken, &key("cmd+t")), Pressed::Run("view.sidebar"));
        assert_eq!(resolve(&taken, &key("cmd+/")), Pressed::Dead);
        let (back, _) = assign(&moved, "pane.split.right", None);
        assert!(back.is_empty());
    }
}
