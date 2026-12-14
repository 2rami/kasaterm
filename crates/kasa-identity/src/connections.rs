//! Work permissions attached to a KASA account — GitHub pull requests — held and used by the
//! gateway (docs/account-connections.md). Google connects sign-in identity only.
//!
//! Provider tokens never leave the gateway. Devices ask for an action with their device credential;
//! reads run at once, writes wait as a pending write until a person approves it on an app screen.
//! Every action leaves one audit line without message bodies or tokens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest as _;

use crate::oauth_accounts::{Config, Provider};

/// How long a pending write waits for a person.
pub const PENDING_TTL: u64 = 24 * 60 * 60;
const MAX_PENDING: usize = 50;
const MAX_CONNECTIONS: usize = 16;
const MAX_RESPONSE: usize = 4 * 1024 * 1024;
const AUDIT_ROTATE: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Feature {
    #[serde(rename = "github.pr")]
    GithubPr,
}

impl Feature {
    pub fn provider(self) -> Provider {
        match self {
            Self::GithubPr => Provider::Github,
        }
    }
}

/// Tokens a provider returned for a connect flow. Lives only between the provider callback and the
/// requesting device's redemption, then in the sealed book.
#[derive(Clone, Debug)]
pub struct Grant {
    pub provider: Provider,
    pub subject: String,
    pub display: String,
    pub access_token: String,
    pub access_expires: u64,
    pub refresh_token: Option<String>,
    pub refresh_expires: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Connection {
    id: String,
    provider: Provider,
    subject: String,
    display: String,
    features: Vec<Feature>,
    access_token: String,
    /// Unix seconds; zero means the token does not expire.
    access_expires: u64,
    refresh_token: Option<String>,
    refresh_expires: u64,
    created: u64,
    updated: u64,
    /// The provider refused the stored tokens; only reconnecting fixes it.
    #[serde(default)]
    broken: bool,
}

impl Connection {
    fn summary(&self) -> Value {
        json!({"id":self.id,"provider":self.provider.name(),"display":self.display,
            "features":self.features,"state":if self.broken { "reconnect_required" } else { "ok" },
            "created":self.created,"updated":self.updated})
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrDraft {
    pub repo: String,
    pub base: String,
    pub head: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub draft: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Write {
    Pr(PrDraft),
}

impl Write {
    fn feature(&self) -> Feature {
        match self {
            Self::Pr(_) => Feature::GithubPr,
        }
    }
    fn action(&self) -> &'static str {
        match self {
            Self::Pr(_) => "pr.create",
        }
    }
    fn digest(&self) -> String {
        hex(&sha2::Sha256::digest(serde_json::to_vec(self).unwrap_or_default()))
    }
    /// What an audit line may say about the write: no body, no title.
    fn target(&self) -> Value {
        match self {
            Self::Pr(pr) => json!({"repo":pr.repo,"base":pr.base,"head":pr.head,"draft":pr.draft}),
        }
    }
    fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Pr(pr) => {
                if !valid_repo(&pr.repo)
                    || !valid_branch(&pr.base)
                    || !valid_head(&pr.head)
                    || pr.title.trim().is_empty()
                    || pr.title.chars().count() > 256
                    || pr.title.chars().any(char::is_control)
                    || pr.body.len() > 64 * 1024
                {
                    return Err(Error::Invalid);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    id: String,
    connection: String,
    write: Write,
    digest: String,
    device: String,
    device_label: String,
    created: u64,
}

impl Pending {
    fn view(&self, connections: &[Connection]) -> Value {
        let via = connections
            .iter()
            .find(|connection| connection.id == self.connection);
        json!({"id":self.id,"connection":self.connection,
            "provider":via.map(|c| c.provider.name()),"display":via.map(|c| c.display.as_str()),
            "write":self.write,"digest":self.digest,"device":self.device,
            "device_label":self.device_label,"created":self.created,
            "expires":self.created + PENDING_TTL})
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    connections: Vec<Connection>,
    #[serde(default)]
    pending: Vec<Pending>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    NotFound,
    /// More than one connection could serve the request; the caller must name one.
    ChooseConnection,
    FeatureMissing,
    Reconnect,
    ApproverRequired,
    DigestMismatch,
    NotAccessible,
    /// The provider refused the request itself; carries its short reason.
    Rejected(String),
    Provider,
    /// The send left the gateway but no answer came back; it may or may not have gone out.
    Unknown,
    Setup,
    Storage,
    Full,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid => "invalid_request",
            Self::NotFound => "not_found",
            Self::ChooseConnection => "connection_required",
            Self::FeatureMissing => "feature_missing",
            Self::Reconnect => "reconnect_required",
            Self::ApproverRequired => "approver_required",
            Self::DigestMismatch => "content_changed",
            Self::NotAccessible => "repo_not_accessible",
            Self::Rejected(_) => "provider_rejected",
            Self::Provider => "provider_unavailable",
            Self::Unknown => "result_unknown",
            Self::Setup => "setup_required",
            Self::Storage => "storage_unavailable",
            Self::Full => "too_many_pending",
        }
    }
    pub fn status(&self) -> u16 {
        match self {
            Self::Invalid => 400,
            Self::NotFound => 404,
            Self::ChooseConnection | Self::Reconnect | Self::DigestMismatch => 409,
            Self::FeatureMissing | Self::ApproverRequired | Self::NotAccessible => 403,
            Self::Rejected(_) => 422,
            Self::Provider | Self::Unknown => 502,
            Self::Setup | Self::Storage => 503,
            Self::Full => 429,
        }
    }
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Rejected(reason) => Some(reason),
            _ => None,
        }
    }
}

impl From<crate::sealed::Error> for Error {
    fn from(error: crate::sealed::Error) -> Self {
        match error {
            crate::sealed::Error::Invalid => Self::Invalid,
            crate::sealed::Error::Storage => Self::Storage,
        }
    }
}

/// Who asked, as the gateway authenticated it.
pub struct Caller<'a> {
    pub account: &'a str,
    pub device: &'a str,
    pub label: &'a str,
}

#[derive(Clone)]
pub struct Endpoints {
    pub google_revoke: String,
    pub github_token: String,
    pub github_api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            google_revoke: "https://oauth2.googleapis.com/revoke".into(),
            github_token: "https://github.com/login/oauth/access_token".into(),
            github_api: "https://api.github.com".into(),
        }
    }
}

pub struct Service {
    vault: crate::sealed::Vault,
    audit: PathBuf,
    audit_write: Mutex<()>,
    /// Serializes read-modify-write of the sealed books, including token refresh: a GitHub
    /// refresh token is single-use, so two refreshes must never race.
    books: tokio::sync::Mutex<()>,
    /// Device id → hash of the approval key its app registered for this gateway run. Memory only:
    /// a gateway restart asks the apps to register again.
    approvers: Mutex<HashMap<String, String>>,
    config: Config,
    pub endpoints: Endpoints,
    http: reqwest::Client,
}

impl Service {
    pub fn open(state_path: Option<&Path>, config: Config) -> Option<Arc<Self>> {
        let directory = state_path?.with_file_name("connections");
        let vault = match crate::sealed::Vault::open(directory.clone(), "kasa.connections.v1") {
            Ok(vault) => vault,
            Err(_) => {
                eprintln!("[gateway] account connections disabled: storage_unavailable");
                return None;
            }
        };
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("KASA-Connections/1")
            .build()
            .ok()?;
        Some(Arc::new(Self {
            vault,
            audit: directory.join("audit.jsonl"),
            audit_write: Mutex::new(()),
            books: tokio::sync::Mutex::new(()),
            approvers: Mutex::new(HashMap::new()),
            config,
            endpoints: Endpoints::default(),
            http,
        }))
    }

    fn load(&self, account: &str) -> Result<Book, Error> {
        let Some(mut raw) = self.vault.read::<Value>(account)? else {
            return Ok(Book::default());
        };
        take_gmail(&mut raw);
        serde_json::from_value(raw).map_err(|_| Error::Storage)
    }

    /// Revokes and forgets the Gmail connections books sealed before the feature was withdrawn.
    /// Runs before the gateway serves, so no request saves a book that dropped them unrevoked.
    pub async fn retire_gmail(&self) {
        let _guard = self.books.lock().await;
        let (mut retired, mut revoked) = (0, 0);
        for account in self.vault.accounts() {
            let Ok(Some(mut raw)) = self.vault.read::<Value>(&account) else {
                continue;
            };
            let before = raw.clone();
            let tokens = take_gmail(&mut raw);
            if raw == before {
                continue;
            }
            let count = |book: &Value| book["connections"].as_array().map_or(0, Vec::len);
            let connections = count(&before) - count(&raw);
            let mut confirmed = 0;
            for token in &tokens {
                if self.revoke_google(token).await {
                    confirmed += 1;
                }
            }
            if self.vault.write(&account, &raw).is_err() {
                continue;
            }
            retired += connections;
            revoked += confirmed;
            let caller = Caller { account: &account, device: "gateway", label: "" };
            self.record(
                &caller,
                "gateway",
                "gmail.retire",
                json!({"connections":connections,"revoked":confirmed}),
                if confirmed == tokens.len() { "ok" } else { "provider_revoke_unconfirmed" },
            );
        }
        if retired > 0 {
            eprintln!("[gateway] gmail connections retired={retired} revoked={revoked}");
        }
    }

    fn save(&self, account: &str, book: &Book) -> Result<(), Error> {
        Ok(self.vault.write(account, book)?)
    }

    fn record(&self, caller: &Caller, via: &str, action: &str, target: Value, result: &str) {
        let _audit = self.audit_write.lock().unwrap();
        let line = json!({"at":crate::relay_auth::now_secs(),"account":caller.account,"device":caller.device,
            "via":via,"action":action,"target":target,"result":result});
        if std::fs::metadata(&self.audit).is_ok_and(|meta| meta.len() > AUDIT_ROTATE) {
            let _ = std::fs::rename(&self.audit, self.audit.with_extension("jsonl.1"));
        }
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        if let Ok(mut file) = options.open(&self.audit) {
            use std::io::Write as _;
            let _ = writeln!(file, "{line}");
        }
    }

    /// The account's newest audit lines, newest first.
    pub fn audit(&self, account: &str, limit: usize) -> Vec<Value> {
        let mut lines: Vec<Value> = [self.audit.with_extension("jsonl.1"), self.audit.clone()]
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .flat_map(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                    .collect::<Vec<_>>()
            })
            .filter(|line| line["account"] == account)
            .collect();
        lines.reverse();
        lines.truncate(limit);
        lines
    }

    pub async fn list(&self, account: &str) -> Result<Value, Error> {
        let _guard = self.books.lock().await;
        let mut book = self.load(account)?;
        if prune(&mut book) {
            self.save(account, &book)?;
        }
        Ok(json!({"ok":true,
            "connections":book.connections.iter().map(Connection::summary).collect::<Vec<_>>(),
            "pending":book.pending.iter().map(|pending| pending.view(&book.connections)).collect::<Vec<_>>()}))
    }

    /// (provider, provider-side identity, display) of each work connection — the account page
    /// names logins linked before the gateway kept their labels with this.
    pub async fn identities(&self, account: &str) -> Vec<(Provider, String, String)> {
        let _guard = self.books.lock().await;
        self.load(account)
            .map(|book| {
                book.connections
                    .iter()
                    .map(|c| (c.provider, c.subject.clone(), c.display.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Saves a grant from a connect flow; reconnecting the same provider identity replaces it.
    pub async fn store(
        &self,
        caller: &Caller<'_>,
        grant: Grant,
        requested: &[Feature],
    ) -> Result<Value, Error> {
        let features: Vec<Feature> = requested
            .iter()
            .copied()
            .filter(|feature| feature.provider() == grant.provider)
            .collect();
        let _guard = self.books.lock().await;
        let mut book = self.load(caller.account)?;
        let now = crate::relay_auth::now_secs();
        let existing = book
            .connections
            .iter()
            .position(|c| c.provider == grant.provider && c.subject == grant.subject);
        if existing.is_none() && book.connections.len() >= MAX_CONNECTIONS {
            return Err(Error::Full);
        }
        let connection = Connection {
            id: existing.map_or_else(
                || format!("con_{}", &crate::oauth_accounts::secret()[..16]),
                |index| book.connections[index].id.clone(),
            ),
            provider: grant.provider,
            subject: grant.subject,
            display: grant.display,
            features,
            access_token: grant.access_token,
            access_expires: grant.access_expires,
            refresh_token: grant.refresh_token,
            refresh_expires: grant.refresh_expires,
            created: existing.map_or(now, |index| book.connections[index].created),
            updated: now,
            broken: false,
        };
        let summary = connection.summary();
        match existing {
            Some(index) => book.connections[index] = connection,
            None => book.connections.push(connection),
        }
        self.save(caller.account, &book)?;
        drop(_guard);
        self.record(caller, "device", "connect", json!({"provider":summary["provider"]}), "ok");
        Ok(summary)
    }

    /// Revokes at the provider first, then forgets the tokens even when the provider is unreachable.
    pub async fn disconnect(&self, caller: &Caller<'_>, id: &str) -> Result<Value, Error> {
        let guard = self.books.lock().await;
        let mut book = self.load(caller.account)?;
        let index = book
            .connections
            .iter()
            .position(|connection| connection.id == id)
            .ok_or(Error::NotFound)?;
        let connection = book.connections.remove(index);
        book.pending.retain(|pending| pending.connection != id);
        self.save(caller.account, &book)?;
        drop(guard);
        let revoked = self.revoke(&connection).await;
        self.record(
            caller,
            "device",
            "disconnect",
            json!({"provider":connection.provider.name()}),
            if revoked { "ok" } else { "provider_revoke_unconfirmed" },
        );
        Ok(json!({"ok":true,"provider_revoked":revoked}))
    }

    pub async fn remove_account(&self, account: &str, devices: &[String]) -> Result<u32, Error> {
        let book = {
            let _guard = self.books.lock().await;
            self.load(account)?
        };
        // Leave the sealed grants available for a retry if the relay stops during revocation.
        let mut unconfirmed = 0;
        for connection in book.connections {
            if !tokio::time::timeout(Duration::from_secs(4), self.revoke(&connection)).await.unwrap_or(false) {
                unconfirmed += 1;
            }
        }
        let _guard = self.books.lock().await;
        {
            let _audit = self.audit_write.lock().unwrap();
            crate::relay_auth::remove_account_audit(&self.audit, account).map_err(|_| Error::Storage)?;
        }
        self.vault.remove(account)?;
        self.approvers.lock().unwrap().retain(|id, _| !devices.contains(id));
        Ok(unconfirmed)
    }

    async fn revoke(&self, connection: &Connection) -> bool {
        let Some((id, secret)) = self.config.credentials(Provider::Github, true, &self.config.origin) else {
            return false;
        };
        self.http
            .delete(format!("{}/applications/{id}/grant", self.endpoints.github_api))
            .basic_auth(id, Some(secret))
            .header("Accept", "application/vnd.github+json")
            .json(&json!({"access_token":connection.access_token}))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success() || response.status() == 404)
    }

    /// Google answers 400 `invalid_token` for a grant that is already gone.
    async fn revoke_google(&self, token: &str) -> bool {
        self.http
            .post(&self.endpoints.google_revoke)
            .form(&[("token", token)])
            .send()
            .await
            .is_ok_and(|response| response.status().is_success() || response.status() == 400)
    }

    /// A usable access token for the connection that serves `feature`, refreshing it when it is
    /// about to expire. `id` picks a connection when the account has several.
    async fn token(
        &self,
        account: &str,
        id: Option<&str>,
        feature: Feature,
    ) -> Result<(String, Connection), Error> {
        let _guard = self.books.lock().await;
        let mut book = self.load(account)?;
        let index = pick(&book.connections, id, feature)?;
        let connection = &book.connections[index];
        if connection.broken {
            return Err(Error::Reconnect);
        }
        if !connection.features.contains(&feature) {
            return Err(Error::FeatureMissing);
        }
        let now = crate::relay_auth::now_secs();
        if connection.access_expires == 0 || connection.access_expires > now + 60 {
            return Ok((connection.access_token.clone(), connection.clone()));
        }
        match self.refresh(connection).await {
            Ok(refreshed) => {
                book.connections[index] = refreshed;
                self.save(account, &book)?;
            }
            Err(Error::Reconnect) => {
                let connection = &mut book.connections[index];
                connection.broken = true;
                connection.access_token.clear();
                connection.refresh_token = None;
                self.save(account, &book)?;
                return Err(Error::Reconnect);
            }
            Err(error) => return Err(error),
        }
        let connection = &book.connections[index];
        Ok((connection.access_token.clone(), connection.clone()))
    }

    async fn refresh(&self, connection: &Connection) -> Result<Connection, Error> {
        let refresh = connection.refresh_token.as_deref().ok_or(Error::Reconnect)?;
        let (id, secret) = self
            .config
            .credentials(connection.provider, true, &self.config.origin)
            .ok_or(Error::Setup)?;
        let response = self
            .http
            .post(&self.endpoints.github_token)
            .header("Accept", "application/json")
            .form(&[
                ("client_id", id),
                ("client_secret", secret),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
            ])
            .send()
            .await
            .map_err(|_| Error::Provider)?;
        let status = response.status();
        let value = bounded(response).await?;
        // GitHub answers refresh failures with 200 and an `error` field.
        if status.is_client_error() || value.get("error").is_some() {
            return Err(Error::Reconnect);
        }
        if !status.is_success() {
            return Err(Error::Provider);
        }
        let now = crate::relay_auth::now_secs();
        let access = value["access_token"]
            .as_str()
            .filter(|token| !token.is_empty() && token.len() < 4096)
            .ok_or(Error::Provider)?;
        let mut next = connection.clone();
        next.access_token = access.into();
        next.access_expires = value["expires_in"].as_u64().map_or(0, |secs| now + secs);
        // GitHub rotates the refresh token on every use.
        if let Some(rotated) = value["refresh_token"].as_str().filter(|t| !t.is_empty()) {
            next.refresh_token = Some(rotated.into());
            next.refresh_expires = value["refresh_token_expires_in"]
                .as_u64()
                .map_or(0, |secs| now + secs);
        }
        next.updated = now;
        Ok(next)
    }

    /// Queues a write for a person to approve. The caller learns only its id.
    pub async fn request(
        &self,
        caller: &Caller<'_>,
        connection: Option<&str>,
        write: Write,
    ) -> Result<Value, Error> {
        write.validate()?;
        let _guard = self.books.lock().await;
        let mut book = self.load(caller.account)?;
        prune(&mut book);
        let index = pick(&book.connections, connection, write.feature())?;
        let via = &book.connections[index];
        if via.broken {
            return Err(Error::Reconnect);
        }
        if !via.features.contains(&write.feature()) {
            return Err(Error::FeatureMissing);
        }
        if book.pending.len() >= MAX_PENDING {
            return Err(Error::Full);
        }
        let pending = Pending {
            id: format!("pw_{}", &crate::oauth_accounts::secret()[..16]),
            connection: via.id.clone(),
            digest: write.digest(),
            write,
            device: caller.device.into(),
            device_label: caller.label.chars().take(60).collect(),
            created: crate::relay_auth::now_secs(),
        };
        let view = pending.view(&book.connections);
        let target = pending.write.target();
        let action = pending.write.action();
        book.pending.push(pending);
        self.save(caller.account, &book)?;
        drop(_guard);
        self.record(caller, "device", action, target, "pending");
        Ok(json!({"ok":true,"status":"pending","pending":view}))
    }

    /// Remembers the approval key an app screen holds for this device until the gateway restarts.
    pub fn register_approver(&self, device: &str, key: &str) -> Result<(), Error> {
        if !opaque(key) {
            return Err(Error::Invalid);
        }
        self.approvers
            .lock()
            .map_err(|_| Error::Storage)?
            .insert(device.into(), crate::relay_auth::token_hash(key));
        Ok(())
    }

    fn approver_ok(&self, device: &str, key: &str) -> bool {
        self.approvers.lock().is_ok_and(|approvers| {
            approvers.get(device).is_some_and(|hash| *hash == crate::relay_auth::token_hash(key))
        })
    }

    pub async fn reject(&self, caller: &Caller<'_>, id: &str) -> Result<Value, Error> {
        let guard = self.books.lock().await;
        let mut book = self.load(caller.account)?;
        let index = book
            .pending
            .iter()
            .position(|pending| pending.id == id)
            .ok_or(Error::NotFound)?;
        let pending = book.pending.remove(index);
        self.save(caller.account, &book)?;
        drop(guard);
        self.record(caller, "device", "reject", pending.write.target(), "ok");
        Ok(json!({"ok":true}))
    }

    /// Runs a pending write a person approved on an app screen. The digest is what that screen
    /// showed, so a write changed after it was shown is refused.
    pub async fn approve(
        &self,
        caller: &Caller<'_>,
        approver: &str,
        id: &str,
        digest: &str,
    ) -> Result<Value, Error> {
        if !self.approver_ok(caller.device, approver) {
            return Err(Error::ApproverRequired);
        }
        let pending = {
            let _guard = self.books.lock().await;
            let mut book = self.load(caller.account)?;
            prune(&mut book);
            let index = book
                .pending
                .iter()
                .position(|pending| pending.id == id)
                .ok_or(Error::NotFound)?;
            if book.pending[index].digest != digest {
                return Err(Error::DigestMismatch);
            }
            let pending = book.pending.remove(index);
            self.save(caller.account, &book)?;
            pending
        };
        let target = pending.write.target();
        let action = pending.write.action();
        let result = self.execute(caller.account, &pending).await;
        match &result {
            Ok(_) => self.record(caller, "approver", action, target, "ok"),
            Err(Outcome::Before(error)) => {
                // Nothing left the gateway, so the person can approve it again after fixing it.
                let _guard = self.books.lock().await;
                if let Ok(mut book) = self.load(caller.account) {
                    book.pending.push(pending.clone());
                    let _ = self.save(caller.account, &book);
                }
                self.record(caller, "approver", action, target, error.code());
            }
            Err(Outcome::After(error)) => self.record(caller, "approver", action, target, error.code()),
        }
        result.map_err(|outcome| match outcome {
            Outcome::Before(error) | Outcome::After(error) => error,
        })
    }

    async fn execute(&self, account: &str, pending: &Pending) -> Result<Value, Outcome> {
        let feature = pending.write.feature();
        let (token, _) = self
            .token(account, Some(&pending.connection), feature)
            .await
            .map_err(Outcome::Before)?;
        match &pending.write {
            Write::Pr(pr) => self.create_pr(&token, pr).await,
        }
    }

    async fn create_pr(&self, token: &str, pr: &PrDraft) -> Result<Value, Outcome> {
        let response = self
            .http
            .post(format!("{}/repos/{}/pulls", self.endpoints.github_api, pr.repo))
            .bearer_auth(token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .json(&json!({"title":pr.title,"head":pr.head,"base":pr.base,"body":pr.body,"draft":pr.draft}))
            .send()
            .await
            .map_err(|_| Outcome::After(Error::Unknown))?;
        match response.status().as_u16() {
            201 => {
                let created = bounded(response).await.map_err(Outcome::After)?;
                Ok(json!({"ok":true,"status":"created","number":created["number"],"url":created["html_url"]}))
            }
            401 => Err(Outcome::Before(Error::Reconnect)),
            403 | 404 => Err(Outcome::Before(Error::NotAccessible)),
            422 => Err(Outcome::Before(Error::Rejected(provider_message(response).await))),
            _ => Err(Outcome::After(Error::Unknown)),
        }
    }

    /// Whether the GitHub App is installed on any account or repo this user can reach, so the app
    /// can open the install page right after connecting. `None` when GitHub did not answer.
    pub async fn github_installed(&self, access_token: &str) -> Option<bool> {
        let response = self
            .http
            .get(format!("{}/user/installations?per_page=1", self.endpoints.github_api))
            .bearer_auth(access_token)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .ok()
            .filter(|response| response.status().is_success())?;
        Some(bounded(response).await.ok()?["total_count"].as_u64()? > 0)
    }

    pub fn github_install_url(&self) -> Option<String> {
        self.config
            .github_app_slug()
            .map(|slug| format!("https://github.com/apps/{slug}/installations/new"))
    }
}

/// Where a failed write stopped: before anything was sent (safe to approve again), or after the
/// request left the gateway (it may have happened; do not resend blindly).
enum Outcome {
    Before(Error),
    After(Error),
}

/// Gmail work permissions were withdrawn on 2026-10-07: their scopes put an unverified-app warning
/// on every Google consent (docs/account-connections.md). Takes Google connections and queued mail
/// out of a book sealed before that and returns the tokens to revoke.
fn take_gmail(book: &mut Value) -> Vec<String> {
    let mut tokens = Vec::new();
    if let Some(connections) = book["connections"].as_array_mut() {
        connections.retain(|connection| {
            if connection["provider"] != "google" {
                return true;
            }
            let token = [&connection["refresh_token"], &connection["access_token"]]
                .into_iter()
                .find_map(|token| token.as_str().filter(|token| !token.is_empty()));
            tokens.extend(token.map(str::to_string));
            false
        });
    }
    if let Some(pending) = book["pending"].as_array_mut() {
        pending.retain(|pending| pending["write"]["kind"] != "mail");
    }
    tokens
}

fn prune(book: &mut Book) -> bool {
    let now = crate::relay_auth::now_secs();
    let before = book.pending.len();
    book.pending
        .retain(|pending| pending.created + PENDING_TTL > now);
    before != book.pending.len()
}

fn pick(connections: &[Connection], id: Option<&str>, feature: Feature) -> Result<usize, Error> {
    if let Some(id) = id {
        return connections
            .iter()
            .position(|connection| connection.id == id && connection.provider == feature.provider())
            .ok_or(Error::NotFound);
    }
    let mut candidates = connections
        .iter()
        .enumerate()
        .filter(|(_, connection)| {
            connection.provider == feature.provider() && connection.features.contains(&feature)
        });
    match (candidates.next(), candidates.next()) {
        (Some((index, _)), None) => Ok(index),
        (Some(_), Some(_)) => Err(Error::ChooseConnection),
        (None, _) if connections.iter().any(|c| c.provider == feature.provider()) => {
            Err(Error::FeatureMissing)
        }
        (None, _) => Err(Error::NotFound),
    }
}

async fn bounded(mut response: reqwest::Response) -> Result<Value, Error> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE as u64)
    {
        return Err(Error::Provider);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Provider)? {
        if data.len() + chunk.len() > MAX_RESPONSE {
            return Err(Error::Provider);
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| Error::Provider)
}

/// GitHub's own short explanation of a refused write (validation errors).
async fn provider_message(response: reqwest::Response) -> String {
    let value = bounded(response).await.unwrap_or(Value::Null);
    let mut parts: Vec<String> = Vec::new();
    for text in [&value["message"], &value["error"]["message"]] {
        if let Some(text) = text.as_str() {
            parts.push(text.into());
        }
    }
    for error in value["errors"].as_array().into_iter().flatten() {
        if let Some(text) = error["message"].as_str() {
            parts.push(text.into());
        }
    }
    let joined = parts.join(" · ");
    joined.chars().filter(|c| !c.is_control()).take(300).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn opaque(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

fn valid_name(value: &str) -> bool {
    (1..=100).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        && value != "."
        && value != ".."
}

fn valid_repo(value: &str) -> bool {
    value
        .split_once('/')
        .is_some_and(|(owner, name)| valid_name(owner) && valid_name(name))
}

fn valid_branch(value: &str) -> bool {
    (1..=255).contains(&value.len())
        && !value.starts_with('-')
        && !value.contains("..")
        && value
            .chars()
            .all(|c| !c.is_control() && !c.is_whitespace() && !"~^:?*[\\".contains(c))
}

fn valid_head(value: &str) -> bool {
    match value.split_once(':') {
        Some((owner, branch)) => valid_name(owner) && valid_branch(branch),
        None => valid_branch(value),
    }
}

#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
