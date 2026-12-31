//! 이 기기가 믿는 기기 명단과 새 기기 허락(`docs/device-join.md`).
//!
//! - 관문 명단(`GET /relay/roster`)을 받아 이 기기의 명단 파일(`device-trust.json`)에 합친다. 관문은 기기를 찾아 줄 뿐이고,
//!   컴퓨터를 들일지는 서명(`kasa_net::trust`)으로만 정한다.
//! - 믿는 컴퓨터는 주소를 적지 않아도 기기 목록에 서고 카사넷으로 곧장 이어진다(`machines::set_account_machines`).
//! - 이미 ssh 로 잇던 컴퓨터는 묻지 않고 이 기기가 서명한다 — 지금도 서로 셸을 열 수 있는 사이다.
//! - 관문에 이 창구가 없으면(옛 버전) 아무 일도 안 하고 예전처럼 돈다.

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use kasa_net::identity;
use kasa_net::iroh::EndpointId;
use kasa_net::trust::{Act, Kind, Ledger, Standing, Statement, Subject};
use serde_json::{json, Value};

use crate::device_auth::DeviceCred;
use crate::kasanet::fit::{Fit, Power};
use crate::machines::AccountMachine;

/// 기기의 카사넷 id.
pub type NodeId = EndpointId;

const FILE: &str = "device-trust.json";
/// 마지막으로 이은 컴퓨터들의 주소 — 관문이 안 닿아도 다시 이어지게.
const PEERS_FILE: &str = "device-peers.json";
/// 본진의 카사넷 id — 관문이 안 닿아도 본진을 거치는 길은 서게.
const HOME_FILE: &str = "device-home.json";
const EVERY: Duration = Duration::from_secs(60);
/// 허락을 기다리는 동안은 자주 묻는다 — 사람이 옆 기기에서 누르고 이 화면을 보고 있다.
const WAITING_EVERY: Duration = Duration::from_secs(4);
/// 관문이 다시 떠 주소를 잃었을 때를 위해 바뀌지 않아도 가끔 다시 알린다.
const REPORT_EVERY: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// 로그인하지 않았거나 관문에 이 창구가 없다.
    #[default]
    Off,
    /// 로그인은 됐고 쓰던 기기의 허락을 기다린다.
    Waiting,
    Member,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub device_id: String,
    /// 관문이 적은 종류 — `desktop`·`phone`·그 밖.
    pub kind: String,
    pub label: String,
    pub machine_id: Option<String>,
    pub online: bool,
    /// 관문이 마지막으로 이 기기를 본 때(유닉스 초).
    pub last_seen: u64,
    pub current: bool,
    /// 허락을 기다리기 시작한 때(유닉스 초).
    pub waiting: Option<u64>,
    pub node: Option<Value>,
    /// 이 기기가 서명을 따라 믿는 기기.
    pub trusted: bool,
}

impl Device {
    fn node_id(&self) -> Option<EndpointId> {
        kasa_net::peer::addr_from_json(self.node.as_ref()?).map(|addr| addr.id)
    }

    /// 본진이 될 수 있는 컴퓨터면 그 id.
    pub fn home_id(&self) -> Option<NodeId> {
        self.node_id().filter(|_| self.kind == "desktop")
    }

    /// 사람에게 물어볼 기기 — 허락을 기다리거나, 이 계정의 컴퓨터인데 아직 이 기기와 이어지지 않았다.
    pub fn asks(&self) -> bool {
        !self.current && (self.waiting.is_some() || self.kind == "desktop" && self.node.is_some() && !self.trusted)
    }

    pub fn name(&self) -> &str {
        if self.label.is_empty() { "이름 없는 기기" } else { &self.label }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub phase: Phase,
    /// 기다리는 동안 물어본 기기 이름들 — 켜져 있는 것부터.
    pub asked: Vec<(String, bool)>,
    /// 새로 로그인한 기기가 모두 허락을 기다리는 관문인가. 아니면 컴퓨터끼리 잇는 것만 묻는다.
    pub required: bool,
    pub devices: Vec<Device>,
    /// 본진(`docs/home-base.md`)을 고를 수 있는 관문인가.
    pub homes: bool,
    /// 본진의 카사넷 id.
    pub home: Option<EndpointId>,
}

/// 본진으로 고를 수 있는 컴퓨터 한 대.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub id: EndpointId,
    pub name: String,
    pub current: bool,
    /// 관문이 보기에 켜져 있다.
    pub online: bool,
    /// 이 기기와 이어져 있다.
    pub linked: bool,
    /// 스스로 알린 값. 본진을 모르는 옛 버전이거나 안 이어졌으면 없다.
    pub fit: Option<Fit>,
    pub chosen: bool,
}

impl Candidate {
    pub fn usable(&self) -> bool {
        self.linked && self.fit.is_some_and(|fit| fit.power != Power::Battery && fit.reach != Some(false))
    }

    fn rank(&self) -> (bool, bool, bool, bool) {
        let fit = self.fit.unwrap_or_default();
        (self.usable(), fit.power == Power::Always, fit.reach == Some(true), !self.current)
    }
}

impl State {
    /// 허락 카드에 세울 기기들. 오래 기다린 것부터.
    pub fn asking(&self) -> Vec<&Device> {
        let mut list: Vec<&Device> = self.devices.iter().filter(|d| self.phase == Phase::Member && d.asks()).collect();
        list.sort_by_key(|d| (d.waiting.is_none(), d.waiting, d.device_id.clone()));
        list
    }

    pub fn is_home(&self, device: &Device) -> bool {
        self.home.is_some() && device.node_id() == self.home
    }

    /// 본진 후보 — 나은 것부터. 맨 앞이 쓸 만하면 그것을 권한다.
    pub fn candidates(&self) -> Vec<Candidate> {
        let mut list: Vec<Candidate> = self.devices.iter()
            .filter(|d| d.kind == "desktop" && d.waiting.is_none() && (d.current || d.trusted))
            .filter_map(|d| {
                let id = d.node_id()?;
                let fit = if d.current { Some(crate::kasanet::fit::own()) } else { crate::kasanet::fit::of(&id) };
                Some(Candidate { id, name: d.name().to_string(), current: d.current, online: d.current || d.online, linked: d.current || crate::kasanet::carries(&id), fit, chosen: self.home == Some(id) })
            })
            .collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.rank()));
        list
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static LEDGER: Mutex<Option<Ledger>> = Mutex::new(None);
static ON_CHANGE: OnceLock<Box<dyn Fn(&State) + Send + Sync>> = OnceLock::new();

pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// 상태가 바뀔 때마다 불린다. 앱이 켜질 때 한 번 건다.
pub fn on_change(call: impl Fn(&State) + Send + Sync + 'static) {
    let _ = ON_CHANGE.set(Box::new(call));
}

fn publish(next: State) {
    {
        let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref() == Some(&next) {
            return;
        }
        *slot = Some(next.clone());
    }
    if let Some(call) = ON_CHANGE.get() {
        call(&next);
    }
}

fn signal() -> &'static tokio::sync::Notify {
    static SIGNAL: OnceLock<tokio::sync::Notify> = OnceLock::new();
    SIGNAL.get_or_init(tokio::sync::Notify::new)
}

/// 지금 다시 읽는다 — 관문이 명단이 바뀌었다고 알렸거나 로그인이 바뀌었다.
pub fn poke() {
    signal().notify_one();
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// 이 기기의 로그인. 격리 실행은 사람의 로그인을 빌리지 않는다 — 임시 열쇠가 사람 기기 이름으로 올라간다.
fn credential() -> Option<DeviceCred> {
    if let Some((cred, _)) = crate::device_auth::capture() {
        return Some(cred);
    }
    std::env::var_os("KASATERM_DEVICE_FILE")?;
    crate::device_auth::for_gateway(&crate::mobile::gateway()?)
}

fn path(name: &str) -> Option<PathBuf> {
    if crate::kasanet::throwaway_key() {
        return None;
    }
    Some(identity::default_key_path()?.with_file_name(name))
}

fn load(account: &str) -> Ledger {
    path(FILE)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str::<Ledger>(&text).ok())
        .filter(|ledger| ledger.account == account)
        .unwrap_or_else(|| Ledger::new(account))
}

fn store(ledger: &Ledger) {
    write(FILE, ledger);
}

fn write(name: &str, body: &impl serde::Serialize) {
    let Some(path) = path(name) else { return };
    let written = serde_json::to_string_pretty(body)
        .map_err(std::io::Error::other)
        .and_then(|text| kasa_identity::relay_auth::write_private(&path, &text));
    if let Err(e) = written {
        eprintln!("[roster] {name} 를 못 남겼다: {e}");
    }
}

/// 앱이 막 떴을 때 — 관문에 묻기 전에 지난번 주소로 먼저 잇는다. 그 사이 끊은 기기는 명단에 없어 빠진다.
async fn restore() {
    let (Some(cred), Some(key), Some(saved)) = (credential(), crate::kasanet::secret_key(), path(PEERS_FILE)) else { return };
    let peers: Vec<AccountMachine> = std::fs::read_to_string(saved).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let standing = with_ledger(&cred.account, |ledger| ledger.standing(&key.public()));
    let peers = peers.into_iter().filter(|p| {
        kasa_net::peer::addr_from_json(&p.node).is_some_and(|addr| standing.members.get(&addr.id).is_some_and(|m| m.kind == Kind::Desktop))
    }).collect();
    crate::machines::set_account_machines(peers);
    let home = path(HOME_FILE).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Option<EndpointId>>(&t).ok()).flatten();
    crate::kasanet::home::set(home.filter(|id| *id == key.public() || standing.members.contains_key(id))).await;
}

/// 본진을 바꿔 걸고 다음 켤 때를 위해 적어 둔다.
async fn settle_home(home: Option<EndpointId>) {
    static LAST: Mutex<Option<Option<EndpointId>>> = Mutex::new(None);
    crate::kasanet::home::set(home).await;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if *last != Some(home) {
        write(HOME_FILE, &home);
        *last = Some(home);
    }
}

/// 이 계정의 명단을 쥐고 고친다. 바뀌었으면 파일에도 남긴다.
fn with_ledger<T>(account: &str, change: impl FnOnce(&mut Ledger) -> T) -> T {
    let mut slot = LEDGER.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_none_or(|ledger| ledger.account != account) {
        *slot = Some(load(account));
    }
    let ledger = slot.get_or_insert_with(|| Ledger::new(account));
    let before = ledger.clone();
    let out = change(ledger);
    if *ledger != before {
        store(ledger);
    }
    out
}

/// 사람이 끊은 기기인가 — ssh 로 다시 배워도 허용 목록에 넣지 않는다.
pub(crate) fn is_removed(id: &EndpointId) -> bool {
    let Some(key) = crate::kasanet::secret_key() else { return false };
    let mut slot = LEDGER.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        let Some(cred) = credential() else { return false };
        *slot = Some(load(&cred.account));
    }
    slot.as_ref().is_some_and(|ledger| ledger.standing(&key.public()).removed.contains(id))
}

enum Reply {
    Ok(Value),
    /// 이 창구가 없는 관문.
    Missing,
    LoggedOut,
    Failed(String),
}

async fn call(request: reqwest::RequestBuilder, token: &str) -> Reply {
    let response = match request.bearer_auth(token).send().await {
        Ok(response) => response,
        Err(e) => return Reply::Failed(e.to_string()),
    };
    match response.status().as_u16() {
        200..=299 => response.json().await.map_or_else(|e| Reply::Failed(e.to_string()), Reply::Ok),
        401 => Reply::LoggedOut,
        404 | 405 => Reply::Missing,
        status => {
            let body: Value = response.json().await.unwrap_or_default();
            Reply::Failed(body["error"].as_str().map_or_else(|| format!("HTTP {status}"), str::to_string))
        }
    }
}

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build().ok()
}

fn url(cred: &DeviceCred, path: &str) -> String {
    format!("{}/relay/roster{path}", cred.relay.trim_end_matches('/'))
}

/// 관문에 알릴 이 기기 주소 — 화면 서비스·보기 앱 칸은 빼고 이어지는 데 드는 것만.
fn own_node() -> Option<Value> {
    let info = crate::kasanet::info()?;
    let keep = ["id", "relay", "relay_preferred", "addrs", "port"];
    Some(Value::Object(keep.into_iter().filter_map(|key| Some((key.to_string(), info.get(key).filter(|v| !v.is_null())?.clone()))).collect()))
}

/// 카사넷이 뜬 뒤 한 번. 로그인·로그아웃·관문의 알림에 깨어난다.
pub(crate) async fn run() {
    let Some(client) = client() else { return };
    restore().await;
    let mut reported: Option<(String, Value, Instant)> = None;
    loop {
        let wait = turn(&client, &mut reported).await;
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = signal().notified() => {}
        }
    }
}

async fn turn(client: &reqwest::Client, reported: &mut Option<(String, Value, Instant)>) -> Duration {
    let (Some(cred), Some(key), Some(node)) = (credential(), crate::kasanet::secret_key(), own_node()) else {
        apply(&[], &Standing::default());
        settle_home(None).await;
        publish(State::default());
        return Duration::from_secs(10);
    };
    let due = reported.as_ref().is_none_or(|(token, sent, at)| *token != cred.token || *sent != node || at.elapsed() >= REPORT_EVERY);
    if due {
        let proof = kasa_net::trust::prove(&key, &cred.account, &cred.device_id);
        match call(client.post(url(&cred, "/node")).json(&json!({"node": node, "proof": proof})), &cred.token).await {
            Reply::Ok(_) => *reported = Some((cred.token.clone(), node, Instant::now())),
            Reply::Missing => {
                publish(State::default());
                return Duration::from_secs(3600);
            }
            Reply::LoggedOut => return logged_out(&cred).await,
            Reply::Failed(why) => eprintln!("[roster] 이 기기 주소를 못 알림: {why}"),
        }
    }
    let view = match call(client.get(url(&cred, "")), &cred.token).await {
        Reply::Ok(view) => view,
        Reply::Missing => {
            publish(State::default());
            return Duration::from_secs(3600);
        }
        Reply::LoggedOut => return logged_out(&cred).await,
        // 관문이 잠깐 안 닿아도 이미 아는 명단은 그대로 쓴다.
        Reply::Failed(_) => return Duration::from_secs(15),
    };
    if view["state"] == "waiting" {
        let asked = view["asked"].as_array().into_iter().flatten()
            .map(|a| (a["label"].as_str().unwrap_or_default().to_string(), a["online"].as_bool().unwrap_or(false)))
            .filter(|(label, _)| !label.is_empty()).collect();
        publish(State { phase: Phase::Waiting, asked, ..State::default() });
        return WAITING_EVERY;
    }
    let was_waiting = state().phase == Phase::Waiting;
    let me = key.public();
    let statements: Vec<Statement> = view["statements"].as_array().into_iter().flatten()
        .filter_map(|s| serde_json::from_value(s.clone()).ok()).collect();
    let mut devices = devices_of(&view);
    let linked = crate::kasanet::linked_ids();
    let (standing, fresh) = with_ledger(&cred.account, |ledger| {
        ledger.merge(&me, &statements, now());
        ledger.adopt(&me);
        let standing = ledger.standing(&me);
        let known: Vec<Statement> = unasked(&devices, &linked, &ledger.roots, &standing).into_iter()
            .map(|subject| Statement::sign(&key, &cred.account, Act::Add, subject, now()))
            .collect();
        ledger.merge(&me, &known, now());
        (ledger.standing(&me), unsent(ledger, &me, &statements))
    });
    if !fresh.is_empty() {
        if let Reply::Failed(why) = call(client.post(url(&cred, "/statements")).json(&json!({"statements": fresh})), &cred.token).await {
            eprintln!("[roster] 서명한 줄을 못 올림: {why}");
        }
    }
    for device in &mut devices {
        device.trusted = device.node_id().is_some_and(|id| standing.members.contains_key(&id));
    }
    apply(&devices, &standing);
    // 관문은 본진을 가리킬 뿐이다. 이 기기가 서명을 따라 믿는 컴퓨터가 아니면 거쳐 가지 않는다.
    let home = view["home"].as_str().and_then(|id| EndpointId::from_str(id).ok())
        .filter(|id| *id == me || standing.members.get(id).is_some_and(|m| m.kind == Kind::Desktop));
    settle_home(home).await;
    publish(State { phase: Phase::Member, required: view["required"] == true, devices, homes: view.get("home").is_some(), home, ..State::default() });
    if was_waiting {
        // 기다리는 동안 관문이 거절하던 것들을 곧바로 다시 잇는다.
        crate::uplink::poke();
        crate::account_sync::poke();
    }
    EVERY
}

async fn logged_out(cred: &DeviceCred) -> Duration {
    crate::device_auth::reject_token(&cred.token);
    apply(&[], &Standing::default());
    settle_home(None).await;
    publish(State::default());
    Duration::from_secs(30)
}

/// 묻지 않고 서명할 컴퓨터 — 이미 ssh 로 잇던 것과, 이 기기를 들인 것(그쪽 사람이 방금 「허락」을 눌렀다).
fn unasked(devices: &[Device], linked: &HashSet<EndpointId>, roots: &BTreeSet<EndpointId>, standing: &Standing) -> Vec<Subject> {
    devices.iter()
        .filter(|d| !d.current && d.waiting.is_none() && d.kind == "desktop")
        .filter_map(|d| Some((d, d.node_id()?)))
        .filter(|(_, id)| linked.contains(id) || roots.contains(id))
        .filter(|(_, id)| !standing.members.contains_key(id) && !standing.removed.contains(id))
        .map(|(d, id)| subject(d, id))
        .collect()
}

/// 이 기기가 서명했는데 관문에 아직 없는 줄.
fn unsent(ledger: &Ledger, me: &EndpointId, there: &[Statement]) -> Vec<Statement> {
    ledger.statements.iter().filter(|s| s.by == *me && !there.iter().any(|t| t.sig == s.sig)).cloned().collect()
}

fn devices_of(view: &Value) -> Vec<Device> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    view["devices"].as_array().into_iter().flatten().filter(|d| d["device_id"].is_string()).map(|d| Device {
        device_id: text(&d["device_id"]),
        kind: text(&d["kind"]),
        label: text(&d["label"]).chars().filter(|c| !c.is_control()).take(60).collect(),
        machine_id: d["machine_id"].as_str().map(str::to_string),
        online: d["online"].as_bool().unwrap_or(false),
        last_seen: d["last_seen"].as_u64().unwrap_or(0),
        current: d["current"].as_bool().unwrap_or(false),
        waiting: d["waiting"].as_u64(),
        node: d.get("node").filter(|n| n.is_object()).cloned(),
        trusted: false,
    }).collect()
}

fn subject(device: &Device, id: EndpointId) -> Subject {
    let kind = match device.kind.as_str() {
        "desktop" => Kind::Desktop,
        "phone" => Kind::Phone,
        _ => Kind::Viewer,
    };
    Subject { id, kind, machine_id: device.machine_id.clone(), label: device.label.clone() }
}

/// 믿는 컴퓨터를 기기 목록과 카사넷에 잇고, 끊긴 기기를 떼어 낸다.
fn apply(devices: &[Device], standing: &Standing) {
    let peers = devices.iter()
        .filter(|d| !d.current && d.waiting.is_none() && d.kind == "desktop")
        .filter_map(|d| {
            let member = standing.members.get(&d.node_id()?).filter(|m| m.kind == Kind::Desktop)?;
            Some(AccountMachine {
                machine_id: member.machine_id.clone().or_else(|| d.machine_id.clone())?,
                label: if d.label.is_empty() { member.label.clone() } else { d.label.clone() },
                node: d.node.clone()?,
            })
        })
        .collect::<Vec<_>>();
    write_peers(&peers);
    crate::machines::set_account_machines(peers);
    for id in &standing.removed {
        crate::kasanet::cut(id);
    }
}

fn write_peers(peers: &[AccountMachine]) {
    static LAST: Mutex<Option<Vec<AccountMachine>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_deref() != Some(peers) {
        write(PEERS_FILE, &peers);
        *last = Some(peers.to_vec());
    }
}

/// 「허락」·「거절」·「끊기」. 사람이 누른 단추만 부른다. 관문이 받은 뒤 이 기기 명단에도 남긴다.
pub fn decide(device_id: &str, allow: bool) -> Result<(), String> {
    let device_id = device_id.to_string();
    apart(async move { decide_now(&device_id, allow).await })
}

/// 본진을 고르거나(`None` 이면) 거둔다. 사람이 누른 단추만 부른다.
pub fn choose_home(id: Option<EndpointId>) -> Result<(), String> {
    apart(async move {
        let cred = credential().ok_or("로그인돼 있지 않아요")?;
        let client = client().ok_or("관문에 물을 수 없어요")?;
        let request = client.post(url(&cred, "/home")).json(&json!({"id": id.map(|id| id.to_string())}));
        let done = match call(request, &cred.token).await {
            Reply::Ok(_) => Ok(()),
            Reply::Failed(code) if code == "vouch_not_allowed" => Err("이 기기에서는 본진을 바꿀 수 없어요".into()),
            Reply::Failed(code) if code == "home_not_allowed" => Err("그 기기는 본진으로 쓸 수 없게 막아 뒀어요".into()),
            Reply::Missing => Err("그 기기가 명단에 없어요".into()),
            Reply::LoggedOut => Err("로그인이 풀렸어요 — 다시 로그인해 주세요".into()),
            Reply::Failed(why) => Err(format!("관문이 받지 않았어요({why})")),
        };
        poke();
        done
    })
}

/// 부르는 스레드의 런타임과 섞이지 않게 따로 돌리고 끝까지 기다린다.
fn apart(work: impl std::future::Future<Output = Result<(), String>> + Send + 'static) -> Result<(), String> {
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        runtime.block_on(work)
    })
    .join()
    .map_err(|_| "처리하지 못했어요".to_string())?
}

async fn decide_now(device_id: &str, allow: bool) -> Result<(), String> {
    let cred = credential().ok_or("로그인돼 있지 않아요")?;
    let key = crate::kasanet::secret_key().ok_or("카사넷이 꺼져 있어요")?;
    let device = state().devices.into_iter().find(|d| d.device_id == device_id).ok_or("그 기기가 명단에 없어요")?;
    // 옛 버전 기기는 주소를 안 알린다. 그때는 관문의 허락만 남고 컴퓨터끼리는 이어지지 않는다.
    let statement = device.node_id().map(|id| {
        let act = if allow { Act::Add } else { Act::Remove };
        Statement::sign(&key, &cred.account, act, subject(&device, id), now())
    });
    let client = client().ok_or("관문에 물을 수 없어요")?;
    let request = client.post(url(&cred, &format!("/devices/{device_id}"))).json(&json!({"allow": allow, "statement": statement}));
    match call(request, &cred.token).await {
        Reply::Ok(_) => {}
        Reply::Failed(code) if code == "node_changed" => {
            poke();
            return Err("그 기기 주소가 방금 바뀌었어요. 다시 눌러 주세요.".into());
        }
        Reply::Missing => return Err("그 기기가 이미 나갔어요".into()),
        Reply::LoggedOut => return Err("로그인이 풀렸어요 — 다시 로그인해 주세요".into()),
        Reply::Failed(why) => return Err(format!("관문이 받지 않았어요({why})")),
    }
    if let Some(statement) = statement {
        with_ledger(&cred.account, |ledger| ledger.merge(&key.public(), &[statement], now()));
    }
    poke();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_net::iroh::SecretKey;

    fn view(key: &SecretKey, extra: Value) -> Value {
        let mut row = json!({"device_id": "dev_b", "kind": "desktop", "label": "거실 PC", "machine_id": "machine-b",
            "online": true, "current": false, "node": {"id": key.public().to_string(), "port": 8765, "addrs": []}});
        row.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({"devices": [{"device_id": "dev_a", "kind": "desktop", "current": true}, row]})
    }

    #[test]
    fn a_waiting_device_asks_and_a_trusted_one_does_not() {
        let key = SecretKey::generate();
        let state = |extra: Value, trusted: bool| {
            let mut devices = devices_of(&view(&key, extra));
            devices[1].trusted = trusted;
            State { phase: Phase::Member, devices, ..State::default() }
        };
        assert_eq!(state(json!({"waiting": 5}), false).asking().len(), 1);
        assert_eq!(state(json!({}), false).asking().len(), 1, "이 기기와 아직 안 이어진 컴퓨터도 묻는다");
        assert!(state(json!({}), true).asking().is_empty());
        assert!(state(json!({"kind": "phone"}), false).asking().is_empty(), "이미 들어온 폰은 관문 길로 온다");
        assert!(state(json!({"node": null}), false).asking().is_empty(), "옛 버전은 이을 주소가 없다");
        assert_eq!(state(json!({"node": null, "waiting": 5}), false).asking().len(), 1);
    }

    #[test]
    fn the_device_that_let_me_in_is_linked_back_without_asking() {
        let (me, office) = (SecretKey::generate(), SecretKey::generate());
        let devices = devices_of(&view(&office, json!({})));
        let mut ledger = Ledger::new("acct");
        let letter = Statement::sign(&office, "acct", Act::Add, Subject { id: me.public(), kind: Kind::Desktop, machine_id: None, label: "x".into() }, 10);
        ledger.merge(&me.public(), &[letter], 100);
        let ask = |ledger: &Ledger, linked: &HashSet<EndpointId>| unasked(&devices, linked, &ledger.roots, &ledger.standing(&me.public())).len();
        assert_eq!(ask(&ledger, &HashSet::new()), 0, "아무 근거 없는 컴퓨터는 사람에게 묻는다");
        assert_eq!(ask(&ledger, &HashSet::from([office.public()])), 1, "ssh 로 잇던 컴퓨터");
        ledger.adopt(&me.public());
        assert_eq!(ask(&ledger, &HashSet::new()), 1);
        ledger.merge(&me.public(), &[Statement::sign(&me, "acct", Act::Add, subject(&devices[1], office.public()), 20)], 100);
        assert_eq!(ask(&ledger, &HashSet::new()), 0, "한 번이면 된다");
        assert!(ledger.standing(&me.public()).members.contains_key(&office.public()));
        ledger.merge(&me.public(), &[Statement::sign(&me, "acct", Act::Remove, subject(&devices[1], office.public()), 30)], 100);
        assert_eq!(ask(&ledger, &HashSet::from([office.public()])), 0, "사람이 끊은 기기는 저절로 돌아오지 않는다");
    }

    #[test]
    fn the_best_home_is_on_plugged_in_and_reachable() {
        let candidate = |name: &str, online: bool, current: bool, fit: Option<Fit>| Candidate {
            id: SecretKey::generate().public(), name: name.into(), current, online, linked: online, fit, chosen: false };
        let fit = |power, reach| Some(Fit { power, reach });
        let mut list = vec![
            candidate("꺼짐", false, false, fit(Power::Always, Some(true))),
            candidate("안 닿음", true, false, fit(Power::Always, Some(false))),
            candidate("이 노트북", true, true, fit(Power::Lid, Some(true))),
            candidate("모름", true, false, fit(Power::Always, None)),
            candidate("집 맥북", true, false, fit(Power::Always, Some(true))),
            candidate("옛 버전", true, false, None),
        ];
        list.sort_by_key(|c| std::cmp::Reverse(c.rank()));
        assert_eq!(list.iter().map(|c| c.name.as_str()).take(3).collect::<Vec<_>>(), ["집 맥북", "모름", "이 노트북"]);
        assert_eq!(list.iter().filter(|c| c.usable()).count(), 3);
    }

    #[test]
    fn labels_from_other_devices_are_cleaned() {
        let devices = devices_of(&view(&SecretKey::generate(), json!({"label": format!("거실\n{}", "가".repeat(90))})));
        assert_eq!(devices[1].label.chars().count(), 60);
        assert!(!devices[1].label.contains('\n'));
    }

    #[test]
    fn only_my_own_unsent_lines_go_up() {
        let (me, other) = (SecretKey::generate(), SecretKey::generate());
        let line = |by: &SecretKey| Statement::sign(by, "acct", Act::Add, Subject { id: other.public(), kind: Kind::Desktop, machine_id: None, label: "x".into() }, 10);
        let (mine, theirs) = (line(&me), line(&other));
        let mut ledger = Ledger::new("acct");
        ledger.merge(&me.public(), &[mine.clone(), theirs], 100);
        assert_eq!(unsent(&ledger, &me.public(), &[]), vec![mine.clone()]);
        assert!(unsent(&ledger, &me.public(), &[mine]).is_empty());
    }
}
