//! 폰의 「PC 설정」이 그대로 그리는 줄. 줄마다 이름·지금 값·고를 것을 함께 실어 보내므로, 여기에 한 줄을 더하면 이미 깔린
//! 폰 앱에도 나타난다. 폰이 이름을 따로 들고 있던 동안에는 데스크톱에 설정이 늘 때마다 폰에서 빠졌다.
//!
//! 창을 직접 봐야 고를 수 있는 것(색 고르기·단축키·글꼴 파일)과 폰에 이미 줄이 있는 것은 싣지 않는다.

use crate::{App, SettingsAction, app_general, disk_warning, notification_settings, pane_options, terminal_preferences, terminal_text, theme, weather};
use serde_json::{Value, json};

enum Kind {
    Toggle(bool),
    Choice(String, Vec<(String, String)>),
    Slider { value: i64, min: i64, max: i64, step: i64, unit: &'static str },
}

struct Row {
    group: &'static str,
    id: String,
    title: String,
    kind: Kind,
    /// 고른 값을 데스크톱 설정 창과 같은 액션으로. 고를 수 없는 값이면 없다.
    act: Box<dyn Fn(&str) -> Option<SettingsAction>>,
}

impl Row {
    fn value(&self) -> Value {
        match &self.kind {
            Kind::Toggle(on) => json!(on),
            Kind::Choice(id, _) => json!(id),
            Kind::Slider { value, .. } => json!(value),
        }
    }

    fn json(&self) -> Value {
        let mut row = json!({"group": self.group, "id": self.id, "title": self.title, "value": self.value()});
        match &self.kind {
            Kind::Toggle(_) => row["kind"] = json!("toggle"),
            Kind::Choice(_, choices) => {
                row["kind"] = json!("choice");
                row["choices"] = json!(choices.iter().map(|(id, label)| json!([id, label])).collect::<Vec<_>>());
            }
            Kind::Slider { min, max, step, unit, .. } => {
                row["kind"] = json!("slider");
                row["range"] = json!([min, max, step]);
                row["unit"] = json!(unit);
            }
        }
        row
    }

    /// 요청 문자열이 이 줄이 고를 수 있는 값인가 — 화면이 아니라 네트워크로 오므로 여기서 거른다.
    fn accepts(&self, want: &str) -> bool {
        match &self.kind {
            Kind::Toggle(_) => matches!(want, "true" | "false"),
            Kind::Choice(_, choices) => choices.iter().any(|(id, _)| id == want),
            Kind::Slider { min, max, step, .. } =>
                want.parse::<i64>().is_ok_and(|n| (*min..=*max).contains(&n) && (n - min) % step == 0),
        }
    }
}

fn toggle(group: &'static str, id: impl Into<String>, title: impl Into<String>, on: bool,
    act: impl Fn(bool) -> SettingsAction + 'static) -> Row {
    Row { group, id: id.into(), title: title.into(), kind: Kind::Toggle(on),
        act: Box::new(move |want| Some(act(want == "true"))) }
}

/// 뒤집기만 있는 액션 — 이미 그 값이면 아무 일도 하지 않는다.
fn flip(group: &'static str, id: impl Into<String>, title: impl Into<String>, on: bool,
    act: impl Fn() -> SettingsAction + 'static) -> Row {
    Row { group, id: id.into(), title: title.into(), kind: Kind::Toggle(on),
        act: Box::new(move |want| ((want == "true") != on).then(&act)) }
}

fn choice<T: Copy + PartialEq + 'static>(group: &'static str, id: &str, title: &str, now: T, all: &[(T, &str, &str)],
    act: impl Fn(T) -> SettingsAction + 'static) -> Row {
    let options: Vec<(T, String)> = all.iter().map(|(value, key, _)| (*value, (*key).to_owned())).collect();
    Row {
        group, id: id.into(), title: title.into(),
        kind: Kind::Choice(
            all.iter().find(|(value, _, _)| *value == now).map_or_else(String::new, |(_, key, _)| (*key).to_owned()),
            all.iter().map(|(_, key, label)| ((*key).to_owned(), (*label).to_owned())).collect(),
        ),
        act: Box::new(move |want| options.iter().find(|(_, key)| key == want).map(|(value, _)| act(*value))),
    }
}

fn slider(group: &'static str, id: &str, title: &str, value: i64, (min, max, step): (i64, i64, i64), unit: &'static str,
    act: impl Fn(i64) -> SettingsAction + 'static) -> Row {
    Row { group, id: id.into(), title: title.into(), kind: Kind::Slider { value, min, max, step, unit },
        act: Box::new(move |want| want.parse().ok().map(&act)) }
}

impl App {
    fn remote_rows(&self) -> Vec<Row> {
        use notification_settings::{Change as Notify, Channel, Status};
        use pane_options::Change as Pane;
        let mut rows = Vec::new();

        let notify = notification_settings::prefs();
        const NOTIFY: &str = "PC 알림";
        for (channel, id, title) in [(Channel::Desktop, "notify.desktop", "알림 띄우기"), (Channel::Sound, "notify.sound", "소리"),
            (Channel::Badge, "notify.badge", "아이콘 배지")] {
            rows.push(toggle(NOTIFY, id, title, notify.master.get(channel),
                move |on| SettingsAction::Notification(Notify::Master(channel, on))));
        }
        rows.push(slider(NOTIFY, "notify.volume", "음량", i64::from(notify.volume), (0, 100, 5), "%",
            |n| SettingsAction::Notification(Notify::Volume(n as u8))));
        for (status, label) in Status::AGENT {
            let id = match status {
                Status::Working => "working", Status::Waiting => "waiting", Status::Error => "error", _ => "done",
            };
            for (channel, key, what) in [(Channel::Desktop, "desktop", "알림"), (Channel::Sound, "sound", "소리")] {
                rows.push(toggle(NOTIFY, format!("notify.{id}.{key}"), format!("{label} · {what}"), notify.status(status).get(channel),
                    move |on| SettingsAction::Notification(Notify::State(status, channel, on))));
            }
        }

        const LOOK: &str = "창과 움직임";
        // 직접 맞춘 값이면 아무것도 고르지 않은 줄로 선다.
        let mark = match self.weather.settings.work_mark() {
            _ if !self.weather.settings.enabled => "off",
            Some(weather::model::WorkMark::Rain) => "rain",
            Some(weather::model::WorkMark::Bar) => "bar",
            None => "custom",
        };
        rows.push(choice(LOOK, "work.mark", "작업 중 표시", mark, &[("rain", "rain", "비"), ("bar", "bar", "프로세스바"), ("off", "off", "끔")],
            |mark| SettingsAction::Weather(match mark {
                "rain" => weather::model::Change::WorkMark(weather::model::WorkMark::Rain),
                "bar" => weather::model::Change::WorkMark(weather::model::WorkMark::Bar),
                _ => weather::model::Change::Enabled(false),
            })));
        rows.push(choice(LOOK, "motion", "움직임", self.pane_options.motion, &crate::motion::Style::CHOICES,
            |style| SettingsAction::PaneOption(Pane::Motion(style))));
        use crate::window_glass::Backdrop;
        let backdrop = Backdrop::of(self.window_glass, self.pane_options.window_material);
        rows.push(choice(LOOK, "window.backdrop", "창 바탕", backdrop, &[(Backdrop::Solid, "solid", "불투명"), (Backdrop::Glass, "glass", "유리")],
            SettingsAction::WindowBackdrop));
        if backdrop == Backdrop::Glass {
            rows.push(slider(LOOK, "window.transparency", "칸도 비치게", i64::from(self.window_glass.transparency), (0, i64::from(crate::window_glass::MAX_THROUGH), 5), "%",
                |n| SettingsAction::WindowTransparency(n as u8)));
        }
        use crate::device_tint::Reach;
        let tint = self.pane_options.device_tint;
        rows.push(choice(LOOK, "tint.reach", "기기 색 입히기", tint.reach, &Reach::CHOICES, |reach| SettingsAction::PaneOption(Pane::TintReach(reach))));
        if tint.reach != Reach::Off {
            rows.push(slider(LOOK, "tint.depth", "기기 색 진하기", i64::from(tint.depth), (0, 100, 5), "%", |n| SettingsAction::PaneOption(Pane::TintDepth(n as u8))));
            if tint.reach == Reach::Window {
                rows.push(slider(LOOK, "tint.pane", "창에 입히는 색 진하기", i64::from(tint.pane), (0, 100, 5), "%", |n| SettingsAction::PaneOption(Pane::TintPane(n as u8))));
            }
            rows.push(slider(LOOK, "tint.light", "기기 색 밝기", i64::from(tint.light), (0, 100, 5), "%", |n| SettingsAction::PaneOption(Pane::TintLight(n as u8))));
        }
        rows.push(slider(LOOK, "pane.dim", "초점 없는 칸 글자 흐리기", i64::from(self.pane_options.inactive_dim), (0, 100, 10), "%",
            |n| SettingsAction::PaneOption(Pane::InactiveDim(n as u8))));

        const TERMINAL: &str = "터미널";
        let text = terminal_text::Preferences::from_settings(&crate::socket::read_settings());
        rows.push(slider(TERMINAL, "text.line", "줄 높이", i64::from(text.line_height),
            (i64::from(*terminal_text::LINE_HEIGHT.start()), i64::from(*terminal_text::LINE_HEIGHT.end()), 5), "%",
            |n| SettingsAction::TerminalText(terminal_text::Change::LineHeight(n as i32))));
        rows.push(toggle(TERMINAL, "text.ligatures", "합자", text.ligatures,
            |on| SettingsAction::TerminalText(terminal_text::Change::Ligatures(on))));
        let term = self.terminal_prefs;
        // 「직접 지정」은 간격을 쳐 넣어야 해서 폰에서는 고르게 하지 않는다. 이미 그 값이면 아무것도 고르지 않은 줄로 선다.
        let speeds: Vec<(&'static str, &str, &str)> = terminal_preferences::BLINK_SPEEDS.iter()
            .filter(|(key, _, _)| *key != "custom").map(|(key, label, _)| (*key, *key, *label)).collect();
        rows.push(choice(TERMINAL, "cursor.blink", "커서 깜빡임", term.blink_speed, &speeds, SettingsAction::CursorBlinkSpeed));
        let effects = terminal_preferences::CURSOR_EFFECTS.map(|(_, key, label)| (key, key, label));
        let effect = terminal_preferences::CURSOR_EFFECTS.iter().find(|(effect, _, _)| *effect == term.cursor_effect)
            .map_or("off", |(_, key, _)| *key);
        rows.push(choice(TERMINAL, "cursor.effect", "커서 효과", effect, &effects, SettingsAction::CursorEffect));
        for (key, title, on) in [
            ("cursor_smooth_movement", "커서 부드럽게 이동", term.cursor_smooth),
            ("smooth_scroll", "부드러운 스크롤", term.smooth_scroll),
            ("copy_on_selection", "선택하면 바로 복사", term.copy_on_selection),
        ] {
            rows.push(toggle(TERMINAL, key, title, on, move |on| SettingsAction::TerminalToggle(key, on)));
        }

        // 하단바가 없는 배치에서는 바꿔도 아무 일이 없는 줄이라 싣지 않는다.
        const BAR: &str = "하단 상태줄";
        for id in self.set_statusbar.order.clone().into_iter().filter(|_| !self.tray_icons()) {
            let shown = self.set_statusbar.visible(&id);
            let title = crate::native_settings::statusbar_widget_label(&id);
            rows.push(flip(BAR, format!("bar.{id}"), title, shown, move || SettingsAction::ToggleStatusbarItem(id.clone())));
        }

        const CHARACTER: &str = "캐릭터";
        rows.push(flip(CHARACTER, "character.look", "캐릭터 외형", theme::character_appearance(), || SettingsAction::ToggleCharacterAppearance));
        rows.push(flip(CHARACTER, "character.persona", "캐릭터 페르소나", self.set_claude_persona, || SettingsAction::ToggleClaudePersona));

        const APP: &str = "앱과 디스크";
        let general = |change| SettingsAction::AppGeneral(change);
        if !matches!(app_general::login_status(), app_general::LoginItem::Unavailable) {
            rows.push(toggle(APP, "app.login", "로그인할 때 시작", app_general::login_status().requested(),
                move |on| general(app_general::Change::LoginItem(on))));
        }
        rows.push(toggle(APP, "app.window", "켤 때 창 띄우기", self.general.show_window,
            move |on| general(app_general::Change::ShowWindow(on))));
        rows.push(toggle(APP, "app.update", "새 버전 자동으로 받기",
            crate::version::UpdatePolicy::resolve(&crate::socket::read_settings()).automatic,
            move |on| general(app_general::Change::AutomaticDownload(on))));
        let disk = disk_warning::settings_view();
        rows.push(gib(APP, "disk.warn", "남은 공간 경고", disk.warn_gib, &kasa_socket::disk_guard::WARN_CHOICES_GIB, SettingsAction::DiskWarnGib));
        if cfg!(unix) {
            rows.push(toggle(APP, "disk.prune", "빌드 산출물 자동 정리", disk.auto_prune, SettingsAction::DiskAutoPrune));
            if disk.auto_prune {
                rows.push(gib(APP, "disk.cap", "빌드 산출물 상한", disk.cap_gib, &kasa_socket::disk_guard::CAP_CHOICES_GIB, SettingsAction::DiskBuildCapGib));
            }
        }
        rows
    }

    pub(crate) fn remote_rows_json(&self) -> Vec<Value> {
        self.remote_rows().iter().map(Row::json).collect()
    }

    /// 폰이 고른 값 하나. 돌려주는 값은 「정말 그 값이 됐는가」 — 저장이 실패하면 데스크톱이 옛 값을 지킨다.
    pub(crate) fn apply_remote_row(&mut self, id: &str, want: &str) -> Result<bool, String> {
        let row = self.remote_rows().into_iter().find(|row| row.id == id).ok_or("이 기기에 없는 설정이에요")?;
        if !row.accepts(want) {
            return Err(format!("'{want}' 은(는) 고를 수 없는 값이에요"));
        }
        if let Some(action) = (row.act)(want) {
            self.settings_apply(action);
        }
        let now = self.remote_rows().into_iter().find(|row| row.id == id).map(|row| row.value());
        Ok(now.is_some_and(|value| value.as_str().map_or_else(|| value.to_string(), str::to_owned) == want))
    }
}

fn gib(group: &'static str, id: &str, title: &str, now: u64, all: &[u64], act: impl Fn(u64) -> SettingsAction + 'static) -> Row {
    let labels: Vec<(u64, String, String)> = all.iter().map(|gb| (*gb, gb.to_string(), format!("{gb}GB"))).collect();
    let options: Vec<(u64, &str, &str)> = labels.iter().map(|(gb, key, label)| (*gb, key.as_str(), label.as_str())).collect();
    choice(group, id, title, now, &options, act)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_describe_themselves_and_refuse_values_the_phone_cannot_pick() {
        let volume = slider("알림", "v", "음량", 40, (0, 100, 5), "%", |n| SettingsAction::WindowTransparency(n as u8));
        assert_eq!(volume.json(), json!({"group": "알림", "id": "v", "title": "음량", "kind": "slider", "value": 40, "range": [0, 100, 5], "unit": "%"}));
        assert!(volume.accepts("45") && !volume.accepts("42") && !volume.accepts("105") && !volume.accepts("x"));

        let pick = choice("창", "m", "움직임", 2, &[(1, "a", "하나"), (2, "b", "둘")], |n: i32| SettingsAction::DiskWarnGib(n as u64));
        assert_eq!(pick.json()["value"], "b");
        assert_eq!(pick.json()["choices"], json!([["a", "하나"], ["b", "둘"]]));
        assert!(pick.accepts("a") && !pick.accepts("c"));
        assert!(matches!((pick.act)("a"), Some(SettingsAction::DiskWarnGib(1))));

        // 뒤집기만 있는 액션은 이미 그 값이면 부르지 않는다 — 폰이 같은 값을 두 번 보내도 도로 꺼지지 않는다.
        let shown = flip("줄", "s", "예약", true, || SettingsAction::ToggleClaudePersona);
        assert!((shown.act)("true").is_none() && (shown.act)("false").is_some());
        assert!(!shown.accepts("on"));
    }
}
