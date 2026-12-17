//! 프레임을 화면 주사율보다 자주 내지 않는다.
//!
//! PTY 출력이 오면 그 자리에서 그린다(`handler.rs` `user_event` 끝 — 메아리가 한 바퀴 늦지
//! 않게). 창이 많아 출력이 초당 수백 번 오면 그림도 수백 장이 되는데, 화면은 주사율만큼만
//! 받아 가므로 남는 그림은 CAMetalLayer 가 다음 그림판을 내줄 때까지 메인 스레드를 재운다.
//! 창 26개 리그에서 메인 스레드 시간의 31%가 그 대기였고, 그동안 클릭은 줄 서서 기다렸다
//! (2026-10-07 실측, 「창이 많으면 누를 때 멈칫한다」).
//!
//! 그래서 직전 그림이 한 주기 안이면 이번 것은 주기 끝으로 미뤄 한 장으로 합친다. 미룬 그림은
//! 따로 깨워 반드시 그린다 — 출력이 거기서 끊겨도 마지막 화면이 낡은 채 남지 않게.
//!
//! 사람이 기다리는 그림(방금 키를 보낸 칸의 새 화면·조합 중 글자)은 미루지 않는다. 바쁜 거울이
//! 여럿이면 직전 그림이 거의 늘 한 주기 안이라 메아리가 담긴 그림의 절반쯤이 미뤄졌다 — 거울 15칸 중
//! 3칸이 바쁜 리그에서 받음→그림 시작 p90 4.4→0.8ms, 조합 글자 이벤트→그림 p90 4→0.2ms(2026-11-18).
//! 키 몇 번 몫의 그림을 더 그리는 값은 작다.
//!
//! 사람이 1초 넘게 손을 대지 않으면(키·마우스·휠·IME) 배경 애니(일하는 칸 스피너·흐르는 출력)는 두 주기에
//! 한 장으로 그린다 — 144Hz 화면이면 72장. 바쁜 학생 칸이 여럿이면 그 장들이 손 뗀 동안 메인 스레드의 가장 큰
//! 몫이었다(0.2.246 표본의 29%가 그리기). 예전 60장 상한은 144/60=2.4 라 한 장이 화면에 두 번·세 번 번갈아 머물러
//! 끊겨 보였다 — 정확히 두 주기로, Windows 는 DWM 의 vblank 눈금에 붙여 늘 두 번씩 머물게 한다.
//!
//! 사람이 카사텀 밖(다른 앱)에 있으면 배경 애니를 30장 안팎으로, 창이 통째로 가려졌으면 4장으로 그린다 — 역시 주기의
//! 정수배라 한 장이 고르게 머문다. 5K 창 한 장이 GPU fragment 1~5ms 라 손 뗀 60장이 기계 GPU 의 30% 남짓을 먹었고,
//! 그 사이 옆 화면의 카사브라우저 프레임이 밀렸다(2026-12-17 실측).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

struct Pace {
    last: Option<Instant>,
    due: Option<Instant>,
    interval: Duration,
    measured: Option<Instant>,
    urgent: Option<Instant>,
    /// 루프를 깨우지 않고 넘긴 화면 갱신의 가장 늦은 시각 — 잡아 둔 장이 실어 간다.
    unwoken: Option<Instant>,
    /// 사람이 마지막으로 손을 댄 시각.
    touched: Option<Instant>,
    /// 최근 vblank 시각과 화면 주기. 창이 있는 화면의 주기와 맞을 때만.
    vblank: Option<(Instant, Duration)>,
    /// 마지막으로 그림을 미룰지 물었을 때 사람이 어디 있었나.
    presence: Presence,
}

/// 사람이 지금 카사텀을 보고 있나 — 손 뗀 배경 애니를 얼마나 촘촘히 그릴지가 갈린다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Presence {
    /// 카사텀의 어느 창이든 앞에 있다.
    Here,
    /// 다른 앱이 앞에 있다. 창은 보일 수 있다(다른 화면).
    Away,
    /// 창이 통째로 가려졌거나 내려가 있다.
    Hidden,
}

static PACE: Mutex<Pace> = Mutex::new(Pace {
    last: None,
    due: None,
    interval: Duration::from_micros(16_667),
    measured: None,
    urgent: None,
    unwoken: None,
    touched: None,
    vblank: None,
    presence: Presence::Here,
});
/// 사람이 키를 보낸 칸과 그 시각.
static TYPED: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// 화면 갱신이 보낸 깨움이 아직 루프에 안 닿았다 — 그 사이의 갱신은 같은 깨움을 탄다.
static WAKE_POSTED: AtomicBool = AtomicBool::new(false);
static WAKE: Condvar = Condvar::new();
static WAKER: OnceLock<()> = OnceLock::new();

/// 창이 다른 모니터로 옮겨 가면 주사율이 바뀐다 — 이 정도 박자로 다시 읽으면 충분하다.
const REMEASURE: Duration = Duration::from_secs(2);

/// 화면 주사율까지 그린다. Windows 는 한때 60 으로 묶었다 — vsync 없이 내서(`AutoNoVsync`) 출력이 이어지면 143Hz
/// 만큼 전체를 다시 그렸고, 한 장마다 사이드바가 프로세스 표를 훑어 메인 스레드가 한 코어의 70%를 썼다
/// (2026-11-13 집 PC). 그 뒤 기기 목록·거울 투영·쉬는 칸 합성을 다시 쓰게 되어 3840x1600 한 장이 3~5ms 라,
/// 144Hz 화면에서 거울이 60장에 묶여 끊겨 보이던 것을 푼다.
const MAX_HZ: f64 = 240.0;

/// 사람이 손을 뗀 지 이만큼이 지나면 배경 애니를 두 주기에 한 장으로 그린다.
const CALM_AFTER: Duration = Duration::from_secs(1);

/// 사람이 카사텀 밖에 있을 때 배경 애니 한 장의 간격(30장 안팎). 주기의 정수배로 맞춘다.
const AWAY_FRAME: Duration = Duration::from_micros(33_333);

/// 창이 가려졌을 때의 간격. 화면엔 안 나가도 격자 옮기기·캡처 대기가 이 장에 얹혀 돈다.
const HIDDEN_FRAME: Duration = Duration::from_millis(250);

/// 눈금 장은 vblank 바로 뒤에 시작한다 — 한 장(2~5ms)이 다음 vblank 전에 끝나 그 vblank 부터 두 번 머문다.
const AFTER_VBLANK: Duration = Duration::from_micros(500);

/// 키를 보낸 뒤 이만큼은 그 칸의 새 화면을 메아리로 본다. 첫 갱신 하나만 보면 일하는 Claude 칸의
/// 스피너 갱신이 먼저 와 정작 메아리는 미뤄진다. 카사넷 왕복 p90(30ms 안팎)을 넉넉히 덮는다.
const ECHO_WINDOW: Duration = Duration::from_millis(250);

fn refresh_interval(window: &Window) -> Duration {
    let hz = window
        .current_monitor()
        .and_then(|m| m.refresh_rate_millihertz())
        .map_or(60.0, |mhz| f64::from(mhz) / 1000.0)
        .clamp(30.0, MAX_HZ);
    Duration::from_secs_f64(1.0 / hz)
}

/// DWM 의 최근 vblank 와 주기. 창이 있는 화면의 주기와 5% 넘게 다르면(DWM 이 다른 화면 기준) 눈금을 쓰지 않는다.
#[cfg(windows)]
fn vblank_grid(interval: Duration) -> Option<(Instant, Duration)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let mut info = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut qpc, mut freq) = (0i64, 0i64);
    unsafe {
        DwmGetCompositionTimingInfo(HWND::default(), &mut info).ok()?;
        QueryPerformanceCounter(&mut qpc).ok()?;
        QueryPerformanceFrequency(&mut freq).ok()?;
    }
    let now = Instant::now();
    if info.qpcRefreshPeriod == 0 || freq <= 0 {
        return None;
    }
    let period = Duration::from_secs_f64(info.qpcRefreshPeriod as f64 / freq as f64);
    if (period.as_secs_f64() / interval.as_secs_f64() - 1.0).abs() > 0.05 {
        return None;
    }
    // DWM 이 알려 주는 vblank 는 지난 것이 아니라 겨누는 다음 것일 때가 많다 — 지금보다 앞일 수도 있다.
    let ticks = |n: u64| Duration::from_secs_f64(n as f64 / freq as f64);
    let (qpc, vblank) = (qpc as u64, info.qpcVBlank);
    let anchor = if vblank >= qpc { now + ticks(vblank - qpc) } else { now.checked_sub(ticks(qpc - vblank))? };
    Some((anchor, period))
}

#[cfg(not(windows))]
fn vblank_grid(_interval: Duration) -> Option<(Instant, Duration)> {
    None
}

/// 손 뗀 배경 애니가 한 장에 머무는 주기 수.
fn calm_periods(presence: Presence, interval: Duration) -> u32 {
    let span = match presence {
        Presence::Here => return 2,
        Presence::Away => AWAY_FRAME,
        Presence::Hidden => HIDDEN_FRAME,
    };
    ((span.as_secs_f64() / interval.as_secs_f64()).round() as u32).max(2)
}

/// 직전 장 다음에 그릴 수 있는 가장 이른 시각.
fn next_due(p: &Pace, last: Instant, now: Instant) -> Instant {
    if p.touched.is_some_and(|at| now.duration_since(at) < CALM_AFTER) {
        return last + p.interval;
    }
    let n = calm_periods(p.presence, p.interval);
    let Some((vblank, period)) = p.vblank else {
        return last + p.interval * n;
    };
    // 직전 장에서 (n - ½) 주기 뒤의 첫 눈금 — 직전 장이 눈금 위였으면 정확히 n 주기 뒤다.
    let earliest = (last + period.mul_f64(f64::from(n) - 0.5)).max(vblank);
    let periods = ((earliest - vblank).as_secs_f64() / period.as_secs_f64()).ceil();
    vblank + period.mul_f64(periods) + AFTER_VBLANK
}

/// 이번 그림을 미룰까. `true` 면 부른 쪽은 아무것도 그리지 않고 돌아간다 — 미룬 그림은
/// 주기 끝에 `UserEvent::Redraw` 로 다시 온다.
pub(crate) fn hold(window: &Window, proxy: &EventLoopProxy<crate::UserEvent>, presence: Presence) -> bool {
    let now = Instant::now();
    let mut p = PACE.lock().unwrap();
    p.presence = presence;
    if p.measured.is_none_or(|at| now.duration_since(at) >= REMEASURE) {
        p.interval = refresh_interval(window);
        p.vblank = vblank_grid(p.interval);
        p.measured = Some(now);
    }
    if p.urgent.is_some() {
        return false;
    }
    let Some(last) = p.last else { return false };
    let due = next_due(&p, last, now);
    if now >= due {
        return false;
    }
    if p.due.is_none() {
        p.due = Some(due);
        WAKER.get_or_init(|| spawn_waker(proxy.clone()));
        WAKE.notify_one();
    }
    true
}

/// GPU 로 한 장을 냈다. 주기는 그리기 **시작** 시각에서 잰다 — 끝에서 재면 한 장이 오래
/// 걸릴수록 다음 장이 그만큼 더 밀린다.
pub(crate) fn drew(started: Instant) {
    let mut p = PACE.lock().unwrap();
    p.last = Some(started);
    p.due = None;
    // 그리는 도중에 생긴 급한 그림은 이 장에 안 실렸다 — 다음 장도 미루지 않게 남긴다.
    if p.urgent.is_some_and(|at| at <= started) {
        p.urgent = None;
    }
    // 그리는 도중에 깨우지 않고 넘긴 갱신도 이 장에 안 실렸을 수 있다 — 다음 주기 끝에 한 장 더 잡는다.
    if p.unwoken.take().is_some_and(|at| at > started) {
        p.due = Some(next_due(&p, started, Instant::now()));
        WAKE.notify_one();
    }
}

/// 사람이 손을 댔다(키·마우스·휠·IME) — 1초 동안은 화면 주사율로 그린다.
pub(crate) fn touched() {
    PACE.lock().unwrap().touched = Some(Instant::now());
}

/// 다음 한 장은 미루지 않는다 — 사람이 그 그림을 기다린다.
pub(crate) fn urgent() {
    PACE.lock().unwrap().urgent = Some(Instant::now());
}

/// 칸에 키를 보냈다. 그 칸의 다음 화면들은 메아리다.
pub(crate) fn typed(pane: &str) {
    *TYPED.lock().unwrap() = Some((pane.to_owned(), Instant::now()));
}

/// 칸의 화면이 바뀌었다. 루프를 깨워야 하면 `true`. 방금 키를 보낸 칸이면 그 그림은 미루지 않는다.
///
/// 주기 끝에 그릴 장이 이미 잡혀 있거나 앞 갱신의 깨움이 아직 가는 중이면 깨우지 않는다 — 그 장·그 깨움이
/// 이 갱신을 싣는다. 스피너가 도는 거울이 여럿이면 갱신마다 루프가 깨어, 그림은 미뤄진 채 about_to_wait 만
/// 한 바퀴씩 돌았다(거울 26칸 중 4칸이 일하는 리그에서 갱신 초당 119번, 그중 100번이 그랬다, 2026-11-18).
/// 원본은 한 틱을 1ms 안에 서너 번으로 나눠 보내 와서, 장이 잡히기 전의 갱신끼리도 깨움 하나를 나눈다.
pub(crate) fn screen_changed(pane: &str) -> bool {
    let echo = TYPED
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(typed, at)| typed == pane && at.elapsed() < ECHO_WINDOW);
    let now = Instant::now();
    let mut p = PACE.lock().unwrap();
    if echo {
        p.urgent = Some(now);
        return !WAKE_POSTED.swap(true, Ordering::AcqRel);
    }
    if p.due.is_some() && p.urgent.is_none() {
        p.unwoken = Some(now);
        return false;
    }
    !WAKE_POSTED.swap(true, Ordering::AcqRel)
}

/// 루프가 깨움(`UserEvent::Redraw`)을 받았다 — 그리기 전에 부른다. 이 뒤의 화면 갱신은 다시 깨운다.
/// 어떤 깨움이든 지운다: 화면 갱신이 보낸 것이 길을 잃어도 다음 깜빡임이 풀어 준다.
pub(crate) fn wake_received() {
    WAKE_POSTED.store(false, Ordering::Release);
}

fn spawn_waker(proxy: EventLoopProxy<crate::UserEvent>) {
    std::thread::Builder::new()
        .name("frame-pace".into())
        .spawn(move || {
            let mut p = PACE.lock().unwrap();
            loop {
                let Some(due) = p.due else {
                    p = WAKE.wait(p).unwrap();
                    continue;
                };
                let now = Instant::now();
                if now < due {
                    // 조건 변수의 시간 제한은 Windows 에서 프로세스 타이머 해상도에 묶인다 — 아무도 해상도를
                    // 올리지 않은 프로세스는 3ms 를 맡겨도 12ms 뒤에 깨고, 올린 앱 안에서도 1ms 씩 늦었다
                    // (거울 15칸 리그에서 미룬 그림 p50 3.8→2.5ms). 해상도는 드라이버 같은 남의 사정이라
                    // 기대지 않고, 고해상도 타이머로 자는 std 의 sleep 을 쓴다.
                    // 자는 동안 `due` 는 `drew` 가 지우거나 더 늦은 값으로만 바뀌어 일찍 깰 일이 없다.
                    drop(p);
                    std::thread::sleep(due - now);
                    p = PACE.lock().unwrap();
                    continue;
                }
                p.due = None;
                drop(p);
                if proxy.send_event(crate::UserEvent::Redraw).is_err() {
                    return;
                }
                p = PACE.lock().unwrap();
            }
        })
        .expect("frame-pace thread");
}

#[cfg(test)]
mod tests {
    use super::{Presence, calm_periods};
    use std::time::Duration;

    fn hz(rate: f64) -> Duration {
        Duration::from_secs_f64(1.0 / rate)
    }

    #[test]
    fn calm_frames_stay_whole_periods_and_thin_out_when_nobody_looks() {
        for rate in [60.0, 120.0, 144.0, 240.0] {
            assert_eq!(calm_periods(Presence::Here, hz(rate)), 2, "{rate}Hz 앞에서는 두 주기 그대로");
        }
        assert_eq!(calm_periods(Presence::Away, hz(120.0)), 4, "120Hz 밖이면 30장");
        assert_eq!(calm_periods(Presence::Away, hz(144.0)), 5);
        assert_eq!(calm_periods(Presence::Away, hz(60.0)), 2, "60Hz 는 이미 30장");
        assert_eq!(calm_periods(Presence::Hidden, hz(120.0)), 30, "가려지면 4장");
        assert_eq!(calm_periods(Presence::Away, hz(30.0)), 2, "두 주기 아래로는 안 줄인다");
    }
}
