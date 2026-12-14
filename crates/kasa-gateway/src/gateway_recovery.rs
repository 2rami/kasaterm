//! Verified recovery email and single-use password reset links.

use super::*;

use kasa_identity::oauth_accounts::{secret, valid_challenge, valid_origin};
use kasa_identity::relay_auth::{self, token_hash};
use kasa_identity::relay_db::{Db, RecoveryPurpose};
use serde::Deserialize;
use serde_json::json;

const VERIFY_SECONDS: u64 = 30 * 60;
const RESET_SECONDS: u64 = 15 * 60;
const DEFAULT_FROM: &str = "accounts@auth.kasa.page";
const DEFAULT_ORIGIN: &str = "https://kasaterm.kasa.page";
const RESEND: &str = "https://api.resend.com/emails";

pub(super) struct Mail {
    key: String,
    from: String,
    origin: String,
    url: String,
    http: reqwest::Client,
}

impl Mail {
    pub(super) fn from_env() -> Option<Arc<Self>> {
        let key = std::env::var("KASA_RESEND_API_KEY").ok().filter(|key| !key.trim().is_empty())?;
        let from = std::env::var("KASA_RECOVERY_FROM").unwrap_or_else(|_| DEFAULT_FROM.to_string());
        let origin = std::env::var("KASA_RECOVERY_ORIGIN").unwrap_or_else(|_| DEFAULT_ORIGIN.to_string());
        if email(&from).is_none() || !origin.starts_with("https://") || !valid_origin(&origin) {
            eprintln!("[gateway] password recovery disabled: invalid sender or origin");
            return None;
        }
        let http = reqwest::Client::builder()
            .user_agent("KASA-Relay/1")
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build().ok()?;
        Some(Arc::new(Self { key, from, origin, url: RESEND.to_string(), http }))
    }

    async fn send(&self, to: &str, token: &str, purpose: RecoveryPurpose) -> Result<(), ()> {
        let (subject, mode, limit) = match purpose {
            RecoveryPurpose::VerifyEmail => ("KASA 복구 이메일 확인", "verify", "30분"),
            RecoveryPurpose::ResetPassword => ("KASA 비밀번호 재설정", "reset", "15분"),
        };
        let link = format!("{}/relay/recovery#{mode}={token}", self.origin);
        self.http.post(&self.url).bearer_auth(&self.key)
            .json(&json!({
                "from": format!("KASA <{}>", self.from),
                "to": [to],
                "subject": subject,
                "text": format!("{subject}\n\n아래 링크를 {limit} 안에 열어 주세요.\n{link}\n\n직접 요청하지 않았다면 이 메일은 무시해 주세요."),
            }))
            .send().await.map_err(|_| ())?.error_for_status().map_err(|_| ())?;
        Ok(())
    }
}

pub(super) fn routes() -> Router<Gate> {
    Router::new()
        .route("/relay/recovery", get(page))
        .route("/relay/recovery.js", get(|| async {
            ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("gateway_recovery/recovery.js"))
        }))
        .route("/relay/recovery.css", get(|| async {
            ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("gateway_recovery/recovery.css"))
        }))
        .route("/relay/recovery/request", axum::routing::post(request_reset))
        .route("/relay/recovery/reset", axum::routing::post(reset_password))
        .route("/relay/recovery/verify", axum::routing::post(verify_address))
        .route("/relay/profile/recovery-email", axum::routing::post(request_address))
        .layer(axum::middleware::map_response(secure))
}

async fn secure(mut response: axum::response::Response) -> axum::response::Response {
    for (name, value) in [
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"),
    ] {
        response.headers_mut().insert(header::HeaderName::from_static(name), header::HeaderValue::from_static(value));
    }
    response
}

async fn page(State(gate): State<Gate>) -> axum::response::Response {
    if !gate.recovery_ready() {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "recovery_unavailable");
    }
    axum::response::Html(include_str!("gateway_recovery/index.html")).into_response()
}

fn email(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (local, domain) = raw.rsplit_once('@')?;
    if raw.len() > 254 || local.is_empty() || local.len() > 64 || !local.is_ascii()
        || local.starts_with('.') || local.ends_with('.') || local.contains("..")
        || !local.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&byte))
        || !domain.contains('.') || !domain.split('.').all(|label| {
            !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-')
                && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return None;
    }
    Some(format!("{local}@{}", domain.to_ascii_lowercase()))
}

async fn body<T: serde::de::DeserializeOwned>(req: axum::extract::Request) -> Result<T, axum::response::Response> {
    let json = req.headers().get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(';').next().is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/json")));
    if !json {
        return Err(json_err(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required"));
    }
    oauth::body(req).await
}

fn accepted() -> axum::response::Response {
    (StatusCode::ACCEPTED, axum::Json(json!({"ok":true}))).into_response()
}

fn limited(gate: &Gate, account: &str, ip: &str) -> bool {
    gate.limiter.allow(account, ip).is_err()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddressInput {
    email: String,
    password: String,
}

async fn request_address(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let (Some(db), Some(mail)) = (&gate.db, &gate.recovery) else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "recovery_unavailable");
    };
    let Some((_, device)) = gate.device_of(req.headers()) else {
        return json_err(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    let ip = client_ip(&req);
    let input: AddressInput = match body(req).await { Ok(input) => input, Err(response) => return response };
    let Some(email) = email(&input.email) else { return json_err(StatusCode::BAD_REQUEST, "invalid_email"); };
    if input.password.is_empty() || input.password.len() > 1024 {
        return json_err(StatusCode::BAD_REQUEST, "password_required");
    }
    let account = device.account;
    if limited(&gate, &account, &ip) {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let accounts = gate.accounts.clone();
    let owner = account.clone();
    let valid = tokio::task::spawn_blocking(move || accounts.check(&owner, &input.password)).await.unwrap_or(false);
    gate.limiter.record(&account, valid);
    if !valid {
        return json_err(StatusCode::UNAUTHORIZED, "bad_credentials");
    }
    match issue_mail(db, mail, &account, &email, RecoveryPurpose::VerifyEmail, VERIFY_SECONDS).await {
        Ok(true) => accepted(),
        Ok(false) => json_err(StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
        Err(()) => json_err(StatusCode::SERVICE_UNAVAILABLE, "mail_unavailable"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestInput { login: String }

async fn request_reset(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let (Some(db), Some(mail)) = (gate.db.clone(), gate.recovery.clone()) else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "recovery_unavailable");
    };
    let ip = client_ip(&req);
    if limited(&gate, "", &ip) {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let input: RequestInput = match body(req).await { Ok(input) => input, Err(response) => return response };
    let login = input.login.trim().to_ascii_lowercase();
    if relay_auth::valid_account_name(&login) {
        let accounts = gate.accounts.clone();
        tokio::spawn(async move {
            if let Some(account) = accounts.resolve(&login) {
                if let Ok(Some(to)) = db.recovery_email(&account) {
                    if issue_mail(&db, &mail, &account, &to, RecoveryPurpose::ResetPassword, RESET_SECONDS).await.is_err() {
                        eprintln!("[gateway] password recovery email could not be sent");
                    }
                }
            }
        });
    }
    // Delivery and account lookup happen after the same public response for every login.
    accepted()
}

async fn issue_mail(
    db: &Db, mail: &Mail, account: &str, to: &str, purpose: RecoveryPurpose, lifetime: u64,
) -> Result<bool, ()> {
    let token = secret();
    let digest = token_hash(&token);
    let issued = db.issue_recovery_token(account, purpose, to, &digest, now_secs(), lifetime).map_err(|_| ())?;
    if !issued {
        return Ok(false);
    }
    if mail.send(to, &token, purpose).await.is_err() {
        let _ = db.cancel_recovery_token(&digest);
        return Err(());
    }
    Ok(true)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Verify { token: String }

async fn verify_address(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let Some(db) = &gate.db else { return json_err(StatusCode::SERVICE_UNAVAILABLE, "recovery_unavailable"); };
    if limited(&gate, "", &client_ip(&req)) {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let input: Verify = match body(req).await { Ok(input) => input, Err(response) => return response };
    if !valid_challenge(&input.token) { return json_err(StatusCode::BAD_REQUEST, "invalid_link"); }
    match db.verify_recovery_email(&token_hash(&input.token), now_secs()) {
        Ok(true) => axum::Json(json!({"ok":true})).into_response(),
        Ok(false) => json_err(StatusCode::BAD_REQUEST, "invalid_link"),
        Err(_) => json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reset { token: String, password: String }

async fn reset_password(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let Some(db) = &gate.db else { return json_err(StatusCode::SERVICE_UNAVAILABLE, "recovery_unavailable"); };
    if limited(&gate, "", &client_ip(&req)) {
        return json_err(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let input: Reset = match body(req).await { Ok(input) => input, Err(response) => return response };
    if !valid_challenge(&input.token) { return json_err(StatusCode::BAD_REQUEST, "invalid_link"); }
    if input.password.chars().count() < relay_auth::MIN_PASSWORD_CHARS || input.password.len() > 1024 {
        return json_err(StatusCode::BAD_REQUEST, "weak_password");
    }
    let digest = token_hash(&input.token);
    let account = match db.reset_account(&digest, now_secs()) {
        Ok(Some(account)) => account,
        Ok(None) => return json_err(StatusCode::BAD_REQUEST, "invalid_link"),
        Err(_) => return json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    };
    let Ok(hash) = tokio::task::spawn_blocking(move || relay_auth::hash_password(&input.password)).await else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable");
    };
    let lock = gate.deletions.account(&account);
    let _guard = lock.write().await;
    match gate.complete_reset(db, &digest, &account, hash) {
        Ok(true) => axum::Json(json!({"ok":true})).into_response(),
        Ok(false) => json_err(StatusCode::BAD_REQUEST, "invalid_link"),
        Err(_) => json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
}

impl Gate {
    pub(super) fn recovery_ready(&self) -> bool {
        self.db.is_some() && self.recovery.is_some()
    }

    fn complete_reset(&self, db: &Db, digest: &str, account: &str, hash: relay_auth::PwHash) -> anyhow::Result<bool> {
        let revoked = {
            let _write = self.state_write.lock().unwrap();
            let mut devices = self.devices.lock().unwrap();
            let now = now_secs();
            if !db.complete_password_reset(digest, account, hash, now)? {
                return Ok(false);
            }
            devices.iter_mut().filter(|(_, device)| device.account == account && device.revoked_at.is_none())
                .map(|(id, device)| {
                    device.revoked_at = Some(now);
                    id.clone()
                }).collect::<Vec<_>>()
        };
        self.kick_devices(&revoked);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "gateway_recovery/tests.rs"]
mod tests;
