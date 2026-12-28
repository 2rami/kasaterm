//! 기기 토큰을 정해 둔 바깥 주소에서만 받기. 토큰은 어디서 보내든 통하니, 늘 같은 망에 있는 기기는 그 망에서 온 것만 받는다.
//! 설정 파일(`KASA_RELAY_DEVICE_SOURCES`)은 `{"<기기 id>": ["<IP>", …]}` 다. 변수나 파일이 없으면 아무도 가리지 않는다.
//!
//! - 거절은 503 `source_not_allowed` 다. 앱은 401·403 을 「로그인이 풀렸다」로 읽고 토큰을 버린다 — 설정이 틀렸을 때 그 기기가
//!   로그아웃되면 설정을 되돌려도 살아나지 않는다. 업링크 거절이 `device_token_invalid` 가 아닌 것도 같은 까닭이다.
//! - 토큰은 세 길로 온다: Authorization, 웹소켓 하위 프로토콜, 업링크의 첫 메시지. 앞의 둘은 [`guard`] 가, 마지막은 `uplink_run` 이 본다.
//! - 접속 주소는 `client_ip` 가 정한다. 앞단이 CF-Connecting-IP 를 덮어쓰니 접속자가 꾸민 값은 여기까지 오지 않는다.
//! - 파일이 바뀌면 이미 붙어 있는 업링크와 계정 스트림도 다시 본다.

use super::*;
use std::net::IpAddr;
use std::time::SystemTime;

const ENV: &str = "KASA_RELAY_DEVICE_SOURCES";
const RECHECK: Duration = Duration::from_secs(3);
pub(super) const REFUSED: &str = "source_not_allowed";

/// 요청이 온 바깥 주소. 주소를 모르면(`None`) 가리는 기기는 거절한다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Source(Option<IpAddr>);

impl Source {
    fn of(req: &axum::extract::Request) -> Self {
        Self(client_ip(req).trim().parse::<IpAddr>().ok().map(|ip| ip.to_canonical()))
    }
}

type Allow = HashMap<String, Vec<IpAddr>>;

#[derive(Default)]
struct Loaded {
    /// 읽어 낸 파일의 표식. 못 읽었으면 그대로 둬 다음 확인에서 다시 읽는다.
    stamp: Option<(SystemTime, u64)>,
    allow: Allow,
    /// 마지막으로 남긴 탈 — 같은 말을 3초마다 되풀이하지 않는다.
    trouble: Option<String>,
}

#[derive(Default)]
pub(super) struct Sources {
    path: Option<PathBuf>,
    loaded: Mutex<Loaded>,
}

fn parse(bytes: &[u8]) -> Result<Allow, String> {
    let raw: HashMap<String, Vec<String>> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    raw.into_iter()
        .map(|(id, list)| {
            if !id.starts_with("dev_") || list.is_empty() {
                return Err("기기 id 나 주소 목록이 이상하다".to_string());
            }
            let ips = list.iter().map(|ip| ip.trim().parse::<IpAddr>().map(|ip| ip.to_canonical()).map_err(|e| e.to_string()));
            Ok((id, ips.collect::<Result<Vec<_>, _>>()?))
        })
        .collect()
}

impl Sources {
    pub(super) fn from_env() -> Self {
        Self::open(std::env::var_os(ENV).filter(|v| !v.is_empty()).map(PathBuf::from))
    }

    pub(super) fn open(path: Option<PathBuf>) -> Self {
        let sources = Self { path, loaded: Mutex::default() };
        sources.reload();
        if let Some(path) = sources.path.as_ref().filter(|p| !p.exists()) {
            eprintln!("[gateway] 기기 접속 주소 설정 {} 가 없다 — 어느 기기도 가리지 않는다", path.display());
        }
        sources
    }

    /// 파일이 달라졌으면 다시 읽는다. 규칙이 바뀌었을 때만 true — 못 읽는 내용이면 쓰던 규칙을 그대로 둔다.
    fn reload(&self) -> bool {
        let Some(path) = &self.path else { return false };
        let stamp = std::fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        let mut loaded = self.loaded.lock().unwrap();
        if loaded.stamp == stamp {
            return false;
        }
        let read = match std::fs::read(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            read => read.map(Some),
        };
        if read.is_ok() {
            loaded.stamp = stamp;
        }
        let next = read.map_err(|e| e.to_string()).and_then(|bytes| bytes.map_or_else(|| Ok(Allow::new()), |bytes| parse(&bytes)));
        match next {
            Ok(allow) => {
                loaded.trouble = None;
                eprintln!("[gateway] 접속 주소를 정해 둔 기기 {}대", allow.len());
                let changed = loaded.allow != allow;
                loaded.allow = allow;
                changed
            }
            Err(e) => {
                if loaded.trouble.as_ref() != Some(&e) {
                    let kept = loaded.allow.len();
                    eprintln!("[gateway] 기기 접속 주소 설정을 못 읽었다 — 쓰던 규칙({kept}대)을 그대로 둔다: {e}");
                    loaded.trouble = Some(e);
                }
                false
            }
        }
    }

    fn ruled(&self) -> Vec<String> {
        self.loaded.lock().unwrap().allow.keys().cloned().collect()
    }

    fn active(&self) -> bool {
        !self.loaded.lock().unwrap().allow.is_empty()
    }

    pub(super) fn blocks(&self, device_id: &str, source: Source) -> bool {
        self.loaded.lock().unwrap().allow.get(device_id).is_some_and(|ips| source.0.is_none_or(|ip| !ips.contains(&ip)))
    }
}

/// 토큰을 헤더로 보내는 모든 길의 문. 핸들러마다 두면 새 길이 빠진다.
pub(super) async fn guard(
    State(gate): State<Gate>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let source = Source::of(&request);
    if gate.sources.active() {
        let headers = request.headers();
        if bearer(headers).into_iter().chain(socket_token(headers)).any(|token| gate.token_blocked(token, source)) {
            return (StatusCode::SERVICE_UNAVAILABLE, [(header::CACHE_CONTROL, "no-store")],
                axum::Json(serde_json::json!({ "ok": false, "error": REFUSED }))).into_response();
        }
    }
    request.extensions_mut().insert(source);
    next.run(request).await
}

impl Gate {
    pub(super) fn token_blocked(&self, token: &str, source: Source) -> bool {
        let want = kasa_identity::relay_auth::token_hash(token);
        let devices = self.devices.lock().unwrap();
        devices
            .iter()
            .find(|(_, d)| d.revoked_at.is_none() && d.token_hash == want)
            .is_some_and(|(id, _)| self.sources.blocks(id, source))
    }

    pub(super) fn uplink_blocked(&self, up: &Uplink) -> bool {
        up.device_id.as_deref().is_some_and(|id| self.sources.blocks(id, up.source))
    }

    /// 끊는 까닭. 폐기가 아닌데 `device_revoked` 라고 하면 앱이 로그인을 버린다.
    pub(super) fn kick_reason(&self, up: &Uplink) -> &'static str {
        let live = up.device_id.as_deref().is_some_and(|id| {
            let account = self.devices.lock().unwrap().get(id).filter(|d| d.revoked_at.is_none()).map(|d| d.account.clone());
            account.is_some_and(|account| self.account_active(&account))
        });
        if live && self.uplink_blocked(up) { REFUSED } else { "device_revoked" }
    }

    /// 규칙에 적혔지만 살아 있는 기기가 아닌 id. 다시 로그인하면 새 id 가 나와 규칙이 헛돈다.
    fn stale_rules(&self) -> Vec<String> {
        let mut ids = self.sources.ruled();
        let devices = self.devices.lock().unwrap();
        ids.retain(|id| devices.get(id).is_none_or(|d| d.revoked_at.is_some()));
        ids.sort();
        ids
    }

    pub(super) fn recheck_sources(&self) {
        if !self.sources.reload() {
            return;
        }
        self.auth_changes.send_modify(|n| *n = n.wrapping_add(1));
        for (_, up) in self.live.lock().unwrap().values() {
            if self.uplink_blocked(up) {
                up.kick.notify_one();
            }
        }
    }

    pub(crate) fn watch_sources(&self) {
        if self.sources.path.is_none() {
            return;
        }
        let gate = self.clone();
        tokio::spawn(async move {
            let mut told = Vec::new();
            loop {
                let stale = gate.stale_rules();
                if stale != told {
                    for id in &stale {
                        eprintln!("[gateway] 접속 주소 규칙의 기기 {id} 는 살아 있는 기기가 아니다 — 이 규칙은 아무것도 안 막는다");
                    }
                    told = stale;
                }
                tokio::time::sleep(RECHECK).await;
                gate.recheck_sources();
            }
        });
    }
}

#[cfg(test)]
#[path = "gateway_device_sources/tests.rs"]
mod tests;
