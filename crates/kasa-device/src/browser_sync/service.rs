//! 앱 안에서 도는 북마크·탭 동기화 스레드. 계정에서 한 번 시작하면 로그인한 기기는 늘 맞춘다 — 켜고 끄는
//! 단추가 있으면 기기마다 켜 줘야 해서 안 맞춰진 채로 남았다(2026-11-18). 바퀴마다 카사브라우저 설정 「동기화」에 보일 상태(`display`)를 브라우저에 넘긴다.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use super::bridge::{self, Bridge};
use super::engine::{Counts, Engine, SyncError};
use super::key::{self, Settled};
use super::state::State;
use crate::account_sync::local::account_key;
use crate::device_auth;
use crate::login_vault::engine::RemoteError;
use crate::login_vault::http::Http;
use crate::login_vault::vault_key::{BROWSER_SYNC, LOGIN_VAULT};

const INTERVAL: Duration = Duration::from_secs(15);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
/// 금고 열쇠에서 이 보관소의 열쇠를 가르는 이름. 관문(`gateway_login_vault.rs`)과 같아야 한다.
const BRANCH: &str = "browser-sync";

/// 관문과 열쇠를 맞춰 본 계정. 앱이 뜬 뒤 한 번, 그리고 관문 기록이 바뀌었을 때만 다시 맞춘다.
static SETTLED: Mutex<Option<String>> = Mutex::new(None);

/// 열쇠를 못 받은 채 이어서 헛돈 바퀴 수. 답이 같으면 묻는 사이를 두 배씩 늘린다 — 기기마다 15초에 세 번씩 물으면 관문 앞
/// 통로의 하루 한도를 북마크가 다 쓴다.
static IDLE_ROUNDS: AtomicU32 = AtomicU32::new(0);

fn again() -> Duration {
    waited(IDLE_ROUNDS.fetch_add(1, Ordering::Relaxed))
}

fn waited(rounds: u32) -> Duration {
    MAX_BACKOFF.min(INTERVAL * 2u32.pow(rounds.min(8)))
}

fn unsettle() {
    if let Ok(mut settled) = SETTLED.lock() {
        *settled = None;
    }
}

/// 사람이 시작을 누른 계정.
static START: Mutex<Option<String>> = Mutex::new(None);

/// 사람이 카사텀 창에서 「시작하기」를 확인했다.
pub fn start() {
    if let (Some(account), Ok(mut start)) = (current_account(), START.lock()) {
        *start = Some(account);
    }
    poke();
}

/// 이 계정의 열쇠. 관문과 맞춰 본 뒤에는 키체인 것을 쓴다.
fn sync_key(account: &str, http: &Http) -> Result<Settled, SyncError> {
    let keychain = |_| SyncError::Keychain;
    let cached = BROWSER_SYNC.load(account).map_err(keychain)?;
    let settled = SETTLED.lock().is_ok_and(|settled| settled.as_deref() == Some(account));
    let mut held = Vec::new();
    match cached {
        Some(key) if settled => return Ok(Settled::Ready(key)),
        Some(key) => held.push(key),
        None => {}
    }
    // 금고 열쇠가 있는 기기는 그 갈래로 맞추던 기기다.
    if let Some(vault) = LOGIN_VAULT.load(account).map_err(keychain)? {
        held.push(vault.subkey(BRANCH));
    }
    // 맞추던 기기는 관문이 비면 이어서 시작한다.
    let may_start = !held.is_empty() || START.lock().is_ok_and(|s| s.as_deref() == Some(account));
    let got = key::settle(http, may_start, &held, &mut |key| BROWSER_SYNC.save(account, key).map_err(|_| RemoteError::Failed))?;
    if let (Settled::Ready(_), Ok(mut settled)) = (&got, SETTLED.lock()) {
        *settled = Some(account.into());
    }
    Ok(got)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn sync_dir() -> Option<PathBuf> {
    Some(kasa_socket::home_dir()?.join(".config").join("kasaterm").join("browser-sync"))
}

fn state_path(account: &str) -> Option<PathBuf> {
    Some(sync_dir()?.join(format!("state-{account}.json")))
}

fn current_account() -> Option<String> {
    let (credential, _) = device_auth::capture()?;
    Some(account_key(&credential.relay, &credential.account))
}

/// 켜고 끄던 때의 설정 파일을 걷는다. 북마크를 꺼 둔 기기는 그사이 다른 기기가 바꾼 것을 놓쳤으니, 다시 켤 때처럼
/// 관문을 처음부터 받고 그 첫 바퀴에 사라진 것은 사람 확인까지 보류한다.
fn retire_toggle(account: &str, state: &mut State) {
    let Some(path) = sync_dir().map(|d| d.join(format!("settings-{account}.json"))) else { return };
    let Ok(bytes) = std::fs::read(&path) else { return };
    let bookmarks_were_on = serde_json::from_slice::<Value>(&bytes).is_ok_and(|v| v["bookmarks"] == true);
    if !bookmarks_were_on {
        state.revision = 0;
        for known in state.marks.values_mut() {
            known.rev = 0;
        }
        state.rejoin = true;
    }
    let _ = std::fs::remove_file(path);
}

/// 사람이 확인한 보류 지우기 — 누른 때 화면에 보인 그 목록이다. 그 목록을 다 처리한 바퀴가 끝날 때까지 남는다.
static CONFIRMED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// 사람이 「지우기 N개 — 확인」을 눌렀다. 그때 보류 중이던 것만 지운다 — 그 뒤 더 사라진 것은 다시 묻는다.
pub fn allow_deletions() {
    let Some(path) = current_account().and_then(|a| state_path(&a)) else { return };
    let pending = State::load(&path).pending_deletions;
    if let Ok(mut confirmed) = CONFIRMED.lock() {
        confirmed.extend(pending);
    }
    poke();
}

fn status_cell() -> &'static Mutex<Value> {
    static STATUS: OnceLock<Mutex<Value>> = OnceLock::new();
    STATUS.get_or_init(|| Mutex::new(json!({"state": "checking"})))
}

fn set_status(value: Value) {
    if let Ok(mut status) = status_cell().lock() {
        *status = value;
    }
}

/// 설정 화면이 읽는 지금 상태. 주소·제목은 없고 개수뿐이다.
pub fn status() -> Value {
    status_cell().lock().map(|s| s.clone()).unwrap_or_else(|_| json!({"state": "error"}))
}

fn notify() -> &'static tokio::sync::Notify {
    static NOTIFY: OnceLock<tokio::sync::Notify> = OnceLock::new();
    NOTIFY.get_or_init(tokio::sync::Notify::new)
}

pub fn poke() {
    notify().notify_one();
}

fn log_counts(counts: &Counts) {
    let quiet = Counts { browser_away: counts.browser_away, ..Counts::default() };
    if *counts == quiet {
        return;
    }
    eprintln!(
        "[browser-sync] 올림 {} · 브라우저 고침 {} · 지우기 대기 {} · 미룸 {} · 실패 {} · 안 풀림 {} · 탭 보냄 {} · 기기 {} · 계정 폴더 {}",
        counts.uploaded,
        counts.applied,
        counts.deletions_held,
        counts.stale,
        counts.failed,
        counts.undecryptable,
        u8::from(counts.tabs_sent),
        counts.devices_shown,
        counts.accounts_made
    );
}

fn round() -> Duration {
    let Some((credential, stamp)) = device_auth::capture() else {
        set_status(json!({"state": "signed_out"}));
        return INTERVAL;
    };
    let account = account_key(&credential.relay, &credential.account);
    let Some(path) = state_path(&account) else { return INTERVAL };
    let mut state = State::load(&path);
    let Some(dir) = bridge::data_dir() else {
        set_status(json!({"state": "unsupported_platform"}));
        return INTERVAL;
    };
    let Ok(http) = Http::at(&credential, "/relay/browser-sync") else { return INTERVAL };
    let key = match sync_key(&account, &http) {
        Ok(Settled::Ready(key)) => key,
        Ok(Settled::Waiting) => {
            set_status(json!({"state": "waiting_key"}));
            return again();
        }
        Ok(Settled::NotStarted) => {
            set_status(json!({"state": "not_started"}));
            return again();
        }
        Err(error) => return halt(error, &account),
    };
    retire_toggle(&account, &mut state);
    let browser = Bridge::new(dir);
    let device_name = DEVICE_NAME.get().and_then(|name| name()).unwrap_or_else(|| "이름 없는 기기".into());
    let confirmed = CONFIRMED.lock().map(|c| c.clone()).unwrap_or_default();
    let engine = Engine {
        account: &credential.account,
        device: &credential.device_id,
        device_name: &device_name,
        key: &key,
        browser: &browser,
        remote: &http,
        now_ms: now_ms(),
        allowed_deletions: &confirmed,
        sync_bookmarks: true,
        send_tabs: true,
    };
    let result = engine.round(&mut state);
    if !device_auth::stamp_is_current(&stamp) {
        return INTERVAL;
    }
    if let Ok(counts) = &result {
        let clean = !counts.browser_away && counts.failed == 0 && counts.stale == 0;
        if clean {
            if let Ok(mut done) = CONFIRMED.lock() {
                done.retain(|id| !confirmed.contains(id));
            }
        }
    }
    let _ = state.save(&path);
    match result {
        Ok(counts) => {
            IDLE_ROUNDS.store(0, Ordering::Relaxed);
            log_counts(&counts);
            let bookmarks = state.marks.values().filter(|k| k.alive()).count();
            let devices = state.remote_tabs.values().filter(|(_, r)| !r.gone && r.device != credential.device_id).count();
            let phase = match () {
                _ if counts.deletions_held > 0 => "deletions_pending",
                _ if counts.browser_away => "browser_closed",
                _ => "synced",
            };
            let rooms = state.rooms.values().filter(|k| k.record.alive()).count();
            set_status(json!({
                "state": phase,
                "bookmarks": bookmarks,
                "rooms": rooms,
                "rooms_paused": counts.rooms_paused,
                "devices": devices,
                "deletions": counts.deletions_held,
                "too_large": counts.too_large,
                "at_ms": now_ms(),
            }));
            // 브라우저가 방금 만든 계정 폴더는 다음 바퀴가 처음 합류로 채운다 — 15초를 기다리지 않는다.
            if counts.accounts_made > 0 { Duration::from_secs(1) } else { INTERVAL }
        }
        Err(error) => halt(error, &account),
    }
}

/// 멈춘 까닭을 화면에 남기고 다음 바퀴까지 쉴 시간을 준다.
fn halt(error: SyncError, account: &str) -> Duration {
    let (phase, message) = match error {
        // 관문 기록이 새로 만들어졌거나 열쇠가 바뀌었다 — 다음 바퀴가 열쇠부터 다시 받는다.
        SyncError::NoStore | SyncError::KeyMismatch => {
            unsettle();
            ("waiting_key", "")
        }
        SyncError::Undecryptable => ("key_mismatch", "이 기기의 동기화 열쇠로 계정 기록을 열지 못했어요"),
        SyncError::ClockSkew => ("clock_mismatch", "이 기기 시계와 관문 시계가 5분 넘게 달라요. 시계를 맞추면 다시 맞춰요"),
        SyncError::Remote(RemoteError::Unauthorized) => ("reauth_required", "다시 로그인해야 동기화할 수 있어요"),
        SyncError::Remote(RemoteError::Unsupported) => ("unsupported", "이 관문은 북마크·탭 동기화를 아직 지원하지 않아요"),
        SyncError::Remote(RemoteError::NotAllowed) => {
            // 뺀 기기에 열쇠와 받은 기록이 남아 있으면 뺀 뜻이 없다.
            unsettle();
            let _ = BROWSER_SYNC.forget(account);
            if let Some(path) = state_path(account) {
                let _ = std::fs::remove_file(path);
            }
            ("not_allowed", "이 기기는 북마크·탭을 맞추지 않게 해 두었어요. 이 기기의 북마크는 그대로예요")
        }
        SyncError::Keychain => ("error", "키체인에서 동기화 열쇠를 읽지 못했어요"),
        SyncError::Browser(_) => ("error", "카사브라우저와 주고받지 못했어요"),
        SyncError::Remote(_) => ("offline", "관문에 닿지 않아요. 이 기기의 북마크는 그대로예요"),
    };
    eprintln!("[browser-sync] 멈춤 {phase}");
    set_status(json!({"state": phase, "message": message}));
    match phase {
        "offline" => MAX_BACKOFF.min(INTERVAL * 4),
        "not_allowed" => MAX_BACKOFF,
        _ => again(),
    }
}

/// 카사브라우저 설정 「동기화」에 지금 상태를 넘긴다. 브라우저가 꺼져 있으면 그냥 넘어간다 — 켜지면 다음 바퀴에 간다.
fn show_in_browser() {
    let Some(dir) = bridge::data_dir() else { return };
    let state = super::display::display(&crate::login_vault::status(), &status(), now_ms());
    let _ = Bridge::new(dir).put_state(&state);
}

/// 다른 기기의 「다른 기기의 탭」에 보일 이 기기 이름 — 앱이 사람이 붙인 기기 이름을 준다.
static DEVICE_NAME: OnceLock<fn() -> Option<String>> = OnceLock::new();

pub fn spawn(device_name: fn() -> Option<String>) {
    if cfg!(any(test, feature = "test-isolation")) || !device_auth::sync_environment_allowed() {
        return;
    }
    let _ = DEVICE_NAME.set(device_name);
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = std::thread::Builder::new().name("browser-sync".into()).spawn(|| {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        loop {
            let wait = round();
            show_in_browser();
            runtime.block_on(async {
                tokio::select! {
                    _ = notify().notified() => {}
                    _ = tokio::time::sleep(wait) => {}
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_answer_is_asked_for_less_and_less_often() {
        let waits: Vec<u64> = (0..7).map(|n| waited(n).as_secs()).collect();
        assert_eq!(waits, [15, 30, 60, 120, 240, 300, 300]);
        assert_eq!(waited(u32::MAX), MAX_BACKOFF);
    }
}
