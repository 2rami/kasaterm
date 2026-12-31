//! `/relay/login-vault` — 웹 로그인 동기화의 잠긴 사본과 맡긴 금고 열쇠(docs/login-vault-sync.md).
//! 열쇠를 가진 데스크톱이 금고 열쇠를 맡기고, 같은 계정으로 로그인한 데스크톱은 그것을 받아 간다 — 그래서 관문은
//! 덩어리를 열 수 있다(사람이 고른 대가). 계정은 기기 토큰이 정하고, 데스크톱만 쓴다. 북마크·탭 동기화 보관소는 폰
//! 카사브라우저도 쓰고, 그 열쇠는 `/relay/browser-sync/key` 로만 오간다 — 비밀번호 금고는 열 수 없다. 보관소에 맡긴 제 열쇠가
//! 있으면 그것이고, 없으면 예전처럼 금고 열쇠에서 가른 `browser-sync` 갈래다.
//! `KASA_RELAY_LOGIN_VAULT=closed` 면 비밀번호 금고 창구만 통째로 닫는다.
//! `KASA_RELAY_SYNC_DENY` 파일에 적힌 기기는 두 보관소를 하나도 못 쓴다.
//! 로그에 남기는 것은 없다(항목 이름조차 HMAC 이지만 남길 까닭이 없다).

use super::*;
use kasa_device::login_vault::server::{Error, Put, Store};
use serde::Deserialize;
use serde_json::json;

const MAX_BODY: usize = 1024 * 1024;

pub(super) fn routes() -> Router<Gate> {
    store_routes("/relay/login-vault", Members::Desktops, Opening::Always, |gate| &gate.login_vault)
        .route("/relay/login-vault/escrow", get(escrow).put(put_escrow))
        .merge(store_routes("/relay/browser-sync", Members::WithPhones, Opening::WithLogins, |gate| &gate.browser_sync))
        .route("/relay/browser-sync/key", get(browser_key).put(put_browser_key))
}

/// 닫아 둔 금고의 답은 503 이다 — 앱이 「관문에 닿지 않음」으로 보고 로컬을 그대로 둔다. 401 은 기기 로그아웃, 404 는 「금고 없음」이 되어
/// 앱이 새로 만들려 든다.
pub(super) async fn closed(State(gate): State<Gate>, request: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    let vault = request.uri().path().strip_prefix("/relay/login-vault").is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    if gate.vault_closed && vault {
        return ([(header::CACHE_CONTROL, "no-store")], json_err(StatusCode::SERVICE_UNAVAILABLE, "closed")).into_response();
    }
    next.run(request).await
}

const DENY_ENV: &str = "KASA_RELAY_SYNC_DENY";

/// 동기화를 못 쓰는 기기 목록 파일 — `["<기기 id 나 machine_id>", …]`. 다시 로그인하면 기기 id 가 바뀌어 machine_id 도 받는다.
/// 변수가 없으면 아무도 안 막는다. 변수가 있는데 파일이 없거나 깨졌으면 모두 멈춘다 — 관문을 옮기다 빠뜨린 파일 때문에
/// 막아 둔 기기가 조용히 열쇠를 받아 가지 않게.
#[derive(Default)]
pub(super) struct Deny(Option<PathBuf>);

impl Deny {
    pub(super) fn from_env() -> Self {
        let deny = Self(std::env::var_os(DENY_ENV).filter(|v| !v.is_empty()).map(PathBuf::from));
        match deny.list() {
            Ok(list) if list.is_empty() => {}
            Ok(list) => eprintln!("[gateway] 동기화를 막아 둔 기기 {}대", list.len()),
            Err(e) => eprintln!("[gateway] 동기화를 막을 기기 목록을 못 읽었다 — 고칠 때까지 모든 기기의 동기화를 멈춘다: {e}"),
        }
        deny
    }

    #[cfg(test)]
    pub(super) fn at(path: PathBuf) -> Self {
        Self(Some(path))
    }

    /// 이 기기가 목록에 있나. 목록을 못 읽으면 있는 것으로 본다.
    pub(super) fn blocks(&self, device_id: &str, machine_id: Option<&str>) -> bool {
        self.list().map_or(true, |list| list.iter().any(|who| who == device_id || Some(who.as_str()) == machine_id))
    }

    fn list(&self) -> Result<Vec<String>, String> {
        let Some(path) = &self.0 else { return Ok(Vec::new()) };
        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
}

/// 보관소를 읽고 쓰는 기기. 만들기(`init`)는 늘 데스크톱이다 — 금고 열쇠를 가진 기기만 갈래 기록을 연다.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Members {
    Desktops,
    WithPhones,
}

/// `init` 으로 보관소를 만들 수 있는 때.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    Always,
    /// 같은 계정에 로그인 금고가 있을 때만. 금고가 없는 관문의 북마크 보관소는 `PUT …/key` 로만 만든다 — 업데이트하지 않은
    /// 데스크톱은 빈 보관소를 보면 제 금고 열쇠의 갈래로 먼저 만들어, 새 열쇠를 쓰는 기기를 모두 밀어낸다.
    WithLogins,
}

/// 맡긴 금고 열쇠의 `browser-sync` 갈래 — 폰 카사브라우저가 북마크·탭을 풀고 쓰는 열쇠. 금고 열쇠 자체는 주지 않는다.
const BROWSER_SYNC: &str = "browser-sync";

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 쓸 수 있는 데스크톱 — `(기기 id, 계정)`.
fn desktop(gate: &Gate, headers: &axum::http::HeaderMap) -> Result<(String, String), axum::response::Response> {
    member(gate, headers, Members::Desktops)
}

/// 쓸 수 있는 기기 — `(기기 id, 계정)`. `WithPhones` 면 폰도 든다.
fn member(gate: &Gate, headers: &axum::http::HeaderMap, members: Members) -> Result<(String, String), axum::response::Response> {
    let Some((id, device)) = gate.device_of(headers) else {
        return Err(json_err(StatusCode::UNAUTHORIZED, "unauthorized"));
    };
    let live = gate.devices.lock().unwrap().get(&id).is_some_and(|d| d.revoked_at.is_none());
    if !live || !gate.account_active(&device.account) {
        return Err(json_err(StatusCode::UNAUTHORIZED, "unauthorized"));
    }
    if device.kind != "desktop" && !(members == Members::WithPhones && device.kind == "phone") {
        return Err(json_err(StatusCode::FORBIDDEN, "desktop_only"));
    }
    match gate.sync_deny.list() {
        Ok(list) if list.iter().any(|who| *who == id || device.machine_id.as_ref() == Some(who)) => {
            return Err(json_err(StatusCode::FORBIDDEN, "sync_not_allowed"));
        }
        Ok(_) => {}
        Err(_) => return Err(json_err(StatusCode::SERVICE_UNAVAILABLE, "sync_rules_unavailable")),
    }
    Ok((id, device.account))
}

fn refuse(error: Error) -> axum::response::Response {
    match error {
        Error::Invalid(code) => json_err(StatusCode::BAD_REQUEST, code),
        Error::KeyMismatch => json_err(StatusCode::CONFLICT, "key_mismatch"),
        Error::Exists(key_id) => (StatusCode::CONFLICT, axum::Json(json!({"ok": false, "error": "vault_exists", "key_id": key_id}))).into_response(),
        Error::NotFound => json_err(StatusCode::NOT_FOUND, "not_found"),
        Error::BadSignature => json_err(StatusCode::FORBIDDEN, "bad_signature"),
        Error::TooMany => json_err(StatusCode::TOO_MANY_REQUESTS, "too_many"),
        Error::Storage => json_err(StatusCode::INTERNAL_SERVER_ERROR, "storage_unavailable"),
    }
}

fn ok(value: serde_json::Value) -> axum::response::Response {
    ([(header::CACHE_CONTROL, "no-store")], axum::Json(value)).into_response()
}

/// 본문을 받은 뒤 인증을 다시 본다 — 느린 업로드가 기기 폐기와 엇갈리지 않게.
async fn body<T: for<'de> Deserialize<'de>>(
    gate: &Gate,
    req: axum::extract::Request,
    members: Members,
) -> Result<(String, String, T), axum::response::Response> {
    let headers = req.headers().clone();
    member(gate, &headers, members)?;
    let bytes = match tokio::time::timeout(Duration::from_secs(10), axum::body::to_bytes(req.into_body(), MAX_BODY)).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => return Err(json_err(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large")),
        Err(_) => return Err(json_err(StatusCode::REQUEST_TIMEOUT, "request_timeout")),
    };
    let value = serde_json::from_slice(&bytes).map_err(|_| json_err(StatusCode::BAD_REQUEST, "bad_request"))?;
    let (id, account) = member(gate, &headers, members)?;
    Ok((id, account, value))
}

#[derive(Deserialize)]
struct Since {
    #[serde(default)]
    since: u64,
}

/// 잠긴 사본의 받기·만들기·쓰기 창구. 로그인 금고와 북마크·탭 동기화(`/relay/browser-sync`)가 저마다의 보관소로 쓴다 —
/// 열쇠 표식·서명 공개키·한도가 보관소마다 따로라 한쪽의 서명이나 덩어리로 다른 쪽에 쓰지 못한다.
fn store_routes(base: &'static str, members: Members, opening: Opening, pick: fn(&Gate) -> &Store) -> Router<Gate> {
    Router::new()
        .route(
            base,
            get(move |State(gate): State<Gate>, headers: axum::http::HeaderMap, query: axum::extract::Query<Since>| async move {
                fetch(pick(&gate), &gate, headers, query, members).await
            }),
        )
        .route(
            &format!("{base}/init"),
            axum::routing::post(move |State(gate): State<Gate>, req: axum::extract::Request| async move { init(pick(&gate), &gate, req, opening).await }),
        )
        .route(
            &format!("{base}/items"),
            axum::routing::put(move |State(gate): State<Gate>, req: axum::extract::Request| async move { put(pick(&gate), &gate, req, members).await }),
        )
}

async fn fetch(
    store: &Store,
    gate: &Gate,
    headers: axum::http::HeaderMap,
    query: axum::extract::Query<Since>,
    members: Members,
) -> axum::response::Response {
    let (_, account) = match member(gate, &headers, members) {
        Ok(who) => who,
        Err(response) => return response,
    };
    match store.fetch(&account, query.since, now_ms()) {
        Ok(fetched) => ok(serde_json::to_value(fetched).unwrap_or_default()),
        Err(error) => refuse(error),
    }
}

#[derive(Deserialize)]
struct Init {
    key_id: String,
    sign_pub: String,
}

async fn init(store: &Store, gate: &Gate, req: axum::extract::Request, opening: Opening) -> axum::response::Response {
    let (device, account, init) = match body::<Init>(gate, req, Members::Desktops).await {
        Ok(parts) => parts,
        Err(response) => return response,
    };
    if opening == Opening::WithLogins {
        match gate.login_vault.fetch(&account, u64::MAX, now_ms()) {
            // `not_found` 가 아닌 404 를 예전 데스크톱은 「이 관문은 아직 지원하지 않는다」로 읽고 그대로 기다린다.
            Ok(vault) if vault.key_id.is_empty() => return json_err(StatusCode::NOT_FOUND, "key_required"),
            Ok(_) => {}
            Err(error) => return refuse(error),
        }
    }
    let label = label(gate, &device);
    match store.init(&account, &init.key_id, &init.sign_pub, &label, now_ms()) {
        Ok(()) => ok(json!({"ok": true})),
        Err(error) => refuse(error),
    }
}

fn label(gate: &Gate, device: &str) -> String {
    gate.devices.lock().unwrap().get(device).map(|d| d.label.clone()).unwrap_or_default()
}

#[derive(Deserialize)]
struct Items {
    key_id: String,
    puts: Vec<Put>,
    sig: String,
}

async fn put(store: &Store, gate: &Gate, req: axum::extract::Request, members: Members) -> axum::response::Response {
    let (_, account, items) = match body::<Items>(gate, req, members).await {
        Ok(parts) => parts,
        Err(response) => return response,
    };
    match store.put(&account, &items.key_id, &items.puts, &items.sig, now_ms()) {
        Ok(outcomes) => ok(json!({"outcomes": outcomes})),
        Err(error) => refuse(error),
    }
}

#[derive(Deserialize)]
struct Escrow {
    key: String,
}

async fn put_escrow(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let (_, account, escrow) = match body::<Escrow>(&gate, req, Members::Desktops).await {
        Ok(parts) => parts,
        Err(response) => return response,
    };
    match gate.login_vault.put_escrow(&account, &escrow.key) {
        Ok(()) => ok(json!({"ok": true})),
        Err(error) => refuse(error),
    }
}

async fn escrow(State(gate): State<Gate>, headers: axum::http::HeaderMap) -> axum::response::Response {
    let (_, account) = match desktop(&gate, &headers) {
        Ok(who) => who,
        Err(response) => return response,
    };
    match gate.login_vault.escrow(&account) {
        Ok(Some(key)) => ok(json!({"key": key})),
        Ok(None) => refuse(Error::NotFound),
        Err(error) => refuse(error),
    }
}

async fn browser_key(State(gate): State<Gate>, headers: axum::http::HeaderMap) -> axum::response::Response {
    let (_, account) = match member(&gate, &headers, Members::WithPhones) {
        Ok(who) => who,
        Err(response) => return response,
    };
    match gate.browser_sync.escrow(&account) {
        Ok(Some(key)) => return ok(json!({"key": key})),
        Ok(None) => {}
        Err(error) => return refuse(error),
    }
    let key = match gate.login_vault.escrow(&account) {
        Ok(Some(key)) => key,
        Ok(None) => return refuse(Error::NotFound),
        Err(error) => return refuse(error),
    };
    match kasa_device::login_vault::crypto::VaultKey::from_base64(&key) {
        Ok(vault) => ok(json!({"key": vault.subkey(BROWSER_SYNC).to_base64().as_str()})),
        Err(_) => refuse(Error::Storage),
    }
}

/// 북마크 보관소의 제 열쇠를 맡긴다. 보관소가 비어 있으면 이 열쇠로 만들고, 다른 열쇠의 것이면 409 `vault_exists` 다 —
/// 받은 데스크톱은 제 열쇠를 버리고 다시 받아 간다.
async fn put_browser_key(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let (device, account, escrow) = match body::<Escrow>(&gate, req, Members::Desktops).await {
        Ok(parts) => parts,
        Err(response) => return response,
    };
    match gate.browser_sync.open_with_key(&account, &escrow.key, &label(&gate, &device), now_ms()) {
        Ok(()) => ok(json!({"ok": true})),
        Err(error) => refuse(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{account_gate, get_json, post, spawn_relay};
    use kasa_device::login_vault::crypto::VaultKey;
    use kasa_device::login_vault::server::{put_message, Put};
    use serde_json::json;

    async fn put(addr: std::net::SocketAddr, token: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let reply = reqwest::Client::new().put(format!("http://{addr}/relay/login-vault/items")).bearer_auth(token).json(&body).send().await.unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap_or_default())
    }

    async fn escrow(addr: std::net::SocketAddr, token: &str) -> (u16, serde_json::Value) {
        let reply = reqwest::Client::new().get(format!("http://{addr}/relay/login-vault/escrow")).bearer_auth(token).send().await.unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap_or_default())
    }

    async fn leave(addr: std::net::SocketAddr, token: &str, key: String) -> (u16, serde_json::Value) {
        let reply = reqwest::Client::new()
            .put(format!("http://{addr}/relay/login-vault/escrow"))
            .bearer_auth(token)
            .json(&json!({"key": key}))
            .send()
            .await
            .unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap_or_default())
    }

    fn signed(key: &VaultKey, puts: &[Put]) -> serde_json::Value {
        let key_id = key.key_id();
        json!({"key_id": key_id, "puts": puts, "sig": key.sign(&put_message("tester", &key_id, puts))})
    }

    /// 닫은 관문은 금고만 503 이고 북마크 창구와 나머지는 그대로다.
    #[tokio::test]
    async fn a_closed_vault_answers_nobody_and_leaves_bookmarks_alone() {
        let dir = std::env::temp_dir().join(format!("kasa-vault-closed-{}", uuid::Uuid::new_v4()));
        let mut gate = account_gate(&dir);
        gate.vault_closed = true;
        let addr = spawn_relay(gate).await;
        let (_, v) = post(addr, "/relay/login", None, json!({"account": "tester", "password": "correct horse", "kind": "desktop", "label": "맥", "machine_id": "machine-a"})).await;
        let token = v["token"].as_str().unwrap();
        for path in ["/relay/login-vault", "/relay/login-vault/escrow", "/relay/login-vault/anything"] {
            let (status, v) = get_json(addr, path, token).await;
            assert_eq!((status, v["error"].as_str()), (503, Some("closed")), "{path}");
        }
        assert_eq!(leave(addr, token, "x".into()).await.0, 503);
        assert_ne!(get_json(addr, "/relay/browser-sync", token).await.0, 503);
        assert_eq!(get_json(addr, "/relay/whoami", token).await.0, 200);
        let link = reqwest::get(format!("http://{addr}/.well-known/apple-app-site-association")).await.unwrap();
        assert!(link.headers()["content-type"].to_str().unwrap().starts_with("application/json"));
        assert!(link.text().await.unwrap().contains("webcredentials"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 데스크톱 둘·폰 하나로 창구 그대로 — 금고 만들기·서명된 쓰기·열쇠 맡기고 받기, 폰과 열쇠 없는 기기는 못 쓴다.
    #[tokio::test]
    async fn login_vault_over_http_for_two_desktops() {
        let dir = std::env::temp_dir().join(format!("kasa-login-vault-http-{}", uuid::Uuid::new_v4()));
        let addr = spawn_relay(account_gate(&dir)).await;
        let login = |machine: &'static str, kind: &'static str| async move {
            post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","machine_id":machine,"kind":kind})).await.1
        };
        let mac = login("vault-mac", "desktop").await;
        let pc = login("vault-pc", "desktop").await;
        let phone = login("", "phone").await;
        let (mac_token, pc_token, phone_token) = (mac["token"].as_str().unwrap(), pc["token"].as_str().unwrap(), phone["token"].as_str().unwrap());

        assert_eq!(get_json(addr, "/relay/login-vault", phone_token).await.0, 403, "폰은 쓰지 않는다");
        assert_eq!(get_json(addr, "/relay/login-vault", "invalid").await.0, 401);
        let key = VaultKey::generate().unwrap();
        let other = VaultKey::generate().unwrap();
        assert_eq!(post(addr, "/relay/login-vault/init", Some(mac_token), json!({"key_id": key.key_id(), "sign_pub": key.sign_pub()})).await.0, 200);
        let (status, exists) = post(addr, "/relay/login-vault/init", Some(pc_token), json!({"key_id": other.key_id(), "sign_pub": other.sign_pub()})).await;
        assert_eq!((status, exists["error"].as_str()), (409, Some("vault_exists")));

        let id = "ab".repeat(32);
        let first = [Put { id: id.clone(), expected_rev: 0, blob: Some("c2VhbGVk".into()) }];
        let (status, out) = put(addr, mac_token, signed(&key, &first)).await;
        assert_eq!(status, 200, "{out}");
        assert_eq!(out["outcomes"][0]["result"], "ok");
        let (status, out) = put(addr, pc_token, signed(&key, &[Put { id: id.clone(), expected_rev: 0, blob: Some("b3RoZXI=".into()) }])).await;
        assert_eq!((status, out["outcomes"][0]["result"].as_str()), (200, Some("conflict")));
        // 열쇠 표식은 누구나 받아 본다 — 표식만 맞춘 쓰기는 서명에서 막힌다.
        let mut forged = signed(&other, &[Put { id: id.clone(), expected_rev: 1, blob: Some("eA==".into()) }]);
        forged["key_id"] = json!(key.key_id());
        let (status, refused) = put(addr, pc_token, forged).await;
        assert_eq!((status, refused["error"].as_str()), (403, Some("bad_signature")));
        let fetched = get_json(addr, "/relay/login-vault?since=0", pc_token).await.1;
        assert_eq!((fetched["revision"].as_u64(), fetched["items"][0]["blob"].as_str()), (Some(1), Some("c2VhbGVk")));
        assert!(fetched["now_ms"].as_u64().is_some_and(|n| n > 0), "관문 시계를 함께 준다");
        assert_eq!(get_json(addr, "/relay/login-vault?since=1", pc_token).await.1["items"], json!([]));

        // 열쇠를 가진 기기(mac)가 맡기면 같은 계정으로 로그인한 새 기기(pc)가 받는다. 다른 열쇠는 못 끼우고 폰은 못 받는다.
        assert_eq!(escrow(addr, pc_token).await.0, 404, "아직 아무도 맡기지 않았다");
        let (status, refused) = leave(addr, pc_token, other.to_base64().to_string()).await;
        assert_eq!((status, refused["error"].as_str()), (409, Some("key_mismatch")), "열쇠 없는 기기는 다른 열쇠를 못 끼운다");
        assert_eq!(leave(addr, mac_token, key.to_base64().to_string()).await.0, 200);
        let (status, taken) = escrow(addr, pc_token).await;
        assert_eq!(status, 200);
        assert_eq!(VaultKey::from_base64(taken["key"].as_str().unwrap()).unwrap().key_id(), key.key_id());
        assert_eq!(escrow(addr, phone_token).await.0, 403, "폰은 받지 않는다");
        assert_eq!(escrow(addr, "invalid").await.0, 401);

        let saved = std::fs::read_to_string(dir.join("login-vault").join("tester.json")).unwrap();
        assert!(saved.contains("c2VhbGVk"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 북마크·탭 동기화는 같은 창구 꼴의 다른 보관소다 — 금고 열쇠의 갈래로 만들고, 금고보다 큰 덩어리(탭 목록)를 받으며,
    /// 금고 서명으로는 쓰지 못한다.
    #[tokio::test]
    async fn browser_sync_is_its_own_store_beside_the_login_vault() {
        // 계정 이름(tester)은 시험 관문 account_gate 가 정한 것이다.
        let dir = std::env::temp_dir().join(format!("kasatest-browser-sync-http-{}", uuid::Uuid::new_v4()));
        let addr = spawn_relay(account_gate(&dir)).await;
        let mac = post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","machine_id":"kasatest-sync-mac","kind":"desktop"})).await.1;
        let phone = post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","kind":"phone"})).await.1;
        let (token, phone_token) = (mac["token"].as_str().unwrap(), phone["token"].as_str().unwrap());
        let vault = VaultKey::generate().unwrap();
        let sync = vault.subkey("browser-sync");
        assert_eq!(get_json(addr, "/relay/login-vault", phone_token).await.0, 403, "폰은 금고를 쓰지 않는다");
        assert_eq!(post(addr, "/relay/login-vault/init", Some(token), json!({"key_id": vault.key_id(), "sign_pub": vault.sign_pub()})).await.0, 200);
        assert_eq!(get_json(addr, "/relay/browser-sync", token).await.1["key_id"], "", "금고를 만들어도 동기화 기록은 따로다");
        assert_eq!(post(addr, "/relay/browser-sync/init", Some(token), json!({"key_id": sync.key_id(), "sign_pub": sync.sign_pub()})).await.0, 200);

        let big = "QUFB".repeat(12 * 1024);
        let id = "cd".repeat(32);
        let puts = [Put { id: id.clone(), expected_rev: 0, blob: Some(big.clone()) }];
        let body = |key: &VaultKey| json!({"key_id": sync.key_id(), "puts": puts, "sig": key.sign(&put_message("tester", &sync.key_id(), &puts))});
        let send = |body: serde_json::Value| async move {
            let reply = reqwest::Client::new().put(format!("http://{addr}/relay/browser-sync/items")).bearer_auth(token).json(&body).send().await.unwrap();
            (reply.status().as_u16(), reply.json::<serde_json::Value>().await.unwrap_or_default())
        };
        let (status, refused) = send(body(&vault)).await;
        assert_eq!((status, refused["error"].as_str()), (403, Some("bad_signature")), "금고 서명으로는 못 쓴다");
        let (status, out) = send(body(&sync)).await;
        assert_eq!((status, out["outcomes"][0]["result"].as_str()), (200, Some("ok")), "탭 목록만 한 덩어리를 받는다");
        let (status, _) = put(addr, token, signed(&vault, &[Put { id, expected_rev: 0, blob: Some(big) }])).await;
        assert_eq!(status, 400, "금고는 그대로 4KB 까지");
        assert!(dir.join("browser-sync").join("tester.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 폰 카사브라우저는 북마크·탭 보관소를 읽고 쓰되 만들지는 못하고, 열쇠는 금고 열쇠가 아닌 `browser-sync` 갈래만 받는다 —
    /// 그 갈래로는 비밀번호 금고를 풀지도 쓰지도 못한다.
    #[tokio::test]
    async fn a_phone_browser_takes_only_the_browser_sync_branch() {
        let dir = std::env::temp_dir().join(format!("kasatest-browser-sync-phone-{}", uuid::Uuid::new_v4()));
        let addr = spawn_relay(account_gate(&dir)).await;
        let mac = post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","machine_id":"kasatest-sync-mac","kind":"desktop"})).await.1;
        let phone = post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","kind":"phone"})).await.1;
        let (token, phone_token) = (mac["token"].as_str().unwrap(), phone["token"].as_str().unwrap());
        let vault = VaultKey::generate().unwrap();
        let sync = vault.subkey("browser-sync");
        assert_eq!(get_json(addr, "/relay/browser-sync/key", phone_token).await.0, 404, "아직 아무도 맡기지 않았다");
        assert_eq!(post(addr, "/relay/login-vault/init", Some(token), json!({"key_id": vault.key_id(), "sign_pub": vault.sign_pub()})).await.0, 200);
        assert_eq!(leave(addr, token, vault.to_base64().to_string()).await.0, 200);

        let (status, taken) = get_json(addr, "/relay/browser-sync/key", phone_token).await;
        assert_eq!(status, 200);
        let branch = VaultKey::from_base64(taken["key"].as_str().unwrap()).unwrap();
        assert_eq!(branch.key_id(), sync.key_id(), "갈래 열쇠다");
        assert_ne!(branch.key_id(), vault.key_id(), "금고 열쇠가 아니다");
        assert_eq!(get_json(addr, "/relay/browser-sync/key", "invalid").await.0, 401);

        let (status, refused) = post(addr, "/relay/browser-sync/init", Some(phone_token), json!({"key_id": sync.key_id(), "sign_pub": sync.sign_pub()})).await;
        assert_eq!((status, refused["error"].as_str()), (403, Some("desktop_only")), "갈래 기록은 데스크톱이 연다");
        assert_eq!(post(addr, "/relay/browser-sync/init", Some(token), json!({"key_id": sync.key_id(), "sign_pub": sync.sign_pub()})).await.0, 200);
        let (status, fetched) = get_json(addr, "/relay/browser-sync?since=0", phone_token).await;
        assert_eq!((status, fetched["key_id"].as_str()), (200, Some(sync.key_id().as_str())));
        let puts = [Put { id: "ef".repeat(32), expected_rev: 0, blob: Some("c2VhbGVk".into()) }];
        let reply = reqwest::Client::new()
            .put(format!("http://{addr}/relay/browser-sync/items"))
            .bearer_auth(phone_token)
            .json(&json!({"key_id": sync.key_id(), "puts": puts, "sig": branch.sign(&put_message("tester", &sync.key_id(), &puts))}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status().as_u16(), 200);
        assert_eq!(reply.json::<serde_json::Value>().await.unwrap()["outcomes"][0]["result"], "ok", "폰이 갈래 서명으로 쓴다");

        let lock = [Put { id: "ab".repeat(32), expected_rev: 0, blob: Some("c2VhbGVk".into()) }];
        let mut forged = signed(&branch, &lock);
        forged["key_id"] = json!(vault.key_id());
        assert_eq!(put(addr, token, forged).await.0, 403, "갈래 서명으로는 금고에 못 쓴다");
        assert_eq!(get_json(addr, "/relay/login-vault", phone_token).await.0, 403);
        assert_eq!(escrow(addr, phone_token).await.0, 403, "폰은 금고 열쇠를 받지 않는다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    async fn login(addr: std::net::SocketAddr, machine: Option<&str>) -> (String, String) {
        let mut who = json!({"account":"tester","password":"correct horse","kind":"phone"});
        if let Some(machine) = machine {
            who["kind"] = json!("desktop");
            who["machine_id"] = json!(machine);
        }
        let v = post(addr, "/relay/login", None, who).await.1;
        (v["device_id"].as_str().unwrap().into(), v["token"].as_str().unwrap().into())
    }

    async fn give(addr: std::net::SocketAddr, token: &str, key: &VaultKey) -> (u16, serde_json::Value) {
        let reply = reqwest::Client::new()
            .put(format!("http://{addr}/relay/browser-sync/key"))
            .bearer_auth(token)
            .json(&json!({"key": key.to_base64().as_str()}))
            .send()
            .await
            .unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap_or_default())
    }

    /// 로그인 금고가 없는 관문 — 북마크 보관소는 제 열쇠로만 열리고, 갈래로 만들려는 예전 데스크톱이 자리를 먼저 차지하지 못한다.
    #[tokio::test]
    async fn without_a_login_vault_the_bookmarks_open_with_their_own_key() {
        let dir = std::env::temp_dir().join(format!("kasatest-browser-sync-key-{}", uuid::Uuid::new_v4()));
        let addr = spawn_relay(account_gate(&dir)).await;
        let (_, mac) = login(addr, Some("kasatest-key-mac")).await;
        let (_, pc) = login(addr, Some("kasatest-key-pc")).await;
        let (_, phone) = login(addr, None).await;
        let (key, late, branch) = (VaultKey::generate().unwrap(), VaultKey::generate().unwrap(), VaultKey::generate().unwrap().subkey("browser-sync"));

        let (status, refused) = post(addr, "/relay/browser-sync/init", Some(&pc), json!({"key_id": branch.key_id(), "sign_pub": branch.sign_pub()})).await;
        assert_eq!((status, refused["error"].as_str()), (404, Some("key_required")), "예전 데스크톱이 먼저 와도 빈 채로 남는다");
        assert_eq!(get_json(addr, "/relay/browser-sync/key", &mac).await.0, 404);
        assert_eq!(give(addr, &phone, &key).await.0, 403, "여는 것은 데스크톱이다");
        assert_eq!(give(addr, &mac, &key).await.0, 200);
        assert_eq!(give(addr, &mac, &key).await.0, 200, "같은 열쇠는 다시 맡겨도 된다");
        let (status, lost) = give(addr, &pc, &late).await;
        assert_eq!((status, lost["error"].as_str()), (409, Some("vault_exists")), "늦은 쪽은 제 열쇠를 버린다");
        for token in [&pc, &phone] {
            let taken = get_json(addr, "/relay/browser-sync/key", token).await.1;
            assert_eq!(taken["key"].as_str(), Some(key.to_base64().as_str()));
        }
        let fetched = get_json(addr, "/relay/browser-sync?since=0", &phone).await.1;
        assert_eq!(fetched["key_id"].as_str(), Some(key.key_id().as_str()));
        assert!(!fetched.to_string().contains(key.to_base64().as_str()), "받기 답에 열쇠가 섞이지 않는다");
        assert_eq!(get_json(addr, "/relay/login-vault", &mac).await.1["key_id"], "", "로그인 금고는 생기지 않는다");

        let again = spawn_relay(account_gate(&dir)).await;
        let (_, mac) = login(again, Some("kasatest-key-mac")).await;
        assert_eq!(get_json(again, "/relay/browser-sync/key", &mac).await.1["key"].as_str(), Some(key.to_base64().as_str()), "다시 켜도 남는다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 금고에서 가른 갈래를 쓰던 보관소는 값이 그대로고, 그 위에 다른 열쇠를 덮지 못한다.
    #[tokio::test]
    async fn a_store_opened_with_the_vault_branch_keeps_its_key() {
        let dir = std::env::temp_dir().join(format!("kasatest-browser-sync-branch-{}", uuid::Uuid::new_v4()));
        let addr = spawn_relay(account_gate(&dir)).await;
        let (_, mac) = login(addr, Some("kasatest-branch-mac")).await;
        let vault = VaultKey::generate().unwrap();
        let sync = vault.subkey("browser-sync");
        post(addr, "/relay/login-vault/init", Some(&mac), json!({"key_id": vault.key_id(), "sign_pub": vault.sign_pub()})).await;
        leave(addr, &mac, vault.to_base64().to_string()).await;
        assert_eq!(post(addr, "/relay/browser-sync/init", Some(&mac), json!({"key_id": sync.key_id(), "sign_pub": sync.sign_pub()})).await.0, 200);
        assert_eq!(give(addr, &mac, &VaultKey::generate().unwrap()).await.1["error"], "vault_exists");
        for _ in 0..2 {
            assert_eq!(get_json(addr, "/relay/browser-sync/key", &mac).await.1["key"].as_str(), Some(sync.to_base64().as_str()));
            assert_eq!(give(addr, &mac, &sync).await.0, 200);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_denied_device_gets_nothing_from_either_store() {
        let dir = std::env::temp_dir().join(format!("kasatest-sync-deny-{}", uuid::Uuid::new_v4()));
        let list = dir.join("sync-deny.json");
        let mut gate = account_gate(&dir);
        gate.sync_deny = std::sync::Arc::new(super::Deny(Some(list.clone())));
        let addr = spawn_relay(gate).await;
        let (by_id, first) = login(addr, Some("kasatest-deny-one")).await;
        let (_, second) = login(addr, Some("kasatest-deny-two")).await;
        let (_, free) = login(addr, Some("kasatest-deny-free")).await;
        let key = VaultKey::generate().unwrap();
        let (status, stopped) = give(addr, &free, &key).await;
        assert_eq!((status, stopped["error"].as_str()), (503, Some("sync_rules_unavailable")), "목록이 있어야 하는데 없으면 모두 멈춘다");

        std::fs::write(&list, json!([by_id, "kasatest-deny-two"]).to_string()).unwrap();
        assert_eq!(give(addr, &free, &key).await.0, 200);
        for token in [&first, &second] {
            for path in ["/relay/browser-sync?since=0", "/relay/browser-sync/key", "/relay/login-vault?since=0", "/relay/login-vault/escrow"] {
                let (status, refused) = get_json(addr, path, token).await;
                assert_eq!((status, refused["error"].as_str()), (403, Some("sync_not_allowed")), "{path}");
            }
            assert_eq!(give(addr, token, &key).await.0, 403);
            let init = json!({"key_id": key.key_id(), "sign_pub": key.sign_pub()});
            assert_eq!(post(addr, "/relay/browser-sync/init", Some(token), init).await.0, 403);
            assert_eq!(get_json(addr, "/relay/whoami", token).await.0, 200, "로그인은 그대로다");
        }
        let (_, again) = login(addr, Some("kasatest-deny-two")).await;
        assert_eq!(get_json(addr, "/relay/browser-sync/key", &again).await.0, 403, "다시 로그인해도 막힌다");
        std::fs::write(&list, "[broken").unwrap();
        assert_eq!(get_json(addr, "/relay/browser-sync/key", &free).await.0, 503);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 금고 없는 관문에 앱 쪽 HTTP 클라이언트로 — 시작한 데스크톱만 열쇠를 만들고, 막아 둔 기기는 하나도 못 받는다.
    #[tokio::test]
    async fn desktops_settle_on_one_bookmark_key_through_the_real_routes() {
        use kasa_device::browser_sync::key::{settle, Settled};
        use kasa_device::login_vault::engine::{Remote, RemoteError};
        use kasa_device::login_vault::http::Http;

        let dir = std::env::temp_dir().join(format!("kasatest-browser-sync-settle-{}", uuid::Uuid::new_v4()));
        let list = dir.join("sync-deny.json");
        let mut gate = account_gate(&dir);
        gate.sync_deny = std::sync::Arc::new(super::Deny(Some(list.clone())));
        std::fs::write(&list, json!(["kasatest-settle-out"]).to_string()).unwrap();
        let addr = spawn_relay(gate).await;
        let mut https = Vec::new();
        for machine in ["kasatest-settle-mac", "kasatest-settle-pc", "kasatest-settle-out"] {
            let (device_id, token) = login(addr, Some(machine)).await;
            https.push(kasa_device::device_auth::DeviceCred { relay: format!("http://{addr}"), account: "tester".into(), device_id, token, display_name: None });
        }
        tokio::task::spawn_blocking(move || {
            let http: Vec<Http> = https.iter().map(|cred| Http::at(cred, "/relay/browser-sync").unwrap()).collect();
            let ask = |http: &Http, may_start: bool| settle(http, may_start, &[], &mut |_| Ok(()));
            assert!(matches!(ask(&http[1], false), Ok(Settled::NotStarted)));
            let Ok(Settled::Ready(key)) = ask(&http[0], true) else { panic!("시작한 데스크톱은 열쇠를 갖는다") };
            let Ok(Settled::Ready(taken)) = ask(&http[1], false) else { panic!("시작된 계정에는 그냥 합류한다") };
            assert_eq!(taken.key_id(), key.key_id());
            assert_eq!(http[1].fetch(0).unwrap().key_id, key.key_id());
            assert!(matches!(ask(&http[2], true), Err(RemoteError::NotAllowed)));
        })
        .await
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 앱 쪽 HTTP 클라이언트와 엔진을 진짜 관문 창구에 — 두 데스크톱이 잠긴 사본으로 맞춘다.
    #[tokio::test]
    async fn two_desktops_sync_through_the_real_routes() {
        use kasa_device::login_vault::engine::{Engine, Remote};
        use kasa_device::login_vault::http::Http;
        use kasa_device::login_vault::state::State;
        use kasa_device::login_vault::store::{LoginStore, MemoryStore};

        let dir = std::env::temp_dir().join(format!("kasa-login-vault-e2e-{}", uuid::Uuid::new_v4()));
        let addr = spawn_relay(account_gate(&dir)).await;
        let login = |machine: &'static str| async move {
            post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","machine_id":machine,"kind":"desktop"})).await.1
        };
        let cred = |v: serde_json::Value| kasa_device::device_auth::DeviceCred {
            relay: format!("http://{addr}"),
            account: "tester".into(),
            device_id: v["device_id"].as_str().expect(&v.to_string()).into(),
            token: v["token"].as_str().unwrap().into(),
            display_name: None,
        };
        let (mac, pc) = (cred(login("vault-sync-mac").await), cred(login("vault-sync-pc").await));
        let synced = tokio::task::spawn_blocking(move || {
            let key = VaultKey::generate().unwrap();
            let (mac_http, pc_http) = (Http::new(&mac).unwrap(), Http::new(&pc).unwrap());
            mac_http.init(&key.key_id(), &key.sign_pub()).unwrap();
            let (mac_store, pc_store) = (MemoryStore::default(), MemoryStore::default());
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
            mac_store.set_clock(now - 60_000);
            mac_store.write("mail.example", "me", "hunter2").unwrap();
            let pc_key = VaultKey::from_base64(&key.to_base64()).unwrap();
            let round = |key: &VaultKey, who: &kasa_device::device_auth::DeviceCred, store: &MemoryStore, http: &Http, state: &mut State, at: u64| {
                Engine { account: &who.account, device: &who.device_id, key, store, remote: http, now_ms: at, allow_bulk_delete: false }.round(state).unwrap()
            };
            let (mut mac_state, mut pc_state) = (State::default(), State::default());
            assert_eq!(round(&key, &mac, &mac_store, &mac_http, &mut mac_state, now).uploaded, 1);
            assert_eq!(round(&pc_key, &pc, &pc_store, &pc_http, &mut pc_state, now + 1_000).received, 1);
            pc_store.delete("mail.example", "me").unwrap();
            assert_eq!(round(&pc_key, &pc, &pc_store, &pc_http, &mut pc_state, now + 2_000).uploaded, 1);
            assert_eq!(round(&key, &mac, &mac_store, &mac_http, &mut mac_state, now + 3_000).tombstones, 1);
            mac_store.snapshot().is_empty() && pc_store.snapshot().is_empty()
        })
        .await
        .unwrap();
        assert!(synced, "지운 것도 넘어간다");
        let saved = std::fs::read_to_string(dir.join("login-vault").join("tester.json")).unwrap();
        assert!(!saved.contains("hunter2") && !saved.contains("mail.example"), "관문 디스크에 평문이 없다");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
