use super::*;
use axum::extract::State;
use axum::routing::{get, post};
use std::sync::Mutex;

/// What the fake Anthropic endpoints saw: (endpoint, request body or bearer).
pub type Seen = Arc<Mutex<Vec<(String, String)>>>;

pub fn seen_calls(calls: &Seen, what: &str) -> Vec<String> {
    calls.lock().unwrap().iter().filter(|(p, _)| p == what).map(|(_, b)| b.clone()).collect()
}

pub const PERSON: &str = "00000000-0000-4000-8000-000000000001";

pub const PERSONAL_ORG: &str = "00000000-0000-4000-8000-000000000011";

pub const TEAM_ORG: &str = "00000000-0000-4000-8000-000000000022";

pub const GMAIL: &str = "00000000-0000-4000-8000-000000000004";

pub const GMAIL_ORG: &str = "00000000-0000-4000-8000-000000000044";

pub const TWIN: &str = "00000000-0000-4000-8000-000000000003";

pub const TWIN_ORG: &str = "00000000-0000-4000-8000-000000000033";

/// Profile: `access-personal*` is a personal organization, `access-team*` a team, `access-twin*` another
/// account with the same names as the personal one; anything else 401.
/// Token: `refresh-dead` is refused with invalid_grant, `refresh-busy` gets 429, others rotate.
pub async fn anthropic() -> (String, Seen) {
    let calls: Seen = Arc::default();
    let app = axum::Router::new()
        .route(
            "/profile",
            get(|State(calls): State<Seen>, headers: axum::http::HeaderMap| async move {
                let bearer = headers["authorization"].to_str().unwrap().trim_start_matches("Bearer ").to_string();
                calls.lock().unwrap().push(("profile".into(), bearer.clone()));
                if bearer.starts_with("access-personal") {
                    return (axum::http::StatusCode::OK, axum::Json(json!({"account":{"email":"Fixture@Example.invalid","uuid":PERSON},
                        "organization":{"name":"fixture@example.invalid's Organization","organization_type":"claude_max","uuid":PERSONAL_ORG}})));
                }
                if bearer.starts_with("access-team") {
                    return (axum::http::StatusCode::OK, axum::Json(json!({"account":{"email":"fixture@example.invalid","uuid":PERSON},
                        "organization":{"name":"Fixture Team","organization_type":"claude_team","uuid":TEAM_ORG}})));
                }
                if bearer.starts_with("access-gmail") {
                    return (axum::http::StatusCode::OK, axum::Json(json!({"account":{"email":"other@example.invalid","uuid":GMAIL},
                        "organization":{"name":"other@example.invalid's Organization","organization_type":"claude_max","uuid":GMAIL_ORG}})));
                }
                // Same email and organization name as `access-personal`, a different provider account.
                if bearer.starts_with("access-twin") {
                    return (axum::http::StatusCode::OK, axum::Json(json!({"account":{"email":"fixture@example.invalid","uuid":TWIN},
                        "organization":{"name":"fixture@example.invalid's Organization","organization_type":"claude_max","uuid":TWIN_ORG}})));
                }
                (axum::http::StatusCode::UNAUTHORIZED, axum::Json(json!({"error":"invalid_token"})))
            }),
        )
        .route(
            "/token",
            post(|State(calls): State<Seen>, body: String| async move {
                calls.lock().unwrap().push(("token".into(), body.clone()));
                let v: Value = serde_json::from_str(&body).unwrap();
                match v["refresh_token"].as_str().unwrap() {
                    "refresh-dead" => (axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({"error":"invalid_grant"}))),
                    "refresh-busy" => (axum::http::StatusCode::TOO_MANY_REQUESTS, axum::Json(json!({"error":"rate_limited"}))),
                    _ => (axum::http::StatusCode::OK, axum::Json(json!({"access_token":"access-personal-2",
                        "refresh_token":"refresh-2","expires_in":28800,"scope":"user:inference user:profile"}))),
                }
            }),
        )
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, calls)
}

pub fn endpoints(base: &str) -> Endpoints {
    Endpoints { token: format!("{base}/token"), profile: format!("{base}/profile") }
}

pub fn state_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kasa-chains-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn service() -> (Arc<Service>, Seen, PathBuf) {
    let dir = state_dir();
    let mut service = Service::open(Some(&dir.join("state.json"))).unwrap();
    let (base, calls) = anthropic().await;
    Arc::get_mut(&mut service).unwrap().endpoints = endpoints(&base);
    (service, calls, dir)
}

pub fn offer(access: &str, refresh: &str, left_ms: u64) -> Offer {
    Offer {
        access_token: access.into(),
        refresh_token: refresh.into(),
        expires_at: now_ms() + left_ms,
        refresh_token_expires_at: now_ms() + 30 * 86_400_000,
        scopes: vec!["user:inference".into(), "user:profile".into(), "user:mcp_servers".into()],
        subscription_type: Some("max".into()),
        rate_limit_tier: Some("default_claude_max_20x".into()),
    }
}

pub const HOUR: u64 = 60 * 60 * 1000;

pub fn slot_doc(access: &str, refresh: Option<&str>, left_ms: i64) -> Value {
    let mut o = json!({"accessToken":access,"expiresAt":(now_ms() as i64 + left_ms),"scopes":["user:inference","user:profile"],
        "subscriptionType":"max","rateLimitTier":"default_claude_max_20x"});
    if let Some(refresh) = refresh {
        o["refreshToken"] = json!(refresh);
        o["refreshTokenExpiresAt"] = json!(now_ms() + 86_400_000);
    }
    json!({"claudeAiOauth":o,"mcpOAuth":{"server|abc":{"accessToken":"mcp-token"}}})
}

pub fn access(token: &str, left_ms: u64) -> Access {
    Access { access_token: token.into(), expires_at: now_ms() + left_ms, scopes: vec!["user:inference".into()],
        subscription_type: Some("team".into()), rate_limit_tier: None }
}

/// Makes every chain due: sealed long ago and expiring within the refresh window.
pub fn age_chains(service: &Service, account: &str) {
    let mut book = service.load(account).unwrap();
    book.values_mut().for_each(|c| {
        // 맡긴 직후 쉬는 틈만 넘긴다 — 0 으로 두면 로그인이 수십 년 전 것처럼 읽혀 새 로그인이 늘 갈아 끼운다.
        c.sealed_at = now_ms().saturating_sub(SEAL_SETTLE_MS + 1);
        c.expires_at = now_ms() + HOUR;
    });
    service.save(account, &book).unwrap();
}

pub fn chain_refresh(service: &Service, account: &str, key: &str) -> String {
    service.load(account).unwrap()[key].refresh_token.clone()
}

pub struct Docs(pub std::sync::Mutex<HashMap<String, Value>>);

impl Stores for Docs {
    fn read(&self, slot: &Slot) -> Read {
        self.0.lock().unwrap().get(&slot.id).cloned().map_or(Read::Absent, Read::Present)
    }
    fn same(&self, _: &Slot) -> bool {
        true
    }
}

// ── Codex ───────────────────────────────────────────────────────────────────────

/// A fake ChatGPT identity: user id, workspace id, email.
pub type CodexId = (&'static str, &'static str, &'static str);
pub const CODEX_A: CodexId = ("user-fixture-a", "00000000-0000-4000-8000-0000000000aa", "codex-a@example.invalid");
pub const CODEX_B: CodexId = ("user-fixture-b", "00000000-0000-4000-8000-0000000000bb", "codex-b@example.invalid");
/// Same email and workspace as `CODEX_A` (so the same chain key), a different ChatGPT user.
pub const CODEX_TWIN: CodexId = ("user-fixture-twin", "00000000-0000-4000-8000-0000000000aa", "codex-a@example.invalid");
const CODEX_KID: &str = "fixture-kid";

fn codex_signer() -> ring::signature::RsaKeyPair {
    // Test-only key generated for these fixtures; it signs nothing outside tests.
    ring::signature::RsaKeyPair::from_pkcs8(include_bytes!("testdata/codex-fixture-rsa.pk8")).unwrap()
}

fn b64url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Signs `claims` like auth.openai.com does (RS256, fixture kid).
pub fn codex_sign(claims: &Value) -> String {
    let head = b64url(json!({"alg":"RS256","typ":"JWT","kid":CODEX_KID}).to_string().as_bytes());
    let body = b64url(claims.to_string().as_bytes());
    let signer = codex_signer();
    let mut signature = vec![0; signer.public().modulus_len()];
    signer
        .sign(&ring::signature::RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), format!("{head}.{body}").as_bytes(), &mut signature)
        .unwrap();
    format!("{head}.{body}.{}", b64url(&signature))
}

/// A codex access token for `who` that expires `left_ms` from now; `nonce` makes tokens distinct.
pub fn codex_access(who: CodexId, left_ms: u64, nonce: &str) -> String {
    let now = now_ms() / 1000;
    codex_sign(&json!({"iss":"https://auth.openai.com","aud":["https://api.openai.com/v1"],
        "client_id":codex::CLIENT_ID,"exp":now + left_ms / 1000,"iat":now,"jti":nonce,
        "https://api.openai.com/auth":{"chatgpt_user_id":who.0,"chatgpt_account_id":who.1,"chatgpt_plan_type":"pro"},
        "https://api.openai.com/profile":{"email":who.2}}))
}

pub fn codex_id(who: CodexId, nonce: &str) -> String {
    let now = now_ms() / 1000;
    codex_sign(&json!({"iss":"https://auth.openai.com","aud":codex::CLIENT_ID,"exp":now + 3600,"iat":now,"jti":nonce,
        "email":who.2,"https://api.openai.com/auth":{"chatgpt_user_id":who.0,"chatgpt_account_id":who.1,"chatgpt_plan_type":"pro"}}))
}

pub fn codex_offer(who: CodexId, left_ms: u64, refresh: &str) -> codex::Offer {
    codex::Offer {
        access_token: codex_access(who, left_ms, refresh),
        id_token: codex_id(who, refresh),
        refresh_token: refresh.into(),
    }
}

/// A codex `auth.json` as codex 0.17x writes it after `codex login`.
pub fn codex_doc(access: &str, id: &str, refresh: &str) -> Value {
    json!({"auth_mode":"chatgpt","OPENAI_API_KEY":null,"last_refresh":"2026-11-30T00:00:00Z",
        "tokens":{"id_token":id,"access_token":access,"refresh_token":refresh,"account_id":"from-file",
            "login_owner_id":"login-fixture","oauth_provenance":{"issuer":"https://auth.openai.com","client_id":codex::CLIENT_ID}}})
}

pub fn codex_key(who: CodexId) -> String {
    format!("codex:{}/{}", who.2, who.1)
}

/// JWKS: the fixture key. Token: `rt-dead*` → 401 `refresh_token_reused`, `rt-busy*` → 503, `rt-swap*` → a token for
/// `CODEX_B`, `rt-b*` → `CODEX_B`, anything else rotates for `CODEX_A`. Bodies are recorded as `token`.
/// Usage: 401 `token_revoked` for an access token whose `jti` contains `revoked`, else 200; recorded as `usage`.
pub async fn openai() -> (String, Seen) {
    let calls: Seen = Arc::default();
    let public = ring::signature::RsaPublicKeyComponents::<Vec<u8>>::from(codex_signer().public());
    let jwks = json!({"keys":[{"kty":"RSA","alg":"RS256","use":"sig","kid":CODEX_KID,"n":b64url(&public.n),"e":b64url(&public.e)}]});
    let app = axum::Router::new()
        .route(
            "/usage",
            get(|State(calls): State<Seen>, headers: axum::http::HeaderMap| async move {
                use base64::Engine as _;
                let bearer = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
                let jti = bearer.strip_prefix("Bearer ").and_then(|jwt| jwt.split('.').nth(1))
                    .and_then(|part| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part).ok())
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                    .and_then(|claims| claims["jti"].as_str().map(str::to_string))
                    .unwrap_or_default();
                calls.lock().unwrap().push(("usage".into(), jti.clone()));
                if jti.contains("revoked") {
                    return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(json!({"error":{"code":"token_revoked"}})));
                }
                (axum::http::StatusCode::OK, axum::Json(json!({"plan_type":"pro"})))
            }),
        )
        .route(
            "/jwks",
            get(move |State(calls): State<Seen>| {
                let jwks = jwks.clone();
                async move {
                    calls.lock().unwrap().push(("jwks".into(), String::new()));
                    axum::Json(jwks)
                }
            }),
        )
        .route(
            "/token",
            post(|State(calls): State<Seen>, body: String| async move {
                calls.lock().unwrap().push(("token".into(), body.clone()));
                let v: Value = serde_json::from_str(&body).unwrap();
                let refresh = v["refresh_token"].as_str().unwrap().to_string();
                if refresh.starts_with("rt-dead") {
                    return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(json!({"error":{"code":"refresh_token_reused"}})));
                }
                if refresh.starts_with("rt-busy") {
                    return (axum::http::StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({"error":"busy"})));
                }
                let who = if refresh.starts_with("rt-swap") || refresh.starts_with("rt-b") { CODEX_B } else { CODEX_A };
                let next = format!("{refresh}+");
                (axum::http::StatusCode::OK, axum::Json(json!({"access_token":codex_access(who, 240 * HOUR, &next),
                    "id_token":codex_id(who, &next),"refresh_token":next})))
            }),
        )
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, calls)
}

pub fn codex_endpoints(base: &str) -> codex::Endpoints {
    codex::Endpoints { token: format!("{base}/token"), jwks: format!("{base}/jwks"), usage: format!("{base}/usage") }
}

pub async fn codex_service() -> (Arc<Service>, Seen, PathBuf) {
    let dir = state_dir();
    let mut service = Service::open(Some(&dir.join("state.json"))).unwrap();
    let (base, calls) = openai().await;
    Arc::get_mut(&mut service).unwrap().codex_endpoints = codex_endpoints(&base);
    (service, calls, dir)
}

/// Makes every Codex chain due: sealed long enough ago and two days from expiry.
pub fn age_codex_chains(service: &Service, account: &str) {
    service.codex_age(account, 48 * HOUR);
}

pub fn codex_chain_refresh(service: &Service, account: &str, key: &str) -> String {
    service.codex_chain_refresh(account, key)
}

/// In-memory Codex slots (`auth.json` documents by slot id).
pub struct CodexDocs(pub std::sync::Mutex<HashMap<String, Value>>);

impl codex::Stores for CodexDocs {
    fn read(&self, slot: &codex::Slot) -> Read {
        self.0.lock().unwrap().get(&slot.id).cloned().map_or(Read::Absent, Read::Present)
    }
    fn compare_and_write(&self, slot: &codex::Slot, expected: Option<&Value>, doc: &Value) -> bool {
        let mut docs = self.0.lock().unwrap();
        if docs.get(&slot.id) != expected {
            return false;
        }
        docs.insert(slot.id.clone(), doc.clone());
        true
    }
    fn same(&self, _: &codex::Slot) -> bool {
        true
    }
}

pub fn codex_slot(id: &str) -> codex::Slot {
    codex::Slot { id: id.into(), path: PathBuf::from(format!("/nonexistent/{id}/auth.json")) }
}
