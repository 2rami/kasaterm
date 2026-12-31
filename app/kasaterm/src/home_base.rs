//! 본진 고르기의 앱 쪽(`docs/home-base.md`) — 설정 「연결 기기」의 본진 줄과 고르는 판, 처음 한 번 권하는 위쪽 알림.
//!
//! 재는 것은 기기마다 제 몫(`kasa_device::kasanet::fit`)이고 여기는 모아 보여 준다. 고르는 길은 여기 단추뿐이다.

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use kasa_device::kasanet::fit::Power;
use kasa_device::roster::{self, Candidate, NodeId, Phase, State};

use crate::update_card::{Action, Badge, Content};
use crate::{App, UserEvent};

pub(crate) const TITLE: &str = "본진";
/// 본진이 무엇을 볼 수 있는지 — 고르는 자리에 늘 보인다.
pub(crate) const PRIVACY: &str = "본진은 전해 주기만 해요. 화면 내용은 못 봐요";
const ASKED_KEY: &str = "home_base_asked";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Open,
    Pick(NodeId),
    /// 켜져 있는지와 밖에서 닿는지를 다시 묻는다.
    Again,
    Use,
    /// 본진을 두지 않는다.
    Stop,
    Close,
    /// 새 기기를 허락하면서 본진으로도 삼는다. 다시 누르면 거둔다.
    WithJoin,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub id: NodeId,
    /// 색과 아이콘을 찾는 이름.
    pub label: String,
    pub name: String,
    pub note: String,
    pub usable: bool,
    pub picked: bool,
    /// 가장 나은 것 하나.
    pub best: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub choices: Vec<Choice>,
    /// 지금 본진이 있다.
    pub chosen: bool,
}

impl View {
    fn of(state: &State, picked: Option<NodeId>) -> Self {
        let list = state.candidates();
        let best = list.first().filter(|c| c.usable()).map(|c| c.id);
        let picked = picked.or(state.home).filter(|id| list.iter().any(|c| c.id == *id && (c.usable() || c.chosen))).or(best);
        let choices = list.iter().map(|c| Choice {
            id: c.id, label: c.name.clone(), name: shown(c), note: note(c), usable: c.usable(), picked: picked == Some(c.id), best: best == Some(c.id),
        }).collect();
        Self { choices, chosen: state.home.is_some() }
    }

    pub(crate) fn title(&self) -> &'static str {
        "본진 고르기"
    }

    pub(crate) fn note(&self) -> &'static str {
        "늘 켜 두는 컴퓨터를 골라요. 두 기기가 바로 안 이어지면 거기를 거쳐 이어져요."
    }

    /// 왼쪽부터 선 단추와 누를 수 있는지. 마지막이 주 단추다.
    pub(crate) fn buttons(&self) -> Vec<(&'static str, Press, bool)> {
        let mut buttons = vec![(if self.chosen { "취소" } else { "나중에" }, Press::Close, true)];
        if self.chosen {
            buttons.push(("본진 안 쓰기", Press::Stop, true));
        }
        buttons.push(("다시 재기", Press::Again, true));
        buttons.push(("본진으로 하기", Press::Use, self.choices.iter().any(|c| c.picked && c.usable)));
        buttons
    }
}

fn shown(candidate: &Candidate) -> String {
    if candidate.current { "이 컴퓨터".into() } else { crate::render::pane_identity::device_name(&candidate.name) }
}

/// 켜져 있는 형편과 밖에서 닿는지 한 줄.
pub(crate) fn note(candidate: &Candidate) -> String {
    if !candidate.online && !candidate.linked {
        return "지금 꺼져 있어요".into();
    }
    let Some(fit) = candidate.fit else {
        return if candidate.linked { "카사텀을 업데이트하면 쓸 수 있어요" } else { "여기서 바로 안 닿아요" }.into();
    };
    let power = match fit.power {
        Power::Always => "늘 켜짐",
        Power::Lid => "덮으면 꺼져요",
        Power::Battery => "전원이 안 꽂혀 있어요",
        Power::Unknown => "",
    };
    let reach = match fit.reach {
        Some(true) => "밖에서 닿음",
        Some(false) => "밖에서 안 닿아요",
        None => "밖에서 닿는지 아직 몰라요",
    };
    [power, reach].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// 설정에 세울 본진 한 줄 — (이름, 설명, 단추, 주의인가, 고른 컴퓨터의 이름). 고를 것이 없으면 줄도 없다.
pub(crate) fn row(state: &State) -> Option<(String, String, &'static str, bool, Option<String>)> {
    if state.phase != Phase::Member || !state.homes {
        return None;
    }
    let list = state.candidates();
    if let Some(home) = list.iter().find(|c| c.chosen) {
        let bad = !home.usable();
        return Some((shown(home), note(home), "바꾸기…", bad, Some(home.name.clone())));
    }
    (list.len() > 1).then(|| ("아직 안 골랐어요".into(), "두 기기가 바로 안 이어질 때 거쳐 갈 컴퓨터예요".into(), "본진 고르기…", false, None))
}

/// 0 아직 안 읽음 · 1 안 물었다 · 2 물었다.
static ASKED: AtomicU8 = AtomicU8::new(0);

fn asked() -> bool {
    match ASKED.load(Ordering::Relaxed) {
        0 => {
            let done = crate::socket::read_settings().get(ASKED_KEY).and_then(|v| v.as_bool()).unwrap_or(false);
            ASKED.store(if done { 2 } else { 1 }, Ordering::Relaxed);
            done
        }
        v => v == 2,
    }
}

/// 처음 한 번 — 컴퓨터가 둘 넘게 이어졌는데 본진이 없을 때.
pub(crate) fn notice() -> Option<Content> {
    if asked() {
        return None;
    }
    let state = roster::state();
    if state.phase != Phase::Member || !state.homes || state.home.is_some() || !state.candidates().iter().any(|c| c.usable() && !c.current) {
        return None;
    }
    Some(Content {
        title: "본진을 골라 볼까요?".into(),
        body: vec!["늘 켜 두는 컴퓨터를 거쳐 밖에서도 이어져요".into()],
        badge: Badge::Computer,
        buttons: vec![("괜찮아요", Action::Home(false)), ("본진 고르기", Action::Home(true))],
        warn: false,
        disabled: false,
    })
}

impl App {
    /// 위쪽 알림의 답. 한 번 답하면 다시 권하지 않는다.
    pub(crate) fn home_answer(&mut self, choose: bool) {
        ASKED.store(2, Ordering::Relaxed);
        let _ = crate::socket::write_settings_patch_atomic(&[(ASKED_KEY, serde_json::json!(true))]);
        if choose {
            let _ = self.proxy.send_event(UserEvent::OpenSettings(Some(crate::SettingsCat::Machines), Some(crate::SettingsAction::Home(Press::Open))));
        }
        self.chrome_dirty = true;
    }

    pub(crate) fn home_view(&self) -> Option<View> {
        let picked = self.home_pick?;
        Some(View::of(&roster::state(), picked))
    }

    pub(crate) fn home_press(&mut self, press: Press) {
        match press {
            Press::Open => {
                self.home_pick = Some(None);
                self.home_measure();
            }
            Press::Again => self.home_measure(),
            Press::Pick(id) => self.home_pick = Some(Some(id)),
            Press::Use => {
                let picked = self.home_view().and_then(|view| view.choices.into_iter().find(|c| c.picked && c.usable)).map(|c| c.id);
                self.home_pick = None;
                if picked.is_some() && picked != roster::state().home { self.home_choose(picked); }
            }
            Press::Stop => {
                self.home_pick = None;
                self.home_choose(None);
            }
            Press::Close => self.home_pick = None,
            Press::WithJoin => self.join_home = !self.join_home,
        }
        self.chrome_dirty = true;
        self.settings_request_redraw();
    }

    /// 검증 앱 — `KASATERM_HOME_RIG=<이름>|<초>` 이면 그 컴퓨터가 고를 만해지고 그만큼 뒤에 고르는 판을 열어 본진으로 삼는다.
    pub(crate) fn home_rig(&mut self) {
        thread_local! { static STEP: std::cell::Cell<(u8, Option<std::time::Instant>)> = const { std::cell::Cell::new((0, None)) }; }
        let Ok(wanted) = std::env::var("KASATERM_HOME_RIG") else { return };
        let Some((name, secs)) = wanted.split_once('|').filter(|_| crate::verification_run()) else { return };
        let (step, since) = STEP.get();
        if step > 1 { return; }
        let Some(target) = roster::state().candidates().into_iter().find(|c| c.name == name && c.usable()).map(|c| c.id) else { return };
        let since = since.unwrap_or_else(std::time::Instant::now);
        STEP.set((step, Some(since)));
        let wait = secs.parse().map_or(0.0, |secs: f32| secs);
        if step == 0 && since.elapsed().as_secs_f32() >= wait {
            self.home_answer(true);
            STEP.set((1, Some(since)));
        } else if step == 1 && since.elapsed().as_secs_f32() >= wait + 8.0 {
            self.home_press(Press::Pick(target));
            self.home_press(Press::Use);
            eprintln!("[home-rig] {name} 본진으로 누름");
            STEP.set((2, None));
        }
    }

    fn home_choose(&self, id: Option<NodeId>) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if let Err(why) = roster::choose_home(id) {
                let _ = proxy.send_event(UserEvent::SocketToast(why));
            }
            let _ = proxy.send_event(UserEvent::Roster);
        });
    }

    /// 기기마다 다시 재게 하고, 답이 오는 동안 화면을 두 번 깨운다.
    fn home_measure(&self) {
        kasa_device::kasanet::fit::again();
        kasa_device::machines::poke();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            for wait in [1, 4] {
                std::thread::sleep(Duration::from_secs(wait));
                let _ = proxy.send_event(UserEvent::Roster);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_device::kasanet::fit::Fit;

    fn id() -> NodeId {
        "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6".parse().unwrap()
    }

    fn candidate(name: &str, online: bool, fit: Option<Fit>) -> Candidate {
        Candidate { id: id(), name: name.into(), current: false, online, linked: online, fit, chosen: false }
    }

    #[test]
    fn each_computer_says_why_it_can_or_cannot_be_home() {
        let line = |online, power, reach| note(&candidate("집 맥북", online, Some(Fit { power, reach })));
        assert_eq!(line(true, Power::Always, Some(true)), "늘 켜짐 · 밖에서 닿음");
        assert_eq!(line(true, Power::Lid, None), "덮으면 꺼져요 · 밖에서 닿는지 아직 몰라요");
        assert_eq!(line(true, Power::Unknown, Some(false)), "밖에서 안 닿아요");
        assert_eq!(line(false, Power::Always, Some(true)), "지금 꺼져 있어요");
        assert_eq!(note(&candidate("옛 PC", true, None)), "카사텀을 업데이트하면 쓸 수 있어요");
        assert_eq!(note(&Candidate { linked: false, ..candidate("먼 PC", true, None) }), "여기서 바로 안 닿아요", "못 물어본 것을 옛 버전이라고 하지 않는다");
    }

    #[test]
    fn stopping_is_offered_only_while_there_is_a_home() {
        let choice = Choice { id: id(), label: String::new(), name: "집 맥북".into(), note: String::new(), usable: true, picked: true, best: true };
        let labels = |view: &View| view.buttons().into_iter().map(|(label, _, on)| (label, on)).collect::<Vec<_>>();
        let mut view = View { choices: vec![choice], chosen: false };
        assert_eq!(labels(&view), [("나중에", true), ("다시 재기", true), ("본진으로 하기", true)]);
        view.chosen = true;
        assert_eq!(labels(&view)[1], ("본진 안 쓰기", true));
        view.choices[0].usable = false;
        assert_eq!(labels(&view).last(), Some(&("본진으로 하기", false)), "꺼진 컴퓨터는 고를 수 없다");
    }
}
