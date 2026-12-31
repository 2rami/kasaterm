//! 본진이 될 만한가(`docs/home-base.md`) — 늘 켜져 있나와 밖에서 닿나. 기기마다 제 것을 재 `/version` 에 싣고, 고르는 화면이 모아 본다.
//!
//! 밖에서 닿는지는 시험 삼아 두드려 재지 않는다. 다른 망의 내 기기가 실제로 곧장 들어온 적이 있어야 「닿음」이다 — 문 하나를
//! 두드려 본 결과는 구멍 뚫기가 되는지를 말해 주지 않는다.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

const LOOK: Duration = Duration::from_secs(5);
const POWER_EVERY: Duration = Duration::from_secs(120);
/// 이만큼 지난 증거는 버린다 — 공유기나 이사로 망이 바뀐다.
const REACH_FRESH: u64 = 14 * 24 * 3600;
/// 이어져 있는데 이만큼 곧장은 안 서면 안 닿는 자리로 본다.
const STUCK_AFTER: Duration = Duration::from_secs(60);
const FILE: &str = "kasanet-reach.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Power {
    /// 전원에 꽂혀 있고 덮개로도 안 꺼진다.
    Always,
    /// 꽂혀 있지만 덮으면 꺼지는 노트북.
    Lid,
    /// 배터리로 돈다.
    Battery,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fit {
    pub power: Power,
    /// 다른 망에서 이 기기로 곧장 닿나. 아직 볼 기회가 없었으면 None.
    pub reach: Option<bool>,
}

impl Fit {
    pub(super) fn to_json(self) -> Value {
        let power = match self.power {
            Power::Always => "always",
            Power::Lid => "lid",
            Power::Battery => "battery",
            Power::Unknown => "unknown",
        };
        serde_json::json!({ "power": power, "reach": self.reach })
    }

    fn from_json(v: &Value) -> Self {
        let power = match v["power"].as_str() {
            Some("always") => Power::Always,
            Some("lid") => Power::Lid,
            Some("battery") => Power::Battery,
            _ => Power::Unknown,
        };
        Self { power, reach: v["reach"].as_bool() }
    }
}

static OWN: Mutex<Fit> = Mutex::new(Fit { power: Power::Unknown, reach: None });
static OTHERS: Mutex<Option<HashMap<EndpointId, Fit>>> = Mutex::new(None);
static AGAIN: AtomicBool = AtomicBool::new(false);

pub fn own() -> Fit {
    *OWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// 그 기기가 스스로 알린 값. 본진을 모르는 옛 버전이거나 아직 안 이어졌으면 None.
pub fn of(id: &EndpointId) -> Option<Fit> {
    OTHERS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(id).copied()
}

pub(super) fn learn(id: EndpointId, v: &Value) {
    OTHERS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id, Fit::from_json(v));
}

/// 「다시 재기」 — 다음 바퀴를 기다리지 않는다.
pub fn again() {
    AGAIN.store(true, Ordering::Relaxed);
}

pub(super) async fn watch() {
    let mut reached = load();
    let mut stuck: HashMap<EndpointId, Instant> = HashMap::new();
    let mut measured: Option<Instant> = None;
    loop {
        let Some(n) = NODE.get() else { return };
        if AGAIN.swap(false, Ordering::Relaxed) || measured.is_none_or(|at| at.elapsed() >= POWER_EVERY) {
            measured = Some(Instant::now());
            if let Ok(power) = tokio::task::spawn_blocking(power).await {
                OWN.lock().unwrap_or_else(|e| e.into_inner()).power = power;
            }
        }
        let links: Vec<Link> = n.links.lock().map(|l| l.values().cloned().collect()).unwrap_or_default();
        let outside = links.iter().filter(|l| l.own_state().is_direct()).filter_map(Link::usable).chain(n.fwd.held())
            .any(|conn| matches!(kasa_net::link::observe(&conn, &n.trust), LinkState::Direct { .. }) && kasa_net::link::over_internet(&conn) == Some(true));
        let now = unix_now();
        if outside && reached.is_none_or(|at| now.saturating_sub(at) > 3600) {
            reached = Some(now);
            store(now);
        }
        stuck.retain(|id, _| links.iter().any(|l| l.id() == *id));
        for link in &links {
            // 끊긴 기기는 꺼진 것일 수 있어 세지 않는다. 중계로라도 이어져 있는데 곧장은 안 서는 것만 센다.
            if matches!(link.own_state(), LinkState::Relay | LinkState::TrustedRelay { .. }) {
                stuck.entry(link.id()).or_insert_with(Instant::now);
            } else {
                stuck.remove(&link.id());
            }
        }
        let reach = verdict(reached, now, stuck.values().any(|since| since.elapsed() >= STUCK_AFTER));
        OWN.lock().unwrap_or_else(|e| e.into_inner()).reach = reach;
        tokio::time::sleep(LOOK).await;
    }
}

fn verdict(reached: Option<u64>, now: u64, stuck: bool) -> Option<bool> {
    if reached.is_some_and(|at| now.saturating_sub(at) < REACH_FRESH) {
        return Some(true);
    }
    stuck.then_some(false)
}

fn path() -> Option<std::path::PathBuf> {
    if cfg!(any(test, feature = "test-isolation")) || throwaway_key() {
        return None;
    }
    Some(identity::default_key_path()?.with_file_name(FILE))
}

fn load() -> Option<u64> {
    let text = std::fs::read_to_string(path()?).ok()?;
    serde_json::from_str::<Value>(&text).ok()?["reached_at"].as_u64()
}

fn store(at: u64) {
    if let Some(path) = path() {
        let _ = std::fs::write(path, serde_json::json!({ "reached_at": at }).to_string());
    }
}

/// 검증 앱은 `KASATERM_HOME_POWER=always|lid|battery` 로 흉내 낸다.
fn power() -> Power {
    if let Ok(wanted) = std::env::var("KASATERM_HOME_POWER") {
        return Fit::from_json(&serde_json::json!({ "power": wanted })).power;
    }
    measure()
}

#[cfg(target_os = "macos")]
fn measure() -> Power {
    let run = |args: &[&str]| std::process::Command::new("/usr/bin/pmset").args(args).output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
    read_pmset(&run(&["-g", "batt"]), &run(&["-g"]))
}

/// `pmset -g batt` 와 `pmset -g`. 본진이 되면 가만두어도 안 잠들게 붙들므로([`Awake`]) 저절로 잠드는 시간은 보지 않는다.
#[cfg(any(target_os = "macos", test))]
fn read_pmset(batt: &str, settings: &str) -> Power {
    if batt.trim().is_empty() {
        return Power::Unknown;
    }
    if !batt.contains("InternalBattery") {
        return Power::Always;
    }
    if !batt.contains("AC Power") {
        return Power::Battery;
    }
    let held = settings.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("SleepDisabled") && words.next() == Some("1")
    });
    if held { Power::Always } else { Power::Lid }
}

#[cfg(target_os = "windows")]
fn measure() -> Power {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: status is a live local the call fills in.
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return Power::Unknown;
    }
    match (status.BatteryFlag, status.ACLineStatus) {
        (128, _) => Power::Always,
        (_, 1) => Power::Lid,
        (_, 0) => Power::Battery,
        _ => Power::Unknown,
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn measure() -> Power {
    Power::Unknown
}

/// 본진인 동안 가만두어도 잠들지 않게 붙든다. 덮개나 사람이 재우는 것은 막지 않는다.
pub(super) struct Awake {
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
    #[cfg(target_os = "windows")]
    stop: Option<std::sync::mpsc::Sender<()>>,
}

impl Awake {
    pub(super) fn hold() -> Self {
        let real = !cfg!(test) && !throwaway_key();
        #[cfg(target_os = "macos")]
        {
            // `-s` 는 전원에 꽂혀 있을 때만 듣는다. `-w` 로 앱이 죽으면 같이 끝난다.
            let pid = std::process::id().to_string();
            let child = real.then(|| std::process::Command::new("/usr/bin/caffeinate").args(["-s", "-w", &pid]).spawn().ok()).flatten();
            Self { child }
        }
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
            // 이 상태는 부른 스레드의 것이라 그 스레드가 살아 있는 동안만 듣는다.
            let stop = real.then(|| {
                let (stop, wait) = std::sync::mpsc::channel::<()>();
                std::thread::spawn(move || {
                    // SAFETY: takes flags only.
                    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                    let _ = wait.recv();
                });
                stop
            });
            Self { stop }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = real;
            Self {}
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(target_os = "windows")]
        drop(self.stop.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_laptop_stays_on_only_when_plugged_in_and_held_open() {
        let laptop = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true";
        assert_eq!(read_pmset(laptop, "System-wide power settings:\n SleepDisabled\t\t1\n"), Power::Always);
        assert_eq!(read_pmset(laptop, " SleepDisabled\t\t0\n sleep 0"), Power::Lid);
        assert_eq!(read_pmset(laptop, ""), Power::Lid);
        assert_eq!(read_pmset(&laptop.replace("AC Power", "Battery Power"), " SleepDisabled 1"), Power::Battery);
        assert_eq!(read_pmset("Now drawing from 'AC Power'\n", ""), Power::Always, "배터리가 없는 맥");
        assert_eq!(read_pmset("", ""), Power::Unknown);
    }

    #[test]
    fn reach_needs_a_real_visit_and_old_ones_expire() {
        let now = 10_000_000;
        assert_eq!(verdict(None, now, false), None, "다른 망에서 온 기기가 없었으면 모른다");
        assert_eq!(verdict(None, now, true), Some(false));
        assert_eq!(verdict(Some(now - 60), now, true), Some(true), "한 기기가 못 와도 다른 기기는 왔다");
        assert_eq!(verdict(Some(now - REACH_FRESH), now, false), None);
    }

    #[test]
    fn what_a_machine_says_reads_back_the_same() {
        for power in [Power::Always, Power::Lid, Power::Battery, Power::Unknown] {
            for reach in [None, Some(true), Some(false)] {
                let fit = Fit { power, reach };
                assert_eq!(Fit::from_json(&fit.to_json()), fit);
            }
        }
        assert_eq!(Fit::from_json(&serde_json::json!({"power": "later"})), Fit::default());
    }
}
