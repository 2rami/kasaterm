//! 날씨 설정과 「이 창에 비가 얼마나 오나」 판정 — 정본은 docs/weather.md.
//!
//! 전역 설정은 계정으로 기기끼리 맞추고, 창별 덮어쓰기는 그 기기 세션에만 둔다.
//! 판정은 순수 함수라 설정 화면·렌더·테스트가 같은 답을 본다.

use super::condition::WeatherCondition;
use super::indicator::{Indicator, Phase};
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RainAmount {
    None,
    #[default]
    Drizzle,
    Rain,
    Downpour,
}

impl RainAmount {
    pub(crate) const ALL: [RainAmount; 4] = [RainAmount::None, RainAmount::Drizzle, RainAmount::Rain, RainAmount::Downpour];

    pub(crate) fn label(self) -> &'static str {
        match self {
            RainAmount::None => "없음",
            RainAmount::Drizzle => "이슬비",
            RainAmount::Rain => "비",
            RainAmount::Downpour => "폭우",
        }
    }

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WeatherTarget {
    AllWindows,
    #[default]
    FocusedOnly,
    UnfocusedOnly,
    PickedOnly,
    BackgroundOnly,
}

impl WeatherTarget {
    pub(crate) const ALL: [WeatherTarget; 5] = [
        WeatherTarget::AllWindows,
        WeatherTarget::FocusedOnly,
        WeatherTarget::UnfocusedOnly,
        WeatherTarget::PickedOnly,
        WeatherTarget::BackgroundOnly,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            WeatherTarget::AllWindows => "전체 창",
            WeatherTarget::FocusedOnly => "초점 창만",
            WeatherTarget::UnfocusedOnly => "초점 아닌 창만",
            WeatherTarget::PickedOnly => "고른 창만",
            WeatherTarget::BackgroundOnly => "창 밖 배경만",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WeatherEffects {
    pub streaks: bool,
    pub drops: bool,
    pub mist: bool,
    pub ripples: bool,
    pub buttons: bool,
}

impl Default for WeatherEffects {
    fn default() -> Self {
        WeatherEffects { streaks: true, drops: true, mist: true, ripples: true, buttons: true }
    }
}

impl WeatherEffects {
    pub(crate) fn any(&self) -> bool {
        self.streaks || self.drops || self.mist || self.ripples || self.buttons
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RainStyle {
    Showers,
    #[default]
    #[serde(other)]
    Liquid,
}

impl RainStyle {
    fn is_liquid(&self) -> bool { *self == Self::Liquid }
}

/// 일하는 칸을 무엇으로 보이나 — 설정의 「작업 중 표시」. 상태별 설정의 자주 쓰는 두 조합을 한 번에 고른다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkMark {
    Rain,
    Bar,
}

/// 네 변을 다 켜면 빛이 둘레를 한 바퀴 돈다.
const ALL_EDGES: u8 = 15;

/// 학생 상태 날씨의 세 갈래. 하네스 상태를 여기로 접는 것은 부르는 쪽 일이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneMood {
    /// 학생이 없는 창이거나 상태를 모른다 — 전역 비 양을 쓴다.
    Unknown,
    Busy,
    YourTurn,
    Resting,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WeatherSettings {
    pub enabled: bool,
    #[serde(skip_serializing_if = "RainStyle::is_liquid")]
    pub style: RainStyle,
    #[serde(skip_serializing_if = "WeatherCondition::is_rain")]
    pub condition: WeatherCondition,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub indicators: BTreeMap<Phase, Indicator>,
    #[serde(skip_serializing_if = "is_enabled")]
    pub beads: bool,
    pub amount: RainAmount,
    /// −1(왼쪽) ~ 1(오른쪽).
    pub wind_dir: f32,
    /// 0 ~ 1.
    pub wind_strength: f32,
    pub target: WeatherTarget,
    pub effects: WeatherEffects,
    /// 비를 맞기 시작한 창이 다 젖기까지(물방울이 늘고 김이 낀다). 30 ~ 600초.
    pub rewet_secs: u32,
    pub by_status: bool,
    pub busy: RainAmount,
    pub your_turn: RainAmount,
    pub resting: RainAmount,
    /// 켜면 OS 「동작 줄이기」「투명도 줄이기」를 따르지 않는다.
    pub ignore_os: bool,
    /// 하는 중인 칸의 터미널 글자 뒤에도 날씨를 그린다.
    #[serde(skip_serializing_if = "is_enabled")]
    pub behind: bool,
    /// 기기(`pane_identity::device_key`)마다 다른 하는 중 날씨. 없는 기기는 공통 날씨다.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub devices: BTreeMap<String, WeatherCondition>,
}

fn is_enabled(value: &bool) -> bool { *value }

impl Default for WeatherSettings {
    fn default() -> Self {
        WeatherSettings {
            enabled: false,
            style: RainStyle::Liquid,
            condition: WeatherCondition::Rain,
            indicators: BTreeMap::new(),
            beads: true,
            amount: RainAmount::Drizzle,
            wind_dir: 0.0,
            wind_strength: 0.0,
            target: WeatherTarget::FocusedOnly,
            effects: WeatherEffects::default(),
            rewet_secs: 180,
            by_status: false,
            busy: RainAmount::Drizzle,
            your_turn: RainAmount::Downpour,
            resting: RainAmount::None,
            ignore_os: false,
            behind: true,
            devices: BTreeMap::new(),
        }
    }
}

pub(crate) const REWET_MIN: u32 = 30;
pub(crate) const REWET_MAX: u32 = 600;

impl WeatherSettings {
    /// 저장·동기화로 들어온 값을 범위 안으로.
    pub(crate) fn sanitized(mut self) -> Self {
        self.wind_dir = if self.wind_dir.is_finite() { self.wind_dir.clamp(-1.0, 1.0) } else { 0.0 };
        self.wind_strength = if self.wind_strength.is_finite() { self.wind_strength.clamp(0.0, 1.0) } else { 0.0 };
        self.rewet_secs = self.rewet_secs.clamp(REWET_MIN, REWET_MAX);
        self
    }

    pub(crate) fn indicator(&self, phase: Phase) -> Indicator {
        self.indicators.get(&phase).copied().unwrap_or_else(|| match phase {
            // 비는 일하는 중만 뜻한다. 압축은 배치도 칸의 차오르는 테두리와 몫이 말한다.
            Phase::Working => Indicator { weather: Some(self.condition), edges: 0 },
            _ => Indicator::default(),
        })
    }

    /// 그 기기에서 하는 중인 칸의 날씨. 기기 몫은 비를 고른 때만 갈아 끼운다 — 프로세스바를 고른 사람에게 날씨가 되살아나지 않게.
    pub(crate) fn indicator_on(&self, phase: Phase, device: &str) -> Indicator {
        let mut rule = self.indicator(phase);
        if phase == Phase::Working && rule.weather.is_some() {
            if let Some(c) = self.devices.get(device) { rule.weather = Some(*c); }
        }
        rule
    }

    /// 지금 고른 「작업 중 표시」. 날씨를 껐거나 손수 다르게 맞췄으면 없다.
    pub(crate) fn work_mark(&self) -> Option<WorkMark> {
        if !self.enabled || self.style != RainStyle::Showers { return None; }
        match self.indicator(Phase::Working) {
            Indicator { weather: Some(c), edges: 0 } if c.is_rainfall() => Some(WorkMark::Rain),
            Indicator { weather: None, edges: ALL_EDGES } => Some(WorkMark::Bar),
            _ => None,
        }
    }

    /// 바람 한 값(−1~1): 방향 × 세기.
    pub(crate) fn wind(&self) -> f32 {
        self.wind_dir.clamp(-1.0, 1.0) * self.wind_strength.clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Streaks,
    Drops,
    Mist,
    Ripples,
    Buttons,
}

impl Effect {
    pub(crate) const ALL: [Effect; 5] = [Effect::Streaks, Effect::Drops, Effect::Mist, Effect::Ripples, Effect::Buttons];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Effect::Streaks => "빗줄기",
            Effect::Drops => "창 물방울",
            Effect::Mist => "김서림",
            Effect::Ripples => "파문",
            Effect::Buttons => "단추 물방울",
        }
    }

    pub(crate) fn get(self, e: &WeatherEffects) -> bool {
        match self {
            Effect::Streaks => e.streaks,
            Effect::Drops => e.drops,
            Effect::Mist => e.mist,
            Effect::Ripples => e.ripples,
            Effect::Buttons => e.buttons,
        }
    }

    fn set(self, e: &mut WeatherEffects, on: bool) {
        match self {
            Effect::Streaks => e.streaks = on,
            Effect::Drops => e.drops = on,
            Effect::Mist => e.mist = on,
            Effect::Ripples => e.ripples = on,
            Effect::Buttons => e.buttons = on,
        }
    }
}

/// 학생 상태 날씨의 세 칸.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mood {
    Busy,
    YourTurn,
    Resting,
}

impl Mood {
    pub(crate) const ALL: [Mood; 3] = [Mood::Busy, Mood::YourTurn, Mood::Resting];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Mood::Busy => "하는 중",
            Mood::YourTurn => "내 차례",
            Mood::Resting => "쉬는 중",
        }
    }

    pub(crate) fn get(self, s: &WeatherSettings) -> RainAmount {
        match self {
            Mood::Busy => s.busy,
            Mood::YourTurn => s.your_turn,
            Mood::Resting => s.resting,
        }
    }
}

/// 기기마다 고르는 하는 중 날씨. 한눈에 갈리는 것만 추린다 — 비슷한 비 여섯 가지는 기기를 가르지 못한다.
pub(crate) const DEVICE_WEATHERS: [(WeatherCondition, &str); 8] = [
    (WeatherCondition::Rain, "비"), (WeatherCondition::Snow, "눈"), (WeatherCondition::Foggy, "안개"), (WeatherCondition::Windy, "바람"),
    (WeatherCondition::Cloudy, "구름"), (WeatherCondition::ClearNight, "별밤"), (WeatherCondition::Sunset, "노을"), (WeatherCondition::Thunderstorms, "뇌우"),
];

/// 젖는 시간의 칸들(초).
pub(crate) const REWET_STEPS: [u32; 7] = [30, 60, 120, 180, 300, 450, 600];

pub(crate) fn rewet_label(secs: u32) -> String {
    if secs < 60 {
        format!("{secs}초")
    } else if secs % 60 == 0 {
        format!("{}분", secs / 60)
    } else {
        format!("{}분 {}초", secs / 60, secs % 60)
    }
}

/// 설정 화면의 한 번 누름. 바람은 4분의 1 단위 정수로 실어 `Eq` 를 지킨다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Enabled(bool),
    Style(RainStyle),
    WorkMark(WorkMark),
    StateWeather(Phase, Option<WeatherCondition>),
    StateEdge(Phase, u8),
    Beads(bool),
    Amount(RainAmount),
    WindDir(i8),
    WindStrength(u8),
    Target(WeatherTarget),
    Effect(Effect, bool),
    Rewet(u32),
    ByStatus(bool),
    Status(Mood, RainAmount),
    IgnoreOs(bool),
    Behind(bool),
    /// 기기 열쇠와 그 기기의 하는 중 날씨. 없으면 공통 날씨로 돌아간다.
    Device(String, Option<WeatherCondition>),
}

pub(crate) fn apply(mut s: WeatherSettings, c: Change) -> WeatherSettings {
    match c {
        Change::Enabled(on) => s.enabled = on,
        Change::Style(v) => s.style = v,
        Change::WorkMark(mark) => {
            (s.enabled, s.style) = (true, RainStyle::Showers);
            // 프로세스바로 갔다 돌아와도 고르던 비 그대로 온다.
            if let Some(c) = s.indicator(Phase::Working).weather.filter(|c| c.is_rainfall()) { s.condition = c; }
            let rain = if s.condition.is_rainfall() { s.condition } else { WeatherCondition::Rain };
            s.indicators.insert(Phase::Working, match mark {
                WorkMark::Rain => Indicator { weather: Some(rain), edges: 0 },
                WorkMark::Bar => Indicator { weather: None, edges: ALL_EDGES },
            });
        }
        Change::StateWeather(phase, condition) => {
            let mut rule = s.indicator(phase);
            rule.weather = condition;
            s.indicators.insert(phase, rule);
        }
        Change::StateEdge(phase, bit) => {
            let mut rule = s.indicator(phase);
            rule.edges ^= bit & 15;
            s.indicators.insert(phase, rule);
        }
        Change::Beads(v) => s.beads = v,
        Change::Amount(a) => s.amount = a,
        Change::WindDir(q) => s.wind_dir = q as f32 / 4.0,
        Change::WindStrength(q) => s.wind_strength = q as f32 / 4.0,
        Change::Target(t) => s.target = t,
        Change::Effect(e, on) => e.set(&mut s.effects, on),
        Change::Rewet(secs) => s.rewet_secs = secs,
        Change::ByStatus(on) => s.by_status = on,
        Change::Status(Mood::Busy, a) => s.busy = a,
        Change::Status(Mood::YourTurn, a) => s.your_turn = a,
        Change::Status(Mood::Resting, a) => s.resting = a,
        Change::IgnoreOs(on) => s.ignore_os = on,
        Change::Behind(on) => s.behind = on,
        Change::Device(key, Some(c)) => { s.devices.insert(key, c); }
        Change::Device(key, None) => { s.devices.remove(&key); }
    }
    s.sanitized()
}

/// 바람을 4분의 1 칸으로(스테퍼가 한 칸씩 옮긴다).
pub(crate) fn quarters(v: f32) -> i8 {
    (v * 4.0).round().clamp(-4.0, 4.0) as i8
}

/// 창 우클릭 「이 창 날씨」. 이 기기 세션에만 남는다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "amount")]
pub(crate) enum PaneWeather {
    #[default]
    Follow,
    /// 「고른 창만」일 때 비가 오는 창. 비 양은 설정을 따른다.
    Picked,
    Clear,
    Fixed(RainAmount),
}

impl PaneWeather {
    pub(crate) const MENU: [PaneWeather; 6] = [
        PaneWeather::Follow,
        PaneWeather::Picked,
        PaneWeather::Clear,
        PaneWeather::Fixed(RainAmount::Drizzle),
        PaneWeather::Fixed(RainAmount::Rain),
        PaneWeather::Fixed(RainAmount::Downpour),
    ];

    /// 창 우클릭 메뉴 한 줄. 사이드바가 좁아 짧게.
    pub(crate) fn menu_label(self) -> &'static str {
        match self {
            PaneWeather::Follow => "날씨 · 설정 따름",
            PaneWeather::Picked => "날씨 · 이 창도 비",
            PaneWeather::Clear => "날씨 · 맑음",
            PaneWeather::Fixed(RainAmount::None) => "날씨 · 없음 고정",
            PaneWeather::Fixed(RainAmount::Drizzle) => "날씨 · 이슬비 고정",
            PaneWeather::Fixed(RainAmount::Rain) => "날씨 · 비 고정",
            PaneWeather::Fixed(RainAmount::Downpour) => "날씨 · 폭우 고정",
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            PaneWeather::Follow => "설정 따름".into(),
            PaneWeather::Picked => "고른 창".into(),
            PaneWeather::Clear => "맑음".into(),
            PaneWeather::Fixed(a) => format!("{} 고정", a.label()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OsMotion {
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
}

/// 이번 프레임의 판정 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// 패스를 통째로 건너뛸지.
    pub active: bool,
    /// 물방울이 흐르고 빗줄기가 내리는지. 꺼지면 맺힌 것만 남는다.
    pub moving: bool,
}

pub(crate) fn verdict(s: &WeatherSettings, os: OsMotion) -> Verdict {
    let os_blocks = !s.ignore_os && os.reduce_transparency;
    let active = s.enabled && !os_blocks && (s.style == RainStyle::Showers || s.effects.any());
    Verdict { active, moving: active && (s.ignore_os || !os.reduce_motion) }
}

/// 창 하나에 오는 비 양. 창별 덮어쓰기가 「어디에」보다 이기고, 학생 상태는 비 양만 바꾼다.
pub(crate) fn pane_amount(s: &WeatherSettings, over: PaneWeather, focused: bool, mood: PaneMood) -> RainAmount {
    let base = || {
        if !s.by_status {
            return s.amount;
        }
        match mood {
            PaneMood::Unknown => s.amount,
            PaneMood::Busy => s.busy,
            PaneMood::YourTurn => s.your_turn,
            PaneMood::Resting => s.resting,
        }
    };
    match over {
        PaneWeather::Clear => RainAmount::None,
        PaneWeather::Fixed(a) => a,
        PaneWeather::Picked => base(),
        PaneWeather::Follow => {
            let included = match s.target {
                WeatherTarget::AllWindows => true,
                WeatherTarget::FocusedOnly => focused,
                WeatherTarget::UnfocusedOnly => !focused,
                WeatherTarget::PickedOnly | WeatherTarget::BackgroundOnly => false,
            };
            if included {
                base()
            } else {
                RainAmount::None
            }
        }
    }
}

pub(crate) fn work_rain_amount(s: &WeatherSettings, over: PaneWeather, working: bool) -> RainAmount {
    if !working {
        return RainAmount::None;
    }
    match over {
        PaneWeather::Clear => RainAmount::None,
        PaneWeather::Fixed(amount) => amount,
        PaneWeather::Follow | PaneWeather::Picked => s.amount,
    }
}

/// 창 밖(사이드바·옆 열·머리줄·하단바)에 오는 비 양.
pub(crate) fn background_amount(s: &WeatherSettings) -> RainAmount {
    match s.target {
        WeatherTarget::AllWindows | WeatherTarget::BackgroundOnly => s.amount,
        _ => RainAmount::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> WeatherSettings {
        WeatherSettings { enabled: true, ..Default::default() }
    }

    #[test]
    fn a_device_changes_only_the_working_weather_and_never_revives_it() {
        let mut s = apply(WeatherSettings::default(), Change::WorkMark(WorkMark::Rain));
        s = apply(s, Change::Device("id:mini".into(), Some(WeatherCondition::Snow)));
        assert_eq!(s.indicator_on(Phase::Working, "id:mini").weather, Some(WeatherCondition::Snow));
        assert_eq!(s.indicator_on(Phase::Working, "id:book").weather, Some(WeatherCondition::Rain), "고르지 않은 기기는 공통 날씨다");
        assert_eq!(s.indicator_on(Phase::Idle, "id:mini"), s.indicator(Phase::Idle), "쉬는 칸에는 기기 날씨도 없다");
        assert!(s.work_mark() == Some(WorkMark::Rain), "기기 날씨가 「작업 중 표시」의 고름을 흐리지 않는다");
        let bar = apply(s.clone(), Change::WorkMark(WorkMark::Bar));
        assert_eq!(bar.indicator_on(Phase::Working, "id:mini").weather, None, "프로세스바를 고르면 날씨는 없다");
        let kept: WeatherSettings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(kept, s);
        assert!(apply(s, Change::Device("id:mini".into(), None)).devices.is_empty());
    }

    #[test]
    fn every_chosen_field_reaches_the_account() {
        let mut s = apply(WeatherSettings::default(), Change::WorkMark(WorkMark::Bar));
        s = apply(apply(s, Change::Device("id:mini".into(), Some(WeatherCondition::Snow))), Change::Behind(false));
        s.condition = WeatherCondition::Snow;
        s.beads = false;
        let saved = serde_json::to_value(&s).unwrap();
        let sent = kasa_device::account_sync::schema::safe_local_settings(&serde_json::json!({"weather": saved.clone()}));
        let fields: std::collections::BTreeMap<_, _> = sent.values().filter_map(|part| part.as_object()).flatten().collect();
        assert_eq!(fields, saved.as_object().unwrap().iter().collect(), "한 칸이라도 걸리면 작업 표시가 통째로 안 오간다");
    }

    #[test]
    fn older_settings_fall_behind_the_text_until_turned_off() {
        let old: WeatherSettings = serde_json::from_value(serde_json::json!({"enabled": true, "style": "showers"})).unwrap();
        assert!(old.behind && old.devices.is_empty());
        assert!(serde_json::to_value(&old).unwrap().get("behind").is_none(), "기본값은 적지 않는다");
        let off = apply(old, Change::Behind(false));
        assert_eq!(serde_json::to_value(&off).unwrap()["behind"], false);
    }

    #[test]
    fn work_rain_requires_work_even_with_a_fixed_amount() {
        let s = WeatherSettings { target: WeatherTarget::BackgroundOnly, amount: RainAmount::Rain, ..on() };
        assert_eq!(work_rain_amount(&s, PaneWeather::Follow, true), RainAmount::Rain);
        assert_eq!(work_rain_amount(&s, PaneWeather::Follow, false), RainAmount::None);
        assert_eq!(work_rain_amount(&s, PaneWeather::Fixed(RainAmount::Downpour), false), RainAmount::None);
        assert_eq!(work_rain_amount(&s, PaneWeather::Clear, true), RainAmount::None);
    }

    #[test]
    fn independent_state_weather_and_edges_survive_sync() {
        let mut s = apply(on(), Change::Style(RainStyle::Showers));
        s = apply(s, Change::Beads(false));
        for phase in Phase::ALL {
            for mask in 0..16 {
                s.indicators.insert(phase, Indicator { weather: Some(WeatherCondition::ClearNight), edges: mask });
                let value = serde_json::to_value(&s).unwrap();
                assert!(kasa_device::account_sync::schema::valid_setting("weather", &value));
                let restored: WeatherSettings = serde_json::from_value(value).unwrap();
                assert_eq!(s, restored);
            }
        }
        s = apply(s, Change::StateEdge(Phase::Done, 1));
        s = apply(s, Change::StateWeather(Phase::Done, None));
        assert_eq!(s.indicator(Phase::Done), Indicator { weather: None, edges: 14 });
        assert_eq!(s.indicator(Phase::Idle).edges, 15);
        assert!(!s.beads);
        assert!(!kasa_device::account_sync::schema::valid_setting("weather", &serde_json::json!({
            "indicators": {"idle": {"edges": 16}}
        })));
    }

    #[test]
    fn every_work_condition_roundtrips_through_account_settings() {
        for &condition in WeatherCondition::ALL {
            let settings = WeatherSettings { condition, style: RainStyle::Showers, ..on() };
            let value = serde_json::to_value(&settings).unwrap();
            assert!(kasa_device::account_sync::schema::valid_setting("weather", &value), "{condition:?}");
            assert_eq!(serde_json::from_value::<WeatherSettings>(value).unwrap(), settings);
        }
        let unknown = serde_json::json!({"enabled": true, "style": "showers", "condition": "future"});
        let settings: WeatherSettings = serde_json::from_value(unknown).unwrap();
        assert!(settings.enabled);
        assert_eq!(settings.condition, WeatherCondition::Rain);
    }

    #[test]
    fn defaults_follow_the_decision_record() {
        let s = WeatherSettings::default();
        assert!(!s.enabled);
        assert_eq!(s.amount, RainAmount::Drizzle);
        assert_eq!(s.target, WeatherTarget::FocusedOnly);
        assert_eq!(s.rewet_secs, 180);
        assert!(s.effects.streaks && s.effects.drops && s.effects.mist && s.effects.ripples && s.effects.buttons);
        assert!(!s.by_status && !s.ignore_os);
        assert_eq!((s.wind_dir, s.wind_strength), (0.0, 0.0));
    }

    #[test]
    fn off_costs_nothing() {
        assert!(!verdict(&WeatherSettings::default(), OsMotion::default()).active);
        let mut s = on();
        s.effects = WeatherEffects { streaks: false, drops: false, mist: false, ripples: false, buttons: false };
        assert!(!verdict(&s, OsMotion::default()).active);
    }

    #[test]
    fn showers_round_trip_independently_of_liquid_effects() {
        let mut s = apply(on(), Change::Style(RainStyle::Showers));
        for effect in Effect::ALL {
            s = apply(s, Change::Effect(effect, false));
        }
        let value = serde_json::to_value(&s).unwrap();
        assert_eq!(value["style"], "showers");
        assert_eq!(serde_json::from_value::<WeatherSettings>(value).unwrap(), s);
        assert!(verdict(&s, OsMotion::default()).moving);
        assert!(!verdict(&s, OsMotion { reduce_motion: true, reduce_transparency: false }).moving);
        assert!(!verdict(&apply(s, Change::Style(RainStyle::Liquid)), OsMotion::default()).active);
    }

    #[test]
    fn the_work_mark_switches_between_rain_and_the_bar_and_back() {
        let off = WeatherSettings::default();
        assert_eq!(off.work_mark(), None);
        let bar = apply(off, Change::WorkMark(WorkMark::Bar));
        assert!(bar.enabled && bar.style == RainStyle::Showers);
        assert_eq!((bar.work_mark(), bar.indicator(Phase::Working)), (Some(WorkMark::Bar), Indicator { weather: None, edges: 15 }));

        let picked = apply(bar, Change::StateWeather(Phase::Working, Some(WeatherCondition::Drizzle)));
        assert_eq!(picked.work_mark(), None, "둘을 섞어 맞췄으면 어느 쪽도 아니다");
        let rain = apply(picked, Change::WorkMark(WorkMark::Rain));
        assert_eq!(rain.work_mark(), Some(WorkMark::Rain));
        let back = apply(apply(rain.clone(), Change::WorkMark(WorkMark::Bar)), Change::WorkMark(WorkMark::Rain));
        assert_eq!(back.indicator(Phase::Working), rain.indicator(Phase::Working), "고르던 비로 돌아온다");
    }

    #[test]
    fn focused_only_rains_on_the_focused_pane() {
        let s = on();
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::Unknown), RainAmount::Drizzle);
        assert_eq!(pane_amount(&s, PaneWeather::Follow, false, PaneMood::Unknown), RainAmount::None);
        assert_eq!(background_amount(&s), RainAmount::None);
    }

    #[test]
    fn each_target_picks_its_places() {
        let mut s = on();
        s.target = WeatherTarget::AllWindows;
        assert_eq!(pane_amount(&s, PaneWeather::Follow, false, PaneMood::Unknown), RainAmount::Drizzle);
        assert_eq!(background_amount(&s), RainAmount::Drizzle);
        s.target = WeatherTarget::UnfocusedOnly;
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::Unknown), RainAmount::None);
        assert_eq!(pane_amount(&s, PaneWeather::Follow, false, PaneMood::Unknown), RainAmount::Drizzle);
        s.target = WeatherTarget::PickedOnly;
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::Unknown), RainAmount::None);
        assert_eq!(pane_amount(&s, PaneWeather::Picked, false, PaneMood::Unknown), RainAmount::Drizzle);
        s.target = WeatherTarget::BackgroundOnly;
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::Unknown), RainAmount::None);
        assert_eq!(background_amount(&s), RainAmount::Drizzle);
    }

    #[test]
    fn the_pane_override_wins_over_the_target() {
        let s = on();
        assert_eq!(pane_amount(&s, PaneWeather::Fixed(RainAmount::Downpour), false, PaneMood::Unknown), RainAmount::Downpour);
        assert_eq!(pane_amount(&s, PaneWeather::Clear, true, PaneMood::Unknown), RainAmount::None);
    }

    #[test]
    fn student_status_changes_only_the_amount() {
        let mut s = on();
        s.by_status = true;
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::YourTurn), RainAmount::Downpour);
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::Resting), RainAmount::None);
        assert_eq!(pane_amount(&s, PaneWeather::Follow, true, PaneMood::Unknown), RainAmount::Drizzle);
        assert_eq!(pane_amount(&s, PaneWeather::Follow, false, PaneMood::YourTurn), RainAmount::None);
        assert_eq!(pane_amount(&s, PaneWeather::Fixed(RainAmount::Rain), true, PaneMood::YourTurn), RainAmount::Rain);
    }

    #[test]
    fn os_settings_turn_weather_down_unless_ignored() {
        let s = on();
        let trans = OsMotion { reduce_motion: false, reduce_transparency: true };
        assert!(!verdict(&s, trans).active);
        let motion = OsMotion { reduce_motion: true, reduce_transparency: false };
        assert_eq!(verdict(&s, motion), Verdict { active: true, moving: false });
        let ignored = WeatherSettings { ignore_os: true, ..on() };
        assert_eq!(verdict(&ignored, OsMotion { reduce_motion: true, reduce_transparency: true }), Verdict { active: true, moving: true });
    }

    #[test]
    fn every_page_change_lands_and_stays_in_range() {
        let s = WeatherSettings::default();
        assert!(apply(s.clone(), Change::Enabled(true)).enabled);
        assert_eq!(apply(s.clone(), Change::WindDir(-2)).wind_dir, -0.5);
        assert_eq!(apply(s.clone(), Change::WindDir(9)).wind_dir, 1.0);
        assert_eq!(apply(s.clone(), Change::WindStrength(3)).wind_strength, 0.75);
        assert!(!apply(s.clone(), Change::Effect(Effect::Mist, false)).effects.mist);
        assert_eq!(apply(s.clone(), Change::Rewet(5)).rewet_secs, REWET_MIN);
        assert_eq!(apply(s.clone(), Change::Status(Mood::Resting, RainAmount::Rain)).resting, RainAmount::Rain);
        assert_eq!(apply(s.clone(), Change::Target(WeatherTarget::BackgroundOnly)).target, WeatherTarget::BackgroundOnly);
        assert_eq!(quarters(0.49), 2);
        assert_eq!(rewet_label(180), "3분");
        assert_eq!(rewet_label(30), "30초");
        assert!(REWET_STEPS.iter().all(|&v| (REWET_MIN..=REWET_MAX).contains(&v)));
    }

    #[test]
    fn stored_values_are_clamped() {
        let s = WeatherSettings { wind_dir: 7.0, wind_strength: -1.0, rewet_secs: 5, ..Default::default() }.sanitized();
        assert_eq!((s.wind_dir, s.wind_strength, s.rewet_secs), (1.0, 0.0, REWET_MIN));
        let old: WeatherSettings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(old.enabled);
        assert_eq!(old.target, WeatherTarget::FocusedOnly);
        let pane: PaneWeather = serde_json::from_str(r#"{"kind":"fixed","amount":"rain"}"#).unwrap();
        assert_eq!(pane, PaneWeather::Fixed(RainAmount::Rain));
    }
}
