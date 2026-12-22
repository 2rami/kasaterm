//! 날씨(리퀴드 비) — 정본 docs/weather.md.
//!
//! 창 사각형·초점·입력·단추 자리는 앱 상태에서 바로 읽는다. 매 프레임 `weather_frame` 이
//! 자리 목록을 만들어 시뮬레이션을 한 걸음 옮기고 GPU 가 그릴 한 장(`gpu::Frame`)을 낸다.
//! 꺼져 있으면 아무것도 만들지 않는다.

pub(crate) mod condition;
pub(crate) mod gpu;
pub(crate) mod indicator;
pub(crate) mod model;
mod rim;
pub(crate) mod sim;

use crate::agent_state::AgentState;
use crate::App;
use indicator::{Indicator, Phase};
use condition::WeatherCondition;
use model::{OsMotion, PaneMood, PaneWeather, RainAmount, Verdict, WeatherSettings};
use sim::{ButtonSpot, Place, PlaceKind};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const RIPPLE_TEXEL: f32 = 3.0;
const RIPPLE_HZ: f32 = 60.0;
const MIST_TIME: f32 = 10.0;

#[derive(Default)]
pub(crate) struct WeatherState {
    pub settings: WeatherSettings,
    /// 창 우클릭 「이 창 날씨」 — 이 기기 세션에만. key 는 pane id.
    pub overrides: HashMap<String, PaneWeather>,
    pub mouse_down: bool,
    world: sim::World,
    os: OsMotion,
    os_at: Option<Instant>,
    last: Option<Instant>,
    places: Vec<Place>,
    spots: Vec<ButtonSpot>,
    showers: HashMap<u64, ShowerFade>,
    indicators: HashMap<u64, Indicator>,
    next_indicator_change: Option<u64>,
    shower_time: f32,
    rim: rim::Rim,
    /// 지금 물이 고이는 테두리 선 — (칸, 몇 번째 선, 선, 비의 세기).
    rim_lines: Vec<(u64, u8, rim::Ledge, f32)>,
    ripple_acc: f32,
    ripple_tail: f32,
    settings_preview: Option<SettingsPreview>,
    scale: f32,
    win: [f32; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct SettingsPreview {
    pub(crate) rect: [f32; 4],
    pub(crate) phase: Phase,
    pub(crate) popup: Option<[f32; 4]>,
}

struct ShowerFade {
    condition: WeatherCondition,
    amount: RainAmount,
    opacity: f32,
}

impl ShowerFade {
    fn step(&mut self, amount: RainAmount, dt: f32, moving: bool) {
        if amount != RainAmount::None {
            self.amount = amount;
            self.opacity = if moving { (self.opacity + dt / 0.35).min(1.0) } else { 1.0 };
        } else {
            self.opacity = if moving { (self.opacity - dt / 1.6).max(0.0) } else { 0.0 };
        }
    }
}

pub(crate) fn key_of(id: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    h.finish()
}

fn mood(state: &AgentState) -> PaneMood {
    match state {
        AgentState::Working | AgentState::Compacting => PaneMood::Busy,
        s if s.needs_you() => PaneMood::YourTurn,
        AgentState::Idle | AgentState::Waiting { .. } => PaneMood::Resting,
        _ => PaneMood::Unknown,
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn os_motion() -> OsMotion {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::msg_send;
    let Some(cls) = AnyClass::get(c"NSWorkspace") else { return OsMotion::default() };
    unsafe {
        let ws: *mut AnyObject = msg_send![cls, sharedWorkspace];
        if ws.is_null() {
            return OsMotion::default();
        }
        let motion: Bool = msg_send![ws, accessibilityDisplayShouldReduceMotion];
        let transparency: Bool = msg_send![ws, accessibilityDisplayShouldReduceTransparency];
        OsMotion { reduce_motion: motion.as_bool(), reduce_transparency: transparency.as_bool() }
    }
}

/// Windows 의 「애니메이션 효과」·「투명 효과」(설정 › 접근성 › 시각 효과)가 맥의 동작 줄이기·
/// 투명도 줄이기에 맞선다.
#[cfg(windows)]
pub(crate) fn os_motion() -> OsMotion {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    let mut animate: i32 = 1;
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut animate as *mut i32).cast(), 0) } != 0;
    // 값이 없으면 켜진 것이다 — 한 번도 안 만진 기기엔 그 값이 아예 없다.
    OsMotion { reduce_motion: read && animate == 0, reduce_transparency: enable_transparency() == Some(0) }
}

/// 투명 효과는 API 가 없어 설정 앱이 쓰는 그 레지스트리 값을 읽는다.
#[cfg(windows)]
fn enable_transparency() -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0".encode_utf16().collect();
    let name: Vec<u16> = "EnableTransparency\0".encode_utf16().collect();
    let (mut value, mut size) = (0u32, std::mem::size_of::<u32>() as u32);
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size)
    };
    (status == 0).then_some(value)
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn os_motion() -> OsMotion {
    OsMotion::default()
}

impl WeatherState {
    pub(crate) fn with_settings(settings: WeatherSettings) -> Self {
        WeatherState { settings, ..Default::default() }
    }

    pub(crate) fn load(value: Option<&serde_json::Value>) -> WeatherSettings {
        value
            .and_then(|v| serde_json::from_value::<WeatherSettings>(v.clone()).ok())
            .unwrap_or_default()
            .sanitized()
    }

    fn verdict(&mut self) -> Verdict {
        if !self.settings.enabled {
            return Verdict { active: false, moving: false };
        }
        if self.os_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            let os = os_motion();
            if self.os_at.is_none() || os != self.os {
                eprintln!("[weather] os reduce_motion={} reduce_transparency={}", os.reduce_motion, os.reduce_transparency);
            }
            self.os = os;
            self.os_at = Some(Instant::now());
        }
        model::verdict(&self.settings, self.os)
    }

    pub(crate) fn os(&self) -> OsMotion {
        self.os
    }

    pub(crate) fn pane_override(&self, pane: &str) -> PaneWeather {
        self.overrides.get(pane).copied().unwrap_or_default()
    }

    pub(crate) fn refresh_custom_indicators(&mut self) -> bool {
        self.settings.style == model::RainStyle::Showers && self.verdict().active
    }

    pub(crate) fn poll_indicator_deadline(&mut self) -> bool {
        if self.next_indicator_change.is_some_and(|deadline| deadline <= kasa_socket::board::now_ms()) {
            self.next_indicator_change = None;
            return true;
        }
        false
    }

    /// Wet places still dripping after the rain stopped keep the frames coming.
    fn busy(&self, v: Verdict) -> bool {
        if self.settings.style == model::RainStyle::Showers {
            return v.moving && (!self.showers.is_empty() || self.indicators.values().any(|r| r.edges != 0));
        }
        v.active
            && v.moving
            && (self.places.iter().any(|p| p.amount != RainAmount::None) || !self.world.settled() || self.ripple_tail > 0.0)
    }
}

/// 칸 안쪽 바닥에서 물이 튀어 오르는 높이(논리 px). 글자에 걸친 물은 셰이더가 옅게 한다.
const FOOT: f32 = 14.0;
/// 칸 둘레 선 — 물은 그 안쪽에 닿는다.
const RIM: f32 = 1.5;

/// 비가 지나가는 바탕 — 칸 양옆의 틈과, 맨 윗줄 칸이면 창 위 끝에서 칸 윗변까지. 칸 밑과 아랫줄 칸 위는 칸이 비를 막는다.
fn backdrop_of([x, y, w, h]: [f32; 4]) -> Vec<[f32; 4]> {
    const GAP: f32 = crate::theme::PANE_CARD_GAP;
    let sides = [[x - GAP, y, GAP, h], [x + w, y, GAP, h]];
    under_the_sky(y).then_some([x - GAP, 0.0, w + 2.0 * GAP, y]).into_iter().chain(sides).collect()
}

/// 비 양의 세기, 0..1.
fn strength_of(amount: RainAmount) -> f32 { [0.0, 0.24, 0.62, 1.0][amount.index()] }

fn under_the_sky(card_top: f32) -> bool { card_top <= 2.0 * crate::theme::PANE_CARD_GAP }

/// 물이 고이는 테두리 선 — 위를 보는 지금 탭 윗변, 그 양옆 머리줄 밑선, 칸 안쪽 바닥.
fn rim_of([cx, cy, cw, ch]: [f32; 4], [hx, hy, hw, hh]: [f32; 4]) -> Vec<rim::Ledge> {
    [
        (hx + 8.0, hx + hw - 8.0, cy + RIM / 2.0),
        (hx + hw + 6.0, cx + cw - 8.0, hy + hh),
        (cx + 8.0, hx - 6.0, hy + hh),
        (cx + 12.0, cx + cw - 12.0, cy + ch - RIM),
    ].into_iter().filter(|(x0, x1, _)| x1 - x0 >= 24.0).map(|(x0, x1, y)| rim::Ledge { x0, x1, y }).collect()
}

/// 프로세스바가 도는 윤곽에서 지금 탭이 솟은 자리 `[왼쪽 x, 목 높이, −폭, 0]`. 머리 없는 칸은 칸 전체가 한 덩어리다. 폭이 음수라
/// 글 보호 자리(폭이 양수)로 읽히지 않는다.
fn outline_head([cx, cy, cw, _]: [f32; 4], head: Option<[f32; 4]>) -> [f32; 4] {
    match head {
        Some([hx, hy, hw, hh]) => [hx, hy + hh, -hw, 0.0],
        None => [cx, cy + 2.0 * crate::theme::radius_md(), -cw, 0.0],
    }
}

/// 빗방울이 튀는 자리들 — 칸 윤곽에서 위를 보는 변(지금 탭 머리의 윗변, 머리줄에서 그 탭 양옆의 밑선)과 칸 안쪽 바닥.
/// 지금 탭 제목 위로는 아무것도 지나지 않는다. 머리 위로는 맨 윗줄 칸에만 떨어지고, 바닥에서 튄 물은 칸 맨 아래
/// [`FOOT`] 안에서 그친다.
fn rain_floors(card: [f32; 4], head: [f32; 4]) -> Vec<[f32; 4]> {
    const SKY: f32 = 8.0;
    const MIN_W: f32 = 24.0;
    // 둥근 모서리에서는 바닥이 휘어 올라가 물이 허공에서 튄다.
    const CORNER: f32 = 6.0;
    let ([cx, cy, cw, ch], [hx, hy, hw, hh]) = (card, head);
    let (left, right) = (cx + 4.0, cx + cw - 4.0);
    let roof = if under_the_sky(cy) { SKY } else { 0.0 };
    [
        [hx + 8.0, hy - roof, hw - 16.0, roof],
        [hx + hw + 2.0, hy + 1.0, right - hx - hw - 2.0, hh - 2.0],
        [left, hy + 1.0, hx - 2.0 - left, hh - 2.0],
        [cx + CORNER, cy + ch - RIM - FOOT, cw - 2.0 * CORNER, FOOT],
    ]
    .into_iter()
    .filter(|r| r[2] >= MIN_W && r[3] > 0.0)
    .collect()
}

impl App {
    pub(crate) fn weather_settings_changed(&mut self) {
        if !self.weather.settings.enabled || self.weather.settings.style == model::RainStyle::Showers {
            self.weather.world.clear();
            self.weather.places.clear();
            self.weather.spots.clear();
        }
        if !self.weather.settings.enabled || self.weather.settings.style != model::RainStyle::Showers {
            self.weather.showers.clear();
            self.weather.rim.clear();
            self.weather.rim_lines.clear();
        }
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 창 우클릭 「이 창 날씨」. 이 기기 세션에만 남는다(session.json `pane_weather`).
    pub(crate) fn weather_set_override(&mut self, pane: &str, choice: PaneWeather) {
        if choice == PaneWeather::Follow {
            self.weather.overrides.remove(pane);
        } else {
            self.weather.overrides.insert(pane.to_owned(), choice);
        }
        self.session_touched = true;
        self.weather_settings_changed();
    }

    /// session.json `pane_weather`: surface key → 값. 창 번호는 다시 켜면 바뀌어도 key 는 남는다.
    pub(crate) fn weather_overrides_json(&self) -> serde_json::Value {
        let map: serde_json::Map<String, serde_json::Value> = self
            .weather
            .overrides
            .iter()
            .filter_map(|(pane, w)| Some((kasa_collab::surface_keys::ensure(pane), serde_json::to_value(w).ok()?)))
            .collect();
        serde_json::Value::Object(map)
    }

    pub(crate) fn weather_restore_overrides(&mut self, state: &serde_json::Value) {
        let Some(map) = state.get("pane_weather").and_then(|v| v.as_object()) else { return };
        for (key, value) in map {
            let (Some(pane), Ok(w)) = (kasa_collab::surface_keys::find(key), serde_json::from_value::<PaneWeather>(value.clone())) else {
                continue;
            };
            if w != PaneWeather::Follow {
                self.weather.overrides.insert(pane, w);
            }
        }
    }

    /// 비가 오거나 물이 아직 흐르면 다음 장을 불러야 한다.
    pub(crate) fn weather_animating(&mut self) -> bool {
        let v = self.weather.verdict();
        self.weather.busy(v)
    }

    /// After a frame's painting: keep the controls it drew for the next frame's drops.
    pub(crate) fn weather_take_spots(&mut self, spots: Vec<ButtonSpot>) {
        if !self.weather.settings.enabled {
            return;
        }
        let cursor = self.cursor_px;
        let hover = |r: (f32, f32, f32, f32)| cursor.0 >= r.0 && cursor.1 >= r.1 && cursor.0 < r.0 + r.2 && cursor.1 < r.1 + r.3;
        let mut all = spots;
        let chrome = [
            Some(self.sidebar_toggle_rect()),
            Some(self.file_tree_toggle_rect()),
            self.git_col_toggle_rect(),
            self.settings_title_rect(),
            self.status_account_rect,
            self.status_version_rect,
        ];
        for r in chrome.into_iter().flatten() {
            if r.2 > 0.0 && r.3 > 0.0 && r.2 < 240.0 {
                all.push(ButtonSpot { rect: [r.0, r.1, r.2, r.3], hover: hover(r), enabled: true });
            }
        }
        all.truncate(gpu::MAX_BUTTONS);
        self.weather.spots = all;
    }

    /// 이번 프레임의 날씨. `panes` 는 창 상자(id, x, y, w, h — 논리 px), `guard` 는 초점 창
    /// 입력줄. 꺼져 있으면 `None`.
    pub(crate) fn weather_frame(
        &mut self,
        scale: f32,
        win: [f32; 2],
        panes: &[(String, f32, f32, f32, f32)],
        tabs: &[(String, f32, f32, f32, f32)],
        sidebar: &[(String, f32, f32, f32, f32)],
        remote: &[indicator::RemoteIndicator],
        active: Option<&str>,
        guard: Option<[f32; 4]>,
    ) -> Option<gpu::Frame> {
        let v = self.weather.verdict();
        self.weather.indicators.clear();
        self.weather.next_indicator_change = None;
        if !v.active {
            self.weather.showers.clear();
            self.weather.places.clear();
            return None;
        }
        let s = self.weather.settings.clone();
        let showers = s.style == model::RainStyle::Showers;
        let mut places = Vec::new();
        let now_ms = kasa_socket::board::now_ms();
        // 작업 날씨는 칸을 덮지 않는다 — 비는 칸 윤곽에 떨어져 튀고, 다른 날씨는 지금 탭 머리 안에만 선다. 머리 없는 칸은
        // 프로세스바만 두른다.
        let surfaces = if showers { tabs } else { panes };
        let headless = panes.iter().filter(|p| showers && !tabs.iter().any(|t| t.0 == p.0));
        let mut rims = Vec::new();
        let surfaces = surfaces.iter().chain(headless).map(|p| (p, false)).chain(sidebar.iter().map(|p| (p, true)));
        for ((id, x, y, w, h), small) in surfaces {
            if places.len() == gpu::MAX_PLACES { break; }
            let key = if small { key_of(&format!("row:{id}")) } else { key_of(id) };
            let focused = !small && active == Some(id.as_str());
            let over = self.weather.pane_override(id);
            let amount = if showers {
                let tab = self.ws.lock().unwrap().active_tab_pid(id);
                let (deadline, failed) = self.collab.hub.indicator_report(&tab);
                let end = deadline.filter(|t| *t > now_ms);
                if let Some(t) = end {
                    self.weather.next_indicator_change = Some(self.weather.next_indicator_change.map_or(t, |cur| cur.min(t)));
                }
                let state = self.agent_state(id);
                let bg = self.pane_activity.get(id).is_some_and(|a| a.bg_active);
                let phase = match Phase::of(&state, bg, end.is_some()) {
                    Some(Phase::Idle | Phase::Done) if failed => Some(Phase::Error),
                    phase => phase,
                };
                let rule = phase.map(|p| s.indicator(p)).unwrap_or_default();
                let amount = model::work_rain_amount(&s, over, rule.weather.is_some());
                if amount == RainAmount::None && rule.edges == 0 && !self.weather.showers.contains_key(&key) { continue; }
                self.weather.indicators.insert(key, rule);
                amount
            } else {
                let m = if s.by_status { mood(&self.agent_state(id)) } else { PaneMood::Unknown };
                model::pane_amount(&s, over, focused, m)
            };
            if showers && !small {
                let rule = self.weather.indicators.get(&key).copied().unwrap_or_default();
                let condition = rule.weather.or_else(|| self.weather.showers.get(&key).map(|s| s.condition));
                let card = panes.iter().find(|p| p.0 == *id).map(|p| [p.1, p.2, p.3, p.4]);
                let Some(card) = card else { continue };
                let head = tabs.iter().any(|t| t.0 == *id).then_some([*x, *y, *w, *h]);
                let raining = condition.is_none_or(WeatherCondition::is_rainfall);
                let spots = if head.is_none() { Vec::new() } else if raining { rain_floors(card, [*x, *y, *w, *h]) } else { vec![[*x, *y, *w, *h]] };
                let kind = if raining { PlaceKind::Floor } else { PlaceKind::Bar };
                for (n, rect) in spots.into_iter().enumerate() {
                    let key = if n == 0 { key } else { key_of(&format!("floor{n}:{id}")) };
                    self.weather.indicators.insert(key, Indicator { edges: 0, ..rule });
                    places.push(Place { key, kind, rect, amount, focused, guard: None });
                }
                if raining && head.is_some() {
                    let strength = strength_of(amount);
                    rims.extend(rim_of(card, [*x, *y, *w, *h]).into_iter().enumerate().map(|(n, line)| (key, n as u8, line, strength)));
                    for (n, rect) in backdrop_of(card).into_iter().enumerate() {
                        let key = key_of(&format!("backdrop{n}:{id}"));
                        self.weather.indicators.insert(key, Indicator { edges: 0, ..rule });
                        places.push(Place { key, kind: PlaceKind::Backdrop, rect, amount, focused, guard: None });
                    }
                }
                // 프로세스바는 지금 탭과 칸 몸을 한 덩어리로 감싼 윤곽을 돈다.
                if rule.edges != 0 {
                    let key = key_of(&format!("edge:{id}"));
                    self.weather.indicators.insert(key, Indicator { weather: None, ..rule });
                    places.push(Place { key, kind: PlaceKind::Outline, rect: card, amount: RainAmount::None, focused, guard: Some(outline_head(card, head)) });
                }
                places.truncate(gpu::MAX_PLACES);
                continue;
            }
            places.push(Place {
                key,
                kind: PlaceKind::Pane,
                rect: [*x, *y, *w, *h],
                amount,
                focused,
                guard: if focused && !showers { guard } else { None },
            });
        }
        if showers {
            for row in remote {
                if places.len() == gpu::MAX_PLACES { break; }
                let rule = s.indicator(row.phase);
                let amount = if rule.weather.is_some() { s.amount } else { RainAmount::None };
                if let Some(t) = row.done_until_ms {
                    self.weather.next_indicator_change = Some(self.weather.next_indicator_change.map_or(t, |cur| cur.min(t)));
                }
                if amount == RainAmount::None && rule.edges == 0 && !self.weather.showers.contains_key(&row.key) { continue; }
                self.weather.indicators.insert(row.key, rule);
                places.push(Place { key: row.key, kind: PlaceKind::Pane, rect: row.rect, amount, focused: false, guard: None });
            }
            self.weather.showers.retain(|key, _| places.iter().any(|p| p.key == *key));
            self.weather.places = places;
            self.weather.rim_lines = rims;
            self.weather.scale = scale;
            self.weather.win = win;
            let frame = self.weather.weather_step(v, self.cursor_px);
            return (!self.weather.showers.is_empty() || self.weather.indicators.values().any(|r| r.edges != 0)).then_some(frame);
        }
        let bg = model::background_amount(&s);
        let title = crate::title_h();
        let body_h = (win[1] - title - self.status_h()).max(0.0);
        let columns = [
            ("panel:sidebar", self.tab_strip_x(), self.tab_strip_w()),
            ("panel:files", self.file_tree_col_x(), self.file_tree_col_w()),
            ("panel:right", self.git_col_x(), self.git_col_w()),
        ];
        for (name, x, w) in columns {
            if w > 1.0 {
                places.push(Place { key: key_of(name), kind: PlaceKind::Panel, rect: [x, title, w, body_h], amount: bg, focused: false, guard: None });
            }
        }
        places.push(Place { key: key_of("bar:title"), kind: PlaceKind::Bar, rect: [0.0, 0.0, win[0], title], amount: bg, focused: false, guard: None });
        if self.status_h() > 0.0 {
            places.push(Place {
                key: key_of("bar:status"),
                kind: PlaceKind::Bar,
                rect: [0.0, win[1] - self.status_h(), win[0], self.status_h()],
                amount: bg,
                focused: false,
                guard: None,
            });
        }
        places.truncate(gpu::MAX_PLACES);
        self.weather.places = places;
        self.weather.scale = scale;
        self.weather.win = win;
        Some(self.weather.weather_step(v, self.cursor_px))
    }

    /// A frame from the last full frame's places, for redraws where only the weather moved.
    pub(crate) fn weather_frame_cached(&mut self) -> Option<gpu::Frame> {
        let v = self.weather.verdict();
        if !v.active || self.weather.places.is_empty() {
            return None;
        }
        Some(self.weather.weather_step(v, self.cursor_px))
    }

}

impl WeatherState {
    pub(crate) fn preview_animating(&mut self) -> bool {
        self.settings_preview.is_some() && self.verdict().moving
    }

    pub(crate) fn preview_frame(&mut self, preview: Option<SettingsPreview>, scale: f32, win: [f32; 2], cursor: (f32, f32)) -> Option<gpu::Frame> {
        self.settings_preview = preview;
        let preview = preview?;
        let v = self.verdict();
        if !v.active {
            self.showers.clear();
            return None;
        }
        let s = &self.settings;
        let showers = s.style == model::RainStyle::Showers;
        use model::WeatherTarget;
        let key = key_of("settings-weather-preview");
        let mut kind = PlaceKind::Pane;
        let amount = if showers {
            let rule = s.indicator(preview.phase);
            self.indicators.insert(key, rule);
            if rule.weather.is_some() { s.amount } else { RainAmount::None }
        } else if s.target == WeatherTarget::BackgroundOnly {
            kind = PlaceKind::Panel;
            s.amount
        } else {
            let over = if s.target == WeatherTarget::PickedOnly { PaneWeather::Picked } else { PaneWeather::Follow };
            model::pane_amount(&s, over, s.target != WeatherTarget::UnfocusedOnly, PaneMood::Busy)
        };
        self.places = vec![Place { key, kind, rect: preview.rect, amount, focused: true, guard: preview.popup }];
        // The sample is the only wet region on this settings page.
        self.showers.retain(|k, _| *k == key);
        self.scale = scale;
        self.win = win;
        Some(self.weather_step(v, cursor))
    }

    fn weather_step(&mut self, v: Verdict, cursor: (f32, f32)) -> gpu::Frame {
        let now = Instant::now();
        let dt = self.last.map_or(1.0 / 30.0, |l| (now - l).as_secs_f32()).clamp(0.0, 0.1);
        self.last = Some(now);
        let st = self;
        let s = st.settings.clone();
        let (scale, win) = (st.scale, st.win);
        if s.style == model::RainStyle::Showers {
            if v.moving {
                st.shower_time = (st.shower_time + dt) % 3600.0;
            }
            let accent = crate::theme::accent();
            let physical = |rect: [f32; 4]| rect.map(|n| n * scale);
            let [w, h] = win.map(|n| (n * scale).max(1.0));
            let mut regions = gpu::PlacesU::zeroed();
            regions.n = [st.places.len() as f32, accent[0] as f32 / 255.0, accent[1] as f32 / 255.0, accent[2] as f32 / 255.0];
            for (i, place) in st.places.iter().enumerate() {
                regions.rect[i] = physical(place.rect);
                regions.c[i] = place.guard.map_or([0.0; 4], physical);
                let rule = st.indicators.get(&place.key).copied().unwrap_or_default();
                regions.a[i][2] = rule.edges as f32;
                regions.b[i][1] = match place.kind {
                    PlaceKind::Bar => crate::theme::radius_sm(),
                    PlaceKind::Floor => -1.0,
                    PlaceKind::Backdrop => -2.0,
                    PlaceKind::Outline => -3.0,
                    _ => 0.0,
                };
                if place.amount != RainAmount::None {
                    st.showers.entry(place.key).or_insert(ShowerFade { condition: WeatherCondition::Rain, amount: place.amount, opacity: 0.0 });
                }
                if let Some(shower) = st.showers.get_mut(&place.key) {
                    if let Some(condition) = rule.weather { shower.condition = condition; }
                    let (material, variant) = shower.condition.material();
                    regions.a[i][0] = material;
                    regions.a[i][1] = variant;
                    shower.step(place.amount, dt, v.moving);
                    regions.a[i][3] = (place.key % 997) as f32;
                    regions.b[i][2] = strength_of(shower.amount);
                    regions.b[i][3] = shower.opacity;
                }
            }
            if v.moving {
                st.rim.step(dt, &st.rim_lines);
            }
            let inst: Vec<gpu::Inst> = st.rim.shown(&st.rim_lines).into_iter().filter_map(|bead| {
                let opacity = ((st.showers.get(&bead.key)?.opacity - 0.28) / 0.72).clamp(0.0, 1.0);
                Some(gpu::Inst {
                    pos: bead.ends[0], size: bead.ends[1],
                    extra: [bead.thick[0], bead.thick[1], bead.steep[0], bead.steep[1]], clip: [opacity, 0.0, 0.0, 0.0],
                })
            }).collect();
            st.showers.retain(|_, shower| shower.opacity > 0.0);
            return gpu::Frame {
                globals: gpu::Globals {
                    res: [w, h, 1.0 / w, 1.0 / h],
                    t: [st.shower_time, dt, scale, crate::theme::radius_md()],
                    rain: [if s.beads { 1.0 } else { 0.0 }, s.wind() * 0.68, 0.0, if v.moving { 1.0 } else { 0.0 }],
                    rip: st.settings_preview.and_then(|p| p.popup).map_or([0.0; 4], physical),
                },
                places: regions, buttons: gpu::ButtonsU::zeroed(), canvas: win,
                showers: true, rain: false, glass: false, ripple: false,
                ripple_dim: [8, 8], ripple_steps: 0, counts: [0; 4],
                boxes: Vec::new(), ripples: Vec::new(), inst,
            };
        }
        let background = if st.settings_preview.is_some() { RainAmount::None } else { model::background_amount(&s) };
        let amount_at = |p: [f32; 2], places: &[Place]| {
            places.iter().find(|pl| sim::inside(p, pl.rect)).map_or(background, |pl| pl.amount)
        };
        let spots: Vec<ButtonSpot> = if s.effects.buttons {
            st.spots
                .iter()
                .filter(|b| {
                    let c = [b.rect[0] + b.rect[2] * 0.5, b.rect[1] + b.rect[3] * 0.5];
                    amount_at(c, &st.places) != RainAmount::None
                })
                .copied()
                .collect()
        } else {
            Vec::new()
        };
        let ev = sim::Events { mouse: Some([cursor.0, cursor.1]), mouse_down: st.mouse_down };
        let places = st.places.clone();
        st.world.step(dt, &s, v.moving, &places, &spots, &ev, win);

        // -- to the GPU (physical px) --
        let (w, h) = (win[0] * scale, win[1] * scale);
        let px = |r: [f32; 4]| [r[0] * scale, r[1] * scale, r[2] * scale, r[3] * scale];
        let ripple_dim = [(win[0] / RIPPLE_TEXEL).ceil().max(8.0) as u32, (win[1] / RIPPLE_TEXEL).ceil().max(8.0) as u32];
        let mut speed = 0.7f32;
        let mut pu = gpu::PlacesU::zeroed();
        let bgl = sim::LEVEL[background.index()];
        pu.n = [places.len() as f32, if s.effects.streaks { bgl[0] } else { 0.0 }, bgl[1], 0.0];
        let mut any_streak = s.effects.streaks && bgl[0] > 0.01;
        let mut any_panel = false;
        let mut any_glass = false;
        for (i, p) in places.iter().enumerate() {
            let Some(ps) = st.world.places.get(&p.key) else { continue };
            let kind = match p.kind {
                PlaceKind::Pane => 0.0,
                PlaceKind::Panel => 1.0,
                PlaceKind::Bar | PlaceKind::Floor | PlaceKind::Backdrop | PlaceKind::Outline => 2.0,
            };
            let rewet = s.rewet_secs as f32;
            let mist = if s.effects.mist && p.kind == PlaceKind::Pane && p.amount != RainAmount::None { ps.mist_target(rewet) } else { 0.0 };
            let ripples = s.effects.ripples && p.kind == PlaceKind::Panel && p.amount != RainAmount::None;
            let damping = if ripples { if p.focused { 0.975 } else { 0.995 } } else { 0.0 };
            let streak = if s.effects.streaks { ps.cur[0] } else { 0.0 };
            speed = speed.max(ps.cur[2]);
            any_streak |= streak > 0.01;
            any_panel |= ripples;
            any_glass |= p.kind == PlaceKind::Pane && (mist > 0.0 || ps.pool > 1.0);
            pu.rect[i] = px(p.rect);
            pu.a[i] = [kind, mist, ps.pool_h() * scale, 0.0];
            pu.b[i] = [ps.wave * scale, damping, streak, ps.cur[1]];
            pu.c[i] = p.guard.map_or([0.0; 4], px);
        }
        if !st.world.ripples.is_empty() {
            st.ripple_tail = 8.0;
        }
        st.ripple_tail = (st.ripple_tail - dt).max(0.0);
        let ripple_on = s.effects.ripples && (any_panel || st.ripple_tail > 0.0);
        let mut ripple_steps = 0;
        if ripple_on && v.moving {
            st.ripple_acc = (st.ripple_acc + dt * RIPPLE_HZ).min(4.0);
            ripple_steps = st.ripple_acc.floor() as u32;
            st.ripple_acc -= ripple_steps as f32;
        }
        let ripples: Vec<[f32; 4]> = st
            .world
            .ripples
            .iter()
            .map(|d| [d[0] / RIPPLE_TEXEL, d[1] / RIPPLE_TEXEL, d[2] / RIPPLE_TEXEL, d[3]])
            .collect();

        let mut inst: Vec<gpu::Inst> = Vec::new();
        let rect_of = |k: u64| st.world.places.get(&k).map_or([0.0; 4], |p| p.rect);
        for d in st.world.drops.iter().take(gpu::MAX_INST / 2) {
            let sz = d.size();
            inst.push(gpu::Inst { pos: d.pos, size: sz, extra: [sz[0] / 100.0, 0.0, 0.0, 0.0], clip: rect_of(d.place) });
        }
        let n_drops = inst.len() as u32;
        for (at, size, k) in st.world.droplets.iter().take(gpu::MAX_INST / 4) {
            inst.push(gpu::Inst { pos: *at, size: [*size; 2], extra: [0.0; 4], clip: rect_of(*k) });
        }
        let n_droplets = inst.len() as u32 - n_drops;
        // Out of the rain: condensation and mist go with the water.
        for p in st.world.places.values().filter(|p| p.kind == PlaceKind::Pane && p.dry) {
            inst.push(gpu::Inst { pos: [p.rect[0], p.rect[1]], size: [p.rect[2], p.rect[3]], extra: [0.0; 4], clip: p.rect });
        }
        let n_dry = inst.len() as u32 - n_drops - n_droplets;
        if s.effects.mist {
            for p in st.world.places.values().filter(|p| p.kind == PlaceKind::Pane) {
                inst.push(gpu::Inst { pos: [p.rect[0], p.rect[1]], size: [p.rect[2], p.rect[3]], extra: [dt / MIST_TIME, 0.0, 0.0, 0.0], clip: p.rect });
            }
        }
        let n_mist = inst.len() as u32 - n_drops - n_droplets - n_dry;
        any_glass |= n_drops > 0 || n_droplets > 0;

        let mut bu = gpu::ButtonsU::zeroed();
        let mut boxes = Vec::new();
        let btns = &st.world.buttons;
        bu.n = [btns.len().min(gpu::MAX_BUTTONS) as f32, 0.0, 0.0, 0.0];
        for (i, b) in btns.iter().take(gpu::MAX_BUTTONS).enumerate() {
            bu.b[i] = [b.pos[0] * scale, b.pos[1] * scale, b.half[0] * scale, b.half[1] * scale];
            bu.s[i] = [b.hover, b.press, b.inflate, b.ring_t];
            let clip = places.iter().find(|pl| sim::inside(b.pos, pl.rect)).map_or([0.0, 0.0, win[0], win[1]], |pl| pl.rect);
            bu.c[i] = px(clip);
            bu.m[i] = [b.group as f32, 0.0, 0.0, 0.0];
        }
        for (g, k) in st.world.group_k.iter().take(gpu::MAX_ROWS).enumerate() {
            bu.k[g] = [k * scale, 0.0, 0.0, 0.0];
            let mut lo = [f32::MAX; 2];
            let mut hi = [f32::MIN; 2];
            for b in btns.iter().take(gpu::MAX_BUTTONS).filter(|b| b.group == g) {
                let ring = if (0.0..0.7).contains(&b.ring_t) { b.half[0].min(b.half[1]) + 52.0 } else { 0.0 };
                let reach = [(b.half[0] * 1.3 + 12.0).max(ring), (b.half[1] * 1.3 + 12.0).max(ring)];
                lo = [lo[0].min(b.pos[0] - reach[0]), lo[1].min(b.pos[1] - reach[1])];
                hi = [hi[0].max(b.pos[0] + reach[0]), hi[1].max(b.pos[1] + reach[1])];
            }
            if lo[0] < hi[0] {
                let (x0, y0) = ((lo[0] * scale).max(0.0), (lo[1] * scale).max(0.0));
                let (x1, y1) = ((hi[0] * scale).min(w), (hi[1] * scale).min(h));
                if x1 > x0 && y1 > y0 {
                    boxes.push(gpu::Inst { pos: [x0, y0], size: [x1 - x0, y1 - y0], ..Default::default() });
                }
            }
        }

        gpu::Frame {
            globals: gpu::Globals {
                res: [w, h, 1.0 / w.max(1.0), 1.0 / h.max(1.0)],
                t: [st.world.time % 3600.0, dt, scale, 0.0],
                rain: [speed, s.wind() * 0.45, 0.0, 0.0],
                rip: [w / ripple_dim[0] as f32, h / ripple_dim[1] as f32, 1.0 / ripple_dim[0] as f32, 1.0 / ripple_dim[1] as f32],
            },
            places: pu,
            buttons: bu,
            boxes,
            ripples,
            ripple_steps,
            ripple_dim,
            inst,
            counts: [n_drops, n_droplets, n_dry, n_mist],
            canvas: win,
            showers: false,
            rain: any_streak && v.moving,
            ripple: ripple_on,
            glass: any_glass && (s.effects.drops || s.effects.mist),
        }
    }
}

use bytemuck::Zeroable;

impl App {
    /// Nothing but the weather moved: redraw it over the last full frame.
    pub(crate) fn weather_only_frame(&mut self) {
        if !self.weather.settings.enabled || !self.weather_animating() {
            return;
        }
        // A pending capture wants a full frame, not a weather-only one.
        if self.gpu.as_ref().is_some_and(|g| g.capture_next.is_some()) {
            self.chrome_dirty = true;
            return;
        }
        let Some(f) = self.weather_frame_cached() else { return };
        let Some(g) = self.gpu.as_mut() else { return };
        let started = std::time::Instant::now();
        match g.render_weather_only(f) {
            Ok(true) => crate::frame_pace::drew(started),
            // No copy of the app frame yet (first frame, resize): take a full one.
            Ok(false) => {
                self.chrome_dirty = true;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            Err(e) => eprintln!("[weather] redraw: {e:?}"),
        }
    }
}

#[cfg(test)]
#[test]
fn work_rain_clears_and_resumes_from_its_current_opacity() {
    let mut fade = ShowerFade { condition: WeatherCondition::Rain, amount: RainAmount::Rain, opacity: 0.0 };
    fade.step(RainAmount::Rain, 0.35, true);
    assert_eq!(fade.opacity, 1.0);
    fade.step(RainAmount::None, 0.8, true);
    assert_eq!(fade.opacity, 0.5);
    assert_eq!(fade.amount, RainAmount::Rain);
    fade.step(RainAmount::Downpour, 0.09, true);
    assert!(fade.opacity > 0.5 && fade.opacity < 1.0);
    assert_eq!(fade.amount, RainAmount::Downpour);
    fade.step(RainAmount::None, 1.6, true);
    assert_eq!(fade.opacity, 0.0);
    fade.step(RainAmount::Rain, 0.0, false);
    assert_eq!(fade.opacity, 1.0);
    fade.step(RainAmount::None, 0.0, false);
    assert_eq!(fade.opacity, 0.0);
}

#[cfg(all(test, windows))]
mod tests {
    /// 투명 효과는 레지스트리를 우리가 직접 읽는다 — 키 경로·값 이름이 한 글자만 틀려도
    /// 「값 없음 = 켜짐」으로 떨어져 끈 사람에게도 비가 온다. reg.exe 가 읽은 값과 맞춘다.
    #[test]
    fn transparency_reads_the_value_the_settings_app_writes() {
        let out = std::process::Command::new("reg")
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "/v", "EnableTransparency"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let listed = text.lines().find(|line| line.contains("EnableTransparency"))
            .and_then(|line| line.split_whitespace().last())
            .and_then(|hex| u32::from_str_radix(hex.trim_start_matches("0x"), 16).ok());
        assert_eq!(super::enable_transparency(), listed, "{text}");
    }
}

#[cfg(test)]
mod floor_tests {
    use super::{FOOT, RIM, backdrop_of, outline_head, rain_floors, rim_of};

    #[test]
    fn rain_behind_the_panes_falls_beside_them_and_above_the_top_row() {
        let sides = |y: f32| [[241.0, y, 6.0, 400.0], [547.0, y, 6.0, 400.0]];
        let top = backdrop_of([247.0, 10.0, 300.0, 400.0]);
        assert_eq!(top[0], [241.0, 0.0, 312.0, 10.0], "칸 윗변에서 그친다");
        assert_eq!(top[1..], sides(10.0), "옆 틈은 칸 높이만큼이고 칸 밑으로는 안 내려간다");
        assert_eq!(backdrop_of([247.0, 420.0, 300.0, 400.0]), sides(420.0), "윗줄 칸이 비를 막는다");
    }

    #[test]
    fn water_gathers_only_where_the_outline_faces_up() {
        let card = [100.0, 50.0, 600.0, 400.0];
        let ledges = rim_of(card, [260.0, 51.0, 120.0, 36.0]);
        assert!(ledges.iter().all(|l| l.x0 > 100.0 && l.x1 < 700.0 && l.x0 < l.x1));
        assert_eq!(ledges.iter().map(|l| l.y).collect::<Vec<_>>(), [50.0 + RIM / 2.0, 87.0, 87.0, 450.0 - RIM], "탭 위, 그 양옆 밑선, 칸 안쪽 바닥");
    }

    #[test]
    fn the_bar_runs_around_the_active_tab_and_the_body() {
        let card = [100.0, 50.0, 600.0, 400.0];
        assert_eq!(outline_head(card, Some([260.0, 51.0, 120.0, 36.0])), [260.0, 87.0, -120.0, 0.0]);
        let [x, neck, w, _] = outline_head(card, None);
        assert!(x == 100.0 && w == -600.0 && neck > 50.0, "머리 없는 칸은 칸 전체를 돈다");
    }

    #[test]
    fn drops_never_cross_the_body_or_the_active_title() {
        let card = [100.0, 10.0, 600.0, 400.0];
        for hx in [100.0, 260.0] {
            let head = [hx, 11.0, 120.0, 36.0];
            let floors = rain_floors(card, head);
            assert_eq!(floors.len(), if hx == 100.0 { 3 } else { 4 });
            let (ground, eaves) = floors.split_last().unwrap();
            assert_eq!(ground[3], FOOT, "바닥에서 튄 물이 본문까지 올라왔다");
            assert_eq!(ground[1] + ground[3], card[1] + card[3] - RIM, "칸 안쪽 바닥에 닿는다");
            assert!(ground[0] > card[0] && ground[0] + ground[2] < card[0] + card[2]);
            for &[x, y, w, h] in eaves {
                assert!(y + h <= head[1] + head[3], "본문으로 내려왔다");
                assert!(x >= card[0] && x + w <= card[0] + card[2], "칸 밖으로 나갔다");
                let over_title = x < head[0] + head[2] && x + w > head[0];
                assert!(!over_title || y + h <= head[1], "지금 탭 제목 위로 지난다");
            }
        }
        assert_eq!(rain_floors(card, [100.0, 11.0, 600.0, 36.0]).len(), 2, "탭이 줄을 다 채우면 머리 위와 바닥만 남는다");
        assert_eq!(rain_floors([100.0, 420.0, 600.0, 400.0], [100.0, 421.0, 600.0, 36.0]).len(), 1, "아랫줄 칸 머리 위로는 비가 안 온다");
    }
}
