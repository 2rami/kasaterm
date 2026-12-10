//! Codex(ChatGPT 로그인) 사슬 — Claude 사슬과 같은 창구·봉인·감사·알림 틀에 얹는다(docs/agent-chains.md 「Codex」).
//!
//! 갱신 토큰은 한 번 쓰면 바뀌고, 이미 쓴 것을 다시 내면 OpenAI 가 `refresh_token_reused` 로 거절한다. 기기마다 사슬을
//! 두면 기기끼리 서로 끊으므로 관문만 갱신한다. 기기 `auth.json` 의 갱신 토큰 칸은 빈 문자열로 둔다 — 칸을 빼면 codex 가
//! 파일을 못 읽어 로그아웃으로 보고, 빈 값이면 접근 토큰이 살아 있는 동안 그대로 돈다. codex 는 만료 5분 안쪽에서만 스스로
//! 갱신하고(빈 값이라 실패할 뿐 파일은 지우지 않는다), 그때와 401 뒤에 파일을 다시 읽어 바뀌었으면 그것을 쓴다(codex-cli
//! 0.166·0.172 소스와 가짜 공급자 실측). 그래서 관문이 넉넉히 앞서 갈고 기기가 파일만 바꿔 주면 도는 codex 도 이어진다.
//!
//! 주인은 OpenAI 가 서명한 JWT 로 가른다. 관문은 공개 JWKS 로 서명을 확인한 주장만 믿는다. 기기는 자기 파일의 주장을 서명
//! 없이 읽는다 — 그 파일은 이 기기의 codex 나 이 코드가 쓴 것이고, 막을 것은 다른 계정으로 덮는 실수다.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{
    bounded, display, matches_document, now_ms, opaque, Alert, Error, Gateway, Notice, Read, Service, SyncError,
    MAX_CHAINS, RETRY_MS,
};

/// codex CLI 의 공개 OAuth 클라이언트 — 관문이 갈아 준 토큰을 기기의 codex 가 그대로 이어 쓴다.
pub const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const ISSUER: &str = "https://auth.openai.com";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// 접근 토큰은 240시간이다. 절반이 남으면 간다 — 관문이 며칠 멈춰도 기기는 버티고, 갱신이 닷새에 한 번이라 옛 토큰이
/// 막혀 도는 칸이 401 한 번을 보는 일도 드물다. codex 가 스스로 갱신하려 드는 만료 5분 전까지는 한참 남는다.
const REFRESH_AHEAD_MS: u64 = 5 * DAY_MS;
/// 맡긴 기기가 파일에서 갱신 토큰을 빼기 전에 관문이 사슬을 갈면, 그 기기의 codex 가 401 뒤 옛 갱신 토큰을 다시 내
/// 재사용으로 사슬 전체가 끊길 수 있다. 기기는 맡긴 같은 주기에 빼고, 실패해도 다음 주기(5분)에 다시 맡기며 뺀다.
const SEAL_SETTLE_MS: u64 = 10 * 60 * 1000;
/// 이보다 덜 남은 로그인은 맡기지 않는다 — codex 가 만료 5분 안쪽에서 제 갱신 토큰을 쓰는 때와 겹치지 않게.
const OFFER_MIN_LEFT_MS: u64 = 60 * 60 * 1000;
/// 관문은 닷새 앞서 가므로 하루가 안 남았다면 며칠을 내리 실패했거나 관문이 멈춘 것이다.
const ALERT_LEFT_MS: u64 = DAY_MS;
/// 모르는 서명 키를 만나도 공개 키 목록은 이보다 자주 다시 받지 않는다.
const JWKS_REFETCH_MS: u64 = 60 * 1000;
/// 기기가 토큰 거절을 알려 와도 같은 사슬은 이보다 자주 공급자에게 묻지 않는다.
const CHECK_EVERY_MS: u64 = 10 * 60 * 1000;

fn b64(part: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part).ok()
}

fn three(jwt: &str) -> Option<(&str, &str, &str)> {
    let mut parts = jwt.split('.');
    let found = (parts.next()?, parts.next()?, parts.next()?);
    parts.next().is_none().then_some(found)
}

/// JWT 의 주장 — 서명은 보지 않는다.
fn payload(jwt: &str) -> Option<Value> {
    serde_json::from_slice(&b64(three(jwt)?.1)?).ok()
}

fn iat_ms(claims: &Value) -> u64 {
    claims["iat"].as_u64().unwrap_or(0).saturating_mul(1000)
}

fn exp_ms(claims: &Value) -> u64 {
    claims["exp"].as_u64().map_or(0, |secs| secs.saturating_mul(1000))
}

fn auth_claim<'a>(claims: &'a Value, field: &str) -> Option<&'a str> {
    claims.get("https://api.openai.com/auth")?.get(field)?.as_str().filter(|s| !s.is_empty())
}

fn email_of(claims: &Value) -> Option<String> {
    claims
        .get("https://api.openai.com/profile")
        .and_then(|p| p.get("email"))
        .or_else(|| claims.get("email"))
        .and_then(Value::as_str)
        .filter(|email| email.contains('@') && email.len() <= 200 && !email.chars().any(char::is_control))
        .map(str::to_string)
}

fn audience(claims: &Value, wanted: &str) -> bool {
    match &claims["aud"] {
        Value::String(aud) => aud == wanted,
        Value::Array(auds) => auds.iter().any(|aud| aud == wanted),
        _ => false,
    }
}

/// 공급자 신원 — ChatGPT 사용자 id 와 작업 공간(계정) id. 이메일과 사슬 열쇠는 이름일 뿐이다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    pub user_id: String,
    pub account_id: String,
}

impl Who {
    pub fn new(user: &str, account: &str) -> Option<Self> {
        let ok = |s: &str| (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic());
        (ok(user) && ok(account)).then(|| Self { user_id: user.into(), account_id: account.into() })
    }

    fn of_claims(claims: &Value) -> Option<Self> {
        let user = auth_claim(claims, "chatgpt_user_id").or_else(|| auth_claim(claims, "user_id"))?;
        Self::new(user, auth_claim(claims, "chatgpt_account_id")?)
    }
}

fn chain_key(email: &str, who: &Who) -> String {
    crate::agent_accounts::account_key("codex", email, "", &who.account_id)
}

// ── 관문 쪽 ─────────────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct Endpoints {
    pub token: String,
    pub jwks: String,
    /// 접근 토큰이 아직 받아들여지는지 묻는 곳 — codex 가 사용량을 읽는 창구라 부작용이 없다.
    pub usage: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            token: format!("{ISSUER}/oauth/token"),
            jwks: format!("{ISSUER}/.well-known/jwks.json"),
            usage: "https://chatgpt.com/backend-api/wham/usage".into(),
        }
    }
}

/// 공개 서명 키(kid → n, e). 받은 때를 함께 둔다.
#[derive(Default)]
pub struct Jwks {
    fetched_at: u64,
    keys: HashMap<String, (Vec<u8>, Vec<u8>)>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Chain {
    email: String,
    #[serde(default)]
    plan: String,
    access_token: String,
    id_token: String,
    expires_at: u64,
    refresh_token: String,
    sealed_at: u64,
    updated: u64,
    #[serde(default)]
    retry_at: u64,
    #[serde(default)]
    broken: bool,
    #[serde(default)]
    warned: bool,
    #[serde(default)]
    checked_at: u64,
    #[serde(flatten)]
    who: Who,
}

impl Chain {
    fn access(&self) -> Access {
        Access {
            access_token: self.access_token.clone(),
            id_token: self.id_token.clone(),
            expires_at: self.expires_at,
            account_id: self.who.account_id.clone(),
        }
    }

    fn due(&self, now: u64) -> bool {
        !self.broken
            && now >= self.sealed_at + SEAL_SETTLE_MS
            && now >= self.retry_at
            && self.expires_at < now + REFRESH_AHEAD_MS
    }
}

type Book = BTreeMap<String, Chain>;

/// 기기가 맡기는 로그인 — codex `auth.json` 의 `tokens` 세 칸.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Offer {
    pub access_token: String,
    pub id_token: String,
    pub refresh_token: String,
}

/// 기기에 건네는 한 벌 — 갱신 토큰은 없다.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Access {
    pub access_token: String,
    pub id_token: String,
    pub expires_at: u64,
    pub account_id: String,
}

/// 관문이 쥔 Codex 사슬 하나를 기기에서 본 모양.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Held {
    pub key: String,
    pub email: String,
    #[serde(default)]
    pub plan: String,
    /// `ok` 또는 `reconnect_required`.
    pub state: String,
    #[serde(default)]
    pub access: Option<Access>,
    #[serde(default)]
    pub updated: u64,
    /// 관문이 서명으로 확인한 주인.
    #[serde(flatten)]
    pub who: Who,
}

/// 서명까지 확인한 접근·id 토큰의 주인.
struct Verified {
    who: Who,
    email: String,
    plan: String,
    issued_at: u64,
    expires_at: u64,
}

/// 토큰 창구가 그 갱신 토큰을 거절했다 — 다시 로그인해야 이어진다. 그 밖(429·5xx)은 다음에 다시.
fn refused(status: u16, value: &Value) -> bool {
    let code = value
        .pointer("/error/code")
        .and_then(Value::as_str)
        .or_else(|| value["error"].as_str())
        .unwrap_or_default();
    status == 401
        || (status == 400
            && (code == "invalid_grant" || code == "invalid_refresh_token" || code.starts_with("refresh_token_")))
}

impl Service {
    fn codex_vault(&self) -> Result<&kasa_identity::sealed::Vault, Error> {
        self.codex.as_ref().ok_or(Error::Storage)
    }

    fn codex_load(&self, account: &str) -> Result<Book, Error> {
        Ok(self.codex_vault()?.read::<Book>(account)?.unwrap_or_default())
    }

    fn codex_save(&self, account: &str, book: &Book) -> Result<(), Error> {
        Ok(self.codex_vault()?.write(account, book)?)
    }

    async fn signing_key(&self, kid: &str) -> Result<(Vec<u8>, Vec<u8>), Error> {
        let mut jwks = self.jwks.lock().await;
        if let Some(key) = jwks.keys.get(kid) {
            return Ok(key.clone());
        }
        let now = now_ms();
        if jwks.fetched_at != 0 && now < jwks.fetched_at + JWKS_REFETCH_MS {
            return Err(Error::Rejected);
        }
        let response = self.http.get(&self.codex_endpoints.jwks).send().await.map_err(|_| Error::Provider)?;
        if response.status().as_u16() != 200 {
            return Err(Error::Provider);
        }
        let doc = bounded(response).await?;
        let mut keys = HashMap::new();
        for key in doc["keys"].as_array().into_iter().flatten() {
            let fits = |field: &str, wanted: &str| key.get(field).is_none_or(|v| v == wanted);
            if key["kty"] != "RSA" || !fits("alg", "RS256") || !fits("use", "sig") {
                continue;
            }
            let (Some(id), Some(n), Some(e)) =
                (key["kid"].as_str(), key["n"].as_str().and_then(b64), key["e"].as_str().and_then(b64))
            else {
                continue;
            };
            keys.insert(id.to_string(), (n, e));
        }
        jwks.fetched_at = now;
        jwks.keys = keys;
        jwks.keys.get(kid).cloned().ok_or(Error::Rejected)
    }

    /// OpenAI 가 서명한 JWT 의 주장. 서명·발급자가 맞지 않으면 거절.
    async fn signed_claims(&self, jwt: &str) -> Result<Value, Error> {
        let (head, body, signature) = three(jwt).ok_or(Error::Invalid)?;
        let header: Value = b64(head).and_then(|raw| serde_json::from_slice(&raw).ok()).ok_or(Error::Invalid)?;
        if header["alg"] != "RS256" {
            return Err(Error::Rejected);
        }
        let kid = header["kid"].as_str().filter(|kid| (1..=128).contains(&kid.len())).ok_or(Error::Rejected)?;
        let signature = b64(signature).ok_or(Error::Invalid)?;
        let (n, e) = self.signing_key(kid).await?;
        let signed = &jwt[..head.len() + 1 + body.len()];
        ring::signature::RsaPublicKeyComponents { n: &n, e: &e }
            .verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
            .map_err(|_| Error::Rejected)?;
        let claims: Value = b64(body).and_then(|raw| serde_json::from_slice(&raw).ok()).ok_or(Error::Invalid)?;
        if claims["iss"] != ISSUER {
            return Err(Error::Rejected);
        }
        Ok(claims)
    }

    /// 기기가 내민 접근·id 토큰의 주인. 둘 다 서명이 맞고, 접근 토큰은 codex 클라이언트 것이며 아직 살아 있고, id 토큰은
    /// 같은 사람·같은 작업 공간이어야 한다. 기기가 적어 보낸 신원은 믿지 않는다.
    async fn codex_verify(&self, access: &str, id: &str) -> Result<Verified, Error> {
        let claims = self.signed_claims(access).await?;
        if claims["client_id"] != CLIENT_ID {
            return Err(Error::Rejected);
        }
        let expires_at = exp_ms(&claims);
        if expires_at <= now_ms() {
            return Err(Error::Rejected);
        }
        let who = Who::of_claims(&claims).ok_or(Error::Rejected)?;
        let id_claims = self.signed_claims(id).await?;
        if !audience(&id_claims, CLIENT_ID) || Who::of_claims(&id_claims).as_ref() != Some(&who) {
            return Err(Error::Rejected);
        }
        let email = email_of(&claims).or_else(|| email_of(&id_claims)).ok_or(Error::Rejected)?;
        let plan = auth_claim(&id_claims, "chatgpt_plan_type")
            .or_else(|| auth_claim(&claims, "chatgpt_plan_type"))
            .filter(|plan| plan.len() <= 64)
            .unwrap_or_default()
            .to_string();
        Ok(Verified { who, email, plan, issued_at: iat_ms(&claims), expires_at })
    }

    /// 사슬의 지금 접근 토큰을 공급자가 받아 주는지. 거절(401·403)이면 Some(false), 답을 못 받으면 None.
    async fn codex_alive(&self, chain: &Chain) -> Option<bool> {
        let response = self
            .http
            .get(&self.codex_endpoints.usage)
            .bearer_auth(&chain.access_token)
            .header("chatgpt-account-id", &chain.who.account_id)
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
            .ok()?;
        match response.status().as_u16() {
            200..=299 => Some(true),
            401 | 403 => Some(false),
            _ => None,
        }
    }

    /// 기기가 Codex 로그인을 맡긴다. 같은 계정의 멀쩡한 사슬이 이미 있으면 그것을 지키고 그 토큰을 돌려준다
    /// (`held: true`) — 기기는 자기 로그인을 버리고 관문 것을 쓴다.
    ///
    /// 「멀쩡한」은 만료 전이라는 뜻만은 아니다. 서버가 접근 토큰을 폐기해도 관문은 닷새마다만 갈아서 그 사이엔 모른다.
    /// 그때 사람이 다시 로그인한 것을 지키면 기기가 새 로그인을 죽은 토큰으로 덮는다(2026-12-10 사이오닉팀 칸이 전환하자마자
    /// 401 로 꺼짐). 그래서 사슬보다 늦게 난 로그인이 오면 사슬 토큰이 아직 받아들여지는지 묻고, 그렇다고 확인될 때만 지킨다.
    /// 옛 사본(이미 쓴 갱신 토큰)은 사슬의 지금 토큰보다 늦게 날 수 없으므로 멀쩡한 사슬을 덮지 못한다.
    pub async fn codex_seal(&self, account: &str, device: &str, offer: Offer) -> Result<Value, Error> {
        self.codex_vault()?;
        if !opaque(&offer.access_token) || !opaque(&offer.id_token) || !opaque(&offer.refresh_token) {
            return Err(Error::Invalid);
        }
        let verified = self.codex_verify(&offer.access_token, &offer.id_token).await?;
        let now = now_ms();
        if verified.expires_at <= now + 10 * 60 * 1000 {
            return Err(Error::Invalid);
        }
        let key = chain_key(&verified.email, &verified.who);
        let _guard = self.books.lock().await;
        let mut book = self.codex_load(account)?;
        if let Some(existing) = book.get(&key).filter(|c| !c.broken && c.expires_at > now + 10 * 60 * 1000) {
            if existing.who != verified.who {
                self.record(account, device, "seal", &key, "identity_conflict");
                return Err(Error::Conflict);
            }
            let newer = verified.issued_at > payload(&existing.access_token).map_or(0, |claims| iat_ms(&claims));
            if !newer || self.codex_alive(existing).await == Some(true) {
                self.record(account, device, "seal", &key, "held");
                return Ok(json!({"ok":true,"key":key,"held":true,"access":existing.access(),
                    "user_id":existing.who.user_id,"account_id":existing.who.account_id}));
            }
            self.record(account, device, "seal", &key, "replaced_rejected");
        }
        if !book.contains_key(&key) && book.len() >= MAX_CHAINS {
            return Err(Error::Full);
        }
        let chain = Chain {
            email: verified.email,
            plan: verified.plan,
            access_token: offer.access_token,
            id_token: offer.id_token,
            expires_at: verified.expires_at,
            refresh_token: offer.refresh_token,
            sealed_at: now,
            updated: now,
            retry_at: 0,
            broken: false,
            warned: false,
            checked_at: 0,
            who: verified.who,
        };
        let access = chain.access();
        let who = chain.who.clone();
        book.insert(key.clone(), chain);
        self.codex_save(account, &book)?;
        self.record(account, device, "seal", &key, "sealed");
        Ok(json!({"ok":true,"key":key,"held":false,"access":access,"user_id":who.user_id,"account_id":who.account_id}))
    }

    /// 기기가 관문에서 받은 토큰을 공급자가 거절했다고 알린다. 관문이 직접 물어 정말 거절되면 곧바로 갈아 보고, 갱신 토큰도
    /// 거절되면 끊긴 것으로 표시해 모든 기기가 「다시 로그인」을 보게 한다. 만료를 기다리면 길게는 닷새를 죽은 토큰으로 돈다.
    /// 돌려주는 것: (답, 알릴 일, 사슬이 바뀌었나).
    pub async fn codex_check(&self, account: &str, device: &str, key: &str) -> Result<(Value, Vec<Notice>, bool), Error> {
        self.codex_vault()?;
        let _guard = self.books.lock().await;
        let mut book = self.codex_load(account)?;
        let now = now_ms();
        let Some(chain) = book.get(key).cloned() else { return Err(Error::Invalid) };
        let state = |chain: &Chain| json!({"ok":true,"key":key,
            "state": if chain.broken { "reconnect_required" } else { "ok" }});
        if chain.broken || now < chain.checked_at + CHECK_EVERY_MS || now < chain.sealed_at + SEAL_SETTLE_MS {
            return Ok((state(&chain), Vec::new(), false));
        }
        book.get_mut(key).expect("key came from the book").checked_at = now;
        let mut notices = Vec::new();
        let mut changed = false;
        if self.codex_alive(&chain).await == Some(false) {
            match self.codex_refresh(&chain, now).await {
                Ok(next) => {
                    let broken = next.broken;
                    book.insert(key.to_string(), Chain { checked_at: now, ..next });
                    changed = true;
                    self.record(account, device, "check", key, if broken { "identity_changed" } else { "refreshed" });
                    if broken {
                        notices.push(Notice {
                            account: account.into(),
                            key: key.into(),
                            title: "Codex 로그인이 끊겼어요".into(),
                            body: format!("{} — 갱신 결과가 다른 계정이라 멈췄어요. 그 계정으로 다시 로그인해 주세요", chain.email),
                        });
                    }
                }
                Err(Error::Rejected) => {
                    let dead = book.get_mut(key).expect("key came from the book");
                    dead.broken = true;
                    dead.access_token.clear();
                    dead.id_token.clear();
                    dead.refresh_token.clear();
                    dead.updated = now;
                    changed = true;
                    self.record(account, device, "check", key, "reconnect_required");
                    notices.push(Notice {
                        account: account.into(),
                        key: key.into(),
                        title: "Codex 로그인이 끊겼어요".into(),
                        body: format!("{} — 아무 기기에서 한 번 다시 로그인하면 모든 기기가 이어져요", chain.email),
                    });
                }
                Err(error) => {
                    eprintln!("[agent-chains] Codex 거절 확인 뒤 갱신 일시 실패({})", error.code());
                    self.record(account, device, "check", key, "stalled");
                }
            }
        } else {
            self.record(account, device, "check", key, "accepted");
        }
        self.codex_save(account, &book)?;
        Ok((state(&book[key]), notices, changed))
    }

    /// 이 관문 계정이 맡긴 Codex 사슬들과 그 접근 토큰. Codex 저장소를 못 열었으면 None — 기기는 옛 관문처럼 본다.
    pub(super) async fn codex_list(&self, account: &str) -> Option<Vec<Held>> {
        self.codex.as_ref()?;
        let _guard = self.books.lock().await;
        let book = self.codex_load(account).ok()?;
        Some(
            book.iter()
                .map(|(key, chain)| Held {
                    key: key.clone(),
                    email: chain.email.clone(),
                    plan: chain.plan.clone(),
                    state: if chain.broken { "reconnect_required" } else { "ok" }.into(),
                    access: (!chain.broken).then(|| chain.access()),
                    updated: chain.updated,
                    who: chain.who.clone(),
                })
                .collect(),
        )
    }

    /// 만료가 다가온 Codex 사슬을 간다. `refresh_due` 와 같은 모양으로 돌려준다.
    pub(super) async fn codex_refresh_due(&self) -> (usize, Vec<Notice>, Vec<String>) {
        let mut refreshed = 0;
        let mut notices = Vec::new();
        let mut changed_accounts = Vec::new();
        let Some(vault) = self.codex.as_ref() else { return (0, notices, changed_accounts) };
        for account in vault.accounts() {
            let _guard = self.books.lock().await;
            let Ok(mut book) = self.codex_load(&account) else { continue };
            let now = now_ms();
            let due: Vec<String> = book.iter().filter(|(_, c)| c.due(now)).map(|(k, _)| k.clone()).collect();
            if due.is_empty() {
                continue;
            }
            let mut changed = false;
            for key in due {
                let chain = book[&key].clone();
                match self.codex_refresh(&chain, now).await {
                    Ok(next) if next.broken => {
                        book.insert(key.clone(), next);
                        changed = true;
                        self.record(&account, "", "refresh", &key, "identity_changed");
                        notices.push(Notice {
                            account: account.clone(),
                            key: key.clone(),
                            title: "Codex 로그인이 끊겼어요".into(),
                            body: format!("{} — 갱신 결과가 다른 계정이라 멈췄어요. 그 계정으로 다시 로그인해 주세요", chain.email),
                        });
                    }
                    Ok(next) => {
                        book.insert(key.clone(), next);
                        refreshed += 1;
                        changed = true;
                        self.record(&account, "", "refresh", &key, "ok");
                    }
                    Err(Error::Rejected) => {
                        let chain = book.get_mut(&key).expect("key came from the book");
                        chain.broken = true;
                        chain.access_token.clear();
                        chain.id_token.clear();
                        chain.refresh_token.clear();
                        chain.updated = now;
                        changed = true;
                        self.record(&account, "", "refresh", &key, "reconnect_required");
                        notices.push(Notice {
                            account: account.clone(),
                            key: key.clone(),
                            title: "Codex 로그인이 끊겼어요".into(),
                            body: format!("{} — 아무 기기에서 한 번 다시 로그인하면 모든 기기가 이어져요", chain.email),
                        });
                    }
                    Err(error) => {
                        let chain = book.get_mut(&key).expect("key came from the book");
                        chain.retry_at = now + RETRY_MS;
                        eprintln!("[agent-chains] Codex 갱신 일시 실패({}) — {}분 뒤 다시", error.code(), RETRY_MS / 60_000);
                        if !chain.warned && chain.expires_at < now + ALERT_LEFT_MS {
                            chain.warned = true;
                            self.record(&account, "", "refresh", &key, "stalled");
                            notices.push(Notice {
                                account: account.clone(),
                                key: key.clone(),
                                title: "Codex 로그인 갱신이 막혔어요".into(),
                                body: format!("{} — {}시간 안에 갱신 못 하면 모든 기기에서 끊겨요",
                                    chain.email, chain.expires_at.saturating_sub(now) / 3_600_000),
                            });
                        }
                    }
                }
            }
            if self.codex_save(&account, &book).is_err() {
                eprintln!("[agent-chains] Codex 갱신 결과 저장 실패 — 회전된 갱신 토큰을 잃었을 수 있어요");
            } else if changed {
                changed_accounts.push(account.clone());
            }
        }
        (refreshed, notices, changed_accounts)
    }

    /// 사슬 하나를 간다. 응답은 토큰 창구가 TLS 로 직접 준 것이라 서명을 다시 묻지 않는다 — 공개 키를 못 받는 일시 장애로
    /// 이미 회전된 갱신 토큰을 버리면 사슬이 끊긴다. 다른 사람의 토큰이 오면 내주지 않도록 끊긴 것으로 둔다.
    async fn codex_refresh(&self, chain: &Chain, now: u64) -> Result<Chain, Error> {
        let body = json!({"grant_type":"refresh_token","client_id":CLIENT_ID,"refresh_token":chain.refresh_token});
        let response = self
            .http
            .post(&self.codex_endpoints.token)
            .json(&body)
            .send()
            .await
            .map_err(|_| Error::Provider)?;
        let status = response.status().as_u16();
        let value = bounded(response).await.unwrap_or(Value::Null);
        if refused(status, &value) {
            return Err(Error::Rejected);
        }
        if status != 200 {
            eprintln!("[agent-chains] Codex 토큰 창구 응답 {status}");
            return Err(Error::Provider);
        }
        let access = value["access_token"].as_str().filter(|t| opaque(t)).ok_or(Error::Provider)?;
        let mut next = chain.clone();
        // 회전된 갱신 토큰을 반드시 남긴다 — 옛것은 이미 쓴 값이다.
        if let Some(rotated) = value["refresh_token"].as_str().filter(|t| opaque(t)) {
            next.refresh_token = rotated.into();
        }
        if let Some(id) = value["id_token"].as_str().filter(|t| opaque(t)) {
            next.id_token = id.into();
        }
        next.access_token = access.into();
        let claims = payload(access).unwrap_or(Value::Null);
        next.expires_at = match exp_ms(&claims) {
            0 => now + value["expires_in"].as_u64().unwrap_or(0) * 1000,
            exp => exp,
        };
        next.updated = now;
        next.retry_at = 0;
        next.warned = false;
        let id_who = payload(&next.id_token).as_ref().and_then(Who::of_claims);
        if Who::of_claims(&claims).as_ref() != Some(&chain.who) || id_who.as_ref() != Some(&chain.who) {
            next.broken = true;
            next.access_token.clear();
            next.id_token.clear();
        }
        Ok(next)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Service {
    /// 시험용: 모든 Codex 사슬을 맡긴 직후 쉬는 틈 밖으로, 만료를 `left_ms` 뒤로 옮기고 쉬는 중이면 깨운다.
    pub fn codex_age(&self, account: &str, left_ms: u64) {
        let mut book = self.codex_load(account).unwrap();
        book.values_mut().for_each(|c| {
            c.sealed_at = now_ms().saturating_sub(SEAL_SETTLE_MS + 1);
            c.expires_at = now_ms() + left_ms;
            c.retry_at = 0;
        });
        self.codex_save(account, &book).unwrap();
    }

    pub fn codex_chain_refresh(&self, account: &str, key: &str) -> String {
        self.codex_load(account).unwrap()[key].refresh_token.clone()
    }
}

// ── 기기 쪽 ─────────────────────────────────────────────────────────────────────

/// 이 기기의 Codex 자리 하나 — 슬롯 id(기본 로그인 `~/.codex` 는 "")와 그 `auth.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub id: String,
    pub path: PathBuf,
}

/// 자리를 읽고 쓰는 곳. 앱은 파일이고, 시험은 메모리다.
pub trait Stores {
    fn read(&self, slot: &Slot) -> Read;
    /// 지금 내용이 `expected` 그대로일 때만 쓴다.
    fn compare_and_write(&self, slot: &Slot, expected: Option<&Value>, doc: &Value) -> bool;
    /// 쓰기 직전에 그 슬롯이 아직 설정에 같은 자리로 있나.
    fn same(&self, slot: &Slot) -> bool;
}

fn tokens(doc: &Value) -> Option<&serde_json::Map<String, Value>> {
    doc.get("tokens")?.as_object()
}

fn token<'a>(doc: &'a Value, field: &str) -> Option<&'a str> {
    tokens(doc)?.get(field)?.as_str().filter(|s| !s.is_empty())
}

/// ChatGPT 로그인 자리인가. API 키 등 다른 로그인은 건드리지 않는다.
fn chatgpt(doc: &Value) -> bool {
    match doc.get("auth_mode").and_then(Value::as_str) {
        Some(mode) => mode == "chatgpt",
        None => tokens(doc).is_some(),
    }
}

/// 이 자리에 든 로그인의 주인과 열쇠·만료 — 파일의 주장을 서명 없이 읽는다.
struct Mine {
    who: Who,
    key: String,
    expires_at: u64,
}

fn mine(doc: &Value) -> Option<Mine> {
    if !chatgpt(doc) {
        return None;
    }
    let access = payload(token(doc, "access_token")?)?;
    let who = Who::of_claims(&access)?;
    let email = email_of(&access).or_else(|| token(doc, "id_token").and_then(payload).as_ref().and_then(email_of))?;
    Some(Mine { key: chain_key(&email, &who), who, expires_at: exp_ms(&access) })
}

/// 맡길 만한 로그인인가 — 갱신 토큰이 있고 접근 토큰이 넉넉히 남았다.
fn offer_of(doc: &Value, now: u64) -> Option<Offer> {
    let refresh = token(doc, "refresh_token")?;
    if mine(doc)?.expires_at <= now + OFFER_MIN_LEFT_MS {
        return None;
    }
    Some(Offer {
        access_token: token(doc, "access_token")?.into(),
        id_token: token(doc, "id_token")?.into(),
        refresh_token: refresh.into(),
    })
}

/// 관문 토큰으로 채울 자리인가. 자기 갱신 토큰이 있는 자리는 맡길 차례를 기다리는 중이라 건드리지 않는다 — 단 접근
/// 토큰이 이미 끝난 자리는 예외다. 관문은 살아 있는 토큰으로만 주인을 확인해 맡을 수 없고, codex 도 그 로그인으로
/// 돌지 않아(돌았다면 스스로 갱신했다) 다른 기기에서 그 계정이 멀쩡해도 이 기기에선 영영 「로그아웃」으로 남았다.
/// 같은 주인의 멀쩡한 사슬이 있으면 그 사슬로 잇는다. 그 사이 codex 가 갱신했으면 잠금 안 비교에서 쓰지 않는다.
fn wants_fill(doc: Option<&Value>, access: &Access, now: u64) -> bool {
    let waiting_to_seal = |d: &Value| token(d, "refresh_token").is_some() && mine(d).is_none_or(|own| own.expires_at > now);
    if doc.is_some_and(|d| !chatgpt(d) || waiting_to_seal(d)) {
        return false;
    }
    let current = doc.and_then(|d| token(d, "access_token"));
    let theirs = current.and_then(payload).map_or(0, |claims| exp_ms(&claims));
    access.expires_at > now && access.expires_at > theirs && current != Some(access.access_token.as_str())
}

/// RFC 3339(UTC). codex 는 `last_refresh` 를 이 꼴로 읽는다.
fn rfc3339(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// 그 자리에 관문 토큰을 싣는다. 갱신 토큰 칸은 **빈 문자열**이다 — 칸을 빼면 codex 가 파일을 못 읽는다. 이 기기 로그인의
/// 소유 표시(`login_owner_id`·`oauth_provenance`)는 걷는다. 관문 토큰은 다른 로그인의 것일 수 있다.
fn with_access(doc: Option<&Value>, access: &Access, now: u64) -> Value {
    let mut doc = doc.filter(|d| d.is_object()).cloned().unwrap_or_else(|| json!({}));
    let mut tokens = doc.get("tokens").and_then(Value::as_object).cloned().unwrap_or_default();
    tokens.remove("login_owner_id");
    tokens.remove("oauth_provenance");
    tokens.insert("id_token".into(), json!(access.id_token));
    tokens.insert("access_token".into(), json!(access.access_token));
    tokens.insert("refresh_token".into(), json!(""));
    tokens.insert("account_id".into(), json!(access.account_id));
    doc["auth_mode"] = json!("chatgpt");
    if doc.get("OPENAI_API_KEY").is_none() {
        doc["OPENAI_API_KEY"] = Value::Null;
    }
    doc["tokens"] = Value::Object(tokens);
    doc["last_refresh"] = json!(rfc3339(now));
    doc
}

#[derive(Clone)]
pub struct Sealed {
    pub key: String,
    pub access: Access,
    pub held: bool,
    pub who: Option<Who>,
}

impl Gateway<'_> {
    async fn codex_seal(&self, offer: &Offer) -> Result<Sealed, SyncError> {
        let value =
            self.call(self.http.post(format!("{}/relay/agent-chains/codex/seal", self.base)).json(offer)).await?;
        let text = |field: &str| value[field].as_str().unwrap_or_default();
        Ok(Sealed {
            key: value["key"].as_str().ok_or(SyncError::Failed)?.to_string(),
            access: serde_json::from_value(value["access"].clone()).map_err(|_| SyncError::Failed)?,
            held: value["held"] == true,
            who: Who::new(text("user_id"), text("account_id")),
        })
    }

    async fn codex_check(&self, key: &str) -> Result<(), SyncError> {
        self.call(self.http.post(format!("{}/relay/agent-chains/codex/check", self.base)).json(&json!({"key":key})))
            .await
            .map(|_| ())
    }

    /// 관문이 쥔 Codex 사슬. 그 칸이 없으면 Codex 를 모르는 관문이다(None).
    async fn codex_list(&self) -> Result<Option<Vec<Held>>, SyncError> {
        let value = self.call(self.http.get(format!("{}/relay/agent-chains", self.base))).await?;
        match value.get("codex") {
            None | Some(Value::Null) => Ok(None),
            Some(list) => serde_json::from_value(list.clone()).map(Some).map_err(|_| SyncError::Failed),
        }
    }
}

/// 한 주기: 갱신 토큰이 있는 자리는 맡기고, 관문이 쥔 계정의 자리는 토큰을 받아 채운다. 맡긴 결과든 받은 사슬이든 관문이
/// 확인한 주인이 그 자리 로그인의 주인과 같아야 덮는다. 빈 자리는 사람이 고른 매핑(`adopt`)이 있어야 채운다.
/// `rejected` 는 공급자가 토큰을 거절한 자리 — 관문 토큰으로 도는 자리면 사슬을 받기 전에 관문에 확인을 청한다.
/// 새로 안 자리 → 사슬 열쇠와, 관문이 보여 준 사슬(Codex 를 모르는 관문이면 None)을 돌려준다.
pub async fn sync_once(
    gateway: &Gateway<'_>,
    slots: &[Slot],
    map: &BTreeMap<String, String>,
    stores: &dyn Stores,
    authorized: &(dyn Fn() -> bool + Sync),
    rejected: &[String],
) -> Result<(BTreeMap<String, String>, Option<Vec<Held>>), SyncError> {
    let now = now_ms();
    let mut learned = BTreeMap::new();
    let mut offered: HashMap<String, Option<Sealed>> = HashMap::new();
    let mut sealing = true;
    for slot in slots {
        let Read::Present(doc) = stores.read(slot) else { continue };
        let (Some(offer), Some(own)) = (offer_of(&doc, now), mine(&doc)) else { continue };
        if !sealing {
            break;
        }
        let sealed = match offered.get(&offer.refresh_token) {
            Some(done) => done.clone(),
            None => {
                let done = match gateway.codex_seal(&offer).await {
                    Ok(done) => Some(done),
                    // 이 로그인 하나의 문제(토큰 거부·일시 실패·같은 열쇠의 다른 사람)면 다음 자리로 — 로그인은 그대로 둔다.
                    Err(SyncError::Failed) => None,
                    Err(SyncError::Unsupported) => {
                        sealing = false;
                        None
                    }
                    Err(error) => return Err(error),
                };
                offered.insert(offer.refresh_token.clone(), done.clone());
                done
            }
        };
        let Some(sealed) = sealed else { continue };
        if sealed.who.as_ref() != Some(&own.who) || sealed.key != own.key {
            eprintln!("[agent-chains] Codex {} 자리는 관문이 확인한 주인과 달라 그대로 뒀어요", display(&slot.id));
            continue;
        }
        if !authorized() || !stores.same(slot) {
            continue;
        }
        // 그 사이 codex 가 다시 로그인했으면 맡긴 것은 낡았다 — 다음 주기에 새것을 맡긴다.
        let Read::Present(current) = stores.read(slot) else { continue };
        if token(&current, "refresh_token") != Some(offer.refresh_token.as_str()) {
            continue;
        }
        if stores.compare_and_write(slot, Some(&current), &with_access(Some(&current), &sealed.access, now)) {
            eprintln!("[agent-chains] Codex {} 자리 로그인을 관문에 맡겼어요", display(&slot.id));
            learned.insert(slot.id.clone(), sealed.key.clone());
        }
    }
    for slot in slots.iter().filter(|slot| rejected.contains(&slot.id)) {
        let Read::Present(doc) = stores.read(slot) else { continue };
        if token(&doc, "refresh_token").is_some() {
            continue;
        }
        if let Some(own) = mine(&doc) {
            if gateway.codex_check(&own.key).await == Err(SyncError::Unsupported) {
                break;
            }
        }
    }
    let Some(chains) = gateway.codex_list().await? else { return Ok((learned, None)) };
    if let Ok(mut seen) = seen().lock() {
        *seen = chains.iter().map(|c| (c.key.clone(), c.state.clone())).collect();
    }
    for slot in slots {
        let before = match stores.read(slot) {
            Read::Present(doc) => Some(doc),
            Read::Absent => None,
            Read::Unknown => continue,
        };
        let own = before.as_ref().and_then(mine);
        let mapped = learned.get(&slot.id).or(map.get(&slot.id)).cloned();
        // 든 로그인이 있으면 그 주인의 사슬만 본다 — 매핑이 남아 있어도 다른 계정으로 다시 로그인한 자리일 수 있다.
        let key = match (&own, &mapped) {
            (Some(own), _) => own.key.clone(),
            (None, Some(key)) => key.clone(),
            (None, None) => continue,
        };
        let Some(chain) = chains.iter().find(|c| c.key == key && c.state == "ok") else { continue };
        let Some(access) = chain.access.as_ref() else { continue };
        if !wants_fill(before.as_ref(), access, now) {
            continue;
        }
        if own.as_ref().is_some_and(|own| own.who != chain.who) {
            eprintln!("[agent-chains] Codex {} 자리는 주인이 달라 관문 토큰을 싣지 않았어요", display(&slot.id));
            continue;
        }
        if !authorized() || !stores.same(slot) {
            continue;
        }
        if stores.compare_and_write(slot, before.as_ref(), &with_access(before.as_ref(), access, now)) {
            eprintln!("[agent-chains] Codex {} 자리에 관문 토큰을 실었어요", display(&slot.id));
            if mapped.as_deref() != Some(key.as_str()) {
                learned.insert(slot.id.clone(), key);
            }
        }
    }
    Ok((learned, Some(chains)))
}

/// 관문에서 받아 쓰는 자리가 곧 끊기거나 끊겼는지. 관문이 멈추면 관문은 알리지 못하므로 기기가 본다.
pub fn device_alerts(
    slots: &[Slot],
    map: &BTreeMap<String, String>,
    stores: &dyn Stores,
    chains: Option<&[Held]>,
    now: u64,
) -> BTreeMap<String, Alert> {
    let mut out = BTreeMap::new();
    for slot in slots {
        let Read::Present(doc) = stores.read(slot) else { continue };
        if token(&doc, "refresh_token").is_some() {
            continue;
        }
        let Some(own) = mine(&doc) else { continue };
        let chain = chains.and_then(|c| c.iter().find(|c| c.key == own.key));
        if !map.contains_key(&slot.id) && chain.is_none() {
            continue;
        }
        let label = own.key.strip_prefix("codex:").unwrap_or(&own.key).to_string();
        if chain.is_some_and(|c| c.state == "reconnect_required") {
            out.insert(format!("codex-broken|{}", own.key), Alert {
                title: "Codex 로그인이 끊겼어요".into(),
                body: format!("{label} — 아무 기기에서 한 번 다시 로그인하면 모든 기기가 이어져요"),
            });
            continue;
        }
        if own.expires_at >= now + ALERT_LEFT_MS {
            continue;
        }
        let why = if chains.is_none() { "관문에 닿지 않아" } else { "관문이 갱신하지 못해" };
        let body = if own.expires_at > now {
            format!("{label} — {why} {}시간 뒤 이 기기에서 끊겨요", (own.expires_at - now) / 3_600_000)
        } else {
            format!("{label} — {why} 이 기기에서 끊겼어요")
        };
        out.insert(format!("codex-stalled|{}", own.key), Alert { title: "Codex 로그인 갱신이 막혔어요".into(), body });
    }
    out
}

/// 슬롯 id 가 자리 이름으로 쓸 만한가 — 경로를 벗어나지 않게.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && !id.contains(['/', '\\']) && !id.contains('\0')
}

/// 기본 `~/.codex` 가 키링에 로그인을 두나. 그러면 `auth.json` 은 남은 옛 사본일 수 있다 — 그 갱신 토큰을 맡기면
/// 이미 쓴 값이라 재사용으로 살아 있는 로그인까지 끊길 수 있어 그 자리는 다루지 않는다.
fn keyring_login(codex_home: &Path) -> bool {
    let Ok(config) = std::fs::read_to_string(codex_home.join("config.toml")) else { return false };
    config.lines().map(str::trim).take_while(|line| !line.starts_with('[')).any(|line| {
        let Some((key, value)) = line.split_once('=') else { return false };
        key.trim() == "cli_auth_credentials_store" && matches!(value.trim().trim_matches(['"', '\'']), "keyring" | "auto")
    })
}

/// 이 기기의 Codex 자리들 — 기본 로그인 `~/.codex` 와 설정의 `codex_accounts` 슬롯(`codex-accounts/<id>`). 슬롯은 칸
/// 래퍼가 늘 파일 저장으로 띄운다.
pub fn local_slots(settings: &Value, base: Option<&Path>, home: Option<&Path>) -> Vec<Slot> {
    let mut out = Vec::new();
    if let Some(codex_home) = home.map(|home| home.join(".codex")).filter(|dir| !keyring_login(dir)) {
        out.push(Slot { id: String::new(), path: codex_home.join("auth.json") });
    }
    if let Some(base) = base {
        for (id, _) in crate::agent_accounts::slots(settings, "codex_accounts") {
            if safe_id(&id) {
                let path = base.join("codex-accounts").join(&id).join("auth.json");
                out.push(Slot { id, path });
            }
        }
    }
    out
}

fn read_file(path: &Path) -> Read {
    match std::fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw).map_or(Read::Unknown, Read::Present),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Read::Absent,
        Err(_) => Read::Unknown,
    }
}

/// 새 내용으로 바꾼다. 유닉스는 임시 파일+이름 바꾸기로 읽는 쪽이 반쪽 파일을 보지 않게 한다(링크가 가리키는 실제
/// 파일 자리에서). Windows 는 칸 홈이 하드 링크로 이 파일을 물고 있을 수 있어 제자리에 쓴다 — 이름을 바꾸면 링크가
/// 옛 내용에 남는다.
fn replace(path: &Path, body: &[u8]) -> bool {
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let Some(name) = target.file_name().and_then(|n| n.to_str()) else { return false };
        let temp = target.with_file_name(format!(".{name}.kasa-{}", uuid::Uuid::new_v4().simple()));
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .and_then(|mut file| file.write_all(body).and_then(|()| file.sync_all()));
        if written.is_err() || std::fs::rename(&temp, &target).is_err() {
            let _ = std::fs::remove_file(&temp);
            return false;
        }
        true
    }
    #[cfg(not(unix))]
    {
        use std::io::Write as _;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .and_then(|mut file| file.write_all(body).and_then(|()| file.sync_all()))
            .is_ok()
    }
}

/// codex 와 같은 잠금(`auth.lock`) 안에서 비교하고 쓴다 — 그 사이 codex 가 로그인으로 바꿨으면 덮지 않는다.
fn write_file(path: &Path, expected: Option<&Value>, doc: &Value) -> bool {
    let Some(dir) = path.parent() else { return false };
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let Ok(lock) = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("auth.lock"))
    else {
        return false;
    };
    if lock.lock().is_err() {
        return false;
    }
    let Ok(body) = serde_json::to_vec_pretty(doc) else { return false };
    let wrote = matches_document(read_file(path), expected) && replace(path, &body);
    let _ = lock.unlock();
    wrote
}

struct Local;

impl Stores for Local {
    fn read(&self, slot: &Slot) -> Read {
        read_file(&slot.path)
    }

    fn compare_and_write(&self, slot: &Slot, expected: Option<&Value>, doc: &Value) -> bool {
        write_file(&slot.path, expected, doc)
    }

    fn same(&self, slot: &Slot) -> bool {
        current_slots().is_some_and(|slots| slots.contains(slot))
    }
}

/// 기기 로그인 세대 잠금 안에서만 쓴다 — 늦게 온 관문 응답이 로그아웃·재로그인 뒤의 자리를 덮지 않게.
struct Guarded<'a>(&'a crate::device_auth::Stamp);

impl Stores for Guarded<'_> {
    fn read(&self, slot: &Slot) -> Read {
        Local.read(slot)
    }

    fn compare_and_write(&self, slot: &Slot, expected: Option<&Value>, doc: &Value) -> bool {
        crate::device_auth::with_current(self.0, || Ok(Local.same(slot) && Local.compare_and_write(slot, expected, doc)))
            .unwrap_or(false)
    }

    fn same(&self, slot: &Slot) -> bool {
        Local.same(slot)
    }
}

fn current_slots() -> Option<Vec<Slot>> {
    let (path, settings) = super::load_settings()?;
    Some(local_slots(&settings, path.parent(), kasa_socket::home_dir().as_deref()))
}

fn map_path() -> Option<PathBuf> {
    Some(crate::agent_accounts::settings_path()?.with_file_name("agent-chains-codex.json"))
}

/// 자리 id → 관문 사슬 열쇠. 맡기거나 받아 온 자리를 적는다. 토큰은 없다.
pub fn load_map() -> BTreeMap<String, String> {
    map_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|file| serde_json::from_value(file["slots"].clone()).ok())
        .unwrap_or_default()
}

fn save_map(map: &BTreeMap<String, String>) {
    if let Some(path) = map_path() {
        let _ = kasa_identity::relay_auth::write_private(&path, &json!({"slots": map}).to_string());
    }
}

fn seen() -> &'static std::sync::Mutex<Vec<(String, String)>> {
    static SEEN: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
    &SEEN
}

/// 관문이 그 Codex 계정 사슬을 멀쩡히 쥐고 있나(마지막 관측).
pub fn held(key: &str) -> bool {
    seen().lock().is_ok_and(|s| s.iter().any(|(k, state)| k == key && state == "ok"))
}

/// 그 계정의 사슬이 이미 묶인 자리. 다시 받을 때 새 자리를 만들지 않게.
pub fn registered_slot<'a>(key: &str, mut slots: impl Iterator<Item = &'a str>) -> Option<String> {
    let map = load_map();
    slots.find(|slot| !slot.is_empty() && map.get(*slot).is_some_and(|mapped| mapped == key)).map(str::to_string)
}

/// 그 자리를 관문 사슬로 채우게 한다 — 「다른 기기에 있는 계정」을 이 기기에 붙일 때. 자리가 비어 있어야 채운다.
pub fn adopt(slot: &str, key: &str) {
    if !safe_id(slot) {
        return;
    }
    let mut map = load_map();
    map.insert(slot.to_string(), key.to_string());
    save_map(&map);
    super::poke();
}

/// 이 기기 Codex 자리로 한 주기를 돌고 새로 안 자리를 적는다. 사람에게 알릴 일을 함께 돌려준다.
pub(super) async fn sync_local(
    gateway: &Gateway<'_>,
    stamp: &crate::device_auth::Stamp,
) -> (Result<(), SyncError>, BTreeMap<String, Alert>) {
    let Some((path, settings)) = super::load_settings() else { return (Ok(()), BTreeMap::new()) };
    let home = kasa_socket::home_dir();
    let slots = local_slots(&settings, path.parent(), home.as_deref());
    let mut map = load_map();
    let authorized = || crate::device_auth::stamp_is_current(stamp);
    let rejected = take_rejected();
    let (outcome, chains) = match sync_once(gateway, &slots, &map, &Guarded(stamp), &authorized, &rejected).await {
        Ok((learned, chains)) => {
            if !learned.is_empty() {
                let saved = crate::device_auth::with_current(stamp, || {
                    let now = current_slots().ok_or("settings unavailable")?;
                    let mut map = load_map();
                    // 이 주기에 본 그대로 남은 자리만 적는다 — 그 사이 지운 슬롯에 옛 매핑을 되살리지 않게.
                    map.extend(learned.into_iter().filter(|(id, _)| {
                        slots.iter().find(|s| &s.id == id).is_some_and(|seen| now.contains(seen))
                    }));
                    map.retain(|id, _| now.iter().any(|slot| &slot.id == id));
                    save_map(&map);
                    Ok(map)
                });
                map = saved.unwrap_or_else(|_| load_map());
            }
            (Ok(()), chains)
        }
        Err(error) => (Err(error), None),
    };
    (outcome, device_alerts(&slots, &map, &Local, chains.as_deref(), now_ms()))
}

fn rejected() -> &'static std::sync::Mutex<Vec<String>> {
    static REJECTED: std::sync::OnceLock<std::sync::Mutex<Vec<String>>> = std::sync::OnceLock::new();
    REJECTED.get_or_init(Default::default)
}

/// 이 자리의 토큰을 공급자가 거절했다(사용량 조회 401 등). 다음 주기를 앞당겨 관문에 확인을 청한다 — 관문은 만료 전에는
/// 갈지 않아 서버가 폐기한 토큰을 모른다.
pub fn report_rejected(slot: &str) {
    let fresh = rejected().lock().is_ok_and(|mut ids| {
        let fresh = !ids.iter().any(|id| id == slot);
        if fresh {
            ids.push(slot.to_string());
        }
        fresh
    });
    if fresh {
        super::poke();
    }
}

fn take_rejected() -> Vec<String> {
    rejected().lock().map(|mut ids| std::mem::take(&mut *ids)).unwrap_or_default()
}

/// 관문 로그인이 없을 때도 관문 토큰으로 도는 자리는 끊기기 전에 알린다.
pub(super) fn offline_alerts() -> BTreeMap<String, Alert> {
    let map = load_map();
    match current_slots() {
        Some(slots) if !map.is_empty() => device_alerts(&slots, &map, &Local, None, now_ms()),
        _ => BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests;
