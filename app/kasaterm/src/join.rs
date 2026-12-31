//! 새 기기 허락의 앱 쪽(docs/device-join.md) — 누가 들어오려고 하면 위쪽 알림을 세우고, 설정 「연결 기기」의 줄을 짓는다.
//!
//! 허락은 여기 단추로만 된다. 소켓·CLI 에는 길을 두지 않는다 — 이 기기에서 도는 에이전트가 기기를 들일 수 있으면 허락이 아니다.

use std::collections::HashSet;
use std::sync::Mutex;

use kasa_device::roster::{self, Device, Phase, State};

use crate::update_card::{Action, Badge, Content};
use crate::{App, UserEvent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Allow(String),
    Refuse(String),
    /// 끊기 전에 한 번 묻는다. 같은 기기를 다시 누르면 접는다.
    AskCut(String),
    Cut(String),
}

/// 답한 기기와 알림에서 치운 기기 — 관문이 받는 동안에도 알림이 그대로 서 있으면 안 눌린 줄 안다.
static SETTLED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn settled<T>(with: impl FnOnce(&mut HashSet<String>) -> T) -> T {
    with(SETTLED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new))
}

/// 명단이 바뀔 때마다 화면을 깨우고, 허락을 기다리는 기기가 새로 생기면 다른 앱을 보고 있어도 알게 한다.
pub(crate) fn start(proxy: winit::event_loop::EventLoopProxy<UserEvent>) {
    let proxy = Mutex::new(proxy);
    let told = Mutex::new(HashSet::<String>::new());
    roster::on_change(move |state| {
        if let Ok(mut told) = told.lock() {
            for device in knocking(state) {
                if told.insert(device.device_id.clone()) {
                    crate::chrome::notify_desktop(&title(device), "내가 로그인한 기기면 카사텀에서 허락해 주세요", None, None, None);
                }
            }
        }
        if let Ok(proxy) = proxy.lock() { let _ = proxy.send_event(UserEvent::Roster); }
    });
}

/// 지금 문 앞에 선 기기 — 로그인했고 답을 기다린다. 이미 들어와 있는데 이 기기와 안 이어진 컴퓨터는 설정에서만 보인다.
fn knocking(state: &State) -> impl Iterator<Item = &Device> {
    state.asking().into_iter().filter(|device| device.waiting.is_some())
}

pub(crate) fn title(device: &Device) -> String {
    if device.waiting.is_some() {
        format!("「{}」 기기가 들어오려고 해요", device.name())
    } else {
        format!("「{}」 기기도 이 계정에 있어요", device.name())
    }
}

pub(crate) fn kind(device: &Device) -> &'static str {
    match device.kind.as_str() { "desktop" => "컴퓨터", "phone" => "폰·태블릿", _ => "앱" }
}

fn ago(at: u64, now: u64) -> String {
    match now.saturating_sub(at) / 60 {
        0 => "방금".into(),
        m if m < 60 => format!("{m}분 전"),
        m if m < 1440 => format!("{}시간 전", m / 60),
        m => format!("{}일 전", m / 1440),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(crate) fn detail(device: &Device) -> String {
    match device.waiting {
        Some(since) => format!("{} · {} 로그인", kind(device), ago(since, now())),
        None => "허락하면 주소 없이 서로 이어져요".into(),
    }
}

/// 명단에만 있는 폰의 상태 한 줄.
pub(crate) fn seen(device: &Device) -> String {
    if device.online { "연결됨".into() } else { format!("{} 연결됨", ago(device.last_seen, now())) }
}

/// 위쪽 알림에 세울 말과 그 기기 id.
pub(crate) fn notice() -> Option<(String, Content)> {
    let state = roster::state();
    let device = knocking(&state).find(|device| !settled(|set| set.contains(&device.device_id)))?;
    let content = Content {
        title: title(device),
        body: vec![format!("{} · 내가 로그인한 기기면 허락해 주세요", kind(device))],
        badge: if device.kind == "phone" { Badge::Phone } else { Badge::Computer },
        buttons: vec![("거절", Action::Join(false)), ("허락", Action::Join(true))],
        warn: false,
        disabled: false,
    };
    Some((device.device_id.clone(), content))
}

/// 이 기기가 허락을 기다리는 동안 설정에 세울 두 줄.
pub(crate) fn waiting(state: &State) -> Option<(&'static str, String)> {
    if state.phase != Phase::Waiting { return None; }
    let on: Vec<&str> = state.asked.iter().filter(|(_, online)| *online).map(|(name, _)| name.as_str()).collect();
    let asked = match (on.first(), state.asked.first()) {
        (Some(name), _) if on.len() > 1 => format!("{name} 외 {}대에 물어봤어요", on.len() - 1),
        (Some(name), _) => format!("{name}에 물어봤어요"),
        (None, Some((name, _))) => format!("{name}에서 카사텀을 켜 주세요"),
        (None, None) => String::new(),
    };
    Some(("로그인은 됐어요. 원래 쓰던 기기에서 「허락」을 눌러 주세요", asked))
}

impl App {
    /// 위쪽 알림의 답. 사람이 본 그 기기에만 답한다.
    pub(crate) fn join_answer(&mut self, allow: bool) {
        let Some(id) = self.join_asked.take() else { return };
        self.join_press(if allow { Press::Allow(id) } else { Press::Refuse(id) });
    }

    /// 알림만 치운다. 답은 설정 「연결 기기」에 남는다.
    pub(crate) fn join_later(&mut self) {
        if let Some(id) = self.join_asked.take() { settled(|set| set.insert(id)); }
        self.chrome_dirty = true;
    }

    pub(crate) fn join_press(&mut self, press: Press) {
        let (id, allow) = match press {
            Press::AskCut(id) => {
                self.join_cut = (self.join_cut.as_ref() != Some(&id)).then_some(id);
                self.chrome_dirty = true;
                self.settings_request_redraw();
                return;
            }
            Press::Allow(id) => (id, true),
            Press::Refuse(id) | Press::Cut(id) => (id, false),
        };
        self.join_cut = None;
        settled(|set| set.insert(id.clone()));
        let home = std::mem::take(&mut self.join_home) && allow;
        let home = roster::state().devices.iter().find(|device| home && device.device_id == id).and_then(Device::home_id);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let done = roster::decide(&id, allow);
            if done.is_err() { settled(|set| set.remove(&id)); }
            if let Err(why) = done.and_then(|()| home.map_or(Ok(()), |id| roster::choose_home(Some(id)))) {
                let _ = proxy.send_event(UserEvent::SocketToast(why));
            }
            let _ = proxy.send_event(UserEvent::Roster);
        });
        self.chrome_dirty = true;
        self.settings_request_redraw();
    }

    /// 검증 앱 — `KASATERM_JOIN_RIG_CUT=<기기 이름>|<초>` 이면 그 기기가 이어진 지 그만큼 뒤에 「끊기」를 누른다.
    fn join_rig_cut(&mut self) {
        thread_local! { static SINCE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }
        let Ok(wanted) = std::env::var("KASATERM_JOIN_RIG_CUT") else { return };
        let Some((name, secs)) = wanted.split_once('|').filter(|_| crate::verification_run()) else { return };
        let Some(id) = roster::state().devices.into_iter().find(|d| d.trusted && d.label == name).map(|d| d.device_id) else { SINCE.set(None); return };
        let since = SINCE.get().unwrap_or_else(std::time::Instant::now);
        SINCE.set(Some(since));
        let after = secs.parse().map_or(0.0, |secs: f32| secs);
        if self.join_cut.is_none() && since.elapsed().as_secs_f32() > after - 5.0 {
            self.settings_scene.device_open = Some(crate::render::pane_identity::device_name_rows().into_iter().find(|row| row.label == name).map_or_else(|| name.to_owned(), |row| row.id));
            self.join_press(Press::AskCut(id.clone()));
        }
        if since.elapsed().as_secs_f32() < after || settled(|set| set.contains(&format!("cut {id}"))) { return; }
        settled(|set| set.insert(format!("cut {id}")));
        eprintln!("[join-rig] {name} 끊기 누름");
        self.join_press(Press::Cut(id));
    }

    /// 검증 앱 — `KASATERM_JOIN_RIG_BUTTON=<단추 이름>` 이면 알림이 선 지 2.5초 뒤 그 단추를 누른다.
    pub(crate) fn join_rig(&mut self) {
        self.join_rig_cut();
        self.home_rig();
        thread_local! { static SINCE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }
        let Ok(wanted) = std::env::var("KASATERM_JOIN_RIG_BUTTON") else { return };
        if !crate::verification_run() { return; }
        if self.join_asked.is_none() { SINCE.set(None); return; }
        let since = SINCE.get().unwrap_or_else(std::time::Instant::now);
        SINCE.set(Some(since));
        if since.elapsed() < std::time::Duration::from_millis(2500) { return; }
        let Some((_, content)) = notice() else { return };
        if let Some(action) = crate::update_card::rig_choice(&content, Some(&wanted)) {
            eprintln!("[join-rig] {} · {wanted} 누름", content.title);
            self.update_card_act(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_device_says_whom_it_asked() {
        let state = |asked: &[(&str, bool)]| State { phase: Phase::Waiting, asked: asked.iter().map(|(n, on)| (n.to_string(), *on)).collect(), ..State::default() };
        let line = |asked: &[(&str, bool)]| waiting(&state(asked)).unwrap().1;
        assert_eq!(line(&[("회사 맥북", true)]), "회사 맥북에 물어봤어요");
        assert_eq!(line(&[("회사 맥북", true), ("맥미니", true), ("거실 PC", false)]), "회사 맥북 외 1대에 물어봤어요");
        assert_eq!(line(&[("회사 맥북", false)]), "회사 맥북에서 카사텀을 켜 주세요");
        assert!(waiting(&State::default()).is_none());
    }

    #[test]
    fn time_reads_in_the_largest_whole_unit() {
        assert_eq!([0, 59, 60, 3599, 3600, 90_000].map(|s| ago(1_000_000 - s, 1_000_000)), ["방금", "방금", "1분 전", "59분 전", "1시간 전", "1일 전"]);
    }
}
