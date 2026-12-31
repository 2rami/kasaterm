//! One local observer plus an independent remote I/O lane; readers only copy cache.
use anyhow::{bail, ensure, Context, Result};
use kasa_socket::{
    backend::Backend,
    board::{self, field, BoardStore},
};
use serde_json::{json, Value};
use std::collections::HashMap;
#[cfg(feature = "net")]
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

struct Service {
    machine_id: String,
    configured_machines: Option<Vec<crate::env::Route>>,
    store: Mutex<BoardStore>,
    backend: Weak<dyn Backend>,
    routes: Mutex<HashMap<String, crate::env::Route>>,
    aliases: Mutex<HashMap<String, String>>,
    /// 답하지 않은 관문 우회 길과 그때. `DETOUR_REST` 동안 다시 묻지 않는다.
    quiet_detours: Mutex<HashMap<String, Instant>>,
    stop: AtomicBool,
    source_override: Option<Value>,
    /// 로컬 관측을 지금 다시 하라는 신호(`poke`). 훅·판정이 바뀐 순간 보드가 따라오게 —
    /// 주기(`LOCAL_FALLBACK`)만 믿으면 그만큼 늦는다(2026-09-18 「보드가 실시간이 아닌가」).
    wake: (Mutex<bool>, Condvar),
}

/// 아무 신호가 없어도 이만큼마다 한 번은 긁는다 — 훅이 없는 하네스(codex·agy)의 기록 변화,
/// 닫힌 pane 정리 같은 것은 신호 없이 일어난다.
const LOCAL_FALLBACK: Duration = Duration::from_secs(2);
/// 다른 기계 판을 당겨 오는 주기. 저쪽 판도 신호로 곧장 갱신되므로 이 주기가 곧 기계 간 지연이다.
#[cfg(feature = "net")]
const REMOTE_EVERY: Duration = Duration::from_secs(2);
/// 답하지 않은 관문 우회 길을 쉬게 두는 시간. 관문은 하루에 받는 요청 수가 정해져 있다(docs/home-gateway.md).
#[cfg(feature = "net")]
const DETOUR_REST: Duration = Duration::from_secs(60);

pub struct CollectorConfig {
    pub machine_id: String,
    pub label: String,
    pub journal_path: Option<PathBuf>,
    pub remote_enabled: bool,
    pub source_override: Option<Value>,
    pub machines: Option<Vec<crate::env::Route>>,
}

impl Service {
    fn machines(&self) -> Vec<crate::env::Route> {
        if let Some(fixed) = self.configured_machines.clone() {
            return fixed;
        }
        let mut out = crate::env::env().machines();
        // 직통 길 뒤에 **관문 우회 길**도 세운다 — 기계 id 를 아는 기계마다 하나. 직통이 답하지 않는
        // 바퀴에만 폴링이 우회로 관측을 잇고, `verified_route` 는 직통이 살아 있는 한
        // 직통을 고른다. id 는 명부 값이거나 지난 폴링이 그
        // base 에서 본 것(`aliases`).
        let aliases = self.aliases.lock().map(|a| a.clone()).unwrap_or_default();
        let mut relays = Vec::new();
        for m in &out {
            let Some(id) = m
                .machine_id
                .clone()
                .or_else(|| aliases.get(&m.base).cloned())
                .filter(|id| !id.is_empty() && *id != self.machine_id && !id.starts_with("unresolved:"))
            else {
                continue;
            };
            let Some(base) = relay_base(&id) else { break };
            if out.iter().any(|x| x.base == base) || relays.iter().any(|x: &crate::env::Route| x.base == base) {
                continue;
            }
            relays.push(crate::env::Route { base, machine_id: Some(id), ..m.clone() });
        }
        out.extend(relays);
        out
    }
}

/// 관문을 거치는 우회 base — 직통 길이 없을 때의 폴백. 관문의 `/u/<slug>/m/~<id>/…` 가 그
/// 기계의 업링크로 흘리므로 이 뒤에 `/collab/…` 를 그대로 붙이면 된다. slug 는 이 기계 주인의
/// 폰 주소(자격)라 토큰이 따로 없다. 관문이 꺼져 있거나 주인 유저가 없으면 None.
pub fn relay_base(machine_id: &str) -> Option<String> {
    let (gateway, slug) = crate::env::env().relay()?;
    Some(format!("{}/u/{slug}/m/~{machine_id}", gateway.trim_end_matches('/')))
}

pub fn is_relay_base(base: &str) -> bool {
    base.contains("/u/") && base.contains("/m/~")
}

fn isolated() -> bool {
    kasa_socket::isolated_collab_root().is_some()
        || std::env::var_os("KASATERM_TEST_BOARD_FIXTURE").is_some()
}

fn fixture_root() -> Option<PathBuf> {
    if !cfg!(debug_assertions) || std::env::var("KASATERM_AUTORESTORE").as_deref() != Ok("fresh") {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("TMPDIR")?);
    if ![
        "/tmp",
        "/private/tmp",
        "/var/folders",
        "/private/var/folders",
    ]
    .iter()
    .any(|base| root.starts_with(base))
    {
        return None;
    }
    if !root.is_absolute()
        || !root
            .file_name()?
            .to_string_lossy()
            .starts_with("kasaterm-board-")
    {
        return None;
    }
    for name in [
        "KASATERM_SETTINGS_FILE",
        "KASATERM_SESSION_FILE",
        "KASATERM_SOCKET_PATH",
        "KASATERM_WINDOW_FILE",
        "KASATERM_VIEWER_STATE_FILE",
    ] {
        let path = PathBuf::from(std::env::var_os(name)?);
        if !path.starts_with(&root)
            || path == root
            || path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return None;
        }
    }
    Some(root)
}

fn slot() -> &'static Mutex<Weak<Service>> {
    static SLOT: OnceLock<Mutex<Weak<Service>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(Weak::new()))
}

pub struct CollectorGuard(Arc<Service>);
impl Drop for CollectorGuard {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Release);
    }
}

pub fn instance_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

pub fn local_id() -> Result<String> {
    if isolated() {
        static VERIFY: OnceLock<String> = OnceLock::new();
        return Ok(VERIFY
            .get_or_init(|| format!("verify-{}", uuid::Uuid::new_v4()))
            .clone());
    }
    static ID: OnceLock<String> = OnceLock::new();
    if let Some(id) = ID.get() {
        return Ok(id.clone());
    }
    let id =
        crate::identity::machine_identity().context("persistent machine identity unavailable")?;
    let _ = ID.set(id.clone());
    Ok(id)
}

pub fn address(surface: &str, session: Option<&str>) -> Result<Value> {
    let mut address = json!({"machine_id":local_id()?,"surface_key":crate::surface_keys::ensure(surface),
        "surface_id":surface,"instance_id":instance_id()});
    if let Some(session) = session.filter(|s| !s.is_empty()) {
        address["session_id"] = json!(session);
    }
    Ok(address)
}

pub fn local_source(panes: Vec<Value>, complete: bool) -> Result<Value> {
    Ok(
        json!({"machine_id":local_id()?,"label":if isolated() {"Verification".into()} else {crate::env::env().self_label()},
        "state":"online","observed_at_ms":board::now_ms(),"complete":complete,"panes":panes}),
    )
}

fn journal_path(port: u16) -> Option<PathBuf> {
    let root = if let Some(root) = kasa_socket::isolated_collab_root() {
        root
    } else if let Some(path) = std::env::var_os("KASATERM_SESSION_FILE").filter(|s| !s.is_empty()) {
        PathBuf::from(path).parent()?.to_path_buf()
    } else {
        let root = kasa_socket::home_dir()?.join(".config/kasaterm");
        kasa_socket::session_storage::session_path(&root, None)
            .parent()?
            .to_path_buf()
    };
    Some(
        root.join("collaboration")
            .join(format!("observations-{port}.json")),
    )
}

pub fn register(backend: Arc<dyn Backend>, port: u16) -> Result<CollectorGuard> {
    let fixture = std::env::var_os("KASATERM_TEST_BOARD_FIXTURE").is_some();
    if fixture && fixture_root().is_none() {
        bail!("board fixture storage is not isolated");
    }
    let machine = local_id()?;
    let label = if isolated() {
        "Verification".into()
    } else {
        crate::env::env().self_label()
    };
    let source_override = fixture.then(||json!({"machine_id":machine,"label":label,"state":"online",
        "source_kind":"fixture","capabilities":["synthetic"],"complete":true,"observed_at_ms":board::now_ms(),"panes":[]}));
    register_with_config(
        backend,
        CollectorConfig {
            machine_id: machine,
            label,
            journal_path: journal_path(port),
            remote_enabled: !isolated() || (std::env::var_os("KASATERM_TEST_BOARD_REMOTE").is_some()
                && std::env::var_os("KASATERM_MACHINES").is_some()),
            source_override,
            machines: None,
        },
    )
}

pub fn register_with_config(
    backend: Arc<dyn Backend>,
    config: CollectorConfig,
) -> Result<CollectorGuard> {
    let machine = config.machine_id;
    let label = config.label;
    let mut store = BoardStore::new(
        machine.clone(),
        uuid::Uuid::new_v4().to_string(),
        config.journal_path,
    );
    store.fail_source(&machine, &label, "initial observation pending");
    store.persist();
    let service = Arc::new(Service {
        machine_id: machine.clone(),
        configured_machines: config.machines,
        store: Mutex::new(store),
        backend: Arc::downgrade(&backend),
        routes: Mutex::new(HashMap::new()),
        aliases: Mutex::new(HashMap::new()),
        quiet_detours: Mutex::default(),
        stop: AtomicBool::new(false),
        source_override: config.source_override,
        wake: (Mutex::new(false), Condvar::new()),
    });
    {
        let mut current = slot().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(previous) = current.upgrade() {
            previous.stop.store(true, Ordering::Release);
        }
        *current = Arc::downgrade(&service);
    }
    let weak = Arc::downgrade(&service);
    std::thread::Builder::new()
        .name("collab-local-observer".into())
        .spawn(move || loop {
            let Some(service) = weak.upgrade() else { break };
            if service.stop.load(Ordering::Acquire) {
                break;
            }
            let started = std::time::Instant::now();
            if !collect_local(&service, &machine, &label) {
                break;
            }
            if std::env::var_os("KASATERM_STATE_LOG").is_some() {
                eprintln!("[board] local observe {}ms", started.elapsed().as_millis());
            }
            // 신호가 오면 바로, 없으면 주기마다. 관측 중에 온 신호는 플래그로 남아 다음 바퀴가
            // 곧장 돈다 — 잠든 사이의 변화를 한 번에 접어 긁는다.
            {
                let (flag, cv) = &service.wake;
                let mut poked = flag.lock().unwrap_or_else(|e| e.into_inner());
                if !*poked {
                    poked = cv.wait_timeout(poked, LOCAL_FALLBACK).unwrap_or_else(|e| e.into_inner()).0;
                }
                *poked = false;
            }
            drop(service);
        })?;
    if !config.remote_enabled {
        return Ok(CollectorGuard(service));
    }
    #[cfg(feature = "net")]
    spawn_remote_observer(&service)?;
    Ok(CollectorGuard(service))
}

#[cfg(feature = "net")]
fn spawn_remote_observer(service: &Arc<Service>) -> Result<()> {
    let weak = Arc::downgrade(service);
    std::thread::Builder::new()
        .name("collab-remote-observer".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async move {
                let Ok(client) = http_client() else { return };
                loop {
                    let Some(service) = weak.upgrade() else { break };
                    if service.stop.load(Ordering::Acquire) || service.backend.strong_count() == 0 {
                        break;
                    }
                    refresh_remotes(&service, &client).await;
                    drop(service);
                    tokio::time::sleep(REMOTE_EVERY).await;
                }
            });
        })?;
    Ok(())
}

fn collect_local(service: &Service, machine: &str, label: &str) -> bool {
    let Some(backend) = service.backend.upgrade() else {
        return false;
    };
    let result = if let Some(source) = &service.source_override {
        let mut source = source.clone();
        source["observed_at_ms"] = json!(board::now_ms());
        Ok(source)
    } else {
        backend.collab_board_source()
    };
    let mut store = service.store.lock().unwrap_or_else(|e| e.into_inner());
    let before = store.cursor();
    if let Err(e) = result.and_then(|source| {
        if field(&source, "machine_id") != Some(machine) {
            bail!("local source machine mismatch");
        }
        store.observe(&source)
    }) {
        // 이유를 남긴다 — 보드가 「관측 불가」로만 서면 30분이 지나도 무엇이 막는지 알 길이
        // 없다(2026-09-16). 같은 이유는 한 번만 적는다.
        static LAST: std::sync::OnceLock<std::sync::Mutex<String>> = std::sync::OnceLock::new();
        let text = format!("{e:#}");
        let mut last = LAST.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if *last != text {
            eprintln!("[board] local observation failed: {text}");
            *last = text;
        }
        store.fail_source(machine, label, "local observation unavailable");
    }
    if store.cursor() != before {
        store.persist();
    }
    true
}

/// 로컬 보드를 지금 다시 긁으라고 깨운다. 훅 핸들러(turn·attention·notify·done·bind)와 GUI 의
/// 상태 투영이 부른다. 수집기가 없으면 아무 일도 없다 — 호출부가 신경 쓸 것 없다.
pub fn poke() {
    let Ok(service) = service() else { return };
    let (flag, cv) = &service.wake;
    *flag.lock().unwrap_or_else(|e| e.into_inner()) = true;
    cv.notify_one();
}

/// 지금 판의 커서 — 바뀌었는지만 보려는 독자(보드 방)가 스냅샷 전체를 안 뜨고 비교한다.
pub fn cursor() -> Option<String> {
    let service = service().ok()?;
    let cursor = service.store.lock().unwrap_or_else(|e| e.into_inner()).cursor();
    Some(cursor)
}

fn service() -> Result<Arc<Service>> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .upgrade()
        .context("collaboration collector is not running")
}

fn local_scope(params: &Value) -> Result<bool> {
    match field(params, "scope").unwrap_or("all") {
        "local" => Ok(true),
        "all" => Ok(false),
        _ => bail!("scope must be all or local"),
    }
}

pub fn snapshot(params: &Value) -> Result<Value> {
    let local = local_scope(params)?;
    let service = service()?;
    let result = service
        .store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .snapshot(local);
    Ok(result)
}

pub fn changes(params: &Value) -> Result<Value> {
    let local = local_scope(params)?;
    let service = service()?;
    let result = service
        .store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .changes(
            field(params, "since"),
            params["limit"].as_u64().unwrap_or(100).min(200) as usize,
            local,
        );
    Ok(result)
}

#[cfg(feature = "net")]
fn http_client() -> Result<reqwest::Client> {
    http_client_within(Duration::from_secs(3))
}

#[cfg(feature = "net")]
fn http_client_within(timeout: Duration) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

#[cfg(feature = "net")]
async fn fetch_json(
    client: &reqwest::Client,
    base: &str,
    path: &str,
    query: &[(&str, String)],
) -> Result<Value> {
    let host = crate::env::env();
    let routed = host.route_base(base);
    let mut request = client
        .get(format!("{}{path}", routed.trim_end_matches('/')))
        .query(query);
    if let Some(token) = host.auth_token(base) {
        request = request.header("x-kasa-token", token);
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("unreachable"))?;
    match response.status().as_u16() {
        200..=299 => (),
        404 | 405 | 501 => bail!("unsupported_api"),
        401 | 403 => bail!("authentication_required"),
        // 원본이 거절한 까닭(낡은 주소·기록 없는 칸) — 짧게 잘라 그대로 준다. 판 당겨 오기는 409 를 안 낸다.
        409 => {
            let reason = response.json::<Value>().await.ok()
                .and_then(|v| v["error"].as_str().map(|e| board::short(e, 200)))
                .unwrap_or_default();
            bail!("remote_error: {reason}")
        }
        _ => bail!("remote_error"),
    }
    if response
        .content_length()
        .is_some_and(|n| n > board::MAX_SOURCE_BYTES as u64)
    {
        bail!("response_too_large");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("unreachable"))?
    {
        if bytes.len() + chunk.len() > board::MAX_SOURCE_BYTES {
            bail!("response_too_large");
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!("invalid_response"))
}

#[cfg(feature = "net")]
fn source_from_snapshot(value: &Value, expected: Option<&str>) -> Result<Value> {
    if value["schema_version"] != 1 || value["scope"] != "local" {
        bail!("unsupported_api");
    }
    let sources = value["sources"].as_array().context("invalid_response")?;
    if sources.len() != 1 {
        bail!("ambiguous_source");
    }
    let mut source = sources[0].clone();
    let machine = field(&source, "machine_id").context("identity_missing")?;
    if expected.is_some_and(|expected| expected != machine) {
        bail!("identity_mismatch");
    }
    if source["state"] != "online" {
        bail!("source_unavailable");
    }
    let at = source["observed_at_ms"]
        .as_u64()
        .context("invalid_response")?;
    // Cache freshness is a failure state, never a reason to delete old places.
    if board::now_ms().saturating_sub(at) > 30_000 || at > board::now_ms() + 30_000 {
        bail!("stale_observation");
    }
    source["panes"] = value["panes"].clone();
    Ok(source)
}

#[cfg(feature = "net")]
async fn refresh_remotes(service: &Service, client: &reqwest::Client) {
    use futures_util::{stream, StreamExt};
    let local = service.machine_id.clone();
    let mut seen = HashSet::new();
    let machines: Vec<_> = service
        .machines()
        .into_iter()
        .filter(|machine| {
            !machine.base.is_empty()
                && machine.machine_id.as_deref() != Some(&local)
                && seen.insert(machine.base.clone())
        })
        .take(128)
        .collect();
    let mut resolved = HashSet::new();
    let mut failures = Vec::new();
    let (detours, direct): (Vec<_>, Vec<_>) = machines.into_iter().partition(|machine| is_relay_base(&machine.base));
    for (detour, mut round) in [(false, direct), (true, detours)] {
        if detour {
            // 직통이 방금 답한 기계는 관문에 또 묻지 않는다.
            let quiet = service.quiet_detours.lock().unwrap_or_else(|e| e.into_inner());
            round.retain(|machine| {
                !machine.machine_id.as_ref().is_some_and(|id| resolved.contains(id))
                    && quiet.get(&machine.base).is_none_or(|at| at.elapsed() >= DETOUR_REST)
            });
        }
        let mut pending = stream::iter(round.into_iter().map(|machine| async move {
            let value = fetch_json(
                client,
                &machine.base,
                "/collab/board",
                &[("scope", "local".into())],
            )
            .await;
            let result =
                value.and_then(|value| source_from_snapshot(&value, machine.machine_id.as_deref()));
            (machine, result)
        }))
        .buffer_unordered(4);
        while let Some((mut machine, result)) = pending.next().await {
            if service.stop.load(Ordering::Acquire) {
                return;
            }
            let mut store = service.store.lock().unwrap_or_else(|e| e.into_inner());
            let before = store.cursor();
            match result {
                Ok(source) => {
                    let id = source["machine_id"].as_str().unwrap().to_owned();
                    let previous_identity = service
                        .aliases
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(machine.base.clone(), id.clone());
                    if let Some(previous) =
                        previous_identity.filter(|old| !old.is_empty() && old != &id)
                    {
                        store.fail_source(&previous, &machine.label, "route_identity_changed");
                    }
                    store.resolve_alias(&unresolved_id(&machine.base), &id);
                    if id == local {
                        continue;
                    }
                    if !resolved.insert(id.clone()) {
                        // 이번 바퀴에 다른 길로 이미 관측했다 — 이쪽이 직통이고 잡힌 길이 우회면
                        // 길만 직통으로 갈아 끼운다(관측은 한 번이면 된다).
                        let mut routes = service.routes.lock().unwrap_or_else(|e| e.into_inner());
                        if !is_relay_base(&machine.base)
                            && routes.get(&id).is_some_and(|m| is_relay_base(&m.base))
                        {
                            machine.machine_id = Some(id.clone());
                            routes.insert(id, machine);
                        }
                        continue;
                    }
                    machine.machine_id = Some(id.clone());
                    if store.observe(&source).is_ok() {
                        service
                            .routes
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(id, machine);
                    } else {
                        store.fail_source(&id, &machine.label, "invalid or incomplete remote data");
                    }
                }
                Err(error) => {
                    if is_relay_base(&machine.base) {
                        service.quiet_detours.lock().unwrap_or_else(|e| e.into_inner()).insert(machine.base.clone(), Instant::now());
                    }
                    if error.to_string() == "identity_mismatch" {
                        service
                            .aliases
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(machine.base.clone(), String::new());
                    }
                    let id = machine
                        .machine_id
                        .clone()
                        .or_else(|| service.aliases.lock().ok()?.get(&machine.base).cloned())
                        .unwrap_or_else(|| unresolved_id(&machine.base));
                    failures.push((id, machine.label, error.to_string()));
                }
            }
            if before != store.cursor() {
                store.persist();
            }
        }
    }
    // A roster lease expiring means discovery stopped, not that an agent died.
    let current_bases: HashSet<_> = service.machines().into_iter().map(|m| m.base).collect();
    let routes = service
        .routes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let mut store = service.store.lock().unwrap_or_else(|e| e.into_inner());
    let before = store.cursor();
    for (id, label, error) in failures {
        if !resolved.contains(&id) {
            store.fail_source(&id, &label, &error);
        }
    }
    for (id, machine) in routes {
        if !current_bases.contains(&machine.base) {
            store.fail_source(&id, &machine.label, "source absent from current discovery");
        }
    }
    if before != store.cursor() {
        store.persist();
    }
}

#[cfg(feature = "net")]
fn unresolved_id(base: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    base.hash(&mut hash);
    format!("unresolved:{:016x}", hash.finish())
}

pub(crate) fn validate_address(actual: &Value, requested: &Value) -> Result<()> {
    for key in [
        "machine_id",
        "surface_key",
        "surface_id",
        "session_id",
        "instance_id",
    ] {
        if actual.get(key) != requested.get(key) {
            bail!("pane identity changed ({key}); refresh the board");
        }
    }
    Ok(())
}

/// 다른 기기로 넘기는 일(tell·화면 보기·칸 쓰기)이 쓰는 길: 검증된 직통 → 명부의 base → 관문 우회.
/// 우회는 넷버드·터널 없이도 닿는다. 받는 기기가 제 칸 신원을 다시 확인한다.
pub fn remote_base(machine_id: &str) -> Option<String> {
    known_route(machine_id)
        .or_else(|| crate::env::env().machines().into_iter()
            .find(|m| m.machine_id.as_deref() == Some(machine_id)).map(|m| m.base))
        .or_else(|| relay_base(machine_id))
}

/// 그 기기를 이 기기 명부에서 부르는 이름 — 거울 칸은 명부 이름으로 연다. 관문 우회 길만 있으면 None.
pub fn roster_label(machine_id: &str) -> Option<String> {
    let aliases = service().ok()
        .and_then(|service| service.aliases.lock().ok().map(|a| a.clone()))
        .unwrap_or_default();
    crate::env::env().machines().into_iter()
        .filter(|m| !is_relay_base(&m.base))
        .find(|m| m.machine_id.as_deref() == Some(machine_id)
            || (m.machine_id.is_none() && aliases.get(&m.base).is_some_and(|id| id == machine_id)))
        .map(|m| m.label)
}

/// 기기마다 지금 닿는 길 — 직통·관문 중계·끊김. 판 출처 기준이라 그 기기에 칸이 하나도 없어도 줄이 선다.
pub fn reach() -> Result<Value> {
    let board = snapshot(&json!({"scope": "all"}))?;
    let machines: Vec<Value> = board["sources"].as_array().into_iter().flatten().map(|source| {
        let id = source["machine_id"].as_str().unwrap_or("");
        let route = if source["is_local"] == true {
            "local"
        } else {
            match known_route(id) {
                Some(base) if is_relay_base(&base) => "relay",
                Some(_) => "direct",
                None => "none",
            }
        };
        json!({"machine_id": id, "label": source["label"], "roster_label": roster_label(id), "state": source["state"],
            "route": route, "observed_at_ms": source["observed_at_ms"]})
    }).collect();
    Ok(json!({"machines": machines}))
}

/// Internal routing only; callers must still validate the receiving pane.
pub fn known_route(machine_id: &str) -> Option<String> {
    let service = service().ok()?;
    verified_route(&service, machine_id)
}

fn verified_route(service: &Service, machine: &str) -> Option<String> {
    let source = service.store.lock().ok()?.source(machine)?;
    if source["state"] != "online"
        || board::now_ms().saturating_sub(source["observed_at_ms"].as_u64()?) > 15_000
    {
        return None;
    }
    let current = service.machines();
    let aliases = service.aliases.lock().ok()?.clone();
    let preferred = service.routes.lock().ok()?.get(machine)?.base.clone();
    // A configured identity contradicting an observed identity is ambiguous,
    // even if another alias happens to answer with the requested machine ID.
    if current.iter().any(|m| {
        m.machine_id.as_deref() == Some(machine)
            && aliases
                .get(&m.base)
                .is_some_and(|observed| observed != machine)
    }) {
        return None;
    }
    let mut candidates: Vec<_> = current
        .iter()
        .filter(|m| {
            aliases
                .get(&m.base)
                .is_some_and(|observed| observed == machine)
                && current
                    .iter()
                    .filter(|other| other.base == m.base)
                    .all(|other| other.machine_id.as_deref().is_none_or(|id| id == machine))
        })
        .map(|m| m.base.clone())
        .collect();
    // 직통이 앞, 우회가 뒤 — 둘 다 살아 있으면 직통.
    candidates.sort_by_key(|base| (is_relay_base(base), base.clone()));
    candidates.dedup();
    if candidates.contains(&preferred) {
        Some(preferred)
    } else {
        candidates.into_iter().next()
    }
}

pub fn inspect(backend: &dyn Backend, params: &Value) -> Result<Value> {
    let address = params.get("address").context("inspect requires address")?;
    let machine = field(address, "machine_id").context("inspect requires machine_id")?;
    let surface = field(address, "surface_id").context("inspect requires surface_id")?;
    let key = field(address, "surface_key").context("inspect requires surface_key")?;
    let limit = params["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
    if machine != local_id()? {
        if params["local_only"] == true {
            bail!("remote inspection must terminate at its source");
        }
        return inspect_remote(machine, params, limit);
    }
    if crate::surface_keys::get(surface).as_deref() != Some(key) {
        bail!("surface identity changed; refresh the board");
    }
    let live = kasa_pty::lookup_session(surface).context("selected live place no longer exists")?;
    validate_address(&backend.collab_pane_identity(surface)?, address)?;
    let mut events = serde_json::to_value(backend.pane_activity_log(surface, limit)?)?;
    // Existing activity is bounded by input tail and event count; individual
    // tool output still needs a byte cap before it crosses the HTTP boundary.
    bound_detail(&mut events);
    let mut truncated = false;
    while serde_json::to_vec(&events)?.len() > 128 * 1024 {
        let rows = events.as_array_mut().context("activity must be an array")?;
        if rows.is_empty() {
            break;
        }
        rows.remove(0);
        truncated = true;
    }
    if validate_address(&backend.collab_pane_identity(surface)?, address).is_err()
        || crate::surface_keys::get(surface).as_deref() != Some(key)
        || !kasa_pty::lookup_session(surface).is_some_and(|now| Arc::ptr_eq(&live, &now))
    {
        bail!("pane identity changed during inspection");
    }
    Ok(
        json!({"schema_version":1,"address":address,"events":events,"bounded":true,"limit":limit,"truncated":truncated}),
    )
}

#[cfg(not(feature = "net"))]
fn inspect_remote(_machine: &str, _params: &Value, _limit: usize) -> Result<Value> {
    bail!("다른 기계 칸을 보려면 kasa-collab feature net 이 필요하다")
}

#[cfg(feature = "net")]
fn inspect_remote(machine: &str, params: &Value, limit: usize) -> Result<Value> {
    let base = known_route(machine)
        .or_else(|| relay_base(machine))
        .context("remote source has no current unambiguous route")?;
    let mut remote_params = params.clone();
    remote_params["local_only"] = json!(true);
    remote_params["limit"] = json!(limit);
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let value = fetch_json(
                &http_client()?,
                &base,
                "/collab/inspect",
                &[("params", remote_params.to_string())],
            )
            .await?;
            validate_address(&remote_params["address"], &value["address"])?;
            if value["schema_version"] != 1
                || value["bounded"] != true
                || value["events"]
                    .as_array()
                    .is_none_or(|events| events.len() > limit)
                || serde_json::to_vec(&value)?.len() > 132 * 1024
            {
                bail!("invalid bounded inspection response");
            }
            Ok(value)
        })
    })
    .join()
    .map_err(|_| anyhow::anyhow!("remote inspection worker failed"))?
}

/// 원본 기기가 화면 글을 이만큼까지만 돌려준다 — 판 원천(`MAX_SOURCE_BYTES`)보다 한참 작게.
const VIEW_TEXT_MAX: usize = 256 * 1024;
/// 다른 기기로 실어 보내는 캡처 PNG 상한. base64 로 4/3 배가 되어도 `MAX_SOURCE_BYTES` 안에 든다.
const VIEW_PNG_MAX: usize = 2_500_000;

/// 다른 기기 칸 이벤트를 한 번에 기다리는 상한. 관문 우회는 답 머리를 20초까지만 기다린다.
#[cfg(feature = "net")]
const REMOTE_EVENTS_WAIT_MS: u64 = 10_000;

/// 칸 하나의 화면 글(`peek`)·그림(`capture`)·최근 대화(`transcript`)·이벤트(`events`)와 기기 하나의 방 배치(`where`). 주소의 기기(`where` 는
/// `machine_id`, 없으면 이 기기)가 다른 기기면 activity 와 같은 길(직통 → 관문 우회)로 그 기기에 묻는다.
/// 다른 기기에서 온 요청(`local_only`)은 이 기기 칸만 답하고, 그림은 파일 대신 본문(`png_base64`)으로 준다 —
/// 요청에 실린 경로를 이 기기 디스크에 쓰지 않는다.
pub fn view(backend: &dyn Backend, op: &str, params: &Value) -> Result<Value> {
    let local = local_id()?;
    let machine = match op {
        "where" => params["machine_id"].as_str().filter(|m| !m.is_empty()).unwrap_or(local.as_str()).to_owned(),
        "peek" | "capture" | "transcript" | "events" => {
            let address = params.get("address").filter(|a| a.is_object()).context("view requires address")?;
            field(address, "machine_id").context("view requires machine_id")?.to_owned()
        }
        _ => bail!("unknown view {op:?}"),
    };
    if machine != local {
        if params["local_only"] == true {
            bail!("remote view must terminate at its source");
        }
        return view_remote(op, &machine, params);
    }
    let inline = params["inline"] == true || params["local_only"] == true;
    if op == "where" {
        let mut map = backend.where_map()?;
        map["machine_id"] = json!(local);
        map["machine_label"] = json!(if isolated() { "Verification".into() } else { crate::env::env().self_label() });
        return Ok(map);
    }
    let address = &params["address"];
    let surface = field(address, "surface_id").context("view requires surface_id")?;
    let key = field(address, "surface_key").context("view requires surface_key")?;
    if crate::surface_keys::get(surface).as_deref() != Some(key) {
        bail!("surface identity changed; refresh the board");
    }
    validate_address(&backend.collab_pane_identity(surface)?, address)?;
    if op == "events" {
        let mut ask = json!({"pane": surface});
        for key in ["since", "wait_ms", "text"] {
            if !params[key].is_null() {
                ask[key] = params[key].clone();
            }
        }
        let mut out = backend.pane_events(&ask)?;
        out["address"] = address.clone();
        return Ok(out);
    }
    if op == "transcript" {
        let turns = params["turns"].as_u64().unwrap_or(6).clamp(1, 50) as usize;
        let mut turns = backend.transcript_tail(surface, turns)?;
        let mut truncated = false;
        while turns.len() > 1 && serde_json::to_vec(&turns)?.len() > VIEW_TEXT_MAX {
            turns.remove(0);
            truncated = true;
        }
        return Ok(json!({"address": address, "turns": turns, "truncated": truncated}));
    }
    if op == "peek" {
        let lines = params["lines"].as_u64().unwrap_or(30).clamp(1, 2000) as usize;
        let text = backend.peek(surface, lines)?;
        let truncated = text.len() > VIEW_TEXT_MAX;
        let text = if truncated {
            let mut start = text.len() - VIEW_TEXT_MAX;
            while !text.is_char_boundary(start) {
                start += 1;
            }
            text[start..].to_owned()
        } else {
            text
        };
        return Ok(json!({"address": address, "text": text, "truncated": truncated}));
    }
    let max_width = params["max_width"].as_u64().unwrap_or(1200).min(4096) as u32;
    if !inline {
        let mut out = backend.capture_surface(surface, params["path"].as_str().filter(|p| !p.is_empty()), max_width)?;
        out["address"] = address.clone();
        return Ok(out);
    }
    let scratch = std::env::temp_dir().join(format!("kasaterm-view-{}.png", uuid::Uuid::new_v4()));
    let scratch_text = scratch.to_string_lossy().into_owned();
    let shot = backend.capture_surface(surface, Some(&scratch_text), max_width);
    let bytes = std::fs::read(&scratch);
    let _ = std::fs::remove_file(&scratch);
    let shot = shot?;
    let bytes = bytes.context("capture produced no file")?;
    if bytes.len() > VIEW_PNG_MAX {
        bail!("capture is too large to send ({} bytes) — lower --max-width", bytes.len());
    }
    use base64::Engine as _;
    let mut out = json!({"address": address, "bytes": bytes.len(),
        "png_base64": base64::engine::general_purpose::STANDARD.encode(&bytes)});
    for key in ["width", "height", "offscreen"] {
        if !shot[key].is_null() {
            out[key] = shot[key].clone();
        }
    }
    Ok(out)
}

/// 다른 기기에서 받아 온 캡처 본문을 이 기기 파일로 푼다. `path` 가 없으면 임시 폴더에 기기·칸 이름으로.
pub fn write_view_capture(value: &mut Value, path: Option<&str>) -> Result<()> {
    use base64::Engine as _;
    let encoded = value["png_base64"].as_str().context("capture response has no image")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .context("capture image is not base64")?;
    if bytes.len() > VIEW_PNG_MAX || !bytes.starts_with(b"\x89PNG") {
        bail!("capture image is not a bounded PNG");
    }
    let path = path.filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        let tag = |key: &str| {
            field(&value["address"], key).unwrap_or("x")
                .chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect::<String>()
        };
        std::env::temp_dir().join(format!("kasaterm-capture-{}-{}.png", tag("machine_id"), tag("surface_id")))
    });
    std::fs::write(&path, &bytes).with_context(|| format!("write {}", path.display()))?;
    let object = value.as_object_mut().context("capture response must be an object")?;
    object.remove("png_base64");
    object.insert("path".into(), json!(path.to_string_lossy()));
    object.insert("bytes".into(), json!(bytes.len()));
    object.insert("remote".into(), json!(true));
    Ok(())
}

#[cfg(not(feature = "net"))]
fn view_remote(_op: &str, _machine: &str, _params: &Value) -> Result<Value> {
    bail!("다른 기계 칸을 보려면 kasa-collab feature net 이 필요하다")
}

#[cfg(feature = "net")]
fn view_remote(op: &str, machine: &str, params: &Value) -> Result<Value> {
    let base = remote_base(machine).context("remote source has no current unambiguous route")?;
    let mut remote_params = params.clone();
    remote_params["local_only"] = json!(true);
    if let Some(object) = remote_params.as_object_mut() {
        object.remove("path");
        object.remove("inline");
    }
    let events_wait = params["wait_ms"].as_u64().unwrap_or(0).min(REMOTE_EVENTS_WAIT_MS);
    if op == "events" {
        remote_params["wait_ms"] = json!(events_wait);
    }
    // 원본 앱은 그림 한 장을 그리고 읽어 내는 데 5초까지 쓴다(`capture_surface`).
    let timeout = match op {
        "capture" => Duration::from_secs(12),
        "events" => Duration::from_millis(events_wait) + Duration::from_secs(5),
        _ => Duration::from_secs(5),
    };
    let (op_owned, machine_owned) = (op.to_owned(), machine.to_owned());
    let sent = remote_params.clone();
    let mut value = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            fetch_json(
                &http_client_within(timeout)?,
                &base,
                &format!("/collab/{op_owned}"),
                &[("params", sent.to_string())],
            )
            .await
        })
    })
    .join()
    .map_err(|_| anyhow::anyhow!("remote view worker failed"))??;
    if op == "where" {
        if value["machine_id"].as_str() != Some(machine_owned.as_str()) || !value["rooms"].is_array() {
            bail!("identity_mismatch");
        }
        return Ok(value);
    }
    validate_address(&remote_params["address"], &value["address"])?;
    if op == "capture" {
        write_view_capture(&mut value, params["path"].as_str())?;
    } else if op == "transcript" {
        ensure!(value["turns"].is_array(), "invalid transcript response");
    } else if op == "events" {
        ensure!(value["events"].is_array() && value["last"].is_u64(), "invalid events response");
    } else if !value["text"].is_string() {
        bail!("invalid peek response");
    }
    Ok(value)
}

fn bound_detail(value: &mut Value) {
    match value {
        Value::String(text) => *text = board::detail_text(text, 2048),
        Value::Array(values) => {
            values.truncate(50);
            for value in values {
                bound_detail(value);
            }
        }
        Value::Object(values) => {
            for value in values.values_mut() {
                bound_detail(value);
            }
        }
        _ => (),
    }
}

/// 시험용 백엔드 — 보드 원천을 부를 때마다 횟수만 센다. 다른 크레이트 시험도 쓴다(feature `test-support`).
#[cfg(any(test, feature = "test-support"))]
pub mod synthetic {
    use super::*;
    #[derive(Default)]
    pub struct SyntheticBackend(pub std::sync::atomic::AtomicUsize);
    impl Backend for SyntheticBackend {
        fn list_workspaces(&self) -> Result<Vec<kasa_socket::backend::WorkspaceInfo>> {
            panic!("legacy workspace scan")
        }
        fn current_workspace(&self) -> Result<Option<kasa_socket::backend::WorkspaceInfo>> {
            panic!("legacy workspace scan")
        }
        fn list_surfaces(&self) -> Result<Vec<kasa_socket::backend::SurfaceInfo>> {
            panic!("legacy surface scan")
        }
        fn focus_surface(&self, _: &str) -> Result<()> {
            panic!("unexpected mutation")
        }
        fn split_surface(
            &self,
            _: kasa_socket::SplitDirection,
            _: bool,
            _: Option<&str>,
        ) -> Result<kasa_socket::backend::SurfaceInfo> {
            panic!("unexpected mutation")
        }
        fn send_text(&self, _: Option<&str>, _: &str) -> Result<()> {
            panic!("unexpected mutation")
        }
        fn send_key(&self, _: Option<&str>, _: &str) -> Result<()> {
            panic!("unexpected mutation")
        }
        fn collab_board(&self) -> Result<Vec<kasa_socket::backend::PaneActivity>> {
            panic!("legacy Claude/peer board must not run")
        }
        fn collab_board_source(&self) -> Result<Value> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(
                json!({"machine_id":"synthetic","label":"Synthetic","state":"online","complete":true,
                "source_kind":"synthetic","capabilities":["live_places"],"observed_at_ms":board::now_ms(),"panes":[]}),
            )
        }
        fn collab_snapshot(&self, params: &Value) -> Result<Value> {
            Ok(json!({"schema_version":1,"scope":params["scope"],"panes":[],"synthetic":true}))
        }
        fn collab_changes(&self, _: &Value) -> Result<Value> {
            Ok(json!({"changes":[],"synthetic":true}))
        }
        fn collab_inspect(&self, _: &Value) -> Result<Value> {
            Ok(json!({"events":[],"synthetic":true}))
        }
        fn collab_view(&self, op: &str, params: &Value) -> Result<Value> {
            Ok(json!({"synthetic":true,"op":op,"params":params}))
        }
        fn collab_act(&self, params: &Value) -> Result<Value> {
            Ok(json!({"synthetic":true,"op":params["op"],"params":params}))
        }
    }
}

#[cfg(all(test, feature = "net"))]
pub(crate) mod tests {
    use super::*;
    pub(crate) use super::synthetic::SyntheticBackend;

    #[test]
    fn collector_is_harness_independent_and_cache_readers_do_not_scan() {
        let backend = Arc::new(SyntheticBackend::default());
        let object: Arc<dyn Backend> = backend.clone();
        let mut service = Service {
            machine_id: "synthetic".into(),
            configured_machines: Some(Vec::new()),
            store: Mutex::new(BoardStore::new("synthetic".into(), "test".into(), None)),
            backend: Arc::downgrade(&object),
            routes: Mutex::new(HashMap::new()),
            aliases: Mutex::new(HashMap::new()),
            quiet_detours: Mutex::default(),
            stop: AtomicBool::new(false),
            source_override: None,
            wake: (Mutex::new(false), Condvar::new()),
        };
        assert!(collect_local(&service, "synthetic", "Synthetic"));
        for _ in 0..100 {
            assert_eq!(
                service.store.lock().unwrap().snapshot(false)["sources"][0]["is_local"],
                true
            );
        }
        assert_eq!(backend.0.load(Ordering::SeqCst), 1);
        assert!(collect_local(&service, "synthetic", "Synthetic"));
        assert_eq!(backend.0.load(Ordering::SeqCst), 2);
        service.source_override = Some(
            json!({"machine_id":"synthetic","label":"Fixture","state":"online",
            "source_kind":"fixture","capabilities":["synthetic"],"complete":true,"panes":[]}),
        );
        assert!(collect_local(&service, "synthetic", "Fixture"));
        assert_eq!(
            backend.0.load(Ordering::SeqCst),
            2,
            "fixture must not inspect live producers"
        );
        drop(object);
        drop(backend);
        assert!(!collect_local(&service, "synthetic", "Synthetic"));
    }

    #[test]
    fn remote_requires_local_scope_and_matching_identity() {
        let value = json!({"schema_version":1,"scope":"local","sources":[{"machine_id":"remote",
            "state":"online","observed_at_ms":board::now_ms(),"complete":true}],"panes":[]});
        assert!(source_from_snapshot(&value, Some("remote")).is_ok());
        assert!(source_from_snapshot(&value, Some("other")).is_err());
        let mut all = value.clone();
        all["scope"] = json!("all");
        assert!(source_from_snapshot(&all, None).is_err());
        let mut stale = value;
        stale["sources"][0]["state"] = json!("stale");
        assert!(source_from_snapshot(&stale, None).is_err());
    }
    #[test]
    fn inspect_identity_includes_session_and_instance() {
        let address = json!({"machine_id":"m","surface_key":"s","surface_id":"%1","session_id":"old","instance_id":"one"});
        assert!(validate_address(&address, &address).is_ok());
        for key in [
            "machine_id",
            "surface_key",
            "surface_id",
            "session_id",
            "instance_id",
        ] {
            let mut wrong = address.clone();
            wrong[key] = json!("different");
            assert!(validate_address(&address, &wrong).is_err());
        }
    }
    #[test]
    fn remote_fetch_uses_local_scope_and_rejects_redirects() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]);
            assert!(request.starts_with("GET /collab/board?scope=local "));
            socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/secret\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(runtime
            .block_on(fetch_json(
                &http_client().unwrap(),
                &base,
                "/collab/board",
                &[("scope", "local".into())]
            ))
            .is_err());
        thread.join().unwrap();
    }

    #[test]
    fn remote_reads_follow_transport_changes_and_keep_source_credentials() {
        use std::io::{Read, Write};
        use crate::env::{CollabEnv, Route};

        struct Routed {
            previous: Arc<dyn CollabEnv>,
            source: String,
            transport: Arc<Mutex<String>>,
        }
        impl CollabEnv for Routed {
            fn self_label(&self) -> String { self.previous.self_label() }
            fn machines(&self) -> Vec<Route> { self.previous.machines() }
            fn relay(&self) -> Option<(String, String)> { self.previous.relay() }
            fn auth_token(&self, base: &str) -> Option<String> {
                if base == self.source { Some("fixture-source-token".into()) }
                else { self.previous.auth_token(base) }
            }
            fn route_base(&self, base: &str) -> String {
                if base == self.source { self.transport.lock().unwrap().clone() }
                else { self.previous.route_base(base) }
            }
            fn is_remote_pane(&self, surface: &str) -> bool { self.previous.is_remote_pane(surface) }
        }
        struct RestoreEnv(Arc<dyn CollabEnv>);
        impl Drop for RestoreEnv {
            fn drop(&mut self) { crate::env::set_env(self.0.clone()); }
        }

        let unavailable = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let source = format!("http://{}/unavailable-original", unavailable.local_addr().unwrap());
        let transport = Arc::new(Mutex::new(String::new()));
        let previous = crate::env::env();
        let _restore = RestoreEnv(previous.clone());
        crate::env::set_env(Arc::new(Routed { previous, source: source.clone(), transport: transport.clone() }));
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let client = http_client().unwrap();
        for generation in 0..2 {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            *transport.lock().unwrap() = format!("http://{}", listener.local_addr().unwrap());
            let responder = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut bytes = Vec::new();
                while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                    let mut chunk = [0; 1024];
                    let n = socket.read(&mut chunk).unwrap();
                    assert!(n > 0 && bytes.len() + n <= 8192);
                    bytes.extend_from_slice(&chunk[..n]);
                }
                let request = String::from_utf8(bytes).unwrap();
                assert!(request.starts_with("GET /collab/board?scope=local "));
                assert!(request.to_ascii_lowercase().contains("x-kasa-token: fixture-source-token\r\n"));
                let body = json!({"schema_version":1,"scope":"local","sources":[{
                    "machine_id":"routed-source","state":"online","observed_at_ms":board::now_ms(),
                    "complete":true}],"panes":[],"generation":generation}).to_string();
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            });
            let value = runtime.block_on(fetch_json(&client, &source, "/collab/board", &[("scope", "local".into())])).unwrap();
            assert_eq!(value["generation"], generation);
            assert!(source_from_snapshot(&value, Some("routed-source")).is_ok());
            assert!(source_from_snapshot(&value, Some("another-source")).is_err());
            responder.join().unwrap();
        }
    }

    #[test]
    fn the_gateway_detour_is_asked_only_when_the_direct_way_is_silent_and_rests_after_a_miss() {
        use std::io::{Read, Write};
        // 직통과 우회가 따로 세는 서버 둘. 우회는 늘 404 다.
        let serve = |answer: bool| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            let (asked, up) = (Arc::new(std::sync::atomic::AtomicUsize::new(0)), Arc::new(AtomicBool::new(answer)));
            let (count, alive) = (asked.clone(), up.clone());
            std::thread::spawn(move || {
                for socket in listener.incoming() {
                    let Ok(mut socket) = socket else { return };
                    let _ = socket.read(&mut [0; 4096]);
                    count.fetch_add(1, Ordering::SeqCst);
                    let body = json!({"schema_version":1,"scope":"local","sources":[{"machine_id":"remote-machine",
                        "label":"Remote","state":"online","observed_at_ms":board::now_ms(),"complete":true}],"panes":[]}).to_string();
                    let status = if alive.load(Ordering::SeqCst) { "200 OK" } else { "404 Not Found" };
                    let _ = write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }
            });
            (address, asked, up)
        };
        let (direct, _, alive) = serve(true);
        let (gateway, asked, _) = serve(false);
        let route = |base: String| crate::env::Route { label: "Remote".into(), machine_id: Some("remote-machine".into()), base };
        let backend: Arc<dyn Backend> = Arc::new(SyntheticBackend::default());
        let service = Service {
            machine_id: "synthetic".into(),
            // 우회가 먼저 적혀 있어도 직통부터 묻는다.
            configured_machines: Some(vec![route(format!("{gateway}/u/fixture/m/~remote-machine")), route(direct)]),
            store: Mutex::new(BoardStore::new("synthetic".into(), "test".into(), None)),
            backend: Arc::downgrade(&backend),
            routes: Mutex::new(HashMap::new()),
            aliases: Mutex::new(HashMap::new()),
            quiet_detours: Mutex::default(),
            stop: AtomicBool::new(false),
            source_override: None,
            wake: (Mutex::new(false), Condvar::new()),
        };
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let client = http_client().unwrap();
        for _ in 0..3 { runtime.block_on(refresh_remotes(&service, &client)); }
        assert_eq!(asked.load(Ordering::SeqCst), 0, "직통이 답하면 관문에 묻지 않는다");
        alive.store(false, Ordering::SeqCst);
        for _ in 0..3 { runtime.block_on(refresh_remotes(&service, &client)); }
        assert_eq!(asked.load(Ordering::SeqCst), 1, "직통이 끊긴 바로 그 바퀴에 한 번 묻고, 답이 없으면 쉰다");
        assert_eq!(service.store.lock().unwrap().snapshot(false)["sources"][0]["state"], "stale");
    }

    #[test]
    fn injected_remote_aliases_merge_and_failed_sources_keep_last_rows() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let responder = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = [0; 4096];
                let n = socket.read(&mut bytes).unwrap();
                assert!(String::from_utf8_lossy(&bytes[..n]).contains("/collab/board?scope=local"));
                let body = json!({"schema_version":1,"scope":"local","sources":[{"machine_id":"remote-machine",
                    "label":"Remote","state":"online","observed_at_ms":board::now_ms(),"complete":true}],
                    "panes":[{"address":{"machine_id":"remote-machine","surface_key":"stable","surface_id":"%1"},"status":"working"}]}).to_string();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let machines: Vec<_> = ["first", "second"]
            .into_iter()
            .map(|label| crate::env::Route {
                label: label.into(),
                machine_id: None,
                base: format!("{base}/{label}"),
            })
            .collect();
        let backend: Arc<dyn Backend> = Arc::new(SyntheticBackend::default());
        let mut service = Service {
            machine_id: "synthetic".into(),
            configured_machines: Some(machines.clone()),
            store: Mutex::new(BoardStore::new("synthetic".into(), "test".into(), None)),
            backend: Arc::downgrade(&backend),
            routes: Mutex::new(HashMap::new()),
            aliases: Mutex::new(HashMap::new()),
            quiet_detours: Mutex::default(),
            stop: AtomicBool::new(false),
            source_override: None,
            wake: (Mutex::new(false), Condvar::new()),
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let client = http_client().unwrap();
        runtime.block_on(refresh_remotes(&service, &client));
        responder.join().unwrap();
        let first = service.store.lock().unwrap().snapshot(false);
        assert_eq!(first["sources"].as_array().unwrap().len(), 1);
        assert_eq!(first["panes"].as_array().unwrap().len(), 1);
        assert_eq!(service.aliases.lock().unwrap().len(), 2);
        assert!(
            verified_route(&service, "remote-machine").is_some(),
            "base-only configured sources must reuse the observed route"
        );
        service.configured_machines = Some(Vec::new());
        assert!(
            verified_route(&service, "remote-machine").is_none(),
            "removed routes must not remain usable"
        );
        let aliases = service.aliases.lock().unwrap().clone();
        let mut conflicting = machines.clone();
        conflicting[0].machine_id = Some("remote-machine".into());
        service
            .aliases
            .lock()
            .unwrap()
            .insert(conflicting[0].base.clone(), String::new());
        service.configured_machines = Some(conflicting);
        assert!(
            verified_route(&service, "remote-machine").is_none(),
            "contradictory identities must fail closed"
        );
        *service.aliases.lock().unwrap() = aliases;
        service.configured_machines = Some(machines);
        runtime.block_on(refresh_remotes(&service, &client));
        let failed = service.store.lock().unwrap().snapshot(false);
        assert_eq!(failed["sources"].as_array().unwrap().len(), 1);
        assert_eq!(failed["sources"][0]["state"], "stale");
        assert_eq!(failed["panes"][0]["id"], first["panes"][0]["id"]);
        assert!(
            verified_route(&service, "remote-machine").is_none(),
            "stale sources need a new observation before control"
        );
    }
}
