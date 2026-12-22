//! 프록시가 칸의 요청을 지금 작업대 계정으로 보낼지 묻는 앱 쪽 판정(`kasa_students::proxy::follow`).
//!
//! - 어느 자리를 보나: shim 이 단 표식이 없는 칸(이 버전 전에 뜬 claude)만 여기 온다. 칸의 claude 프로세스 env 를 읽어
//!   금고·별도 설정 폴더·환경 토큰이 하나도 없으면 작업대다. 읽기가 실패하면 모른다 — 바꾸지 않는다.
//! - 지금 작업대 토큰: 전환(`write_credentials`)이 세대를 올리면 바로 버리고, 칸이 처음 보는 토큰을 들고 오면 claude 가
//!   스스로 갱신했을 수 있어 다시 읽는다.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kasa_students::proxy::follow::{self, BoxFuture, Follow, Store};

/// 이 중 하나라도 있으면 그 claude 는 작업대가 아닌 자기 자격을 쓴다. `CLAUDE_SECURESTORAGE_CONFIG_DIR` 이 비어 있으면
/// claude 는 기본 자리를 쓰는데, 빈 값은 `process_env_vars` 가 걸러 없는 것과 같게 읽힌다.
const OWN_KEYS: [&str; 6] = [
    "CLAUDE_SECURESTORAGE_CONFIG_DIR",
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
];
const BASE_KEY: &str = "ANTHROPIC_BASE_URL";
/// 세대가 안 바뀌어도(밖에서 `claude /login`) 이만큼 지나면 다시 읽는다.
const TOKEN_TTL: Duration = Duration::from_secs(10);
/// 처음 보는 토큰마다 다시 읽되, 한 칸이 여러 요청을 몰아 보내도 저장소를 연달아 두드리지 않게.
const REREAD_GAP: Duration = Duration::from_secs(2);

pub(crate) fn install() {
    if let Some(source) = Source::pick(|key| std::env::var_os(key)) {
        follow::install(Arc::new(AppFollow(Arc::new(Inner::new(source)))));
    }
}

#[derive(Debug, PartialEq)]
enum Source {
    Workbench,
    /// 격리 리그의 합성 작업대(평문 자격 JSON).
    File(PathBuf),
}

impl Source {
    /// 리그·가짜 상류에서는 사람의 진짜 작업대를 읽지 않는다 — 그 토큰이 가짜 상류의 기록에 남는다.
    fn pick(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<Self> {
        let rigged = crate::version::isolated_environment(|key| var(key).is_some())
            || ["KASATERM_WINDOW_SIZE", "KASATERM_WINDOW_POS", "KASATERM_PROXY_UPSTREAM"].iter().any(|key| var(key).is_some());
        if !rigged {
            return Some(Self::Workbench);
        }
        var("KASATERM_RIG_WORKBENCH_FILE").filter(|path| !path.is_empty()).map(|path| Self::File(PathBuf::from(path)))
    }

    fn read(&self) -> Option<Vec<u8>> {
        match self {
            Self::Workbench => crate::claude_auth::read_workbench_credentials(),
            Self::File(path) => std::fs::read(path).ok(),
        }
    }
}

struct AppFollow(Arc<Inner>);

struct Inner {
    source: Source,
    token: Mutex<Cached>,
    stores: Mutex<HashMap<(String, u32), Store>>,
}

#[derive(Default)]
struct Cached {
    token: Option<(String, i64)>,
    generation: u64,
    read_at: Option<Instant>,
    /// 이번 읽기 뒤에 이미 견줘 본 칸 토큰 — 같은 옛 토큰이 올 때마다 다시 읽지 않는다.
    checked: HashSet<String>,
}

impl Inner {
    fn new(source: Source) -> Self {
        Self { source, token: Mutex::default(), stores: Mutex::default() }
    }

    fn token_for(&self, incoming: &str, generation: u64, now: Instant) -> Option<String> {
        let mut cached = self.token.lock().unwrap_or_else(|e| e.into_inner());
        let age = cached.read_at.map(|at| now.saturating_duration_since(at));
        let stale = cached.generation != generation || age.is_none_or(|age| age >= TOKEN_TTL);
        let unseen = cached.token.as_ref().is_none_or(|(token, _)| token != incoming) && !cached.checked.contains(incoming);
        if stale || (unseen && age.is_none_or(|age| age >= REREAD_GAP)) {
            cached.token = self.source.read().and_then(|blob| crate::claude_auth::live_access_token(&blob));
            cached.generation = generation;
            cached.read_at = Some(now);
            cached.checked.clear();
        }
        if cached.checked.len() >= 64 {
            cached.checked.clear();
        }
        cached.checked.insert(incoming.to_string());
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
        cached.token.as_ref().filter(|(_, expires)| *expires > 0 && (*expires as u128) > now_ms).map(|(token, _)| token.clone())
    }

    fn pane_store(&self, pane: &str) -> Store {
        if pane.is_empty() || !pane.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Store::Unknown;
        }
        let Some(shell) = kasa_pty::lookup_session(&format!("%{pane}")).and_then(|session| session.shell_pid()) else {
            return Store::Unknown;
        };
        let Some((kasa_pty::AgentKind::Claude, pid)) = kasa_pty::agent_pid_for_shell_shared(shell) else {
            return Store::Unknown;
        };
        let key = (pane.to_string(), pid);
        if let Some(store) = self.stores.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return *store;
        }
        let mut keys = OWN_KEYS.to_vec();
        keys.push(BASE_KEY);
        let store = store_from_env(pane, &kasa_pty::process_env_vars(pid, &keys));
        if store != Store::Unknown {
            let mut stores = self.stores.lock().unwrap_or_else(|e| e.into_inner());
            stores.retain(|(cached_pane, _), _| cached_pane != pane);
            stores.insert(key, store);
        }
        store
    }
}

/// 프록시를 거치는 claude 는 반드시 이 칸의 주소를 env 에 지닌다 — 그것이 안 보이면 읽기가 실패했거나 다른 프로세스다.
fn store_from_env(pane: &str, env: &HashMap<String, String>) -> Store {
    let Some(base) = env.get(BASE_KEY) else { return Store::Unknown };
    if !base.trim_end_matches('/').ends_with(&format!("/p/{pane}")) {
        return Store::Unknown;
    }
    if OWN_KEYS.iter().any(|key| env.contains_key(*key)) {
        Store::Own
    } else {
        Store::Workbench
    }
}

impl Follow for AppFollow {
    fn pane_store(&self, pane: &str) -> BoxFuture<'static, Store> {
        let (inner, pane) = (self.0.clone(), pane.to_string());
        Box::pin(async move { tokio::task::spawn_blocking(move || inner.pane_store(&pane)).await.unwrap_or(Store::Unknown) })
    }

    fn workbench_token(&self, incoming: &str) -> BoxFuture<'static, Option<String>> {
        let (inner, incoming) = (self.0.clone(), incoming.to_string());
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                inner.token_for(&incoming, crate::claude_auth::workbench_generation(), Instant::now())
            })
            .await
            .ok()
            .flatten()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn the_process_env_decides_which_store_a_pane_reads() {
        let base = ("ANTHROPIC_BASE_URL", "http://127.0.0.1:8765/p/17");
        assert_eq!(store_from_env("17", &env(&[base])), Store::Workbench);
        assert_eq!(store_from_env("17", &env(&[("ANTHROPIC_BASE_URL", "http://127.0.0.1:51001/p/17/")])), Store::Workbench);
        for key in OWN_KEYS {
            assert_eq!(store_from_env("17", &env(&[base, (key, "x")])), Store::Own, "{key}");
        }
        assert_eq!(store_from_env("17", &env(&[])), Store::Unknown, "an unreadable env changes nothing");
        assert_eq!(store_from_env("17", &env(&[("ANTHROPIC_BASE_URL", "http://127.0.0.1:8765/p/170")])), Store::Unknown);
        assert_eq!(store_from_env("17", &env(&[("ANTHROPIC_BASE_URL", "https://api.anthropic.com")])), Store::Unknown);
    }

    #[test]
    fn a_rig_never_reads_the_real_workbench() {
        let none = |_: &str| None;
        assert_eq!(Source::pick(none), Some(Source::Workbench));
        let upstream = |key: &str| (key == "KASATERM_PROXY_UPSTREAM").then(|| "http://127.0.0.1:9".into());
        assert_eq!(Source::pick(upstream), None);
        let rig = |key: &str| match key {
            "KASATERM_SETTINGS_FILE" => Some("/tmp/rig/settings.json".into()),
            "KASATERM_RIG_WORKBENCH_FILE" => Some("/tmp/rig/credentials.json".into()),
            _ => None,
        };
        assert_eq!(Source::pick(rig), Some(Source::File("/tmp/rig/credentials.json".into())));
    }

    fn blob(token: &str, expires_in_ms: i64) -> String {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        serde_json::json!({"claudeAiOauth": {"accessToken": token, "expiresAt": now + expires_in_ms}}).to_string()
    }

    #[test]
    fn the_workbench_token_is_reread_on_a_switch_or_an_unseen_token() {
        let dir = std::env::temp_dir().join(format!("kt-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("credentials.json");
        std::fs::write(&file, blob("sk-ant-oat01-a", 3_600_000)).unwrap();
        let inner = Inner::new(Source::File(file.clone()));
        let t0 = Instant::now();
        assert_eq!(inner.token_for("sk-ant-oat01-old", 1, t0).as_deref(), Some("sk-ant-oat01-a"));

        std::fs::write(&file, blob("sk-ant-oat01-b", 3_600_000)).unwrap();
        assert_eq!(inner.token_for("sk-ant-oat01-old", 1, t0 + Duration::from_secs(1)).as_deref(), Some("sk-ant-oat01-a"),
            "the same old token within the TTL uses the cache");
        assert_eq!(inner.token_for("sk-ant-oat01-old", 2, t0 + Duration::from_secs(1)).as_deref(), Some("sk-ant-oat01-b"),
            "a switch in this app drops the cache at once");

        std::fs::write(&file, blob("sk-ant-oat01-c", 3_600_000)).unwrap();
        assert_eq!(inner.token_for("sk-ant-oat01-c", 2, t0 + Duration::from_secs(4)).as_deref(), Some("sk-ant-oat01-c"),
            "a token claude just refreshed is not swapped back to the cached one");

        std::fs::write(&file, blob("sk-ant-oat01-d", -1)).unwrap();
        assert_eq!(inner.token_for("sk-ant-oat01-x", 3, t0 + Duration::from_secs(5)), None, "an expired workbench is not sent");
        let _ = std::fs::remove_dir_all(dir);
    }
}
