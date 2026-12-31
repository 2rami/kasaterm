//! 새 버전 카드의 앱 쪽 — 업데이터가 알린 단계를 카드로 세우고(`update_card.rs`), 카드의 단추를 그 업데이터에 돌려준다.
//! 다시 켜면 끊길 일(일하는 창·저장 안 한 문서)은 준비된 카드가 늘 보여 준다 — 「다시 켜기」를 누르는 것이 그 확인이다.

use super::*;
use crate::update_card::{Action, Stage};

/// 쉬는 중에도 전경 프로세스가 이 이름이라, 명령 이름으로는 일하는지 못 가린다.
const HARNESSES: [&str; 3] = ["claude", "codex", "gemini"];

/// 다시 켜면 잃는 것 — 끊길 창 이름(첫 것만 부른다)과 저장 안 한 문서 수.
fn interrupts(busy: &[String], dirty_docs: usize) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(who) = busy.first() {
        parts.push(match busy.len() {
            1 => format!("일하는 창: {who}"),
            n => format!("일하는 창: {who} 외 {}개", n - 1),
        });
    }
    if dirty_docs > 0 {
        parts.push(format!("저장 안 한 문서 {dirty_docs}개"));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// 끊길 일을 다시 재는 주기 — 프로세스를 훑으니 프레임마다 하지 않는다.
const INTERRUPTS_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// 새 버전으로 다시 켠다는 표식 — 다음 실행이 「복원할까요」에서 멈추지 않고 칸·세션을 바로 되살린다.
/// 설정 파일 옆에 두어 격리 리그는 제 자리에만 쓴다.
fn relaunch_marker() -> Option<std::path::PathBuf> {
    Some(crate::socket::settings_file_path()?.with_file_name("update-relaunch"))
}

/// 표식이 이만큼 지났으면 새 버전 다시 켜기가 아니라 나중에 사람이 켠 것이다.
const RELAUNCH_MARKER_FRESH: std::time::Duration = std::time::Duration::from_secs(15 * 60);

pub(crate) fn mark_relaunch() -> Option<std::path::PathBuf> {
    let path = relaunch_marker()?;
    std::fs::write(&path, "").ok()?;
    Some(path)
}

/// 이번 실행이 새 버전 다시 켜기인가. 표식은 한 번 보면 걷는다.
pub(crate) fn relaunched_for_update() -> bool {
    let Some(path) = relaunch_marker() else { return false };
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|age| age < RELAUNCH_MARKER_FRESH);
    let _ = std::fs::remove_file(&path);
    fresh
}

/// 저절로 다시 켜도 되나 — 잰 적이 있고, 끊길 일도 막는 까닭(덮개·화면 잠)도 없고, 사람이 자리를 비웠다(`away`).
#[cfg(any(target_os = "macos", windows, test))]
fn quiet_enough(measured: bool, interrupts: Option<&str>, blocker: Option<&str>, away: bool) -> bool {
    measured && interrupts.is_none() && blocker.is_none() && away
}

/// 카사텀을 안 쓴 지 `UNUSED` 가 지났나. 창이 안 보이는 동안은 다른 앱을 만지고 있어도 안 쓰는 것이고, 창이 보이면 이 기기를
/// 아무도 안 만져야 한다. 다른 기기의 미러·폰으로 이 기기의 칸에 치는 것도 쓰는 것이다.
#[cfg(any(target_os = "macos", windows, test))]
fn away(hidden_for: Option<std::time::Duration>, hands_off: std::time::Duration, remote_off: Option<std::time::Duration>) -> bool {
    let long = |d: std::time::Duration| d >= crate::update_card::UNUSED;
    remote_off.is_none_or(long) && (hidden_for.is_some_and(long) || long(hands_off))
}

/// 이 기기의 자판·마우스를 마지막으로 만진 뒤 지난 시간. 검증 실행은 사람의 손을 보지 않고
/// `KASATERM_HANDS_OFF_PROBE=<초>` 로 정한다(없으면 0 — 리그가 사람이 쉬는 틈에 스스로 다시 켜지 않게).
#[cfg(any(target_os = "macos", windows))]
fn hands_off() -> std::time::Duration {
    if crate::verification_run() {
        let secs = std::env::var("KASATERM_HANDS_OFF_PROBE").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        return std::time::Duration::from_secs(secs);
    }
    untouched()
}

#[cfg(windows)]
fn untouched() -> std::time::Duration {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return std::time::Duration::ZERO;
    }
    // 두 값 모두 49.7일마다 0 으로 돌아가는 같은 32비트 시계다.
    std::time::Duration::from_millis(u64::from(unsafe { GetTickCount() }.wrapping_sub(last.dwTime)))
}

#[cfg(target_os = "macos")]
fn untouched() -> std::time::Duration {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }
    const HID_SYSTEM_STATE: i32 = 1;
    const ANY_INPUT: u32 = u32::MAX;
    let secs = unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, ANY_INPUT) };
    std::time::Duration::try_from_secs_f64(secs).unwrap_or_default()
}

/// 창이 화면에 보이나 — 내려 두었거나 숨겼으면 아니다. Windows 는 가려진 창을 알려 주지 않는다.
#[cfg(windows)]
fn on_screen(window: &winit::window::Window) -> bool {
    window.is_minimized() != Some(true) && window.is_visible() != Some(false)
}

/// 창이 화면에 보이나 — 가려짐·내림·다른 데스크톱·앱 숨김이면 아니다(NSWindow `occlusionState`).
#[cfg(target_os = "macos")]
fn on_screen(window: &winit::window::Window) -> bool {
    use objc2_app_kit::NSWindowOcclusionState;
    crate::webpane::ns_window_of(window).is_some_and(|w| w.occlusionState().contains(NSWindowOcclusionState::Visible))
}

impl App {
    /// 주 스레드 루프 턴마다(`about_to_wait`) — 업데이터 틱, 카드의 저절로 걷기·끊길 일 재기·리그 누르기.
    pub(crate) fn tick_update_notice(&mut self) {
        if self.lite {
            return;
        }
        self.share_rig();
        self.join_rig();
        self.share_rig_panel();
        #[cfg(target_os = "macos")]
        if let Some(updater) = self.sparkle_updater.as_ref() {
            crate::macos_sparkle::tick(updater);
        }
        crate::win_update::tick();
        crate::update_card::fake_tick();
        let now = std::time::Instant::now();
        let stage = crate::update_card::current();
        let was = self.update_card.stage.clone();
        if self.update_card.observe(stage.as_ref(), now) {
            crate::update_card::post(None);
        }
        if was != self.update_card.stage {
            self.chrome_dirty = true;
            // 진행 값만 바뀐 것은 같은 단계다 — 단계가 넘어갈 때만 남긴다.
            if was.as_ref().map(std::mem::discriminant) != self.update_card.stage.as_ref().map(std::mem::discriminant) {
                self.rig_update_shot();
            }
        }
        if matches!(stage, Some(Stage::Ready { .. } | Stage::RestartPending { .. }))
            && self.update_card.interrupts_at.is_none_or(|at| now.duration_since(at) >= INTERRUPTS_EVERY)
        {
            let what = self.update_interrupts_now();
            let blocker = self.update_relaunch_blocker().map(str::to_owned);
            if what != self.update_card.interrupts || blocker != self.update_card.blocker {
                self.chrome_dirty = true;
                self.settings_request_redraw();
            }
            crate::update_card::set_measured(what.clone(), blocker.clone());
            self.update_card.interrupts = what;
            self.update_card.blocker = blocker;
            self.update_card.interrupts_at = Some(now);
        }
        if crate::update_card::automatic() {
            self.update_on_its_own(stage.as_ref());
        }
        #[cfg(any(target_os = "macos", windows))]
        self.relaunch_when_away(stage.as_ref(), now);
        #[cfg(windows)]
        if crate::win_update::take_hurry() {
            self.update_card_act(Action::Relaunch);
        }
        // 받은 양은 업데이터 스레드가 바꾸니 보이는 동안 계속 다시 그린다.
        if matches!(stage, Some(Stage::Checking | Stage::Downloading { .. } | Stage::Preparing { .. } | Stage::Installing { .. })) {
            self.chrome_dirty = true;
        }
        self.rig_update_press(now);
        self.rig_update_row_press();
    }

    fn update_on_its_own(&mut self, stage: Option<&Stage>) {
        if let Some(Stage::Found { version, .. }) = stage {
            if self.update_card.fetched_on_its_own.as_deref() != Some(version.as_str()) {
                self.update_card.fetched_on_its_own = Some(version.clone());
                self.update_card_act(Action::Download);
            }
        }
    }

    /// 창이 하나도 안 보이나 — 본창·별도창·설정 창 모두. 검증 실행은 `KASATERM_SIGHT_PROBE=hidden|shown` 으로 정한다.
    #[cfg(any(target_os = "macos", windows))]
    fn windows_out_of_sight(&self) -> bool {
        if crate::verification_run() {
            match std::env::var("KASATERM_SIGHT_PROBE").as_deref() {
                Ok("hidden") => return true,
                Ok("shown") => return false,
                _ => {}
            }
        }
        let Some(main) = self.window.as_ref() else { return true };
        if !(self.window_occluded || main.is_minimized() == Some(true) || main.is_visible() == Some(false)) {
            return false;
        }
        !self.aux.windows.iter().any(|a| on_screen(&a.window)) && !self.settings_paint_window().is_some_and(on_screen)
    }

    /// 받은 버전으로 저절로 다시 켠다 — 「내 기기」이거나 그 버전에 「쉴 때 다시 켜기」를 고른 때, 사람이 자리를 비웠고 끊길 일·
    /// 막는 까닭이 없으면. 끊길 일 때문에 못 켰으면 알림이 사람이 돌아왔을 때 무엇이 끊기는지 묻는다. Windows 는 먼저 화면 서비스가
    /// 깔고(`RestartPending`), 그동안 사람이 돌아왔으면 다시 자리를 비울 때까지 다시 켜기를 미룬다.
    #[cfg(any(target_os = "macos", windows))]
    fn relaunch_when_away(&mut self, stage: Option<&Stage>, now: std::time::Instant) {
        let wanted = match stage {
            Some(Stage::Ready { version }) => crate::update_card::automatic() || crate::update_card::relaunch_when_idle().as_ref() == Some(version),
            Some(Stage::RestartPending { .. }) => cfg!(windows),
            Some(Stage::Installing { .. }) if cfg!(windows) => return,
            _ => {
                self.update_card.hidden_since = None;
                return;
            }
        };
        if !wanted || !crate::update_card::unattended() {
            return;
        }
        let hidden_for = if self.windows_out_of_sight() {
            Some(now.saturating_duration_since(*self.update_card.hidden_since.get_or_insert(now)))
        } else {
            self.update_card.hidden_since = None;
            None
        };
        let away = away(hidden_for, hands_off(), kasa_http::since_remote_typing());
        if quiet_enough(self.update_card.interrupts_at.is_some(), self.update_card.interrupts.as_deref(), self.update_card.blocker.as_deref(), away) {
            self.relaunch_if_still_quiet(if hidden_for.is_some() { "창이 안 보인 지 오래라" } else { "손을 뗀 지 오래라" });
        } else if self.update_card.interrupts.is_some() && away {
            crate::update_card::set_missed(true);
        }
    }

    /// 2초 전에 잰 값이 그사이 바뀌었을 수 있다 — 원격 입력이나 막 시작한 명령. 누르기 직전에 한 번 더 잰다.
    #[cfg(any(target_os = "macos", windows))]
    fn relaunch_if_still_quiet(&mut self, why: &str) {
        self.collab.hub.refresh_from_gui();
        if self.update_interrupts_now().is_none() && self.update_relaunch_blocker().is_none() {
            eprintln!("[update] {why} 다시 켜기");
            #[cfg(windows)]
            crate::win_update::by_itself();
            self.update_card_act(Action::Relaunch);
        }
    }

    /// 저절로 다시 켜지 않는 까닭 — 덮개가 닫혔거나 화면이 잠들었다(그 사이 다시 켠 앱은 그릴 화면이 없어 열었을 때 칸이 멈춰 보인다).
    /// 전체 화면은 막지 않는다 — 전체 화면이던 본창은 다시 켠 뒤 전체 화면으로 돌아온다(`window.json` 의 `fullscreen`).
    pub(crate) fn update_relaunch_blocker(&self) -> Option<&'static str> {
        #[cfg(target_os = "macos")]
        if crate::lid::screen_away() {
            return Some("덮개가 닫혔거나 화면이 잠들어 있어요");
        }
        None
    }

    pub(crate) fn update_deadline(&self) -> Option<std::time::Instant> {
        #[cfg(target_os = "macos")]
        {
            let probe = self.sparkle_updater.as_ref().and_then(crate::macos_sparkle::Updater::next_probe);
            // 준비된 버전을 기다리는 동안은 가려진 창도 2초마다 깨어 창이 안 보이는지·끊길 일을 다시 잰다.
            let waiting = match crate::update_card::current() {
                Some(Stage::Ready { version }) => crate::update_card::automatic()
                    || crate::update_card::relaunch_when_idle().as_ref() == Some(&version),
                _ => false,
            };
            if waiting {
                let retry = std::time::Instant::now() + INTERRUPTS_EVERY;
                return Some(probe.map_or(retry, |probe| probe.min(retry)));
            }
            probe
        }
        // 받기·설치는 다른 스레드가 하고, 쉴 때는 앱 밖의 일이라 잠든 루프를 깨울 것이 없다. 내려 둔 창은 그리기로도 안 깬다.
        #[cfg(windows)]
        {
            let every = match crate::update_card::current() {
                Some(Stage::Downloading { .. } | Stage::Installing { .. }) => std::time::Duration::from_secs(1),
                Some(Stage::Ready { .. } | Stage::RestartPending { .. }) if crate::update_card::unattended() => INTERRUPTS_EVERY,
                _ => return None,
            };
            Some(std::time::Instant::now() + every)
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        None
    }

    /// 카드의 단추.
    pub(crate) fn update_card_act(&mut self, action: Action) {
        self.chrome_dirty = true;
        self.settings_request_redraw();
        match action {
            Action::Join(allow) => {
                self.join_answer(allow);
                return;
            }
            Action::Home(choose) => {
                self.home_answer(choose);
                return;
            }
            Action::Share(consent) => {
                self.share_consent(consent);
                return;
            }
            // 묻는 알림을 치우는 것은 거절이다 — 폰이 답 없이 기다리지 않게.
            Action::Dismiss if self.share_asked.is_some() => {
                self.share_consent(crate::share::Consent::Refuse);
                return;
            }
            Action::Dismiss if self.join_asked.is_some() => {
                self.join_later();
                return;
            }
            Action::Dismiss if self.home_asked => {
                self.home_answer(false);
                return;
            }
            Action::Dismiss => {
                match crate::update_card::current() {
                    // 찾은 버전을 숨기면 「나중에」 — 업데이터가 다음 확인 때 다시 묻는다.
                    Some(Stage::Found { .. }) => self.update_card_act(Action::Later),
                    Some(Stage::Latest | Stage::Installed { .. } | Stage::Failed { .. }) | None => crate::update_card::post(None),
                    // 준비된 버전은 그대로 둔다 — 저절로 다시 켜기·설정 줄의 단추는 살아 있다.
                    Some(stage) => crate::update_card::dismiss(&stage),
                }
                return;
            }
            Action::Close => {
                crate::update_card::post(None);
                return;
            }
            Action::Check => {
                self.check_for_updates_now();
                return;
            }
            Action::RelaunchWhenIdle => {
                if let Some(Stage::Ready { version }) = crate::update_card::current() {
                    crate::update_card::set_relaunch_when_idle(Some(version));
                    // 고른 그 자리에서 다시 잰다 — 2초 박자를 기다리면 카드가 옛 사정을 말한다.
                    self.update_card.interrupts_at = None;
                }
                return;
            }
            Action::StopWaiting => {
                crate::update_card::set_relaunch_when_idle(None);
                return;
            }
            _ => {}
        }
        #[cfg(target_os = "macos")]
        if self.sparkle_updater.is_some() {
            crate::macos_sparkle::respond(action);
            return;
        }
        if action == Action::Relaunch {
            let _ = mark_relaunch();
        }
        if crate::win_update::available() {
            crate::win_update::respond(action, &self.proxy);
            return;
        }
        crate::update_card::fake_respond(action);
    }

    /// 업데이트 리그 — 단계가 바뀔 때마다 앱 화면을 남긴다(`KASATERM_UPDATE_RIG_SHOTS`).
    fn rig_update_shot(&mut self) {
        if !crate::verification_run() && std::env::var_os("KASATERM_UPDATE_RIG_FEED").is_none() {
            return;
        }
        let Some(dir) = std::env::var_os("KASATERM_UPDATE_RIG_SHOTS").map(std::path::PathBuf::from) else { return };
        if self.update_card.stage.is_none() {
            return;
        }
        self.update_card.shots += 1;
        let path = dir.join(format!("{:03}-card.png", self.update_card.shots));
        self.pending_capture.push((std::time::Instant::now() + std::time::Duration::from_millis(400), path.display().to_string()));
    }

    /// 업데이트 리그 — 단계가 `KASATERM_UPDATE_RIG_PRESS_MS` 만큼 그대로면 주 단추(또는 `KASATERM_UPDATE_RIG_BUTTON`)를 누른다.
    fn rig_update_press(&mut self, now: std::time::Instant) {
        if !crate::verification_run() && std::env::var_os("KASATERM_UPDATE_RIG_FEED").is_none() {
            return;
        }
        let Some(after) = std::env::var("KASATERM_UPDATE_RIG_PRESS_MS").ok().and_then(|v| v.parse().ok()).map(std::time::Duration::from_millis) else { return };
        let (Some(stage), Some(since)) = (self.update_card.stage.clone(), self.update_card.since) else { return };
        if self.update_card.pressed || now.duration_since(since) < after {
            return;
        }
        let facts = self.update_card.facts();
        let Some(content) = crate::update_card::notice_content(&stage, &facts, crate::update_card::asked(), crate::update_card::dismissed(&stage))
            .or_else(|| crate::update_card::asked().then(|| crate::update_card::content(&stage, &facts))) else { return };
        let wanted = std::env::var("KASATERM_UPDATE_RIG_BUTTON").ok();
        if let Some(action) = crate::update_card::rig_choice(&content, wanted.as_deref()) {
            self.update_card.pressed = true;
            eprintln!("[update-rig] 카드 {:?} 누름", action);
            crate::update_card::set_asked();
            self.update_card_act(action);
        }
    }

    /// 업데이트 리그 — `KASATERM_UPDATE_ROW_PRESS="1500:check,4000:download"` 면 켠 뒤 그 시각(ms)에 설정 「앱 일반」 새 버전 줄의
    /// 그 단추를 그린 자리 가운데로 누른다(사람 클릭과 같은 길). 단추가 아직 없으면 생길 때까지 기다린다.
    fn rig_update_row_press(&mut self) {
        thread_local! {
            static STEPS: std::cell::RefCell<Option<(std::time::Instant, Vec<(u64, Action)>)>> = const { std::cell::RefCell::new(None) };
        }
        if !crate::verification_run() {
            return;
        }
        let due = STEPS.with(|steps| {
            let mut steps = steps.borrow_mut();
            let (start, list) = steps.get_or_insert_with(|| {
                let plan = std::env::var("KASATERM_UPDATE_ROW_PRESS").unwrap_or_default();
                (std::time::Instant::now(), plan.split(',').filter_map(rig_row_step).collect())
            });
            let elapsed = start.elapsed().as_millis() as u64;
            list.first().filter(|(at, _)| elapsed >= *at).map(|(_, action)| *action)
        });
        let Some(action) = due else { return };
        let target = crate::native_settings::Target::Setting(crate::SettingsAction::Update(action));
        let Some((x, y, w, h)) = self.settings_scene.hits().iter().find(|hit| hit.target == target).map(|hit| hit.rect) else { return };
        eprintln!("[update-rig] 설정 줄 {action:?} 누름");
        self.native_settings_click(x + w * 0.5, y + h * 0.5);
        STEPS.with(|steps| {
            if let Some((_, list)) = steps.borrow_mut().as_mut() {
                list.remove(0);
            }
        });
    }

    /// 지금 다시 켜면 잃는 것. 준비된 카드가 같은 답을 쓴다.
    pub(crate) fn update_interrupts_now(&self) -> Option<String> {
        interrupts(&self.update_interrupted_panes(), self.dirty_docs(&crate::PendingClose::Window).len())
    }

    /// 다시 켜면 끊길 창. 학생은 상태(일함·사람 기다림)로, 학생이 아닌 창은 도는 명령으로 본다.
    /// `restart_facts` 는 상태가 잡힌 셸을 학생으로 쳐 그 안의 명령을 안 본다 — 빌드가 도는 셸을
    /// 놓친 채 다시 켜면 그 빌드가 끊긴다. 앱 밖 프로세스가 쥔 셸(`pty_holder`)과 다른 기기 칸의 거울은 다시 켜도 그대로
    /// 돌아 세지 않는다 — 거울을 세던 때는 다른 기기의 캐릭터가 일하는 동안 저절로 다시 켜기가 막혔다.
    fn update_interrupted_panes(&self) -> Vec<String> {
        let mut ids: Vec<&String> = self.pty.keys().collect();
        ids.sort();
        let mut busy = Vec::new();
        if self.restore_progress.is_some() || self.restore_applying.is_some() || !self.pending_restores.is_empty() {
            busy.push("세션 복원 중".into());
        }
        for id in ids {
            if self.outlives_app(id) || kasa_remote::remote::is_remote_pane(id) {
                continue;
            }
            let resolved = self.collab.hub.resolved(id);
            if resolved.is_some_and(|r| r.state.is_busy() || r.state.needs_you() || r.bg_active || !r.questions.is_empty()) {
                busy.push(self.pane_character_if_known(id).unwrap_or_else(|| id.to_string()));
            } else if let Some(name) = self.pid_busy(id).filter(|n| !HARNESSES.iter().any(|h| n.ends_with(h))) {
                busy.push(name);
            }
        }
        busy
    }
}

fn rig_row_step(step: &str) -> Option<(u64, Action)> {
    let (at, name) = step.trim().split_once(':')?;
    let action = match name {
        "check" => Action::Check,
        "download" => Action::Download,
        "later" => Action::Later,
        "skip" => Action::Skip,
        "cancel" => Action::Cancel,
        "relaunch" => Action::Relaunch,
        "idle" => Action::RelaunchWhenIdle,
        "stop" => Action::StopWaiting,
        "close" => Action::Close,
        _ => return None,
    };
    Some((at.parse().ok()?, action))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_relaunches_on_its_own_only_when_the_person_is_away_and_nothing_breaks() {
        use std::time::Duration;
        assert!(quiet_enough(true, None, None, true));
        assert!(!quiet_enough(false, None, None, true), "끊길 일을 아직 안 쟀다");
        assert!(!quiet_enough(true, Some("일하는 창: 학생"), None, true));
        assert!(!quiet_enough(true, None, Some("덮개가 닫혔거나 화면이 잠들어 있어요"), true));
        assert!(!quiet_enough(true, None, None, false));
        let (long, short) = (crate::update_card::UNUSED, crate::update_card::UNUSED - Duration::from_secs(1));
        assert!(away(Some(long), Duration::ZERO, None), "창이 안 보인 지 오래면 다른 앱을 쓰고 있어도 된다");
        assert!(!away(Some(short), Duration::ZERO, None), "잠깐 다른 앱을 본 것");
        assert!(!away(None, short, None), "창이 보이고 방금까지 손이 닿았다");
        assert!(away(None, long, None), "창이 보여도 오래 아무도 안 만졌다");
        assert!(!away(Some(long), long, Some(short)), "다른 기기에서 치고 있다");
        assert!(away(None, long, Some(long)));
    }

    #[test]
    fn restart_warning_preserves_running_work_and_unsaved_documents() {
        assert_eq!(interrupts(&[], 0), None);
        assert_eq!(interrupts(&["학생".into()], 0).as_deref(), Some("일하는 창: 학생"));
        assert_eq!(interrupts(&["cargo".into(), "학생".into()], 2).as_deref(),
            Some("일하는 창: cargo 외 1개, 저장 안 한 문서 2개"));
    }
}
