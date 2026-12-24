//! 덮어도 마저 하기 — 학생이 일하는 동안 잠자기를 막아 두고(`Armed`), 덮이면 깨어 있는 채 하던 일이 끝나기를
//! 기다렸다가(`Away`) 일이 1분 넘게 멎거나 상한이 차면 재운다. 다시 열면 막음만 이어 간다.
//! 설치물·pmset 명령은 `kasa_socket::lid_away` 다.
//!
//! 덮였다고 학생을 다른 기기로 옮기지 않는다 — 다시 열었을 때 칸이 다른 기기 거울로 바뀌어 있고 미커밋
//! 변경은 맥북에 남아, 그 자리에서 마저 끝내고 자는 편을 골랐다(2026-10-22). 사람이 직접 신청한 이사는
//! 하던 일로 세어 끝날 때까지 깨어 있는다. 외부 모니터를 꽂고 덮은 채 쓰는 자리는 떠난 것이 아니다.
use super::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(crate) mod hotspot;
mod policy;
use policy::{step, Act, Phase, Sense};

const TICK: Duration = Duration::from_secs(1);
const HEARTBEAT_EVERY: Duration = Duration::from_secs(5);
const BATTERY_FLOOR: u8 = 20;
pub(crate) const DEFAULT_MINUTES: u64 = 30;
pub(crate) const MINUTE_CHOICES: [u64; 3] = [10, 30, 60];

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Idle => "Idle",
        Phase::Armed { .. } => "Armed",
        Phase::Away { .. } => "Away",
        Phase::Disarming { .. } => "Disarming",
        Phase::Sleeping { .. } => "Sleeping",
    }
}

#[derive(Clone)]
struct Config {
    on: bool,
    cap: Duration,
    hotspot_on: bool,
    hotspot_ssid: String,
}

struct State {
    phase: Phase,
    booted: bool,
    last_tick: Option<Instant>,
    beat_at: Option<Instant>,
    arm_retry_at: Option<Instant>,
    config: Option<(Instant, Config)>,
    safe: Option<(Instant, bool)>,
    activity: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

thread_local! {
    static STATE: RefCell<State> = {
        RefCell::new(State {
            phase: Phase::Idle,
            booted: false,
            last_tick: None,
            beat_at: None,
            arm_retry_at: None,
            config: None,
            safe: None,
            activity: None,
        })
    };
}

fn read_config() -> Config {
    config_from(&socket::read_settings())
}

fn config_from(settings: &serde_json::Value) -> Config {
    // 덮으면 이사이던 때는 옮길 기기를 고른 것이 켬이었다 — 그 사람은 켠 채로 이어 간다.
    let on = settings["lid_away"]
        .as_bool()
        .unwrap_or_else(|| settings["lid_away_machine"].as_str().is_some_and(|m| !m.trim().is_empty()));
    let minutes = settings["lid_away_minutes"].as_u64().filter(|m| MINUTE_CHOICES.contains(m)).unwrap_or(DEFAULT_MINUTES);
    Config { on, cap: Duration::from_secs(minutes * 60),
        hotspot_on: settings["lid_away_hotspot"].as_bool().unwrap_or(false),
        hotspot_ssid: settings["lid_away_hotspot_ssid"].as_str().unwrap_or_default().into(),
    }
}

fn config(st: &mut State, now: Instant) -> Config {
    match &st.config {
        Some((at, c)) if now.duration_since(*at) < Duration::from_secs(5) => c.clone(),
        _ => {
            let c = read_config();
            st.config = Some((now, c.clone()));
            c
        }
    }
}

/// 설정 화면이 값을 바꾼 직후 — 5초 캐시를 기다리지 않게.
pub(crate) fn forget_config() {
    STATE.with(|s| s.borrow_mut().config = None);
}

#[derive(Clone, serde::Serialize)]
pub(crate) struct View {
    pub(crate) supported: bool,
    pub(crate) on: bool,
    pub(crate) minutes: u64,
    pub(crate) ready: Option<bool>,
    pub(crate) status: String,
    pub(crate) hotspot_on: bool,
    pub(crate) hotspot_ssid: String,
    pub(crate) hotspot: hotspot::View,
}

pub(crate) fn view() -> View {
    let cfg = STATE.with(|s| config(&mut s.borrow_mut(), Instant::now()));
    View { supported: true, on: cfg.on, minutes: cfg.cap.as_secs() / 60,
        ready: sudo_ready(), status: status_line().unwrap_or_default().into(),
        hotspot_on: cfg.hotspot_on, hotspot_ssid: cfg.hotspot_ssid, hotspot: hotspot::view() }
}

/// 0 모름 · 1 없음 · 2 있음. sudo 를 띄워야 알 수 있어 뒤에서 잰다.
static READY: AtomicU8 = AtomicU8::new(0);
static READY_CHECKING: AtomicBool = AtomicBool::new(false);
static READY_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// sudoers 규칙이 깔렸나. 모르면 `None` 이고 뒤에서 재기 시작한다 — 그리기 경로에서 불러도 된다.
pub(crate) fn sudo_ready() -> Option<bool> {
    let stale = READY_AT
        .lock()
        .map(|at| at.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)))
        .unwrap_or(false);
    if stale && !READY_CHECKING.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| {
            let ok = kasa_socket::lid_away::sudo_ready();
            READY.store(if ok { 2 } else { 1 }, Ordering::Release);
            if let Ok(mut at) = READY_AT.lock() {
                *at = Some(Instant::now());
            }
            READY_CHECKING.store(false, Ordering::Release);
        });
    }
    match READY.load(Ordering::Acquire) {
        2 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

/// 하단바 칩이 한눈에 말할 상태.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Glance {
    Off,
    Checking,
    NeedsSetup,
    On,
    Awake,
}

impl Glance {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => "바로 잠자기",
            Self::Checking | Self::On => "마저 하고 잠자기",
            Self::NeedsSetup => "잠자기 허락 필요",
            Self::Awake => "잠자기 막는 중",
        }
    }
}

/// 그리기 경로에서 프레임마다 부르므로 설정 파일은 5초 캐시로 읽는다.
pub(crate) fn glance() -> Glance {
    let (on, phase) = STATE.with(|s| {
        let mut st = s.borrow_mut();
        (config(&mut st, Instant::now()).on, st.phase)
    });
    if phase.keeps_awake() {
        return Glance::Awake;
    }
    if !on {
        return Glance::Off;
    }
    match sudo_ready() {
        None => Glance::Checking,
        Some(false) => Glance::NeedsSetup,
        Some(true) => Glance::On,
    }
}

/// 덮개가 닫혔거나(외부 화면 없이) 화면이 잠들었나 — 새 버전으로 저절로 다시 켜지 않는 때다. 그 사이 다시 켜진 앱은
/// 그릴 화면이 없어 열었을 때 칸이 멈춰 보인다(다른 터미널 Rex 1.0 이 같은 까닭으로 막았다). 리그는
/// `KASATERM_LID_PROBE` 파일의 `closed`·`asleep` 로 흉내 낸다.
pub(crate) fn screen_away() -> bool {
    if let Some(path) = std::env::var_os("KASATERM_LID_PROBE").filter(|v| !v.is_empty()) {
        return std::fs::read_to_string(path).is_ok_and(|s| matches!(s.trim(), "closed" | "asleep"));
    }
    lid_shut() || probe::display_asleep()
}

pub(crate) fn has_lid() -> bool {
    probe::lid().is_some()
}

/// 덮개를 닫았다 — 바깥 화면에 꽂아 닫고 쓰는 중은 아니다.
pub(crate) fn lid_shut() -> bool {
    probe::lid_closed() && !probe::external_display()
}

/// 설정 화면의 한 줄 — 지금 무엇을 하고 있나.
pub(crate) fn status_line() -> Option<&'static str> {
    STATE.with(|s| match s.borrow().phase {
        Phase::Idle => None,
        Phase::Armed { .. } => Some("캐릭터가 일하는 중이라 잠자기를 막아 두었어요"),
        Phase::Away { .. } => Some("덮인 채 캐릭터가 하던 일을 마치는 중이에요"),
        Phase::Disarming { .. } => Some("잠자기 막음을 해제하는 중이에요"),
        Phase::Sleeping { .. } => Some("덮개를 열 때까지 잠자기를 유지해요"),
    })
}

/// 설정 화면과 하단바 팝오버가 함께 쓰는 설명.
pub(crate) fn note(on: bool, ready: Option<bool>, status: &str) -> &str {
    if !on {
        return "꺼져 있어요. 덮으면 macOS 기본대로 잠들어요";
    }
    match ready {
        None => "잠자기를 막을 권한이 있는지 확인하고 있어요",
        Some(false) => "처음 한 번 터미널에서 kasaterm-cli lid-away install 을 실행해 주세요. 잠자기를 막고 푸는 pmset 명령만 비밀번호 없이 쓰게 돼요. 이 계정의 다른 프로그램도 그 명령을 쓸 수 있어요",
        Some(true) if !status.is_empty() => status,
        Some(true) => "캐릭터가 일하는 동안 잠자기를 막아요. 덮으면 일이 끝나고 1분 넘게 쉬거나 「덮인 뒤 최대」 시간이 지나면 잠들어요. 캐릭터를 다른 기기로 옮기지는 않아요",
    }
}

/// 깨어 있는 동안은 1초마다 루프를 깨운다 — 덮이면 화면 이벤트가 없어 `Wait` 에 잠든다.
pub(crate) fn wake_deadline() -> Option<Instant> {
    STATE.with(|s| (s.borrow().phase != Phase::Idle || hotspot::pending()).then(|| Instant::now() + TICK))
}

fn write_heartbeat() {
    if let Some(hb) = kasa_socket::lid_away::heartbeat_path() {
        if let Some(dir) = hb.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(hb, format!("{}\n", std::process::id()));
    }
}

fn clear_heartbeat() {
    if let Some(hb) = kasa_socket::lid_away::heartbeat_path() {
        let _ = std::fs::remove_file(hb);
    }
}

/// 잠자기 요청까지 실패하면 박동을 남겨 앱 밖 감시도 다시 시도하게 한다.
fn release(sleep: bool) -> anyhow::Result<()> {
    kasa_socket::lid_away::set_sleep_disabled(false)?;
    if sleep {
        kasa_socket::lid_away::sleep_now()?;
    }
    clear_heartbeat();
    Ok(())
}

/// 앱이 끝날 때. 막아 둔 채 나가면 감시가 90초 뒤에야 푼다.
pub(crate) fn shutdown() {
    hotspot::cancel();
    STATE.with(|s| {
        let mut st = s.borrow_mut();
        if st.phase != Phase::Idle {
            if let Err(e) = release(false) {
                eprintln!("[lid-away] 끝내며 잠자기 막음을 못 풀었다: {e:#}");
            }
            st.phase = Phase::Idle;
            hold_app_nap_off(&mut st, false);
        }
    });
}

impl App {
    pub(crate) fn tick_lid_away(&mut self) {
        let now = Instant::now();
        let due = STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.last_tick.is_some_and(|t| now.duration_since(t) < TICK) {
                return false;
            }
            st.last_tick = Some(now);
            if !st.booted {
                st.booted = true;
                // 지난 실행이 막아 둔 채 죽었다.
                if kasa_socket::lid_away::heartbeat_path().is_some_and(|hb| hb.exists()) {
                    if let Err(e) = release(false) {
                        eprintln!("[lid-away] 지난 실행의 잠자기 막음을 못 풀었다: {e:#}");
                    }
                }
            }
            true
        });
        if !due {
            return;
        }
        let (phase, cfg) = STATE.with(|s| {
            let mut st = s.borrow_mut();
            (st.phase, config(&mut st, now))
        });
        if !cfg.on && phase == Phase::Idle {
            if hotspot::tick(None) { self.chrome_dirty = true; }
            return;
        }
        let working = self.lid_away_working_panes();
        let migrating = self.migrate_running_any() || !self.migrate_queue.is_empty()
            || self.migrate_handoff.is_some();
        let departed = lid_shut();
        let safe = STATE.with(|s| {
            let mut st = s.borrow_mut();
            match st.safe {
                Some((at, ok)) if now.duration_since(at) < Duration::from_secs(10) => ok,
                _ => {
                    let ok = probe::power_ok(BATTERY_FLOOR) && !probe::thermal_serious();
                    st.safe = Some((now, ok));
                    ok
                }
            }
        });
        let arm_blocked = STATE.with(|s| s.borrow().arm_retry_at.is_some_and(|t| now < t));
        let sense = Sense {
            allowed: cfg.on && sudo_ready() == Some(true) && safe && !arm_blocked,
            busy: !working.is_empty() || migrating,
            departed,
            cap: cfg.cap,
            now,
        };
        let (next, act) = step(phase, sense);
        STATE.with(|s| s.borrow_mut().phase = next);
        let hotspot_target = (cfg.hotspot_on && matches!(next, Phase::Away { .. })).then_some(cfg.hotspot_ssid.as_str());
        if hotspot::tick(hotspot_target) { self.chrome_dirty = true; }
        if act.is_some() || phase_name(phase) != phase_name(next) {
            eprintln!("[lid-away] {act:?} {} → {} (일하는 칸 {}, 이사 {migrating})", phase_name(phase), phase_name(next), working.len());
        }
        match act {
            None => {}
            Some(Act::Arm) => {
                if let Err(e) = kasa_socket::lid_away::set_sleep_disabled(true) {
                    eprintln!("[lid-away] 잠자기를 못 막았다: {e:#}");
                    self.set_toast(format!("덮어도 마저 하기: 잠자기를 못 막았어요 — {e:#}"));
                    STATE.with(|s| {
                        let mut st = s.borrow_mut();
                        st.phase = Phase::Idle;
                        st.arm_retry_at = Some(now + Duration::from_secs(60));
                    });
                    READY.store(0, Ordering::Release);
                    if let Ok(mut at) = READY_AT.lock() {
                        *at = None;
                    }
                } else {
                    write_heartbeat();
                    STATE.with(|s| {
                        let mut st = s.borrow_mut();
                        st.beat_at = Some(now);
                        hold_app_nap_off(&mut st, true);
                    });
                }
            }
            Some(Act::Disarm) => self.lid_away_release(false),
            Some(Act::Sleep) => self.lid_away_release(true),
        }
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if st.phase.keeps_awake() && st.beat_at.is_none_or(|t| now.duration_since(t) >= HEARTBEAT_EVERY) {
                write_heartbeat();
                st.beat_at = Some(now);
            }
        });
    }

    /// 이 기기에서 지금 일하는 학생 칸. 거울은 저쪽 기기의 일이다.
    fn lid_away_working_panes(&self) -> Vec<String> {
        self.collab.hub.refresh();
        let bindings = self.collab.hub.bound.try_lock().map(|b| b.clone()).unwrap_or_default();
        let mut panes: Vec<String> = self.pty.keys()
            .filter(|p| !kasa_remote::remote::is_remote_pane(p))
            .filter(|p| {
                // Hidden tabs and children can still work while the front tab waits for input.
                let busy = self.collab.hub.resolved(p).is_none_or(|r|
                    matches!(r.state, crate::agent_state::AgentState::Working | crate::agent_state::AgentState::Compacting | crate::agent_state::AgentState::Unknown) || r.bg_active);
                let children = bindings.get(*p).filter(|path| crate::socket::codex_sid_from_rollout(path).is_some())
                    .is_some_and(|path| !kasa_agents::codex_children::running(path).0.is_empty());
                busy || children
            })
            .cloned().collect();
        panes.sort();
        panes
    }

    fn lid_away_release(&mut self, sleep: bool) {
        if let Err(e) = release(sleep) {
            eprintln!("[lid-away] 잠자기 전환 실패, 다시 시도한다: {e:#}");
            self.set_toast("덮어도 마저 하기: 잠자기 전환에 실패해 다시 시도하고 있어요".into());
            return;
        }
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.beat_at = None;
            st.phase = st.phase.released();
            let watching = st.phase != Phase::Idle;
            hold_app_nap_off(&mut st, watching);
        });
    }
}

/// 덮이면 창이 안 보여 App Nap 이 타이머를 몇 분씩 미룬다 — 그러면 박동이 끊겨 감시가 막음을 풀고,
/// 일이 끝나도 제때 못 재운다. 깨어 있는 동안만 활동을 쥔다(유휴 잠자기 허락은 pmset 이 따로 쥔다).
fn hold_app_nap_off(st: &mut State, on: bool) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    let Some(cls) = AnyClass::get(c"NSProcessInfo") else { return };
    let info: *mut AnyObject = unsafe { msg_send![cls, processInfo] };
    if info.is_null() {
        return;
    }
    match (on, st.activity.take()) {
        (true, Some(held)) => st.activity = Some(held),
        (true, None) => {
            // NSActivityUserInitiatedAllowingIdleSystemSleep
            let options: u64 = 0x00FF_FFFF & !(1u64 << 20);
            let reason = objc2_foundation::NSString::from_str("kasaterm lid-away");
            st.activity = unsafe { msg_send![info, beginActivityWithOptions: options, reason: &*reason] };
        }
        (false, Some(held)) => {
            let _: () = unsafe { msg_send![info, endActivity: &*held] };
        }
        (false, None) => {}
    }
}

mod probe {
    use std::ffi::{c_char, c_void};

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
        fn IORegistryEntryCreateCFProperty(entry: u32, key: *const c_void, allocator: *const c_void, options: u32) -> *const c_void;
        fn IOObjectRelease(object: u32) -> i32;
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSCopyPowerSourcesList(blob: *const c_void) -> *const c_void;
        fn IOPSGetPowerSourceDescription(blob: *const c_void, source: *const c_void) -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(blob: *const c_void) -> *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32) -> *const c_void;
        fn CFStringCompare(a: *const c_void, b: *const c_void, options: usize) -> isize;
        fn CFRelease(cf: *const c_void);
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFBooleanGetValue(b: *const c_void) -> u8;
        fn CFArrayGetCount(a: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(a: *const c_void, i: isize) -> *const c_void;
        fn CFDictionaryGetValue(d: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(n: *const c_void, kind: isize, out: *mut c_void) -> u8;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayIsBuiltin(display: u32) -> u32;
    }

    const UTF8: u32 = 0x0800_0100;
    const SINT32: isize = 3;

    struct CfString(*const c_void);
    impl CfString {
        fn new(s: &std::ffi::CStr) -> Self {
            Self(unsafe { CFStringCreateWithCString(std::ptr::null(), s.as_ptr(), UTF8) })
        }
    }
    impl Drop for CfString {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) }
            }
        }
    }

    /// 덮개가 닫혔나. 덮개 없는 맥은 `None`. 리그는 파일 하나로 덮개를 흉내 낸다(`closed` 면 덮임).
    pub(super) fn lid() -> Option<bool> {
        if let Some(path) = std::env::var_os("KASATERM_LID_PROBE").filter(|v| !v.is_empty()) {
            return Some(std::fs::read_to_string(path).is_ok_and(|s| s.trim() == "closed"));
        }
        unsafe {
            let root = IOServiceGetMatchingService(0, IOServiceMatching(c"IOPMrootDomain".as_ptr()));
            if root == 0 {
                return None;
            }
            let key = CfString::new(c"AppleClamshellState");
            let value = IORegistryEntryCreateCFProperty(root, key.0, std::ptr::null(), 0);
            IOObjectRelease(root);
            if value.is_null() {
                return None;
            }
            let closed = CFGetTypeID(value) == CFBooleanGetTypeID() && CFBooleanGetValue(value) != 0;
            CFRelease(value);
            Some(closed)
        }
    }

    pub(super) fn lid_closed() -> bool {
        lid() == Some(true)
    }

    /// 주 화면이 잠들었나(화면 보호기 뒤 꺼짐·덮개).
    pub(super) fn display_asleep() -> bool {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGMainDisplayID() -> u32;
            fn CGDisplayIsAsleep(display: u32) -> u32;
        }
        unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
    }

    /// 외부 모니터를 꽂고 덮은 채 쓰는 자리 — 사람이 앞에 있다.
    pub(super) fn external_display() -> bool {
        if std::env::var_os("KASATERM_LID_PROBE").is_some_and(|v| !v.is_empty()) {
            return false;
        }
        let mut ids = [0u32; 16];
        let mut count = 0u32;
        // Online 목록은 뽑은 뒤 잠든 모니터도 남겨 가방 속 덮개를 책상으로 오판한다.
        if unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) } != 0 {
            return false;
        }
        ids[..count as usize].iter().any(|id| unsafe { CGDisplayIsBuiltin(*id) } == 0)
    }

    /// 전원에 꽂혀 있거나 배터리가 `floor`% 이상.
    pub(super) fn power_ok(floor: u8) -> bool {
        unsafe {
            let blob = IOPSCopyPowerSourcesInfo();
            if blob.is_null() {
                return true;
            }
            let ac = CfString::new(c"AC Power");
            let providing = IOPSGetProvidingPowerSourceType(blob);
            let mut ok = !providing.is_null() && CFStringCompare(providing, ac.0, 0) == 0;
            if !ok {
                let list = IOPSCopyPowerSourcesList(blob);
                if list.is_null() {
                    ok = true;
                } else {
                    let cur_key = CfString::new(c"Current Capacity");
                    let max_key = CfString::new(c"Max Capacity");
                    for i in 0..CFArrayGetCount(list) {
                        let desc = IOPSGetPowerSourceDescription(blob, CFArrayGetValueAtIndex(list, i));
                        if desc.is_null() {
                            continue;
                        }
                        let (mut cur, mut max) = (0i32, 0i32);
                        let cur_v = CFDictionaryGetValue(desc, cur_key.0);
                        let max_v = CFDictionaryGetValue(desc, max_key.0);
                        if !cur_v.is_null()
                            && !max_v.is_null()
                            && CFNumberGetValue(cur_v, SINT32, &mut cur as *mut i32 as *mut c_void) != 0
                            && CFNumberGetValue(max_v, SINT32, &mut max as *mut i32 as *mut c_void) != 0
                            && max > 0
                        {
                            ok = cur * 100 / max >= floor as i32;
                            break;
                        }
                    }
                    CFRelease(list);
                }
            }
            CFRelease(blob);
            ok
        }
    }

    /// 가방 속에서 달아오르면 일보다 기계가 먼저다.
    pub(super) fn thermal_serious() -> bool {
        use objc2::msg_send;
        use objc2::runtime::{AnyClass, AnyObject};
        let Some(cls) = AnyClass::get(c"NSProcessInfo") else { return false };
        let info: *mut AnyObject = unsafe { msg_send![cls, processInfo] };
        if info.is_null() {
            return false;
        }
        // NSProcessInfoThermalStateSerious = 2
        let state: isize = unsafe { msg_send![info, thermalState] };
        state >= 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_chosen_for_the_old_move_keeps_the_feature_on() {
        let on = |v: serde_json::Value| config_from(&v).on;
        assert!(on(serde_json::json!({ "lid_away_machine": "나쵸네코" })));
        assert!(!on(serde_json::json!({ "lid_away_machine": "" })));
        assert!(!on(serde_json::json!({})));
        assert!(!on(serde_json::json!({ "lid_away": false, "lid_away_machine": "나쵸네코" })), "새 값이 이긴다");
        assert_eq!(config_from(&serde_json::json!({ "lid_away": true })).cap, Duration::from_secs(DEFAULT_MINUTES * 60));
    }

    #[test]
    fn corrupt_or_unbounded_minutes_keep_the_safety_cap() {
        for minutes in [0, 61, u64::MAX] {
            assert_eq!(config_from(&serde_json::json!({"lid_away_minutes": minutes})).cap, Duration::from_secs(30 * 60));
        }
    }

    #[test]
    fn probes_answer_without_crashing() {
        let _ = probe::lid_closed();
        let _ = probe::external_display();
        let _ = probe::power_ok(BATTERY_FLOOR);
        let _ = probe::thermal_serious();
    }
}
