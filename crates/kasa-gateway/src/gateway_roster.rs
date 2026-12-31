//! 새 기기 허락과 기기 명단(`docs/device-join.md`).
//!
//! 로그인은 「누구인지」까지다. 이미 쓰던 기기가 있는 계정에 새로 로그인한 기기는 **허락을 기다리는** 상태로 서고, 쓰던 기기에서
//! 「허락」을 누르기 전에는 어느 길로도 못 들어온다([`guard`]). 거절 답은 503 `approval_pending` 이다 — 401·403 이면 이미
//! 깔린 앱이 로그인을 버린다.
//!
//! - 켜기: `KASA_RELAY_JOIN_APPROVAL=on`. 끄면 예전처럼 로그인만으로 들어온다(명단 창구는 그대로 답한다).
//! - 허락 없이 되는 것: 계정의 첫 기기, 같은 카사넷 열쇠로 다시 로그인한 기기(열쇠를 쥐고 있다는 증명을 낸다).
//! - 쓰던 기기를 다 잃었을 때: 기다리는 동안 쓰던 기기가 한 대도 안 나타나면 7일 뒤 들어오고 옛 기기는 모두 로그아웃된다.
//! - 동기화를 막아 둔 기기(`KASA_RELAY_SYNC_DENY`)는 남을 들이지도, 명단에 서명하지도 못한다 — 열쇠를 못 맡길 기기의 허락을 믿을 수 없다.
//! - 본진(`docs/home-base.md`)은 계정마다 하나, 카사넷 id 로 적는다 — 같은 기기가 다시 로그인해도 본진 그대로다.
//! - 컴퓨터끼리는 관문의 말이 아니라 기기 열쇠로 서명한 줄(`kasa_net::trust`)만 믿는다. 여기는 그 줄을 나르기만 한다.

use super::*;
use kasa_net::trust::{self, Statement, MAX_STATEMENTS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub(super) const PENDING: &str = "approval_pending";
const ENV: &str = "KASA_RELAY_JOIN_APPROVAL";
const ALONE_SECS: u64 = 7 * 24 * 3600;
/// 비밀번호를 아는 사람이 허락 카드를 끝없이 쌓지 못하게 — 넘으면 가장 오래 기다린 것부터 로그아웃한다.
const MAX_PENDING: usize = 5;
/// 전에 허락한 기기는 로그인하자마자 열쇠를 증명하고 들어온다 — 그 틈에는 묻지 않는다.
const ASK_AFTER: Duration = Duration::from_secs(3);
const RING_EVERY: Duration = Duration::from_secs(60);
const MAX_NODE_BYTES: usize = 4096;
/// 기다리는 기기의 토큰이 닿는 길.
const OPEN_PATHS: [&str; 5] = ["/relay/whoami", "/relay/logout", "/relay/roster", "/relay/roster/node", "/relay/login"];

pub(super) fn routes() -> Router<Gate> {
    Router::new()
        .route("/relay/roster", get(roster))
        .route("/relay/roster/node", axum::routing::post(report_node))
        .route("/relay/roster/statements", axum::routing::post(add_statements))
        .route("/relay/roster/home", axum::routing::post(choose_home))
        .route("/relay/roster/devices/{id}", axum::routing::post(decide))
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    /// 기기 id → 그 기기가 알린 카사넷 주소 `{id, relay, addrs, port}`. 열쇠 증명을 본 것만 적는다.
    #[serde(default)]
    nodes: HashMap<String, Value>,
    /// 계정 → 허락된 적이 있고 끊기지 않은 카사넷 id. 다시 로그인한 같은 기기를 알아보는 데 쓴다.
    #[serde(default)]
    known: HashMap<String, BTreeSet<String>>,
    #[serde(default)]
    statements: HashMap<String, Vec<Statement>>,
    /// 계정 → 본진의 카사넷 id.
    #[serde(default)]
    homes: HashMap<String, String>,
}

pub(super) struct Roster {
    path: Option<PathBuf>,
    pub(super) required: bool,
    book: Mutex<Book>,
    /// 계정 → 마지막으로 폰을 울린 때.
    rung: Mutex<HashMap<String, Instant>>,
}

impl Roster {
    pub(super) fn open(state: Option<&std::path::Path>) -> Self {
        let path = state.map(|p| p.with_file_name("relay-roster.json"));
        let book = path
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|e| eprintln!("[gateway] 기기 명단 파일을 못 읽었다: {e}")).ok()
            })
            .unwrap_or_default();
        let required = std::env::var(ENV).is_ok_and(|v| matches!(v.trim(), "1" | "on" | "true"));
        Self { path, required, book: Mutex::new(book), rung: Mutex::default() }
    }

    fn change<T>(&self, change: impl FnOnce(&mut Book) -> T) -> std::io::Result<T> {
        let mut book = self.book.lock().unwrap();
        let out = change(&mut book);
        if let Some(path) = &self.path {
            let body = serde_json::to_string(&*book).map_err(std::io::Error::other)?;
            kasa_identity::relay_auth::write_private(path, &body)?;
        }
        Ok(out)
    }

    /// 이 계정의 폰을 지금 울려도 되나 — 비밀번호를 아는 사람이 로그인을 되풀이해 알림을 쏟지 못하게.
    fn ring(&self, account: &str, now: Instant) -> bool {
        let mut rung = self.rung.lock().unwrap();
        rung.retain(|_, at| now.duration_since(*at) < RING_EVERY);
        if rung.contains_key(account) {
            return false;
        }
        rung.insert(account.to_string(), now);
        true
    }

    pub(super) fn remove_account(&self, account: &str, devices: &[String]) -> std::io::Result<()> {
        self.change(|book| {
            book.nodes.retain(|id, _| !devices.contains(id));
            book.known.remove(account);
            book.statements.remove(account);
            book.homes.remove(account);
        })
    }

    /// 나간 기기의 주소는 두지 않는다. 다시 로그인하면 새로 알린다.
    pub(super) fn forget_nodes(&self, devices: &[String]) {
        let held = self.book.lock().unwrap().nodes.keys().any(|id| devices.contains(id));
        if held {
            if let Err(e) = self.change(|book| book.nodes.retain(|id, _| !devices.contains(id))) {
                eprintln!("[gateway] 나간 기기의 주소를 못 지웠다: {e}");
            }
        }
    }

    fn node_id(&self, device: &str) -> Option<String> {
        node_id(self.book.lock().unwrap().nodes.get(device)?)
    }
}

fn node_id(node: &Value) -> Option<String> {
    node["id"].as_str().map(str::to_string)
}

/// 새 로그인이 허락을 기다려야 하나 — 같은 계정에 이미 들어와 있는 다른 기기가 있을 때만. 같은 기계의 옛 로그인은 이 로그인이
/// 갈아 끼우므로 세지 않는다. 세면 기기가 하나뿐인 사람이 다시 로그인했을 때 눌러 줄 기기가 없다.
pub(super) fn must_wait(devices: &HashMap<String, DeviceRec>, new: &DeviceRec) -> bool {
    new.kind != launcher::KIND
        && devices.values().any(|old| {
            old.member() && old.account == new.account
                && !(old.kind == new.kind && old.machine_id.is_some() && old.machine_id == new.machine_id)
        })
}

pub(super) async fn guard(
    State(gate): State<Gate>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if !OPEN_PATHS.contains(&request.uri().path()) {
        let headers = request.headers();
        if bearer(headers).into_iter().chain(socket_token(headers)).any(|token| gate.token_waiting(token)) {
            return refuse(StatusCode::SERVICE_UNAVAILABLE, PENDING);
        }
    }
    next.run(request).await
}

fn refuse(status: StatusCode, code: &str) -> axum::response::Response {
    let mut response = json_err(status, code);
    response.headers_mut().insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

fn reply(body: Value) -> axum::response::Response {
    ([(header::CACHE_CONTROL, "no-store"), (header::VARY, "Authorization")], axum::Json(body)).into_response()
}

impl DeviceRec {
    /// 들어와 있는 기기 — 폐기되지 않았고 허락을 기다리지 않는다. 런처는 앱 버전만 다뤄 사람을 들일 자격이 없다.
    fn member(&self) -> bool {
        self.revoked_at.is_none() && self.waiting.is_none() && self.kind != launcher::KIND
    }
}

impl Gate {
    fn may_vouch(&self, device_id: &str, rec: &DeviceRec) -> bool {
        !self.sync_deny.blocks(device_id, rec.machine_id.as_deref())
    }

    pub(super) fn token_waiting(&self, token: &str) -> bool {
        let want = kasa_identity::relay_auth::token_hash(token);
        self.devices.lock().unwrap().values().any(|d| d.revoked_at.is_none() && d.waiting.is_some() && d.token_hash == want)
    }

    /// 계정의 컴퓨터에 명단이 바뀌었다고 알린다. 모르는 버전은 이 글을 지나친다.
    pub(super) fn tell_roster(&self, account: &str) {
        for (_, up) in self.live.lock().unwrap().values() {
            if up.account.as_deref() == Some(account) {
                let _ = up.tx.try_send(Message::Text(r#"{"t":"roster"}"#.into()));
            }
        }
    }

    fn admit_device(&self, device_id: &str) -> std::io::Result<bool> {
        let admitted = self.change_devices(|devices| {
            let Some(device) = devices.get_mut(device_id).filter(|d| d.revoked_at.is_none()) else { return Ok(None) };
            device.waiting = None;
            Ok(Some(device.account.clone()))
        })?;
        let Some(account) = admitted else { return Ok(false) };
        if let Some(id) = self.roster.node_id(device_id) {
            self.roster.change(|book| book.known.entry(account.clone()).or_default().insert(id))?;
        }
        self.tell_roster(&account);
        Ok(true)
    }

    /// 기다리는 동안 쓰던 기기가 한 대도 안 나타났나 — 다 잃어버린 사람이 영영 못 들어오지 않게.
    fn waited_alone(&self, device_id: &str, rec: &DeviceRec) -> bool {
        rec.waiting.is_some_and(|since| {
            now_secs().saturating_sub(since) >= ALONE_SECS
                && !self.devices.lock().unwrap().iter().any(|(id, d)| id != device_id && d.member() && d.account == rec.account && d.last_seen > since)
        })
    }

    fn start_over(&self, device_id: &str, account: &str) -> std::io::Result<()> {
        let old: Vec<String> = self.devices.lock().unwrap().iter()
            .filter(|(id, d)| *id != device_id && d.account == account && d.revoked_at.is_none())
            .map(|(id, _)| id.clone()).collect();
        for id in &old {
            self.cut_device(id, account)?;
        }
        eprintln!("[gateway] 계정 {account} — 쓰던 기기가 7일 동안 안 나타나 {device_id} 로 새로 시작, 옛 기기 {}대 로그아웃", old.len());
        self.admit_device(device_id).map(|_| ())
    }

    /// 사람이 기기를 끊는다. 스스로 로그아웃한 것과 달리 같은 열쇠로 다시 와도 허락부터 받는다.
    pub(super) fn cut_device(&self, device_id: &str, account: &str) -> std::io::Result<bool> {
        self.roster.change(|book| {
            if let Some(id) = book.nodes.remove(device_id).as_ref().and_then(node_id) {
                if let Some(known) = book.known.get_mut(account) {
                    known.remove(&id);
                }
                if book.homes.get(account) == Some(&id) {
                    book.homes.remove(account);
                }
            }
        })?;
        let done = self.revoke(device_id)?;
        self.tell_roster(account);
        Ok(done)
    }

    /// 새로 로그인한 기기가 섰다 — 쓰던 기기에 알리고, 너무 많이 기다리면 오래된 것부터 내보낸다.
    pub(super) fn device_waits(&self, device_id: &str, account: &str, label: &str) {
        let mut waiting: Vec<(u64, String)> = self.devices.lock().unwrap().iter()
            .filter(|(_, d)| d.account == account && d.revoked_at.is_none())
            .filter_map(|(id, d)| Some((d.waiting?, id.clone()))).collect();
        waiting.sort();
        for (_, id) in waiting.iter().take(waiting.len().saturating_sub(MAX_PENDING)) {
            let _ = self.revoke(id);
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let (gate, id, account) = (self.clone(), device_id.to_string(), account.to_string());
        let name = if label.is_empty() { "새 기기".to_string() } else { format!("「{label}」") };
        runtime.spawn(async move {
            tokio::time::sleep(ASK_AFTER).await;
            if !gate.devices.lock().unwrap().get(&id).is_some_and(|d| d.revoked_at.is_none() && d.waiting.is_some()) {
                return;
            }
            gate.tell_roster(&account);
            if !gate.roster.ring(&account, Instant::now()) {
                return;
            }
            approvals::send_push(&gate, &account, json!({
                "aps": {"alert": {"title": format!("{name} 기기가 들어오려고 해요"), "body": "내가 로그인한 기기면 허락해 주세요."}, "sound": "default"},
                "kind": "device_join", "collapse": format!("join-{id}"),
            }));
        });
    }
}

async fn roster(State(gate): State<Gate>, headers: axum::http::HeaderMap) -> axum::response::Response {
    let Some((me, rec)) = gate.any_device_of(&headers).filter(|(_, d)| d.kind != launcher::KIND) else {
        return refuse(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    if gate.waited_alone(&me, &rec) && gate.start_over(&me, &rec.account).is_err() {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable");
    }
    let mut all: Vec<(String, DeviceRec)> = gate.devices.lock().unwrap().iter()
        .filter(|(_, d)| d.account == rec.account && d.revoked_at.is_none() && d.kind != launcher::KIND)
        .map(|(id, d)| (id.clone(), d.clone())).collect();
    all.sort_by(|a, b| (a.1.created, &a.0).cmp(&(b.1.created, &b.0)));
    if let Some(since) = all.iter().find(|(id, _)| *id == me).and_then(|(_, d)| d.waiting) {
        let mut members: Vec<(bool, &DeviceRec)> = all.iter().filter(|(_, d)| d.member()).map(|(id, d)| (gate.device_online(id), d)).collect();
        members.sort_by_key(|(online, d)| std::cmp::Reverse((*online, d.last_seen)));
        let asked: Vec<Value> = members.iter().map(|(online, d)| json!({"label": d.label, "kind": d.kind, "online": online})).collect();
        return reply(json!({"ok": true, "state": "waiting", "account": rec.account, "me": me, "since": since,
            "alone_at": since + ALONE_SECS, "asked": asked}));
    }
    let book = gate.roster.book.lock().unwrap();
    let devices: Vec<Value> = all.iter().map(|(id, d)| json!({
        "device_id": id, "kind": d.kind, "label": d.label, "machine_id": d.machine_id, "created": d.created,
        "last_seen": d.last_seen, "online": gate.device_online(id), "current": *id == me,
        "waiting": d.waiting, "node": book.nodes.get(id),
    })).collect();
    let statements = book.statements.get(&rec.account).cloned().unwrap_or_default();
    reply(json!({"ok": true, "state": "member", "account": rec.account, "me": me, "required": gate.roster.required,
        "devices": devices, "statements": statements, "home": book.homes.get(&rec.account)}))
}

#[derive(Deserialize)]
struct HomeChoice {
    /// 본진으로 삼을 기기의 카사넷 id. 없으면 본진을 두지 않는다.
    id: Option<String>,
}

/// 본진을 고른다. 들어와 있는 컴퓨터만 될 수 있고, 열쇠를 못 맡길 기기는 고르지도 되지도 못한다.
async fn choose_home(State(gate): State<Gate>, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> axum::response::Response {
    let Some((me, rec)) = gate.device_of(&headers) else { return refuse(StatusCode::UNAUTHORIZED, "unauthorized") };
    if !gate.may_vouch(&me, &rec) {
        return refuse(StatusCode::FORBIDDEN, "vouch_not_allowed");
    }
    let Ok(HomeChoice { id }) = serde_json::from_slice::<HomeChoice>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request");
    };
    if let Some(id) = &id {
        let holders: Vec<String> = gate.roster.book.lock().unwrap().nodes.iter()
            .filter(|(_, node)| node_id(node).as_ref() == Some(id)).map(|(device, _)| device.clone()).collect();
        let found = gate.devices.lock().unwrap().iter()
            .find(|(device, d)| holders.contains(device) && d.member() && d.account == rec.account && d.kind == "desktop")
            .map(|(device, d)| (device.clone(), d.clone()));
        let Some((device, target)) = found else { return refuse(StatusCode::NOT_FOUND, "no_such_device") };
        if !gate.may_vouch(&device, &target) {
            return refuse(StatusCode::FORBIDDEN, "home_not_allowed");
        }
    }
    let saved = gate.roster.change(|book| match id {
        Some(id) => book.homes.insert(rec.account.clone(), id.clone()).as_ref() != Some(&id),
        None => book.homes.remove(&rec.account).is_some(),
    });
    match saved {
        Ok(changed) => {
            if changed {
                eprintln!("[gateway] 계정 {} — {me} 가 본진을 바꿈", rec.account);
                gate.tell_roster(&rec.account);
            }
            reply(json!({"ok": true}))
        }
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
}

#[derive(Deserialize)]
struct NodeReport {
    node: Value,
    proof: String,
}

/// 이 기기의 카사넷 주소. 열쇠를 쥐고 있다는 증명이 맞아야 받는다. 전에 허락된 열쇠면 기다리지 않고 들어온다.
async fn report_node(State(gate): State<Gate>, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> axum::response::Response {
    let Some((me, rec)) = gate.any_device_of(&headers).filter(|(_, d)| d.kind != launcher::KIND) else {
        return refuse(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    if body.len() > MAX_NODE_BYTES {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");
    }
    let Ok(NodeReport { node, proof }) = serde_json::from_slice::<NodeReport>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request");
    };
    let Some(id) = kasa_net::peer::addr_from_json(&node).map(|addr| addr.id.to_string()) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_node");
    };
    if !trust::proven(&id, &rec.account, &me, &proof) {
        return refuse(StatusCode::FORBIDDEN, "bad_proof");
    }
    let kept: serde_json::Map<String, Value> = ["relay", "relay_preferred", "addrs", "port"].into_iter()
        .filter_map(|key| Some((key.to_string(), node.get(key)?.clone())))
        .chain([("id".to_string(), Value::from(id.clone()))]).collect();
    let node = Value::Object(kept);
    let saved = gate.roster.change(|book| {
        let changed = book.nodes.get(&me) != Some(&node);
        book.nodes.insert(me.clone(), node);
        let known = book.known.entry(rec.account.clone()).or_default();
        if rec.waiting.is_none() {
            known.insert(id.clone());
        }
        (changed, known.contains(&id))
    });
    let Ok((changed, known)) = saved else { return refuse(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable") };
    if rec.waiting.is_some() && known {
        if gate.admit_device(&me).is_err() {
            return refuse(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable");
        }
        eprintln!("[gateway] 계정 {} 기기 {me} — 전에 허락한 기기라 바로 들임", rec.account);
    } else if changed {
        gate.tell_roster(&rec.account);
    }
    reply(json!({"ok": true, "waiting": rec.waiting.is_some() && !known}))
}

/// 부른 기기가 제 카사넷 열쇠로 서명한 줄만 받는다. 같은 줄은 한 번만 둔다.
fn keep(gate: &Gate, me: &str, account: &str, incoming: Vec<Statement>) -> Result<bool, (StatusCode, &'static str)> {
    if incoming.is_empty() {
        return Ok(false);
    }
    let mine = gate.roster.node_id(me).ok_or((StatusCode::CONFLICT, "node_required"))?;
    if !incoming.iter().all(|s| s.by.to_string() == mine && s.at <= now_secs() + 600 && s.valid(account)) {
        return Err((StatusCode::FORBIDDEN, "bad_statement"));
    }
    gate.roster.change(|book| {
        let list = book.statements.entry(account.to_string()).or_default();
        let fresh: Vec<Statement> = incoming.into_iter().filter(|s| !list.iter().any(|have| have.sig == s.sig)).collect();
        if list.len() + fresh.len() > MAX_STATEMENTS {
            return Err((StatusCode::PAYLOAD_TOO_LARGE, "too_many_statements"));
        }
        let changed = !fresh.is_empty();
        list.extend(fresh);
        Ok(changed)
    }).map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"))?
}

#[derive(Deserialize)]
struct Statements {
    statements: Vec<Statement>,
}

async fn add_statements(State(gate): State<Gate>, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> axum::response::Response {
    let Some((me, rec)) = gate.device_of(&headers) else { return refuse(StatusCode::UNAUTHORIZED, "unauthorized") };
    if !gate.may_vouch(&me, &rec) {
        return refuse(StatusCode::FORBIDDEN, "vouch_not_allowed");
    }
    let Ok(Statements { statements }) = serde_json::from_slice::<Statements>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request");
    };
    match keep(&gate, &me, &rec.account, statements) {
        Ok(changed) => {
            if changed {
                gate.tell_roster(&rec.account);
            }
            reply(json!({"ok": true}))
        }
        Err((status, code)) => refuse(status, code),
    }
}

#[derive(Deserialize)]
struct Decision {
    allow: bool,
    #[serde(default)]
    statement: Option<Statement>,
}

/// 「허락」·「거절」·「끊기」. 허락을 기다리는 기기는 스스로를 들일 수 없다 — 문([`guard`])이 이 길을 막는다.
async fn decide(
    State(gate): State<Gate>,
    AxPath(target): AxPath<String>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> axum::response::Response {
    let Some((me, rec)) = gate.device_of(&headers) else { return refuse(StatusCode::UNAUTHORIZED, "unauthorized") };
    if !gate.may_vouch(&me, &rec) {
        return refuse(StatusCode::FORBIDDEN, "vouch_not_allowed");
    }
    let Ok(Decision { allow, statement }) = serde_json::from_slice::<Decision>(&body) else {
        return refuse(StatusCode::BAD_REQUEST, "bad_request");
    };
    let found = gate.devices.lock().unwrap().get(&target).is_some_and(|d| d.account == rec.account && d.revoked_at.is_none());
    if !found {
        return refuse(StatusCode::NOT_FOUND, "no_such_device");
    }
    if let Some(statement) = statement {
        let act = if allow { trust::Act::Add } else { trust::Act::Remove };
        // 카드에 보인 기기와 서명한 기기가 같아야 한다.
        if statement.act != act || gate.roster.node_id(&target) != Some(statement.subject.id.to_string()) {
            return refuse(StatusCode::CONFLICT, "node_changed");
        }
        if let Err((status, code)) = keep(&gate, &me, &rec.account, vec![statement]) {
            return refuse(status, code);
        }
    }
    let done = if allow { gate.admit_device(&target) } else { gate.cut_device(&target, &rec.account) };
    match done {
        Ok(true) => {
            eprintln!("[gateway] 계정 {} — {me} 가 {target} 를 {}", rec.account, if allow { "들임" } else { "끊음" });
            reply(json!({"ok": true}))
        }
        Ok(false) => refuse(StatusCode::NOT_FOUND, "no_such_device"),
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
}

#[cfg(test)]
#[path = "gateway_roster/tests.rs"]
mod tests;
