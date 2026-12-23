//! 쥐는 프로세스가 칸의 API 연결을 쥔다. 붙은 칸의 `ANTHROPIC_BASE_URL` 은 쥐는 프로세스의 고정 루프백 포트(`relay`)를
//! 가리키고, 상류 연결은 그 프로세스에 있다 — 앱을 다시 켜거나 업데이트해도 흐르던 응답이 끊기지 않는다. 앱 프록시가 하던
//! 일(대화 캡처·작업대를 따르는 칸의 지금 계정 토큰·첫 401 의 같은 계정 새 토큰·한도 헤더로 사용량 기록)은 앱이 곁에서
//! 맡는다(`begin`·`head`·`body`). 앱이 없는
//! 동안 새 요청은 앱이 돌아올 때까지 잡아 둔다. 계약은 docs/pty-holder.md 「API 연결」.

use super::*;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

use axum::extract::{Path as AxPath, State};
use axum::routing::any;

/// 곁 기록 요청이 이 앱의 쥐는 프로세스에서 왔다는 증명. 값은 앱이 세션 폴더의 0600 파일로 알린다.
pub const SECRET_HEADER: &str = "x-kasaterm-held";
const META_HEADER: &str = "x-kasaterm-held-meta";
/// 쥐는 프로세스가 앱을 찾는 세션 폴더의 파일들. 앱 포트는 앱마다 바뀐다(8765 를 못 잡은 앱).
pub const APP_PORT_FILE: &str = "pty-holder-app.port";
pub const SECRET_FILE: &str = "pty-holder-api.key";
/// 앱이 없을 때 새 요청을 잡아 두는 한도 — 앱 재시작·업데이트 사이(수 초~수십 초)보다 넉넉하다. 넘기면 앱 없이 보낸다.
const HOLD: Duration = Duration::from_secs(60);
/// 끝을 못 들은 곁 기록(앱이 응답 중에 꺼졌다 켜짐)은 이만큼 뒤 버린다.
const CALL_TTL: Duration = Duration::from_secs(30 * 60);

// ── 앱 쪽: 곁 기록 ────────────────────────────────────────────────────────────────

static SECRET: OnceLock<String> = OnceLock::new();

pub fn set_secret(secret: &str) {
    let _ = SECRET.set(secret.to_string());
}

fn authorized(headers: &HeaderMap) -> bool {
    let (Some(want), Some(given)) = (SECRET.get(), headers.get(SECRET_HEADER)) else { return false };
    let given = given.as_bytes();
    given.len() == want.len() && want.bytes().zip(given).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

struct Call {
    pane: String,
    method: String,
    rest: String,
    capture: bool,
    sent_authorization: Option<HeaderValue>,
    recovery: Option<BoxFuture<'static, Option<HeaderValue>>>,
    at: Instant,
}

fn calls() -> &'static Mutex<HashMap<String, Call>> {
    static CALLS: OnceLock<Mutex<HashMap<String, Call>>> = OnceLock::new();
    CALLS.get_or_init(Default::default)
}

fn call_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{nanos:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Meta {
    pane: String,
    method: String,
    rest: String,
    headers: Vec<(String, String)>,
}

fn header_pairs(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter_map(|(name, value)| Some((name.as_str().to_string(), value.to_str().ok()?.to_string())))
        .collect()
}

fn header_map(pairs: &[(String, String)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        if let (Ok(name), Ok(value)) =
            (axum::http::HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value))
        {
            map.append(name, value);
        }
    }
    map
}

fn rejected() -> Response {
    StatusCode::FORBIDDEN.into_response()
}

/// 요청을 상류에 보내기 전 — 캡처하고, 작업대를 따르는 칸이면 보낼 토큰을 지금 작업대 것으로 정해 돌려주고(`authorization`),
/// 보낼 Bearer 를 관리 계정에 묶는 복구 표를 지금 발급한다(보낸 뒤엔 헤더를 믿지 않는다).
pub async fn begin(store: ConvStore, loopback: bool, headers: HeaderMap, body: Bytes) -> Response {
    begin_with(store, loopback, headers, body, &AgentChainRecovery, follow::installed()).await
}

async fn begin_with(
    store: ConvStore,
    loopback: bool,
    headers: HeaderMap,
    body: Bytes,
    recovery: &dyn RecoveryAdapter,
    follow: Option<&dyn follow::Follow>,
) -> Response {
    if !loopback || !authorized(&headers) {
        return rejected();
    }
    let Some(meta) = headers
        .get(META_HEADER)
        .and_then(|v| base64::Engine::decode(&base64::engine::general_purpose::STANDARD, v.as_bytes()).ok())
        .and_then(|raw| serde_json::from_slice::<Meta>(&raw).ok())
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(method) = meta.method.parse::<Method>() else { return StatusCode::BAD_REQUEST.into_response() };
    let capture = capture_request(&store, &meta.pane, &method, &meta.rest, &body);
    let (sent, followed) = follow::apply(follow, &meta.pane, header_map(&meta.headers)).await;
    let recovery = recovery_path(&method, &meta.rest).then(|| recovery.issue(&sent)).flatten();
    let sent_authorization = sent.get(axum::http::header::AUTHORIZATION).cloned();
    let mut answer = serde_json::json!({ "id": "", "capture": capture });
    if let Some(value) = sent_authorization.as_ref().filter(|_| followed).and_then(|v| v.to_str().ok()) {
        answer["authorization"] = serde_json::json!(value);
    }
    let id = call_id();
    let mut table = calls().lock().unwrap_or_else(|e| e.into_inner());
    table.retain(|_, call| call.at.elapsed() < CALL_TTL);
    table.insert(
        id.clone(),
        Call {
            pane: meta.pane,
            method: meta.method,
            rest: meta.rest,
            capture,
            sent_authorization,
            recovery,
            at: Instant::now(),
        },
    );
    answer["id"] = serde_json::json!(id);
    axum::Json(answer).into_response()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Head {
    id: String,
    status: u16,
    headers: Vec<(String, String)>,
    sse: bool,
    ms: u64,
    retried: bool,
}

/// 상류의 첫 응답 — 로그·사용량을 남기고, 첫 401 이면 같은 계정·세대의 새 토큰을 찾아 돌려준다(쥐는 쪽이 다시 보낸다).
pub async fn head(loopback: bool, headers: HeaderMap, body: Bytes) -> Response {
    head_with(loopback, headers, body, RECOVERY_TIMEOUT).await
}

async fn head_with(loopback: bool, headers: HeaderMap, body: Bytes, recovery_timeout: Duration) -> Response {
    if !loopback || !authorized(&headers) {
        return rejected();
    }
    let Ok(head) = serde_json::from_slice::<Head>(&body) else { return StatusCode::BAD_REQUEST.into_response() };
    let (pane, method, rest, recovery) = {
        let mut table = calls().lock().unwrap_or_else(|e| e.into_inner());
        let Some(call) = table.get_mut(&head.id) else { return StatusCode::NOT_FOUND.into_response() };
        let recovery = (head.status == 401 && !head.sse && !head.retried).then(|| call.recovery.take()).flatten();
        (call.pane.clone(), call.method.clone(), call.rest.clone(), recovery)
    };
    gateway_log(&pane, &method, &rest, &head.status.to_string(), u128::from(head.ms));
    if let Some(recovery) = recovery {
        if let Ok(Some(authorization)) = tokio::time::timeout(recovery_timeout, recovery).await {
            let value = authorization.to_str().ok().map(str::to_string);
            if let Some(call) = calls().lock().unwrap_or_else(|e| e.into_inner()).get_mut(&head.id) {
                call.sent_authorization = Some(authorization);
            }
            return axum::Json(serde_json::json!({ "authorization": value })).into_response();
        }
    }
    let mut table = calls().lock().unwrap_or_else(|e| e.into_inner());
    let sent = table.get(&head.id).and_then(|call| call.sent_authorization.clone());
    if rest == "v1/messages" {
        kasa_device::access::claude_account::live_limits::record(
            &pane,
            sent.as_ref().and_then(|value| value.to_str().ok()),
            head.headers.iter().map(|(name, value)| (name.as_str(), value.as_str())),
        );
    }
    if !table.get(&head.id).is_some_and(|call| call.capture && head.sse) {
        table.remove(&head.id);
    }
    axum::Json(serde_json::json!({})).into_response()
}

/// 캡처하는 SSE 응답의 사본. 쥐는 쪽이 흘려보내는 대로 칸 기록에 먹인다 — 앱이 중간에 꺼지면 그 응답의 남은
/// 캡처만 빠지고(다음 요청 본문이 대화를 다시 채운다) 칸의 응답은 그대로 흐른다.
pub async fn body(store: ConvStore, loopback: bool, headers: HeaderMap, id: String, body: axum::body::Body) -> Response {
    if !loopback || !authorized(&headers) {
        return rejected();
    }
    let Some(pane) = calls()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .filter(|call| call.capture)
        .map(|call| call.pane.clone())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut stream = body.into_data_stream();
    while let Some(Ok(chunk)) = stream.next().await {
        if let Ok(mut s) = store.lock() {
            feed_sse_bytes(s.entry(pane.clone()).or_default(), &chunk);
        }
    }
    calls().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    axum::Json(serde_json::json!({})).into_response()
}

// ── 쥐는 쪽: 고정 포트에서 받아 상류로 ─────────────────────────────────────────────

/// 앱을 찾을 세션 폴더와 상류 주소.
#[derive(Clone)]
pub struct Link {
    pub dir: PathBuf,
    pub upstream: String,
}

struct Relay {
    link: Link,
    hold: Duration,
    upstream: reqwest::Client,
    app: reqwest::Client,
    /// 앱을 한도까지 기다렸는데 안 왔다 — 사람이 앱을 끈 것이다. 다음 요청부터는 한 번만 두드리고 바로 보낸다.
    absent: AtomicBool,
}

/// 앱을 두드린 결과.
enum Reached {
    Answer(reqwest::Response),
    /// 앱은 있는데 곁 기록을 받지 않는다(이전 버전·열쇠 다름) — 기다리지 않고 앱 없이 간다.
    Declined,
    Absent,
}

impl Relay {
    fn app_address(&self) -> Option<(String, String)> {
        let port = std::fs::read_to_string(self.link.dir.join(APP_PORT_FILE)).ok()?;
        let key = std::fs::read_to_string(self.link.dir.join(SECRET_FILE)).ok()?;
        let port: u16 = port.trim().parse().ok()?;
        Some((format!("http://127.0.0.1:{port}/held-api"), key.trim().to_string()))
    }

    /// 앱에 곁 기록을 보낸다. `wait` 면 앱이 없을 때 돌아올 때까지(한도 `HOLD`) 다시 두드린다.
    async fn reach(&self, wait: bool, build: impl Fn(&reqwest::Client, &str, &str) -> reqwest::RequestBuilder) -> Reached {
        let patient = wait && !self.absent.load(Ordering::Acquire);
        let deadline = Instant::now() + if patient { self.hold } else { Duration::ZERO };
        loop {
            if let Some((base, key)) = self.app_address() {
                match build(&self.app, &base, &key).send().await {
                    Ok(response) if response.status().is_success() => {
                        self.absent.store(false, Ordering::Release);
                        return Reached::Answer(response);
                    }
                    Ok(_) => return Reached::Declined,
                    Err(e) if !(e.is_connect() || e.is_timeout()) => return Reached::Declined,
                    Err(_) => {}
                }
            }
            if Instant::now() >= deadline {
                if patient {
                    self.absent.store(true, Ordering::Release);
                }
                return Reached::Absent;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn begin(&self, pane: &str, rest: &str, method: &Method, headers: &HeaderMap, body: &Bytes) -> Option<Begun> {
        let meta = serde_json::to_vec(&Meta {
            pane: pane.to_string(),
            method: method.to_string(),
            rest: rest.to_string(),
            headers: header_pairs(headers),
        })
        .ok()?;
        let meta = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, meta);
        // 캡처할 수 있는 것은 메인 대화 요청뿐이다 — 다른 요청의 본문은 앱에 옮기지 않는다.
        let sent = if method == Method::POST && rest == "v1/messages" { body.clone() } else { Bytes::new() };
        let reached = self
            .reach(true, |client, base, key| {
                client
                    .post(format!("{base}/begin"))
                    .header(SECRET_HEADER, key)
                    .header(META_HEADER, meta.as_str())
                    .timeout(Duration::from_secs(10))
                    .body(sent.clone())
            })
            .await;
        let Reached::Answer(response) = reached else { return None };
        let v: serde_json::Value = response.json().await.ok()?;
        let authorization = v["authorization"].as_str().and_then(|value| HeaderValue::from_str(value).ok()).map(|mut value| {
            value.set_sensitive(true);
            value
        });
        Some(Begun { id: v["id"].as_str()?.to_string(), capture: v["capture"].as_bool() == Some(true), authorization })
    }

    async fn head(&self, head: &Head, wait: bool) -> Option<HeaderValue> {
        let body = serde_json::to_vec(head).ok()?;
        let reached = self
            .reach(wait, |client, base, key| {
                client
                    .post(format!("{base}/head"))
                    .header(SECRET_HEADER, key)
                    .timeout(Duration::from_secs(20))
                    .body(body.clone())
            })
            .await;
        let Reached::Answer(response) = reached else { return None };
        let v: serde_json::Value = response.json().await.ok()?;
        let mut value = HeaderValue::from_str(v["authorization"].as_str()?).ok()?;
        value.set_sensitive(true);
        Some(value)
    }

    /// 응답 머리 곁 기록은 칸의 응답을 붙잡지 않는다 — 앱이 없으면 돌아올 때까지 뒤에서 기다렸다 남긴다.
    fn head_later(self: &Arc<Self>, head: Head) {
        let relay = self.clone();
        tokio::spawn(async move {
            relay.head(&head, true).await;
        });
    }

    /// 캡처할 SSE 사본을 앱에 흘려보낼 통로. 앱이 없거나 밀리면 사본만 버린다 — 칸 응답은 기다리지 않는다.
    fn tee(&self, id: &str) -> Option<tokio::sync::mpsc::Sender<Bytes>> {
        let (base, key) = self.app_address()?;
        let (tx, rx) = tokio::sync::mpsc::channel::<Bytes>(1024);
        let stream = futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|bytes| (Ok::<Bytes, std::io::Error>(bytes), rx))
        });
        let request = self
            .app
            .post(format!("{base}/body?id={id}"))
            .header(SECRET_HEADER, key)
            .body(reqwest::Body::wrap_stream(stream));
        tokio::spawn(async move {
            let _ = request.send().await;
        });
        Some(tx)
    }
}

/// 앱이 받아 준 요청. `authorization` 이 있으면 칸이 보낸 토큰 대신 그것으로 보낸다(작업대를 따르는 칸).
struct Begun {
    id: String,
    capture: bool,
    authorization: Option<HeaderValue>,
}

async fn relay_call(
    State(relay): State<Arc<Relay>>,
    AxPath((pane, rest)): AxPath<(String, String)>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let call = relay.begin(&pane, &rest, &method, &headers, &body).await;
    let url = format!("{}/{rest}", relay.link.upstream.trim_end_matches('/'));
    let started = Instant::now();
    let followed = call.as_ref().and_then(|call| call.authorization.as_ref());
    let mut upstream = match forward(&relay.upstream, &method, &url, &headers, &body, followed).await {
        Ok(response) => response,
        Err(e) => {
            return (StatusCode::BAD_GATEWAY, format!("kasaterm pty holder could not reach the API: {e}")).into_response();
        }
    };
    let head = |response: &reqwest::Response, retried: bool, id: &str| Head {
        id: id.to_string(),
        status: response.status().as_u16(),
        headers: header_pairs(response.headers()),
        sse: is_sse_response(response),
        ms: started.elapsed().as_millis() as u64,
        retried,
    };
    let mut retried = false;
    if let Some(Begun { id, .. }) = &call {
        if upstream.status() == StatusCode::UNAUTHORIZED && !is_sse_response(&upstream) {
            // 첫 401 은 칸에 아직 한 바이트도 안 썼다 — 앱이 같은 계정의 새 토큰을 찾을 때까지 기다린다.
            let first = head(&upstream, false, id);
            let original = BufferedResponse::read(upstream).await;
            let Some(authorization) = relay.head(&first, true).await else { return original.annotated_error() };
            match forward(&relay.upstream, &method, &url, &headers, &body, Some(&authorization)).await {
                Ok(next) => {
                    upstream = next;
                    retried = true;
                }
                Err(_) => return original.annotated_error(),
            }
        }
        relay.head_later(head(&upstream, retried, id));
    }
    let status = upstream.status();
    let upstream_is_sse = is_sse_response(&upstream);
    let out = downstream_builder(status, upstream.headers());
    if status.as_u16() >= 400 && !upstream_is_sse {
        let raw = upstream.bytes().await.unwrap_or_default();
        let body_out = if retried { raw.to_vec() } else { annotate_upstream_error(&raw).unwrap_or_else(|| raw.to_vec()) };
        return out.body(Body::from(body_out)).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }
    let tee = call.filter(|call| call.capture && upstream_is_sse).and_then(|call| relay.tee(&call.id));
    let stream = upstream.bytes_stream().map(move |chunk| {
        if let (Some(tee), Ok(bytes)) = (&tee, &chunk) {
            let _ = tee.try_send(bytes.clone());
        }
        chunk.map_err(std::io::Error::other)
    });
    out.body(Body::from_stream(stream)).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// 띄운 중계. 버전 전환이 받는 소켓을 다음 버전에 넘기고(`raw_fd`) 이쪽은 흐르던 응답만 마저 흘린 뒤 끝난다(`drain`).
pub struct RelayHandle {
    port: u16,
    #[cfg(unix)]
    raw_fd: std::os::fd::RawFd,
    shutdown: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    done: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl RelayHandle {
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 받는 소켓 — 다음 버전에 넘길 때 dup 해서 보낸다. 같은 포트가 이어져 칸 환경의 주소가 그대로 맞는다.
    #[cfg(unix)]
    pub fn raw_fd(&self) -> std::os::fd::RawFd {
        self.raw_fd
    }

    /// 새 연결을 그만 받고 흐르던 응답이 다 끝날 때까지(한도 `limit`) 기다린다. 다 끝났으면 true.
    pub fn drain(&self, limit: Duration) -> bool {
        if let Some(stop) = self.shutdown.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = stop.send(());
        }
        self.done.lock().unwrap_or_else(|e| e.into_inner()).recv_timeout(limit).is_ok()
    }
}

/// 받는 소켓(루프백)에서 칸 요청을 받아 상류로 보낸다. 다음 버전에서 넘겨받은 소켓이면 같은 포트다.
pub fn spawn_relay(listener: std::net::TcpListener, link: Link) -> std::io::Result<RelayHandle> {
    spawn_relay_with(listener, link, HOLD)
}

fn spawn_relay_with(listener: std::net::TcpListener, link: Link, hold: Duration) -> std::io::Result<RelayHandle> {
    let port = listener.local_addr()?.port();
    #[cfg(unix)]
    let raw_fd = std::os::fd::AsRawFd::as_raw_fd(&listener);
    listener.set_nonblocking(true)?;
    let relay = Arc::new(Relay {
        link,
        hold,
        upstream: reqwest::Client::new(),
        app: reqwest::Client::builder().no_proxy().build().map_err(std::io::Error::other)?,
        absent: AtomicBool::new(false),
    });
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("pty-holder-api".into()).spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else {
            return;
        };
        rt.block_on(async move {
            let Ok(listener) = tokio::net::TcpListener::from_std(listener) else { return };
            let app = axum::Router::new()
                .route("/p/{pane}/{*rest}", any(relay_call))
                .layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024))
                .with_state(relay);
            let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
                let _ = tcp.set_nodelay(true);
            });
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = stop_rx.await;
                })
                .await;
        });
        let _ = done_tx.send(());
    })?;
    Ok(RelayHandle {
        port,
        #[cfg(unix)]
        raw_fd,
        shutdown: Mutex::new(Some(stop_tx)),
        done: Mutex::new(done_rx),
    })
}

#[cfg(test)]
mod tests;
