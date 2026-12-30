//! 링크로 보기(`docs/share-link.md`) — 앱도 로그인도 없는 폰 브라우저에 이 컴퓨터의 칸을 잠깐 보여 준다.
//!
//! 바깥으로 여는 것은 본 창구(8765)가 아니라 링크마다 새로 세우는 문 하나(`kasa_net::door`)다. 그 안에서만 열쇠(`lock`)로 잠근 말이
//! 오가고, 볼 수 있는 칸(`scope`)과 물을 수 있는 것(`door`)을 이쪽이 매번 다시 따진다. 화면을 그리는 쪽은 kasa.page 의 고정된 쪽이라
//! 거쳐 가는 중계가 코드를 바꾸지 못한다.
//!
//! 링크는 앱과 함께 끝난다. 디스크에 남기지 않는다.

mod door;
mod live;
mod lock;
mod scope;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{anyhow, ensure, Context, Result};
use base64::Engine as _;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};

pub use door::Allow;
pub use scope::Scope;

const MINUTE: u64 = 60_000;
/// 만든 뒤 이 안에 처음 연 브라우저 하나에 묶인다. 메신저에 남은 링크를 나중에 누른 사람은 못 연다.
const CLAIM: u64 = 10 * MINUTE;
pub const DEFAULT_MINUTES: u64 = 60;
pub const MAX_MINUTES: u64 = 12 * 60;
const PAGE: &str = "https://kasa.page/v/";
const NOT_HERE: &str = "그 칸은 링크로 못 열어요(다른 기기 칸이거나 닫혔어요)";

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn page() -> String {
    std::env::var("KASATERM_SHARE_PAGE").ok().filter(|page| !page.is_empty()).unwrap_or_else(|| PAGE.into())
}

/// 왜 못 보나. 폰에 그대로 보인다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Over {
    /// 시간이 지났거나 닫았거나 없는 링크.
    Closed,
    /// 다른 브라우저가 먼저 열었다.
    Taken,
    Refused,
}

/// 컴퓨터에서 허락을 기다리는 폰.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    connection: u64,
    number: u8,
}

struct Share {
    /// 목록과 닫기에 쓰는 짧은 이름 — `place` 의 앞부분.
    id: String,
    /// 문의 공개 열쇠. 링크에 적고, 악수에도 섞는다.
    place: String,
    key: [u8; 32],
    who: String,
    opened_ms: u64,
    until_ms: u64,
    claim_by_ms: u64,
    reach: tokio::sync::Mutex<scope::Reach>,
    scope: Scope,
    state: Mutex<State>,
    /// 허락·닫기·권한이 바뀔 때마다 오른다. 붙어 있는 연결이 이것으로 깬다.
    turn: tokio::sync::watch::Sender<u64>,
}

#[derive(Default)]
struct State {
    device: Option<lock::Point>,
    phone: String,
    waiting: Option<Waiting>,
    consent: bool,
    allow: Allow,
    over: Option<Over>,
    connections: Vec<u64>,
    /// 지금 볼 수 있는 칸 번호 — 그 칸에 「폰에서 보는 중」을 붙인다.
    panes: Vec<String>,
}

impl Share {
    fn new(scope: Scope, anchor: &str, who: &str, minutes: u64, rows: &[Value], door: &[u8]) -> Result<Arc<Self>> {
        let reach = scope::Reach::new(scope, anchor, rows).context(NOT_HERE)?;
        let mut key = [0u8; 32];
        SystemRandom::new().fill(&mut key).map_err(|_| anyhow!("열쇠를 못 만들었어요"))?;
        let now = now_ms();
        let minutes = minutes.clamp(1, MAX_MINUTES);
        Ok(Arc::new(Self {
            id: b64(door)[..8].to_owned(), place: b64(door), key, who: who.to_owned(), scope,
            opened_ms: now, until_ms: now + minutes * MINUTE, claim_by_ms: now + CLAIM.min(minutes * MINUTE),
            reach: tokio::sync::Mutex::new(reach),
            state: Mutex::new(State { consent: !scope.needs_consent(), ..State::default() }),
            turn: tokio::sync::watch::Sender::new(0),
        }))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        self.turn.send_modify(|turn| *turn += 1);
        notify();
    }

    /// 처음 연 브라우저에 묶는다. 링크 열쇠로 잠근 말을 제대로 보낸 뒤에만 부른다 — 주소의 앞부분만 본 쪽이 자리를 먼저 차지하지 못한다.
    fn claim(&self, device: &lock::Point, phone: &str, now: u64) -> std::result::Result<(), Over> {
        let mut state = self.state();
        if let Some(over) = state.over { return Err(over); }
        if now >= self.until_ms { return Err(Over::Closed); }
        match &state.device {
            Some(bound) if bound == device => {}
            Some(_) => return Err(Over::Taken),
            None if now >= self.claim_by_ms => return Err(Over::Closed),
            None => state.device = Some(*device),
        }
        state.phone = phone.chars().filter(|c| !c.is_control()).take(40).collect();
        Ok(())
    }

    fn finish(&self, over: Over) {
        {
            let mut state = self.state();
            if state.over.is_some() { return; }
            state.over = Some(over);
            state.waiting = None;
        }
        log(self, if over == Over::Refused { "refused" } else { "closed" });
        self.changed();
    }

    /// 볼 수 있는 칸을 지금 목록에서 다시 고른다. 나누던 자리가 사라졌으면 링크를 닫는다.
    async fn rows(&self, all: &[Value]) -> Option<Vec<Value>> {
        let seen = self.reach.lock().await.now(all);
        let Some(seen) = seen else { self.finish(Over::Closed); return None };
        let ids: Vec<String> = seen.iter().filter_map(|row| row["id"].as_str().map(str::to_owned)).collect();
        let moved = { let mut state = self.state(); let moved = state.panes != ids; state.panes = ids; moved };
        if moved { notify(); }
        Some(seen)
    }
}

/// 화면에 그릴 링크 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub id: String,
    pub scope: Scope,
    /// 링크를 달라고 한 캐릭터. 사람이 직접 열었으면 비어 있다.
    pub who: String,
    /// 연 폰 — 「아이폰 · 사파리」. 아직 아무도 안 열었으면 비어 있다.
    pub phone: String,
    /// 허락을 기다리는 폰의 숫자.
    pub number: Option<u8>,
    pub allow: Allow,
    pub watching: bool,
    pub opened_ms: u64,
    pub until_ms: u64,
    pub panes: Vec<String>,
}

fn shelf() -> &'static Mutex<HashMap<String, Arc<Share>>> {
    static SHELF: OnceLock<Mutex<HashMap<String, Arc<Share>>>> = OnceLock::new();
    SHELF.get_or_init(Default::default)
}

fn shares() -> std::sync::MutexGuard<'static, HashMap<String, Arc<Share>>> {
    shelf().lock().unwrap_or_else(|e| e.into_inner())
}

fn find(id: &str) -> Result<Arc<Share>> {
    shares().get(id).cloned().ok_or_else(|| anyhow!("그런 링크가 없어요(이미 닫혔을 수 있어요)"))
}

static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// 링크 상태가 바뀔 때 화면을 깨운다. 앱이 켤 때 한 번 건다.
pub fn on_change(wake: impl Fn() + Send + Sync + 'static) {
    let _ = CHANGED.set(Box::new(wake));
}

fn notify() {
    if let Some(wake) = CHANGED.get() { wake(); }
}

/// 열려 있는 링크들, 먼저 연 순서로.
pub fn list() -> Vec<Look> {
    let mut all: Vec<Look> = shares().values().filter_map(|share| {
        let state = share.state();
        if state.over.is_some() { return None; }
        Some(Look {
            id: share.id.clone(), scope: share.scope, who: share.who.clone(), phone: state.phone.clone(),
            number: state.waiting.as_ref().map(|waiting| waiting.number), allow: state.allow,
            watching: state.consent && !state.connections.is_empty(),
            opened_ms: share.opened_ms, until_ms: share.until_ms, panes: state.panes.clone(),
        })
    }).collect();
    all.sort_by(|a, b| (a.opened_ms, &a.id).cmp(&(b.opened_ms, &b.id)));
    all
}

/// 숫자를 맞춰 본 사람의 답. `number` 는 사람이 보고 누른 숫자다 — 누르는 사이 다른 연결로 바뀌었으면 받지 않는다.
/// 에이전트가 쓰는 소켓에는 이 길이 없다. 앱 화면의 단추만 부른다.
pub fn answer(id: &str, number: u8, allow: Option<Allow>) -> Result<()> {
    let share = find(id)?;
    {
        let mut state = share.state();
        ensure!(state.over.is_none() && state.waiting.as_ref().is_some_and(|w| w.number == number), "폰이 다시 연결돼 숫자가 바뀌었어요");
        state.waiting = None;
        if let Some(allow) = allow {
            state.consent = true;
            state.allow = allow;
        }
    }
    match allow {
        Some(_) => { log(&share, "allowed"); share.changed(); }
        None => share.finish(Over::Refused),
    }
    Ok(())
}

/// 보고 있는 폰이 할 수 있는 일을 바꾼다. 이것도 앱 화면의 스위치만 부른다.
pub fn permit(id: &str, allow: Allow) -> Result<()> {
    let share = find(id)?;
    share.state().allow = allow;
    log(&share, "allowed");
    share.changed();
    Ok(())
}

pub fn close(id: &str) -> Result<()> {
    find(id)?.finish(Over::Closed);
    Ok(())
}

/// 앱을 끌 때.
pub fn shutdown() {
    let all: Vec<_> = shares().values().cloned().collect();
    for share in all { share.finish(Over::Closed); }
}

/// 링크를 연다. 바깥 중계에 붙느라 1~3초 걸리니 화면을 그리는 스레드에서 부르지 않는다. `local` 은 이 앱의 창구(`http://127.0.0.1:8765`),
/// `anchor` 는 링크를 만드는 칸의 자리 열쇠다.
pub fn open(local: &str, anchor: &str, scope: Scope, minutes: u64, who: &str) -> Result<Value> {
    ensure!(!anchor.is_empty(), "어느 칸인지 모르겠어요");
    let desk = live::Desk::new(local)?;
    let (anchor, who) = (anchor.to_owned(), who.to_owned());
    live::block_on(async move {
        let rows = desk.panes().await?;
        // 못 여는 칸이면 문부터 세우지 않는다.
        scope::Reach::new(scope, &anchor, &rows).context(NOT_HERE)?;
        let door = kasa_net::door::Door::open().await?;
        let relay = door.relay()?;
        let share = Share::new(scope, &anchor, &who, minutes, &rows, &door.id())?;
        // 칸 표시가 폰이 열기 전부터 서게 볼 칸을 미리 고른다.
        share.rows(&rows).await;
        shares().insert(share.id.clone(), share.clone());
        tokio::spawn(live::keep(desk, share.clone(), door));
        log(&share, "opened");
        notify();
        let url = format!("{}#{relay}.{}.{}", page(), share.place, b64(&share.key));
        Ok(json!({ "id": share.id, "url": url, "scope": scope, "consent": scope.needs_consent(), "until_ms": share.until_ms, "claim_by_ms": share.claim_by_ms }))
    })
}

/// 소켓 `share.list` — 열쇠는 싣지 않는다. 링크는 만든 때 한 번만 알려 준다.
pub fn list_json() -> Value {
    json!({ "shares": list().iter().map(|look| json!({
        "id": look.id, "scope": look.scope, "who": look.who, "phone": look.phone, "waiting": look.number.is_some(), "watching": look.watching,
        "allow": look.allow, "opened_ms": look.opened_ms, "until_ms": look.until_ms, "panes": look.panes,
    })).collect::<Vec<_>>() })
}

/// 언제 누가 무엇을 열었고 어느 폰이 봤는지 — `~/.config/kasaterm/share-log.jsonl`. 열쇠와 링크는 적지 않는다.
fn log(share: &Share, what: &str) {
    let Some(path) = crate::shell::log::beside("KASATERM_SHARE_LOG", "share-log.jsonl") else { return };
    let state = share.state();
    let line = json!({ "at_ms": now_ms(), "id": share.id, "what": what, "scope": share.scope, "who": share.who, "phone": state.phone, "allow": state.allow, "panes": state.panes });
    drop(state);
    crate::shell::log::append(&path, &line);
}
