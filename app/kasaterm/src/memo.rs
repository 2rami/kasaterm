//! 메모의 앱 쪽 — 시각이 되거나 맥북 덮개를 닫으면 알리고, 다른 기기의 메모와 합친다(docs/memo.md).
//! 저장·합치기는 `kasa_socket::memo`, 맥의 메모 창은 `macos_ui::memo_window` 다.
//!
//! 이 기기의 알림은 기기마다 뜨고, 폰은 한 번만 울린다 — 알림을 건 기기가 먼저 보내고, 그 기기가 잠들어 있으면
//! 다른 기기가 조금 뒤에 대신 보낸다.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use kasa_socket::memo::{self, Memo};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

/// 알림을 눌렀을 때 어느 칸이 아니라 메모로 간다는 표식.
pub(crate) const ROUTE: &str = "memo";

/// 막 켜졌거나 잠에서 깬 뒤, 그사이 다른 기기가 울렸는지 듣고 나서 울린다.
const SETTLE: u64 = 15;
/// 알림을 건 기기에 먼저 맡기는 시간.
const YIELD: u64 = 25;
/// 폰에 보낼 길이 없는 기기가 물러나는 시간 — 그래도 아무도 안 보냈으면 울린 것으로 적고 끝낸다.
const NO_PHONE: u64 = 90;
/// 폰에 이미 울린 알림을 이 기기에서 뒤늦게라도 띄우는 한도.
const LATE: u64 = 600;
const IDLE: Duration = Duration::from_secs(5);

struct Moment<'a> {
    now: u64,
    awake_since: u64,
    machine: &'a str,
    can_phone: bool,
}

/// 지금 할 일 — (이 기기에 띄울까, 폰에 보낼까).
fn step(memo: &Memo, at: u64, shown: Option<u64>, m: &Moment) -> (bool, bool) {
    if at > m.now || m.now < m.awake_since + SETTLE {
        return (false, false);
    }
    let due = memo.due(m.now);
    let desktop = shown != Some(at) && (due || m.now - at < LATE);
    let turn = if !m.can_phone { NO_PHONE } else if memo.home == m.machine { 0 } else { YIELD };
    (desktop, due && m.now >= at + turn)
}

fn body(memo: &Memo) -> String {
    let text = memo.text.lines().map(str::trim).filter(|line| !line.is_empty()).take(4).collect::<Vec<_>>().join("\n");
    if text.is_empty() { memo.title().to_string() } else { text.chars().take(180).collect() }
}

fn can_phone() -> bool {
    kasa_device::device_auth::capture().is_some() || (kasa_device::push::configured() && !kasa_device::push::tokens().is_empty())
}

static SENDING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn phone(memo: &Memo, title: &str) {
    if crate::verification_run() {
        crate::chrome::notification_probe(&serde_json::json!({ "phone": "memo", "title": title, "body": body(memo) }));
        return;
    }
    let alert = kasa_device::push::Alert {
        title: title.into(),
        body: body(memo),
        machine: None,
        // 어느 칸도 아니라 폰은 눌러도 허브에 머문다. 종류는 관문이 아는 이름이라야 한다.
        pane: ROUTE.into(),
        kind: "waiting:blocked".into(),
        collapse: Some(format!("memo-{}", memo.id)),
        sender: None,
        avatar_slug: None,
        url: None,
    };
    *SENDING.0.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    std::thread::spawn(move || {
        if kasa_device::push::send_blocking(&alert) == 0 {
            eprintln!("[memo] 알림을 받을 폰이 없음");
        }
        *SENDING.0.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        SENDING.1.notify_all();
    });
}

fn desktop(memo: &Memo, at: u64) {
    let id = memo.id.to_string();
    crate::chrome::notify_desktop("메모", &body(memo), None, Some(&format!("memo:{id}:{at}")), Some((ROUTE, Some(&id))));
}

/// 덮개를 닫았다 — 이 맥에 걸어 둔 메모를 폰으로 보낸다.
fn ring_leaving() {
    let (now, machine) = (memo::now_secs(), memo::host().machine);
    for item in memo::list() {
        if item.due_on_leave(now, &machine) && memo::claim_ring(item.id, |memo| memo.due_on_leave(now, &machine)) {
            phone(&item, "나가기 전에");
        }
    }
}

#[cfg(target_os = "macos")]
fn lid_shut() -> bool {
    crate::lid_away::lid_shut()
}

#[cfg(not(target_os = "macos"))]
fn lid_shut() -> bool {
    false
}

fn absorb(seen: &mut u64) {
    let generation = kasa_device::machines::generation();
    if std::mem::replace(seen, generation) == generation {
        return;
    }
    let theirs: Vec<Memo> = kasa_device::machines::cached_memos().into_iter()
        .filter_map(|memos| serde_json::from_value::<Vec<Memo>>(memos).ok()).flatten().collect();
    if let Err(error) = memo::merge(theirs) {
        eprintln!("[memo] {error:#}");
    }
}

fn watch() {
    let mut last = memo::now_secs();
    let mut awake_since = last;
    let mut generation = 0;
    // 다시 켜기 전에 이미 울린 것은 또 띄우지 않는다.
    let mut shown: HashMap<u64, u64> = memo::list().into_iter()
        .filter_map(|memo| memo.at.filter(|at| memo.rung.is_some_and(|rung| rung >= *at)).map(|at| (memo.id, at))).collect();
    let mut wait = Duration::from_secs(1);
    loop {
        std::thread::sleep(wait);
        let now = memo::now_secs();
        if now.abs_diff(last) > 30 {
            awake_since = now;
        }
        let new_day = memo::when::day(now) != memo::when::day(last);
        last = now;
        absorb(&mut generation);
        let machine = memo::host().machine;
        let memos = memo::list();
        shown.retain(|id, _| memos.iter().any(|memo| memo.id == *id));
        wait = IDLE;
        let mut leaving = false;
        let moment = Moment { now, awake_since, machine: &machine, can_phone: memos.iter().any(|memo| memo.due(now)) && can_phone() };
        for item in &memos {
            leaving |= item.due_on_leave(now, &machine);
            let Some(at) = item.at else { continue };
            let (here, away) = step(item, at, shown.get(&item.id).copied(), &moment);
            if here {
                shown.insert(item.id, at);
                desktop(item, at);
            }
            if away && memo::claim_ring(item.id, |memo| memo.due(now)) && moment.can_phone {
                phone(item, "메모");
            }
            if at > now {
                wait = wait.min(Duration::from_secs(at - now));
            } else if item.due(now) {
                wait = Duration::from_secs(1);
            }
        }
        if leaving {
            wait = Duration::from_secs(1);
            if lid_shut() {
                ring_leaving();
            }
        }
        // 「내일 09:00」 이 자정을 넘기면 「오늘」 이 된다.
        if new_day && memos.iter().any(|memo| memo.at.is_some()) {
            nudge();
        }
    }
}

/// 덮개를 닫으면 맥은 몇 초 안에 잠든다 — 잠들기 직전 알림을 받아, 폰에 보낼 것이 나갈 때까지 잠깐 붙든다.
#[cfg(target_os = "macos")]
fn hold_sleep_for_phone() {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceWillSleepNotification};
    let block = block2::RcBlock::new(|_note: *mut AnyObject| {
        if !lid_shut() {
            return;
        }
        ring_leaving();
        let sending = SENDING.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = SENDING.1.wait_timeout_while(sending, Duration::from_secs(4), |left| *left > 0);
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let none: *const AnyObject = std::ptr::null();
    // SAFETY: 인자 꼴은 `addObserverForName:object:queue:usingBlock:` 그대로다. 큐가 없으면 알림을 보낸 자리(메인
    // 스레드)에서 바로 불리고, 돌려받은 관찰자는 앱이 사는 동안 놓지 않는다.
    unsafe {
        let observer: Retained<AnyObject> =
            msg_send![&*center, addObserverForName: NSWorkspaceWillSleepNotification, object: none, queue: none, usingBlock: &*block];
        std::mem::forget(observer);
    }
}

static TOLD: std::sync::OnceLock<EventLoopProxy<UserEvent>> = std::sync::OnceLock::new();

/// 화면의 메모 창을 다시 맞추게 한다.
pub(crate) fn nudge() {
    if let Some(proxy) = TOLD.get() {
        let _ = proxy.send_event(UserEvent::Memo);
    }
}

pub(crate) fn start(proxy: EventLoopProxy<UserEvent>) {
    #[cfg(target_os = "macos")]
    let has_lid = crate::lid_away::has_lid();
    #[cfg(not(target_os = "macos"))]
    let has_lid = false;
    memo::set_host(memo::Host { machine: kasa_collab::board_service::local_id().unwrap_or_default(), has_lid });
    if TOLD.set(proxy).is_err() {
        return;
    }
    memo::on_change(|| {
        kasa_wire::changes::bump();
        nudge();
    });
    #[cfg(target_os = "macos")]
    hold_sleep_for_phone();
    let _ = std::thread::Builder::new().name("memo".into()).spawn(watch);
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 1_800_000_000;

    fn at(now: u64, machine: &str) -> Moment<'_> {
        Moment { now, awake_since: AT - 3600, machine, can_phone: true }
    }

    fn memo() -> Memo {
        Memo { id: 1, text: "\n불 끄기\n\n난방 끄기".into(), home: "mac".into(), at: Some(AT), ..Default::default() }
    }

    #[test]
    fn the_mac_that_set_the_alarm_rings_the_phone_and_others_step_in_late() {
        let memo = memo();
        assert_eq!(step(&memo, AT, None, &at(AT - 1, "mac")), (false, false));
        assert_eq!(step(&memo, AT, None, &at(AT, "mac")), (true, true));
        assert_eq!(step(&memo, AT, None, &at(AT, "mini")), (true, false));
        assert_eq!(step(&memo, AT, Some(AT), &at(AT + YIELD, "mini")), (false, true));
        assert_eq!(step(&memo, AT, Some(AT), &Moment { can_phone: false, ..at(AT + YIELD, "mac") }), (false, false));
    }

    #[test]
    fn a_mac_that_slept_through_it_listens_first() {
        let woke = |now| Moment { awake_since: AT + 5000, ..at(now, "mac") };
        let mut memo = memo();
        assert_eq!(step(&memo, AT, None, &woke(AT + 5001)), (false, false));
        assert_eq!(step(&memo, AT, None, &woke(AT + 5000 + SETTLE)), (true, true), "아무도 안 울렸으면 늦게라도 울린다");
        memo.rung = Some(AT + YIELD);
        assert_eq!(step(&memo, AT, None, &woke(AT + 5000 + SETTLE)), (false, false), "폰이 울린 지 오래면 조용하다");
        assert_eq!(step(&memo, AT, None, &at(AT + 30, "mac")), (true, false));
    }

    #[test]
    fn the_alert_reads_the_first_lines() {
        assert_eq!(body(&memo()), "불 끄기\n난방 끄기");
        assert_eq!(body(&Memo::default()), "빈 메모");
    }
}
