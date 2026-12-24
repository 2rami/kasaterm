use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;

use crate::connections::{Feature, Grant};

pub const TTL: Duration = Duration::from_secs(600);
/// Lifetime of the one-time code handed to an app's redirect URI; the app redeems it immediately.
pub const CODE_TTL: Duration = Duration::from_secs(120);
/// Private-use URI schemes of first-party apps that may receive a login result (RFC 8252 §7.1).
const APP_SCHEMES: [&str; 3] = ["kasaterm", "nachochat", "kasalauncher"];
const MAX_PENDING: usize = 256;
/// Wrong passwords a held sign-in survives before it must start over.
const MAX_CLAIM_FAILURES: u8 = 5;
const MAX_RESPONSE: usize = 128 * 1024;

mod apple;

pub use apple::Event as AppleEvent;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Google,
    Github,
    Apple,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Github => "github",
            Self::Apple => "apple",
        }
    }
    fn authorize_url(self) -> &'static str {
        match self {
            Self::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Self::Github => "https://github.com/login/oauth/authorize",
            Self::Apple => "https://appleid.apple.com/auth/authorize",
        }
    }
    fn token_url(self) -> &'static str {
        match self {
            Self::Google => "https://oauth2.googleapis.com/token",
            Self::Github => "https://github.com/login/oauth/access_token",
            Self::Apple => "https://appleid.apple.com/auth/token",
        }
    }
}

#[derive(Clone)]
pub struct ClientConfig {
    pub id: String,
    secret: String,
}

#[derive(Clone, Default)]
pub struct Config {
    pub origin: String,
    clients: HashMap<Provider, ClientConfig>,
    secondary_origin: Option<String>,
    secondary_github: Option<ClientConfig>,
    apple: Option<std::sync::Arc<apple::Client>>,
    allow_signup: bool,
    /// GitHub App that grants pull-request work permissions; sign-in keeps the OAuth App.
    github_app: Option<ClientConfig>,
    github_app_slug: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        Self::from_values(|key| std::env::var(key).ok())
    }

    fn from_values(get: impl Fn(&str) -> Option<String>) -> Self {
        let Some(origin) = get("KASA_OAUTH_PUBLIC_ORIGIN").filter(|s| valid_origin(s)) else {
            return Self::default();
        };
        let client = |id: &str, secret: &str| {
            let (id, secret) = (get(id)?, get(secret)?);
            [id.as_str(), secret.as_str()]
                .iter()
                .all(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_whitespace))
                .then_some(ClientConfig { id, secret })
        };
        let mut clients = HashMap::new();
        for (provider, prefix) in [(Provider::Google, "GOOGLE"), (Provider::Github, "GITHUB")] {
            if let Some(config) = client(
                &format!("KASA_OAUTH_{prefix}_CLIENT_ID"),
                &format!("KASA_OAUTH_{prefix}_CLIENT_SECRET"),
            ) {
                clients.insert(provider, config);
            }
        }
        let origin = origin.trim_end_matches('/').to_owned();
        let secondary_origin = get("KASA_OAUTH_SECONDARY_ORIGIN")
            .filter(|value| valid_origin(value))
            .map(|value| value.trim_end_matches('/').to_owned())
            .filter(|value| !value.eq_ignore_ascii_case(&origin));
        Self {
            origin,
            clients,
            secondary_origin,
            secondary_github: client(
                "KASA_OAUTH_SECONDARY_GITHUB_CLIENT_ID",
                "KASA_OAUTH_SECONDARY_GITHUB_CLIENT_SECRET",
            ),
            apple: apple::Client::load(&get).map(std::sync::Arc::new),
            allow_signup: get("KASA_OAUTH_ALLOW_SIGNUP").as_deref() == Some("1"),
            github_app: client("KASA_GITHUB_APP_CLIENT_ID", "KASA_GITHUB_APP_CLIENT_SECRET"),
            github_app_slug: get("KASA_GITHUB_APP_SLUG").filter(|slug| {
                (1..=100).contains(&slug.len())
                    && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            }),
        }
    }

    /// 사람에게 내미는 링크의 주소. `origin` 은 옛 앱의 로그인 되돌아오기 때문에 옛 주소로 남아 있어, 새 주소가 있으면 그것이다.
    pub fn link_origin(&self) -> Option<&str> {
        self.secondary_origin.as_deref().or((!self.origin.is_empty()).then_some(self.origin.as_str()))
    }

    pub fn browser_origin(&self, host: Option<&str>) -> Option<&str> {
        let Some(secondary) = self.secondary_origin.as_deref() else {
            return (!self.origin.is_empty()).then_some(self.origin.as_str());
        };
        let host = host?;
        let host = host.strip_suffix(":443").unwrap_or(host);
        [self.origin.as_str(), secondary].into_iter().find(|origin| {
            origin.strip_prefix("https://").is_some_and(|known| known.eq_ignore_ascii_case(host))
        })
    }

    pub fn credentials(&self, provider: Provider, connect: bool, origin: &str) -> Option<(&str, &str)> {
        let secondary = self.secondary_origin.as_deref() == Some(origin);
        if !secondary && origin != self.origin {
            return None;
        }
        let client = match (provider, connect, secondary) {
            (Provider::Github, true, _) => self.github_app.as_ref(),
            (Provider::Github, false, true) => self.secondary_github.as_ref(),
            (_, false, _) => self.clients.get(&provider),
            (_, true, _) => None,
        }?;
        Some((client.id.as_str(), client.secret.as_str()))
    }

    pub fn github_app_slug(&self) -> Option<&str> {
        self.github_app_slug.as_deref()
    }

    fn apple_for_origin(&self, origin: &str) -> Option<&apple::Client> {
        if origin != self.origin && self.secondary_origin.as_deref() != Some(origin) {
            return None;
        }
        self.apple.as_deref()
    }

    pub fn enabled(&self, provider: Provider, origin: &str) -> bool {
        if provider == Provider::Apple {
            self.apple_for_origin(origin).is_some()
        } else {
            self.credentials(provider, false, origin).is_some()
        }
    }

    pub fn signup_enabled(&self) -> bool {
        self.allow_signup
    }
    pub fn providers(&self, storage_ready: bool, origin: &str) -> Value {
        let providers = [Provider::Google, Provider::Github, Provider::Apple].map(|provider| {
            let enabled = storage_ready && self.enabled(provider, origin);
            json!({"id":provider.name(),"enabled":enabled,"reason":if enabled { "" } else { "setup_required" }})
        });
        json!({"ok":true,"signup_enabled":self.allow_signup,"redirect_login":true,"choose_account":true,"providers":providers,
            "connect":{"google":false,"github":storage_ready && self.credentials(Provider::Github, true, origin).is_some()}})
    }
}

pub fn valid_origin(value: &str) -> bool {
    reqwest::Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/"
            && url.port().is_none()
    })
}

/// RFC 8252 redirect targets: an any-port loopback IP literal (never `localhost`, which can be
/// re-resolved) or an allowed app scheme. Anything else could deliver the code off the device.
pub fn valid_redirect_uri(value: &str) -> bool {
    value.len() <= 512
        && reqwest::Url::parse(value).is_ok_and(|url| {
            let target = match url.scheme() {
                "http" => {
                    url.port().is_some() && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
                }
                scheme => APP_SCHEMES.contains(&scheme),
            };
            target
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
}

fn unreserved(value: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

/// S256 challenge: base64url SHA-256 without padding.
pub fn valid_challenge(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

pub fn valid_verifier(value: &str) -> bool {
    unreserved(value, 43..=128)
}

pub fn valid_client_state(value: &str) -> bool {
    unreserved(value, 1..=128)
}

pub fn pkce_challenge(verifier: &str) -> String {
    challenge(verifier)
}

pub fn secret() -> String {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .expect("system random");
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn digest(value: &str) -> String {
    crate::relay_auth::token_hash(value)
}
fn challenge(value: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(value.as_bytes()))
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub provider: Provider,
    pub kind: String,
    pub machine_id: String,
}

/// An app that receives the result at its own redirect URI and proves possession of the PKCE
/// verifier, instead of a person typing a code into the browser.
#[derive(Clone)]
pub struct Native {
    pub challenge: String,
    pub redirect_uri: String,
    pub state: Option<String>,
}

#[derive(Clone)]
pub struct Link {
    pub device_id: String,
    pub account: String,
    pub token_hash: String,
}

#[derive(Clone)]
pub struct Exchange {
    pub provider: Provider,
    origin: String,
    verifier: String,
    nonce: String,
    /// Relay-administrator browser sign-in: it never creates accounts or device credentials.
    pub admin: bool,
    /// Work permissions asked for; the provider's tokens are kept instead of only the identity.
    pub connect: Option<Vec<Feature>>,
}

impl Exchange {
    fn callback_url(&self) -> String {
        format!("{}/relay/oauth/{}/callback", self.origin, self.provider.name())
    }
}

#[derive(Clone, Debug)]
pub struct Identity {
    pub provider: Provider,
    pub subject: String,
    /// Verified Google email or GitHub login, shown to people only; never an identity key.
    pub display: String,
    /// The provider's profile picture (https on the provider's own image host), shown only.
    pub picture: Option<String>,
}

/// Sign-up record of an account created by OAuth. Holds no conversation or screen content.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Profile {
    pub provider: Option<Provider>,
    /// Zero when the account predates this record.
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub display: String,
    #[serde(default)]
    pub last_login: u64,
}

pub struct AccountInfo {
    pub providers: Vec<Provider>,
    pub profile: Option<Profile>,
    pub oauth_created: bool,
    pub active: bool,
}

/// Hosts a provider profile picture may come from. Clients fetch it directly, so anything else
/// (a tracking pixel, an internal address) is dropped here.
pub const PICTURE_HOSTS: &[&str] = &["avatars.githubusercontent.com", "lh3.googleusercontent.com"];

pub fn picture_url(value: Option<&str>) -> Option<String> {
    let url = reqwest::Url::parse(value?.trim()).ok()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.host_str().is_some_and(|host| PICTURE_HOSTS.contains(&host))
        && url.as_str().len() <= 512)
        .then(|| url.to_string())
}

fn display_label(value: Option<&str>) -> String {
    value
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect()
}

enum Outcome {
    Waiting,
    Confirmed,
    Exchanging,
    Ready(Identity),
    Failed(&'static str),
}

struct Pending {
    created: Instant,
    device: Device,
    label: String,
    link: Option<Link>,
    poll_hash: String,
    browser_hash: Option<String>,
    csrf_hash: Option<String>,
    user_code: String,
    confirmation_failures: u8,
    state: String,
    exchange: Exchange,
    outcome: Outcome,
    native: Option<Native>,
    /// Hash and issue time of the code sent to `native.redirect_uri`.
    code: Option<(String, Instant)>,
    /// The client can let the person choose between a new and an existing account.
    choose: bool,
    /// Provider tokens of a connect flow, held until the requesting device redeems the result.
    grant: Option<Grant>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Poll {
    pub request_id: String,
    pub poll_token: String,
    pub provider: Provider,
    pub kind: String,
    pub machine_id: String,
}

#[derive(Clone)]
pub struct Ready {
    pub identity: Identity,
    pub device: Device,
    pub label: String,
    pub link: Option<Link>,
    pub choose: bool,
    pub connect: Option<Vec<Feature>>,
    pub grant: Option<Grant>,
}

/// A verified identity that is not linked to any account yet, waiting for the person to create
/// an account or name an existing one. Only the device that redeemed the sign-in holds the ticket.
struct Held {
    created: Instant,
    ready: Ready,
    failures: u8,
}

pub struct BrowserConfirmation {
    pub cookie: String,
    pub csrf: String,
    pub label: String,
    pub machine_id: String,
    pub account: Option<String>,
    pub provider: Provider,
}

pub struct OAuth {
    pub config: Config,
    pending: Mutex<HashMap<String, Pending>>,
    held: Mutex<HashMap<String, Held>>,
    identities: Mutex<Option<Book>>,
    apple_tokens: Option<crate::sealed::Vault>,
    apple_write: Mutex<()>,
    #[cfg(feature = "relay-sqlite")]
    db: Option<crate::relay_db::Db>,
    path: Option<PathBuf>,
    #[cfg(any(test, feature = "test-support"))]
    pub mock_identity: Mutex<Option<Identity>>,
    #[cfg(any(test, feature = "test-support"))]
    pub mock_grant: Mutex<Option<Grant>>,
}

#[derive(Deserialize, Serialize)]
struct AppleRefresh {
    token: String,
    stored_at: u64,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Book {
    #[serde(default)]
    identities: HashMap<String, String>,
    #[serde(default)]
    accounts: HashMap<String, bool>,
    #[serde(default)]
    profiles: HashMap<String, Profile>,
    /// What each linked identity looked like at its last sign-in, keyed like `identities`.
    #[serde(default)]
    labels: HashMap<String, Label>,
}

/// How a linked login shows on the account page. Older links have none until the next sign-in.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Label {
    #[serde(default)]
    pub display: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// A login linked to an account, as the account page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub provider: Provider,
    pub subject: String,
    pub label: Label,
}

impl OAuth {
    pub fn new(path: Option<PathBuf>, config: Config) -> Self {
        let book = path
            .as_ref()
            .and_then(|path| match std::fs::read_to_string(path) {
                Ok(raw) => serde_json::from_str::<Book>(&raw).ok(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Book::default()),
                Err(_) => None,
            });
        Self {
            config,
            pending: Mutex::new(HashMap::new()),
            held: Mutex::new(HashMap::new()),
            identities: Mutex::new(book),
            apple_tokens: None,
            apple_write: Mutex::new(()),
            #[cfg(feature = "relay-sqlite")]
            db: None,
            path,
            #[cfg(any(test, feature = "test-support"))]
            mock_identity: Mutex::new(None),
            #[cfg(any(test, feature = "test-support"))]
            mock_grant: Mutex::new(None),
        }
    }

    #[cfg(feature = "relay-sqlite")]
    pub fn from_db(db: crate::relay_db::Db, config: Config) -> anyhow::Result<Self> {
        let book = db.read(crate::relay_db::Section::OAuth)?;
        Ok(Self { db: Some(db), identities: Mutex::new(Some(book)), ..Self::new(None, config) })
    }

    #[cfg(feature = "relay-sqlite")]
    pub fn normalize_legacy_book(value: Value) -> serde_json::Result<Value> {
        serde_json::to_value(serde_json::from_value::<Book>(value)?)
    }

    pub fn open_apple_tokens(&mut self, state: Option<&std::path::Path>, allow_apple: bool) {
        let directory = state.map(|state| state.with_file_name("apple-signin"));
        self.apple_tokens = directory
            .filter(|dir| dir.exists() || (allow_apple && self.config.apple.is_some()))
            .and_then(|dir| crate::sealed::Vault::open(dir, "kasa.apple-signin.v1").ok());
        if !allow_apple || self.apple_tokens.is_none() {
            self.config.apple = None;
        }
    }

    pub fn remember_apple(&self, account: &str, ready: &Ready) -> Result<(), &'static str> {
        if ready.identity.provider != Provider::Apple {
            return Ok(());
        }
        let grant = ready.grant.as_ref().filter(|grant| grant.provider == Provider::Apple && grant.subject == ready.identity.subject)
            .ok_or("invalid_token")?;
        let refresh = grant.refresh_token.as_ref().ok_or("invalid_token")?;
        let vault = self.apple_tokens.as_ref().ok_or("storage_unavailable")?;
        let _write = self.apple_write.lock().map_err(|_| "storage_unavailable")?;
        let mut tokens = vault.read::<HashMap<String, AppleRefresh>>(account).map_err(|_| "storage_unavailable")?.unwrap_or_default();
        tokens.insert(grant.subject.clone(), AppleRefresh { token: refresh.clone(), stored_at: crate::relay_auth::now_secs() });
        vault.write(account, &tokens).map_err(|_| "storage_unavailable")
    }

    pub async fn revoke_apple(&self, account: &str) -> Result<(), &'static str> {
        let Some(vault) = &self.apple_tokens else { return Ok(()); };
        let tokens = {
            let _write = self.apple_write.lock().map_err(|_| "storage_unavailable")?;
            vault.read::<HashMap<String, AppleRefresh>>(account).map_err(|_| "storage_unavailable")?.unwrap_or_default()
        };
        if tokens.is_empty() { return Ok(()); }
        let client = self.config.apple.as_ref().ok_or("setup_required")?;
        for token in tokens.values() {
            client.revoke(&token.token).await?;
        }
        let _write = self.apple_write.lock().map_err(|_| "storage_unavailable")?;
        vault.remove(account).map_err(|_| "storage_unavailable")
    }

    pub async fn apple_notification(&self, jwt: &str) -> Result<AppleEvent, &'static str> {
        self.config.apple.as_ref().ok_or("setup_required")?.notification(jwt).await
    }

    pub fn apple_owner(&self, subject: &str) -> Option<String> {
        self.identities.lock().ok()?.as_ref()?.identities.get(&format!("apple:{subject}")).cloned()
    }

    pub fn apple_event_obsolete(&self, account: &str, subject: &str, at: u64) -> Result<bool, &'static str> {
        let Some(vault) = &self.apple_tokens else { return Ok(false); };
        let _write = self.apple_write.lock().map_err(|_| "storage_unavailable")?;
        let tokens = vault.read::<HashMap<String, AppleRefresh>>(account).map_err(|_| "storage_unavailable")?;
        Ok(tokens.and_then(|tokens| tokens.get(subject).map(|grant| grant.stored_at)).is_some_and(|stored| stored > at))
    }

    pub fn apple_end_session(&self, account: &str, subject: &str, at: u64, remove_identity: bool) -> Result<(), &'static str> {
        if self.apple_event_obsolete(account, subject, at)? {
            return Ok(());
        }
        let key = format!("apple:{subject}");
        if remove_identity {
            let mut guard = self.identities.lock().map_err(|_| "storage_unavailable")?;
            let Some(book) = guard.as_ref() else { return Err("storage_unavailable"); };
            if book.identities.get(&key).is_some_and(|owner| owner == account) {
                let mut next = book.clone();
                next.identities.remove(&key);
                next.labels.remove(&key);
                self.commit(&mut guard, next)?;
            }
        }
        if let Some(vault) = &self.apple_tokens {
            let _write = self.apple_write.lock().map_err(|_| "storage_unavailable")?;
            if let Some(mut tokens) = vault.read::<HashMap<String, AppleRefresh>>(account).map_err(|_| "storage_unavailable")? {
                if tokens.get(subject).is_some_and(|grant| grant.stored_at > at) {
                    return Ok(());
                }
                tokens.remove(subject);
                if tokens.is_empty() {
                    vault.remove(account).map_err(|_| "storage_unavailable")?;
                } else {
                    vault.write(account, &tokens).map_err(|_| "storage_unavailable")?;
                }
            }
        }
        let from_apple = |identity: &Identity| identity.provider == Provider::Apple && identity.subject == subject;
        self.pending.lock().map_err(|_| "unavailable")?.retain(|_, pending| !matches!(&pending.outcome, Outcome::Ready(identity) if from_apple(identity)));
        self.held.lock().map_err(|_| "unavailable")?.retain(|_, held| !from_apple(&held.ready.identity));
        Ok(())
    }

    pub fn storage_ready(&self) -> bool {
        self.identities.lock().is_ok_and(|book| book.is_some())
    }
    pub fn active(&self, account: &str) -> bool {
        self.identities.lock().is_ok_and(|book| {
            book.as_ref()
                .is_some_and(|book| book.accounts.get(account) == Some(&true))
        })
    }

    pub fn start(
        &self,
        device: Device,
        label: String,
        link: Option<Link>,
        native: Option<Native>,
        choose: bool,
        connect: Option<Vec<Feature>>,
        origin: &str,
    ) -> Result<Value, &'static str> {
        let enabled = if connect.is_some() {
            self.config.credentials(device.provider, true, origin).is_some()
        } else {
            self.config.enabled(device.provider, origin)
        };
        if !enabled || !self.storage_ready() {
            return Err("setup_required");
        }
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        pending.retain(|_, request| request.created.elapsed() < TTL);
        if pending.len() >= MAX_PENDING {
            return Err("too_many_requests");
        }
        let request_id = secret();
        let poll_token = secret();
        let state = secret();
        let code = digest(&secret()).to_uppercase();
        // A redirect flow is redeemed only with its PKCE verifier, so it has no typed code or poll capability.
        let user_code = if native.is_some() {
            String::new()
        } else {
            format!("{}-{}", &code[..4], &code[4..8])
        };
        let exchange = Exchange {
            provider: device.provider,
            origin: origin.into(),
            verifier: secret(),
            nonce: secret(),
            admin: false,
            connect,
        };
        let authorization_url =
            format!("{origin}/relay/oauth/authorize/{request_id}");
        let mut response = json!({"ok":true,"request_id":request_id,"expires_in":TTL.as_secs(),"authorization_url":authorization_url});
        if native.is_none() {
            response["poll_token"] = json!(poll_token);
            response["user_code"] = json!(user_code);
        }
        pending.insert(
            request_id,
            Pending {
                created: Instant::now(),
                device,
                label,
                link,
                poll_hash: digest(&if native.is_some() {
                    secret()
                } else {
                    poll_token
                }),
                browser_hash: None,
                csrf_hash: None,
                user_code,
                confirmation_failures: 0,
                state,
                exchange,
                outcome: Outcome::Waiting,
                native,
                code: None,
                choose,
                grant: None,
            },
        );
        Ok(response)
    }

    /// Browser entry of a redirect flow: binds this browser to the request and goes straight to the
    /// provider. Returns `None` for code-confirmation flows. Re-opening rebinds to the newest browser.
    pub fn redirect(&self, request_id: &str, origin: &str) -> Result<Option<(String, String)>, &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let request = pending
            .get_mut(request_id)
            .filter(|r| r.exchange.origin == origin && r.created.elapsed() < TTL)
            .ok_or("expired")?;
        if request.native.is_none() {
            return Ok(None);
        }
        if !matches!(request.outcome, Outcome::Waiting | Outcome::Confirmed) {
            return Err("already_used");
        }
        let url = self.authorization_url(&request.state, &request.exchange)?;
        let cookie = secret();
        request.browser_hash = Some(digest(&cookie));
        request.outcome = Outcome::Confirmed;
        Ok(Some((state_cookie(request.device.provider, &request.state, &cookie), url)))
    }

    /// Redeems a redirect flow's one-time code. A presented code is spent even when the verifier or
    /// redirect URI is wrong, so an intercepted code cannot be retried.
    pub fn token(&self, input: &Token) -> Result<Ready, &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let hash = digest(&input.code);
        let id = pending
            .iter()
            .find(|(_, request)| request.code.as_ref().is_some_and(|(code, _)| *code == hash))
            .map(|(id, _)| id.clone())
            .ok_or("invalid_grant")?;
        let request = pending.remove(&id).ok_or("invalid_grant")?;
        let (Some(native), Some((_, issued))) = (&request.native, request.code) else {
            return Err("invalid_grant");
        };
        if request.created.elapsed() >= TTL
            || issued.elapsed() >= CODE_TTL
            || native.redirect_uri != input.redirect_uri
            || !valid_verifier(&input.code_verifier)
            || challenge(&input.code_verifier) != native.challenge
        {
            return Err("invalid_grant");
        }
        let Outcome::Ready(identity) = request.outcome else {
            return Err("invalid_grant");
        };
        Ok(Ready {
            identity,
            device: request.device,
            label: request.label,
            link: request.link,
            choose: request.choose,
            connect: request.exchange.connect,
            grant: request.grant,
        })
    }

    pub fn browser(&self, request_id: &str, origin: &str) -> Result<BrowserConfirmation, &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let request = pending
            .get_mut(request_id)
            .filter(|r| r.exchange.origin == origin && r.created.elapsed() < TTL)
            .ok_or("expired")?;
        if request.native.is_some() {
            return Err("invalid_request");
        }
        if !matches!(request.outcome, Outcome::Waiting) {
            return Err("already_used");
        }
        let cookie = secret();
        let csrf = secret();
        request.browser_hash = Some(digest(&cookie));
        request.csrf_hash = Some(digest(&csrf));
        Ok(BrowserConfirmation {
            cookie: state_cookie(request.device.provider, &request.state, &cookie),
            csrf,
            label: request.label.clone(),
            machine_id: request.device.machine_id.clone(),
            account: request.link.as_ref().map(|link| link.account.clone()),
            provider: request.device.provider,
        })
    }

    pub fn confirm(
        &self,
        request_id: &str,
        origin: &str,
        cookies: &str,
        csrf: &str,
        user_code: &str,
    ) -> Result<String, &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let request = pending
            .get_mut(request_id)
            .filter(|r| r.exchange.origin == origin && r.created.elapsed() < TTL)
            .ok_or("expired")?;
        if request.native.is_some()
            || !matches!(request.outcome, Outcome::Waiting)
            || !browser_matches(request, cookies)
            || request.csrf_hash.as_deref() != Some(digest(csrf).as_str())
        {
            return Err("invalid_confirmation");
        }
        if user_code.trim().to_ascii_uppercase() != request.user_code {
            request.confirmation_failures = request.confirmation_failures.saturating_add(1);
            if request.confirmation_failures >= 5 {
                request.outcome = Outcome::Failed("invalid_confirmation");
            }
            return Err("invalid_confirmation");
        }
        request.outcome = Outcome::Confirmed;
        request.csrf_hash = None;
        self.authorization_url(&request.state, &request.exchange)
    }

    fn authorization_url(&self, state: &str, exchange: &Exchange) -> Result<String, &'static str> {
        let provider = exchange.provider;
        let client_id = if provider == Provider::Apple {
            self.config.apple_for_origin(&exchange.origin).ok_or("setup_required")?.client_id.as_str()
        } else {
            self.config.credentials(provider, exchange.connect.is_some(), &exchange.origin).ok_or("setup_required")?.0
        };
        let mut url = reqwest::Url::parse(provider.authorize_url()).map_err(|_| "unavailable")?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", client_id),
            ("redirect_uri", &exchange.callback_url()),
            ("response_type", "code"),
            ("state", state),
        ]);
        if provider != Provider::Apple {
            url.query_pairs_mut().extend_pairs([
                ("code_challenge", challenge(&exchange.verifier).as_str()),
                ("code_challenge_method", "S256"),
            ]);
        }
        match (provider, &exchange.connect) {
            // Identity scopes only: anything more puts an unverified-app warning on the consent.
            (Provider::Google, _) => {
                url.query_pairs_mut()
                    .append_pair("scope", "openid email profile")
                    .append_pair("prompt", "select_account");
            }
            // A GitHub App's permissions come from the app itself, not from a scope.
            (Provider::Github, Some(_)) => {}
            (Provider::Github, None) => {
                url.query_pairs_mut().append_pair("scope", "read:user");
            }
            (Provider::Apple, None) => {
                url.query_pairs_mut().append_pair("scope", "name email").append_pair("response_mode", "form_post");
            }
            (Provider::Apple, Some(_)) => return Err("invalid_request"),
        }
        if matches!(provider, Provider::Google | Provider::Apple) {
            url.query_pairs_mut().append_pair("nonce", &exchange.nonce);
        }
        Ok(url.to_string())
    }

    /// Browser sign-in to the relay admin page. The browser that starts it is also the one that
    /// receives the result, so the state cookie binds the callback and no app code is involved.
    /// Returns the provider URL and the state cookie.
    pub fn start_admin(&self, provider: Provider, origin: &str) -> Result<(String, String), &'static str> {
        if !self.config.enabled(provider, origin) || !self.storage_ready() {
            return Err("setup_required");
        }
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        pending.retain(|_, request| request.created.elapsed() < TTL);
        if pending.len() >= MAX_PENDING {
            return Err("too_many_requests");
        }
        let state = secret();
        let cookie = secret();
        let exchange = Exchange {
            provider,
            origin: origin.into(),
            verifier: secret(),
            nonce: secret(),
            admin: true,
            connect: None,
        };
        let url = self.authorization_url(&state, &exchange)?;
        let header = state_cookie(provider, &state, &cookie);
        pending.insert(
            secret(),
            Pending {
                created: Instant::now(),
                device: Device {
                    provider,
                    kind: "admin".into(),
                    machine_id: String::new(),
                },
                label: String::new(),
                link: None,
                // Nobody holds this capability, so an admin request can never be polled for a device token.
                poll_hash: digest(&secret()),
                browser_hash: Some(digest(&cookie)),
                csrf_hash: None,
                user_code: String::new(),
                confirmation_failures: 0,
                state,
                exchange,
                outcome: Outcome::Confirmed,
                native: None,
                code: None,
                choose: false,
                grant: None,
            },
        );
        Ok((url, header))
    }

    /// Ends an admin sign-in started by `start_admin`; device requests are left untouched.
    pub fn finish_admin(
        &self,
        id: &str,
        result: Result<Identity, &'static str>,
    ) -> Result<Identity, &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let request = pending
            .get(id)
            .filter(|request| {
                request.exchange.admin
                    && request.created.elapsed() < TTL
                    && matches!(request.outcome, Outcome::Exchanging)
            })
            .ok_or("invalid_state")?;
        let provider = request.device.provider;
        pending.remove(id);
        let identity = result?;
        if identity.provider != provider {
            return Err("provider_mismatch");
        }
        Ok(identity)
    }

    pub fn callback(
        &self,
        provider: Provider,
        origin: &str,
        state: &str,
        cookies: &str,
    ) -> Result<(String, Exchange), &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let (id, request) = pending
            .iter_mut()
            .find(|(_, request)| request.state == state && request.device.provider == provider)
            .ok_or("invalid_state")?;
        if request.exchange.origin != origin
            || request.created.elapsed() >= TTL
            || !matches!(request.outcome, Outcome::Confirmed)
            || !browser_matches(request, cookies)
        {
            return Err("invalid_state");
        }
        // Consume state before network I/O so concurrent callbacks cannot exchange twice.
        request.outcome = Outcome::Exchanging;
        Ok((id.clone(), request.exchange.clone()))
    }

    /// Records the provider result. For a redirect flow, returns where to send the browser: the
    /// app's redirect URI with a fresh one-time code, or with an OAuth error.
    pub fn finish(
        &self,
        id: &str,
        result: Result<(Identity, Option<Grant>), &'static str>,
    ) -> Option<String> {
        let mut pending = self.pending.lock().ok()?;
        let request = pending.get_mut(id).filter(|request| {
            !request.exchange.admin
                && request.created.elapsed() < TTL
                && matches!(request.outcome, Outcome::Exchanging)
        })?;
        let outcome = match result {
            Ok((_, None)) if request.exchange.connect.is_some() => Outcome::Failed("invalid_token"),
            Ok((identity, grant)) if identity.provider == request.device.provider => {
                request.grant = grant;
                Outcome::Ready(identity)
            }
            Ok(_) => Outcome::Failed("provider_mismatch"),
            Err(error) => Outcome::Failed(error),
        };
        let Some(native) = request.native.clone() else {
            request.outcome = outcome;
            return None;
        };
        let mut url = reqwest::Url::parse(&native.redirect_uri).ok()?;
        if let Outcome::Failed(error) = outcome {
            pending.remove(id);
            url.query_pairs_mut().append_pair(
                "error",
                if error == "cancelled" {
                    "access_denied"
                } else {
                    "server_error"
                },
            );
        } else {
            let code = secret();
            request.code = Some((digest(&code), Instant::now()));
            request.outcome = outcome;
            url.query_pairs_mut().append_pair("code", &code);
        }
        if let Some(state) = &native.state {
            url.query_pairs_mut().append_pair("state", state);
        }
        Some(url.to_string())
    }

    pub fn poll(&self, input: &Poll, cancel: bool) -> Result<Option<Ready>, &'static str> {
        let mut pending = self.pending.lock().map_err(|_| "unavailable")?;
        let request = pending.get(&input.request_id).ok_or("expired")?;
        if request.poll_hash != digest(&input.poll_token)
            || request.device
                != (Device {
                    provider: input.provider,
                    kind: input.kind.clone(),
                    machine_id: input.machine_id.clone(),
                })
        {
            return Err("invalid_request");
        }
        if request.created.elapsed() >= TTL {
            pending.remove(&input.request_id);
            return Err("expired");
        }
        if cancel {
            pending.remove(&input.request_id);
            return Ok(None);
        }
        match request.outcome {
            Outcome::Waiting | Outcome::Confirmed | Outcome::Exchanging => return Ok(None),
            Outcome::Failed(error) => {
                pending.remove(&input.request_id);
                return Err(error);
            }
            Outcome::Ready(_) => {}
        }
        let request = pending.remove(&input.request_id).ok_or("expired")?;
        let Outcome::Ready(identity) = request.outcome else {
            return Err("invalid_request");
        };
        Ok(Some(Ready {
            identity,
            device: request.device,
            label: request.label,
            link: request.link,
            choose: request.choose,
            connect: request.exchange.connect,
            grant: request.grant,
        }))
    }

    /// Keeps an unlinked sign-in until the person chooses an account. Returns the ticket.
    pub fn hold(&self, ready: Ready) -> Result<String, &'static str> {
        let mut held = self.held.lock().map_err(|_| "unavailable")?;
        held.retain(|_, entry| entry.created.elapsed() < TTL);
        if held.len() >= MAX_PENDING {
            return Err("too_many_requests");
        }
        let ticket = secret();
        held.insert(
            digest(&ticket),
            Held {
                created: Instant::now(),
                ready,
                failures: 0,
            },
        );
        Ok(ticket)
    }

    /// The held sign-in, left in place so a wrong password can be retried.
    pub fn held(&self, ticket: &str) -> Result<Ready, &'static str> {
        let held = self.held.lock().map_err(|_| "unavailable")?;
        held.get(&digest(ticket))
            .filter(|entry| entry.created.elapsed() < TTL)
            .map(|entry| entry.ready.clone())
            .ok_or("expired")
    }

    /// Ends a held sign-in. False when another request already used or ended it.
    pub fn spend(&self, ticket: &str) -> bool {
        self.held
            .lock()
            .is_ok_and(|mut held| held.remove(&digest(ticket)).is_some())
    }

    /// Counts a wrong password; the ticket dies after a few so it cannot be used to guess.
    pub fn miss(&self, ticket: &str) {
        let Ok(mut held) = self.held.lock() else {
            return;
        };
        let key = digest(ticket);
        if let Some(entry) = held.get_mut(&key) {
            entry.failures = entry.failures.saturating_add(1);
            if entry.failures >= MAX_CLAIM_FAILURES {
                held.remove(&key);
            }
        }
    }

    pub fn resolve(
        &self,
        identity: &Identity,
        link: Option<&str>,
        account_exists: impl Fn(&str) -> bool,
    ) -> Result<String, &'static str> {
        if identity.subject.is_empty()
            || identity.subject.len() > 255
            || !identity.subject.is_ascii()
        {
            return Err("invalid_identity");
        }
        let key = format!("{}:{}", identity.provider.name(), identity.subject);
        let now = crate::relay_auth::now_secs();
        let mut guard = self.identities.lock().map_err(|_| "unavailable")?;
        let book = guard.as_ref().ok_or("storage_unavailable")?;
        let label = Label { display: identity.display.clone(), picture: identity.picture.clone() };
        // A provider answer without a name or picture keeps what the last one showed.
        let relabel = (!label.display.is_empty() || label.picture.is_some())
            && book.labels.get(&key) != Some(&label);
        if let Some(account) = book.identities.get(&key) {
            if link.is_some_and(|link| link != account) {
                return Err("already_linked");
            }
            let account = account.clone();
            let oauth_profile = link.is_none() && book.accounts.contains_key(&account);
            if oauth_profile || relabel {
                let mut next = book.clone();
                if relabel {
                    next.labels.insert(key.clone(), label);
                }
                if !oauth_profile {
                    let _ = self.commit(&mut guard, next);
                    return Ok(account);
                }
                let profile = next
                    .profiles
                    .entry(account.clone())
                    .or_insert_with(|| Profile {
                        provider: Some(identity.provider),
                        ..Profile::default()
                    });
                if !identity.display.is_empty()
                    && (profile.display.is_empty() || profile.provider == Some(identity.provider))
                {
                    profile.display = identity.display.clone();
                }
                profile.last_login = now;
                // The sign-in already succeeded; a failed bookkeeping write must not undo it.
                let _ = self.commit(&mut guard, next);
            }
            return Ok(account);
        }
        if link.is_none() && !self.config.allow_signup {
            return Err("account_not_linked");
        }
        let mut next = book.clone();
        let account = match link {
            Some(account) => account.to_string(),
            None => loop {
                let account = format!(
                    "oauth_{}",
                    uuid::Uuid::new_v4().simple().to_string().get(..24).unwrap()
                );
                if !book.accounts.contains_key(&account) && !account_exists(&account) {
                    next.accounts.insert(account.clone(), true);
                    next.profiles.insert(
                        account.clone(),
                        Profile {
                            provider: Some(identity.provider),
                            created: now,
                            display: identity.display.clone(),
                            last_login: now,
                        },
                    );
                    break account;
                }
            },
        };
        if relabel {
            next.labels.insert(key.clone(), label);
        }
        next.identities.insert(key, account.clone());
        self.commit(&mut guard, next)?;
        Ok(account)
    }

    pub fn remove_account(&self, account: &str) -> Result<(), &'static str> {
        let mut guard = self.identities.lock().map_err(|_| "storage_unavailable")?;
        let mut next = guard.as_ref().ok_or("storage_unavailable")?.clone();
        next.accounts.remove(account);
        next.profiles.remove(account);
        let mut removed = std::collections::HashSet::new();
        next.identities.retain(|key, owner| {
            if owner != account {
                return true;
            }
            removed.insert(key.clone());
            next.labels.remove(key);
            false
        });
        self.commit(&mut guard, next)?;
        drop(guard);
        let owned = |identity: &Identity| removed.contains(&format!("{}:{}", identity.provider.name(), identity.subject));
        self.pending.lock().map_err(|_| "unavailable")?.retain(|_, pending| {
            !pending.link.as_ref().is_some_and(|link| link.account == account)
                && !matches!(&pending.outcome, Outcome::Ready(identity) if owned(identity))
        });
        self.held.lock().map_err(|_| "unavailable")?.retain(|_, held| {
            !held.ready.link.as_ref().is_some_and(|link| link.account == account) && !owned(&held.ready.identity)
        });
        Ok(())
    }

    /// Logins linked to `account`, Google first.
    pub fn linked(&self, account: &str) -> Vec<Linked> {
        let Ok(book) = self.identities.lock() else {
            return Vec::new();
        };
        let Some(book) = book.as_ref() else {
            return Vec::new();
        };
        let mut out: Vec<Linked> = book
            .identities
            .iter()
            .filter(|(_, owner)| owner.as_str() == account)
            .filter_map(|(key, _)| {
                let (provider, subject) = key.split_once(':')?;
                let provider = match provider {
                    "google" => Provider::Google,
                    "github" => Provider::Github,
                    "apple" => Provider::Apple,
                    _ => return None,
                };
                Some(Linked {
                    provider,
                    subject: subject.to_string(),
                    label: book.labels.get(key).cloned().unwrap_or_default(),
                })
            })
            .collect();
        out.sort_by(|a, b| (a.provider.name() != "google", &a.subject).cmp(&(b.provider.name() != "google", &b.subject)));
        out
    }

    fn commit(&self, guard: &mut Option<Book>, next: Book) -> Result<(), &'static str> {
        #[cfg(feature = "relay-sqlite")]
        if let Some(db) = &self.db {
            db.write(crate::relay_db::Section::OAuth, &next).map_err(|_| "storage_unavailable")?;
            *guard = Some(next);
            return Ok(());
        }
        let path = self.path.as_ref().ok_or("storage_unavailable")?;
        crate::relay_auth::write_private(
            path,
            &serde_json::to_string(&next).map_err(|_| "storage_unavailable")?,
        )
        .map_err(|_| "storage_unavailable")?;
        *guard = Some(next);
        Ok(())
    }

    /// The account an identity already belongs to. Never creates or links anything.
    pub fn lookup(&self, identity: &Identity) -> Option<String> {
        let key = format!("{}:{}", identity.provider.name(), identity.subject);
        self.identities
            .lock()
            .ok()?
            .as_ref()?
            .identities
            .get(&key)
            .cloned()
    }

    /// Name to show for an OAuth-created account; password accounts keep their chosen name.
    pub fn display_name(&self, account: &str) -> Option<String> {
        let book = self.identities.lock().ok()?;
        book.as_ref()?
            .profiles
            .get(account)
            .map(|profile| profile.display.clone())
            .filter(|display| !display.is_empty())
    }

    pub fn overview(&self) -> HashMap<String, AccountInfo> {
        let Ok(book) = self.identities.lock() else {
            return HashMap::new();
        };
        let Some(book) = book.as_ref() else {
            return HashMap::new();
        };
        let mut out: HashMap<String, AccountInfo> = HashMap::new();
        for (account, active) in &book.accounts {
            out.insert(
                account.clone(),
                AccountInfo {
                    providers: Vec::new(),
                    profile: book.profiles.get(account).cloned(),
                    oauth_created: true,
                    active: *active,
                },
            );
        }
        for (key, account) in &book.identities {
            let provider = match key.split_once(':').map(|(provider, _)| provider) {
                Some("google") => Provider::Google,
                Some("github") => Provider::Github,
                Some("apple") => Provider::Apple,
                _ => continue,
            };
            let info = out.entry(account.clone()).or_insert_with(|| AccountInfo {
                providers: Vec::new(),
                profile: None,
                oauth_created: false,
                active: true,
            });
            if !info.providers.contains(&provider) {
                info.providers.push(provider);
            }
        }
        for info in out.values_mut() {
            info.providers.sort_by_key(|provider| provider.name());
        }
        out
    }

    /// Redeems the provider's code. A connect flow also returns the provider tokens it got.
    pub async fn exchange(
        &self,
        exchange: &Exchange,
        code: &str,
    ) -> Result<(Identity, Option<Grant>), &'static str> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(identity) = self.mock_identity.lock().unwrap().clone() {
            let grant = exchange
                .connect
                .as_ref()
                .and_then(|_| self.mock_grant.lock().unwrap().clone());
            return Ok((identity, grant));
        }
        if exchange.provider == Provider::Apple {
            return self.config.apple_for_origin(&exchange.origin).ok_or("setup_required")?.exchange(exchange, code).await;
        }
        let (client_id, client_secret) = self
            .config
            .credentials(exchange.provider, exchange.connect.is_some(), &exchange.origin)
            .ok_or("setup_required")?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("KASA-OAuth/1")
            .build()
            .map_err(|_| "provider_unavailable")?;
        let token = bounded_json(
            client
                .post(exchange.provider.token_url())
                .header("Accept", "application/json")
                .form(&[
                    ("client_id", client_id),
                    ("client_secret", client_secret),
                    ("code", code),
                    ("redirect_uri", &exchange.callback_url()),
                    ("code_verifier", &exchange.verifier),
                    ("grant_type", "authorization_code"),
                ])
                .send()
                .await
                .map_err(|_| "provider_unavailable")?,
        )
        .await?;
        if !token["token_type"]
            .as_str()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("bearer"))
        {
            return Err("invalid_token");
        }
        let identity = match exchange.provider {
            Provider::Apple => unreachable!(),
            Provider::Google => {
                let jwt = token["id_token"]
                    .as_str()
                    .filter(|token| token.len() < 32 * 1024)
                    .ok_or("invalid_token")?;
                let jwks = bounded_json(
                    client
                        .get("https://www.googleapis.com/oauth2/v3/certs")
                        .send()
                        .await
                        .map_err(|_| "provider_unavailable")?,
                )
                .await?;
                google_identity(
                    jwt,
                    &jwks,
                    client_id,
                    &exchange.nonce,
                    crate::relay_auth::now_secs(),
                )?
            }
            Provider::Github => {
                let access = token["access_token"]
                    .as_str()
                    .filter(|token| !token.is_empty() && token.len() < 4096)
                    .ok_or("invalid_token")?;
                let user = bounded_json(
                    client
                        .get("https://api.github.com/user")
                        .bearer_auth(access)
                        .header("Accept", "application/vnd.github+json")
                        .send()
                        .await
                        .map_err(|_| "provider_unavailable")?,
                )
                .await?;
                github_identity(&user)?
            }
        };
        let grant = match &exchange.connect {
            Some(_) => Some(grant(&identity, &token, crate::relay_auth::now_secs())?),
            None => None,
        };
        Ok((identity, grant))
    }
}

fn cookie_name(state: &str) -> String {
    format!("__Secure-kasa_oauth_{}", &digest(state)[..16])
}

fn state_cookie(provider: Provider, state: &str, cookie: &str) -> String {
    // Apple delivers the authorization code in a cross-site POST.
    let same_site = if provider == Provider::Apple { "None" } else { "Lax" };
    format!(
        "{}={cookie}; Path=/relay/oauth/; Secure; HttpOnly; SameSite={same_site}; Max-Age=600",
        cookie_name(state)
    )
}

fn browser_matches(request: &Pending, cookies: &str) -> bool {
    let name = cookie_name(&request.state);
    cookies
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .is_some_and(|(_, cookie)| request.browser_hash.as_deref() == Some(digest(cookie).as_str()))
}

async fn bounded_json(mut response: reqwest::Response) -> Result<Value, &'static str> {
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE as u64)
    {
        return Err("provider_rejected");
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "provider_unavailable")? {
        if data.len() + chunk.len() > MAX_RESPONSE {
            return Err("provider_rejected");
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "provider_rejected")
}

/// Tokens of a connect flow's token response, for the identity that response proved.
fn grant(identity: &Identity, token: &Value, now: u64) -> Result<Grant, &'static str> {
    let access = token["access_token"]
        .as_str()
        .filter(|token| !token.is_empty() && token.len() < 4096)
        .ok_or("invalid_token")?;
    let refresh = token["refresh_token"]
        .as_str()
        .filter(|token| !token.is_empty() && token.len() < 4096);
    let expires_in = token["expires_in"].as_u64();
    // A token that expires without a way to renew it would stop working within the hour.
    if expires_in.is_some() && refresh.is_none() {
        return Err("invalid_token");
    }
    Ok(Grant {
        provider: identity.provider,
        subject: identity.subject.clone(),
        display: identity.display.clone(),
        access_token: access.into(),
        access_expires: expires_in.map_or(0, |secs| now + secs),
        refresh_token: refresh.map(str::to_string),
        refresh_expires: token["refresh_token_expires_in"]
            .as_u64()
            .map_or(0, |secs| now + secs),
    })
}

fn github_identity(user: &Value) -> Result<Identity, &'static str> {
    let id = user["id"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or("invalid_identity")?;
    Ok(Identity {
        provider: Provider::Github,
        subject: id.to_string(),
        display: display_label(user["login"].as_str()),
        picture: picture_url(user["avatar_url"].as_str()),
    })
}

fn google_identity(
    jwt: &str,
    jwks: &Value,
    audience: &str,
    nonce: &str,
    now: u64,
) -> Result<Identity, &'static str> {
    google_claims(&rsa_claims(jwt, jwks)?, audience, nonce, now)
}

fn rsa_claims(jwt: &str, jwks: &Value) -> Result<Value, &'static str> {
    let parts: Vec<_> = jwt.split('.').collect();
    if parts.len() != 3 {
        return Err("invalid_token");
    }
    let decode = |part| {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(part)
            .map_err(|_| "invalid_token")
    };
    let header: Value = serde_json::from_slice(&decode(parts[0])?).map_err(|_| "invalid_token")?;
    if header["alg"] != "RS256" {
        return Err("invalid_token");
    }
    let kid = header["kid"]
        .as_str()
        .filter(|kid| !kid.is_empty())
        .ok_or("invalid_token")?;
    let key = jwks["keys"]
        .as_array()
        .and_then(|keys| {
            keys.iter().find(|key| {
                key["kid"] == kid
                    && key["kty"] == "RSA"
                    && key["alg"] == "RS256"
                    && key["use"] == "sig"
            })
        })
        .ok_or("invalid_token")?;
    let n = decode(key["n"].as_str().ok_or("invalid_token")?)?;
    let e = decode(key["e"].as_str().ok_or("invalid_token")?)?;
    ring::signature::RsaPublicKeyComponents { n: &n, e: &e }
        .verify(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &decode(parts[2])?,
        )
        .map_err(|_| "invalid_token")?;
    serde_json::from_slice(&decode(parts[1])?).map_err(|_| "invalid_token")
}

fn google_claims(
    claims: &Value,
    audience: &str,
    nonce: &str,
    now: u64,
) -> Result<Identity, &'static str> {
    if !matches!(
        claims["iss"].as_str(),
        Some("https://accounts.google.com" | "accounts.google.com")
    ) || claims["aud"] != audience
        || claims["nonce"] != nonce
        || claims["email_verified"] != true
        || !claims["exp"].as_u64().is_some_and(|expiry| expiry > now)
        || !claims["iat"]
            .as_u64()
            .is_some_and(|issued| issued <= now.saturating_add(60))
        || claims.get("azp").is_some_and(|azp| azp != audience)
    {
        return Err("invalid_token");
    }
    let subject = claims["sub"]
        .as_str()
        .filter(|sub| !sub.is_empty() && sub.len() <= 255 && sub.is_ascii())
        .ok_or("invalid_identity")?;
    Ok(Identity {
        provider: Provider::Google,
        subject: subject.into(),
        display: display_label(claims["email"].as_str()),
        picture: picture_url(claims["picture"].as_str()),
    })
}

#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
