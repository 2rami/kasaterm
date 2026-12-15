use super::*;

use std::sync::atomic::AtomicUsize;

use axum::extract::Query;
use axum::http::header;
use axum::routing::post;

const SECRET_VALUE: &str = "held-test-secret";

struct NoRecovery;

impl RecoveryAdapter for NoRecovery {
    fn issue(&self, _: &HeaderMap) -> Option<BoxFuture<'static, Option<HeaderValue>>> {
        None
    }
}

/// 원래 Bearer 가 `old-managed` 면 같은 계정의 새 토큰을 찾아 준다.
struct NewToken;

impl RecoveryAdapter for NewToken {
    fn issue(&self, headers: &HeaderMap) -> Option<BoxFuture<'static, Option<HeaderValue>>> {
        (headers.get(header::AUTHORIZATION)?.as_bytes() == b"Bearer old-managed")
            .then(|| -> BoxFuture<'static, Option<HeaderValue>> { Box::pin(async { Some(HeaderValue::from_static("Bearer new-managed")) }) })
    }
}

fn sse_event(text: &str) -> String {
    format!(
        "event: content_block_delta\ndata: {}\n\n",
        serde_json::json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}})
    )
}

/// 가짜 상류: `/v1/messages` 에 글자 `count` 개를 `gap` 간격으로 흘리는 SSE. Bearer 가 `old-managed` 거나 `-rotated` 로
/// 끝나면 401(관문이 갱신해 죽은 토큰).
async fn spawn_upstream(count: usize, gap: Duration) -> (String, Arc<Mutex<Vec<String>>>) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = seen.clone();
    let app = axum::Router::new().fallback(any(move |headers: HeaderMap| {
        let log = log.clone();
        async move {
            let authorization = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            log.lock().unwrap().push(authorization.clone());
            if authorization == "Bearer old-managed" || authorization.ends_with("-rotated") {
                return Response::builder()
                    .status(401)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"type":"error","error":{"type":"authentication_error","message":"expired"}}"#))
                    .unwrap();
            }
            let events = futures_util::stream::iter(0..count).then(move |i| async move {
                tokio::time::sleep(gap).await;
                Ok::<Bytes, std::io::Error>(Bytes::from(sse_event(&format!("c{i}."))))
            });
            let tail = futures_util::stream::once(async {
                Ok::<Bytes, std::io::Error>(Bytes::from("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"))
            });
            Response::builder()
                .status(200)
                .header(header::CONTENT_TYPE, "text/event-stream")
                .header("anthropic-ratelimit-unified-5h-utilization", "0.25")
                .body(Body::from_stream(events.chain(tail)))
                .unwrap()
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{address}"), seen)
}

#[derive(Default)]
struct Hits {
    begin: AtomicUsize,
    head: AtomicUsize,
}

/// 가짜 앱: 곁 기록 세 길만 연다. 돌려준 작업을 끊으면 앱이 꺼진 것이다.
async fn spawn_app(store: ConvStore, recovery: Arc<dyn RecoveryAdapter>, hits: Arc<Hits>) -> (u16, tokio::task::JoinHandle<()>) {
    spawn_app_following(store, recovery, hits, None).await
}

async fn spawn_app_following(
    store: ConvStore,
    recovery: Arc<dyn RecoveryAdapter>,
    hits: Arc<Hits>,
    following: Option<Arc<dyn follow::Follow>>,
) -> (u16, tokio::task::JoinHandle<()>) {
    #[derive(serde::Deserialize)]
    struct Id {
        id: String,
    }
    let begin_store = store.clone();
    let begin_hits = hits.clone();
    let head_hits = hits;
    let app = axum::Router::new()
        .route(
            "/held-api/begin",
            post(move |headers: HeaderMap, body: Bytes| {
                begin_hits.begin.fetch_add(1, Ordering::SeqCst);
                let (store, recovery, following) = (begin_store.clone(), recovery.clone(), following.clone());
                async move { begin_with(store, true, headers, body, recovery.as_ref(), following.as_deref()).await }
            }),
        )
        .route(
            "/held-api/head",
            post(move |headers: HeaderMap, body: Bytes| {
                head_hits.head.fetch_add(1, Ordering::SeqCst);
                head_with(true, headers, body, Duration::from_secs(2))
            }),
        )
        .route(
            "/held-api/body",
            post(move |Query(q): Query<Id>, headers: HeaderMap, body: axum::body::Body| {
                super::body(store.clone(), true, headers, q.id, body)
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (port, task)
}

fn link_dir(upstream: &str) -> (Link, PathBuf) {
    let dir = std::env::temp_dir().join(format!("kt-held-relay-{}", call_id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(SECRET_FILE), SECRET_VALUE).unwrap();
    (Link { dir: dir.clone(), upstream: upstream.to_string() }, dir)
}

fn announce(dir: &std::path::Path, port: u16) {
    std::fs::write(dir.join(APP_PORT_FILE), port.to_string()).unwrap();
}

fn relay_on(link: Link, hold: Duration) -> RelayHandle {
    spawn_relay_with(std::net::TcpListener::bind("127.0.0.1:0").unwrap(), link, hold).unwrap()
}

fn main_request() -> serde_json::Value {
    serde_json::json!({
        "model": "m", "stream": true, "tools": [{"name": "t"}],
        "messages": [{"role": "user", "content": "안녕"}],
    })
}

async fn send(port: u16, authorization: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/p/7/v1/messages"))
        .header(header::AUTHORIZATION, authorization)
        .json(&main_request())
        .send()
        .await
        .unwrap()
}

async fn wait_until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{what}");
}

/// 평소: 응답은 쥐는 쪽이 상류에서 바로 흘리고, 앱은 곁에서 대화를 캡처하고 응답 머리를 받는다.
#[tokio::test(flavor = "multi_thread")]
async fn relayed_stream_reaches_the_pane_and_the_app_still_captures_it() {
    set_secret(SECRET_VALUE);
    let (upstream, _) = spawn_upstream(5, Duration::from_millis(10)).await;
    let store = ConvStore::default();
    let hits = Arc::new(Hits::default());
    let (app_port, _app) = spawn_app(store.clone(), Arc::new(NoRecovery), hits.clone()).await;
    let (link, dir) = link_dir(&upstream);
    announce(&dir, app_port);
    let relay = relay_on(link, Duration::from_secs(2));
    let body = send(relay.port(), "Bearer test").await.text().await.unwrap();
    for i in 0..5 {
        assert!(body.contains(&format!("c{i}.")), "{body}");
    }
    wait_until("앱이 응답 머리를 받아야 한다", || hits.head.load(Ordering::SeqCst) == 1).await;
    wait_until("앱이 SSE 사본으로 대화를 캡처해야 한다", || {
        store.lock().unwrap().get("7").is_some_and(|conv| conv.turns.last().is_some_and(|t| t.text == "c0.c1.c2.c3.c4."))
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

/// 앱 재시작: 흐르던 응답은 끝까지 오고, 앱이 없는 동안 온 새 요청은 앱이 돌아올 때까지 기다렸다 곁 기록과 함께 나간다.
/// 다시 뜬 앱은 다른 포트다(8765 를 못 잡은 앱).
#[tokio::test(flavor = "multi_thread")]
async fn streams_survive_an_app_restart_and_new_requests_wait_for_the_new_app() {
    set_secret(SECRET_VALUE);
    let (upstream, _) = spawn_upstream(20, Duration::from_millis(50)).await;
    let (link, dir) = link_dir(&upstream);
    let old_hits = Arc::new(Hits::default());
    let (old_port, old_app) = spawn_app(ConvStore::default(), Arc::new(NoRecovery), old_hits.clone()).await;
    announce(&dir, old_port);
    let relay = relay_on(link, Duration::from_secs(10));
    let mut response = send(relay.port(), "Bearer test").await;
    let mut got = String::new();
    while !got.contains("c3.") {
        got.push_str(&String::from_utf8_lossy(&response.chunk().await.unwrap().unwrap()));
    }
    old_app.abort();
    let _ = old_app.await;
    while let Some(chunk) = response.chunk().await.unwrap() {
        got.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(got.contains("c19.") && got.contains("message_stop"), "앱이 꺼져도 응답은 끝까지 흘러야 한다: {got}");

    let relay_port = relay.port();
    let waiting = tokio::spawn(async move {
        let started = Instant::now();
        let text = send(relay_port, "Bearer test").await.text().await.unwrap();
        (started.elapsed(), text)
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    let new_hits = Arc::new(Hits::default());
    let (new_port, _new_app) = spawn_app(ConvStore::default(), Arc::new(NoRecovery), new_hits.clone()).await;
    assert_ne!(new_port, old_port);
    announce(&dir, new_port);
    let (waited, text) = waiting.await.unwrap();
    assert!(waited >= Duration::from_millis(600), "앱이 없는 동안 요청을 잡아 둬야 한다({waited:?})");
    assert!(text.contains("c19."));
    assert_eq!(new_hits.begin.load(Ordering::SeqCst), 1, "잡아 둔 요청은 새 앱의 곁 기록을 거친다");
    let _ = std::fs::remove_dir_all(dir);
}

/// 앱이 끝내 안 오면 한도 뒤에 앱 없이 보내고, 그다음 요청부터는 기다리지 않는다(사람이 앱을 끈 것).
#[tokio::test(flavor = "multi_thread")]
async fn without_an_app_the_first_request_waits_once_and_the_rest_go_straight() {
    set_secret(SECRET_VALUE);
    let (upstream, _) = spawn_upstream(1, Duration::ZERO).await;
    let (link, dir) = link_dir(&upstream);
    let relay = relay_on(link, Duration::from_millis(400));
    let started = Instant::now();
    assert!(send(relay.port(), "Bearer test").await.text().await.unwrap().contains("c0."));
    assert!(started.elapsed() >= Duration::from_millis(400));
    let started = Instant::now();
    assert!(send(relay.port(), "Bearer test").await.text().await.unwrap().contains("c0."));
    assert!(started.elapsed() < Duration::from_millis(300), "두 번째부터는 기다리지 않는다({:?})", started.elapsed());
    let _ = std::fs::remove_dir_all(dir);
}

/// 첫 401: 앱이 같은 계정의 새 토큰을 찾아 주고, 쥐는 쪽이 그 토큰으로 한 번만 다시 보낸다.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_401_is_resent_once_with_the_token_the_app_recovers() {
    set_secret(SECRET_VALUE);
    let (upstream, seen) = spawn_upstream(2, Duration::ZERO).await;
    let (app_port, _app) = spawn_app(ConvStore::default(), Arc::new(NewToken), Arc::new(Hits::default())).await;
    let (link, dir) = link_dir(&upstream);
    announce(&dir, app_port);
    let relay = relay_on(link, Duration::from_secs(2));
    let response = send(relay.port(), "Bearer old-managed").await;
    assert_eq!(response.status(), 200);
    assert!(response.text().await.unwrap().contains("c1."));
    assert_eq!(*seen.lock().unwrap(), vec!["Bearer old-managed".to_string(), "Bearer new-managed".to_string()]);
    let _ = std::fs::remove_dir_all(dir);
}

/// 곁 기록은 열쇠가 맞는 루프백 호출만 받는다 — 새 토큰을 돌려주는 길이라서.
#[tokio::test]
async fn side_records_need_the_secret() {
    set_secret(SECRET_VALUE);
    let mut headers = HeaderMap::new();
    assert_eq!(begin_with(ConvStore::default(), true, headers.clone(), Bytes::new(), &NoRecovery, None).await.status(), 403);
    headers.insert(SECRET_HEADER, HeaderValue::from_static("wrong-secret-value"));
    assert_eq!(begin_with(ConvStore::default(), true, headers.clone(), Bytes::new(), &NoRecovery, None).await.status(), 403);
    headers.insert(SECRET_HEADER, HeaderValue::from_static(SECRET_VALUE));
    assert_eq!(begin_with(ConvStore::default(), false, headers.clone(), Bytes::new(), &NoRecovery, None).await.status(), 403);
    assert_eq!(begin_with(ConvStore::default(), true, headers, Bytes::new(), &NoRecovery, None).await.status(), 400, "열쇠는 맞고 내용이 없다");
}

async fn send_marked(port: u16, authorization: &str, store: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/p/7/v1/messages"))
        .header(header::AUTHORIZATION, authorization)
        .header(follow::STORE_HEADER, store)
        .json(&main_request())
        .send()
        .await
        .unwrap()
}

/// 계정을 바꾼 뒤: 작업대를 보는 칸이 떠난 계정 토큰을 들고 와도 쥐는 쪽은 앱이 알려 준 지금 작업대 토큰으로 보낸다.
/// 표식은 상류로 가지 않고, 자기 자격으로 뜬 칸은 그대로 나간다.
#[tokio::test(flavor = "multi_thread")]
async fn a_held_workbench_pane_goes_out_on_the_chosen_account() {
    set_secret(SECRET_VALUE);
    let (upstream, seen) = spawn_upstream(1, Duration::ZERO).await;
    let fake = Arc::new(follow::testing::FakeFollow::default());
    *fake.token.lock().unwrap() = Some("sk-ant-oat01-chosen".into());
    let (app_port, _app) =
        spawn_app_following(ConvStore::default(), Arc::new(NoRecovery), Arc::new(Hits::default()), Some(fake.clone())).await;
    let (link, dir) = link_dir(&upstream);
    announce(&dir, app_port);
    let relay = relay_on(link, Duration::from_secs(2));
    let following = send_marked(relay.port(), "Bearer sk-ant-oat01-departed", follow::STORE_WORKBENCH).await;
    assert!(following.text().await.unwrap().contains("c0."));
    let pinned = send_marked(relay.port(), "Bearer sk-ant-oat01-departed", "own").await;
    assert!(pinned.text().await.unwrap().contains("c0."));
    assert_eq!(*seen.lock().unwrap(), vec!["Bearer sk-ant-oat01-chosen".to_string(), "Bearer sk-ant-oat01-departed".to_string()]);
    let _ = std::fs::remove_dir_all(dir);
}

/// 바꿔 보낸 토큰이 첫 401 을 맞으면 그 토큰의 계정으로 복구한다 — 떠난 계정으로 돌아가지 않는다.
#[tokio::test(flavor = "multi_thread")]
async fn a_followed_token_that_hits_401_recovers_on_the_chosen_account() {
    set_secret(SECRET_VALUE);
    let (upstream, seen) = spawn_upstream(1, Duration::ZERO).await;
    let fake = Arc::new(follow::testing::FakeFollow::default());
    *fake.token.lock().unwrap() = Some("sk-ant-oat01-chosen-rotated".into());
    struct ChosenOnly;
    impl RecoveryAdapter for ChosenOnly {
        fn issue(&self, headers: &HeaderMap) -> Option<BoxFuture<'static, Option<HeaderValue>>> {
            (headers.get(header::AUTHORIZATION)?.as_bytes() == b"Bearer sk-ant-oat01-chosen-rotated")
                .then(|| -> BoxFuture<'static, Option<HeaderValue>> { Box::pin(async { Some(HeaderValue::from_static("Bearer new-managed")) }) })
        }
    }
    let (app_port, _app) =
        spawn_app_following(ConvStore::default(), Arc::new(ChosenOnly), Arc::new(Hits::default()), Some(fake)).await;
    let (link, dir) = link_dir(&upstream);
    announce(&dir, app_port);
    let relay = relay_on(link, Duration::from_secs(2));
    let response = send_marked(relay.port(), "Bearer sk-ant-oat01-departed", follow::STORE_WORKBENCH).await;
    assert_eq!(response.status(), 200);
    assert_eq!(*seen.lock().unwrap(), vec!["Bearer sk-ant-oat01-chosen-rotated".to_string(), "Bearer new-managed".to_string()]);
    let _ = std::fs::remove_dir_all(dir);
}

/// 판 갈아타기: 그만 받기로 한 중계는 흐르던 응답을 끝까지 보낸 뒤 끝난다.
#[tokio::test(flavor = "multi_thread")]
async fn drain_lets_a_running_stream_finish() {
    set_secret(SECRET_VALUE);
    let (upstream, _) = spawn_upstream(10, Duration::from_millis(40)).await;
    let (link, dir) = link_dir(&upstream);
    let relay = Arc::new(relay_on(link, Duration::from_millis(100)));
    let mut response = send(relay.port(), "Bearer test").await;
    let first = response.chunk().await.unwrap().unwrap();
    let draining = relay.clone();
    let drained = tokio::task::spawn_blocking(move || draining.drain(Duration::from_secs(5)));
    let mut got = String::from_utf8_lossy(&first).to_string();
    while let Some(chunk) = response.chunk().await.unwrap() {
        got.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(got.contains("c9.") && got.contains("message_stop"), "{got}");
    assert!(drained.await.unwrap(), "흐르던 응답이 끝나면 중계도 끝나야 한다");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_a_loopback_upstream_overrides_the_api() {
    assert!(loopback_http("http://127.0.0.1:9/x"));
    assert!(loopback_http("http://localhost:9"));
    assert!(loopback_http("http://[::1]:9"));
    assert!(!loopback_http("http://127.0.0.1.evil.example:9"));
    assert!(!loopback_http("https://127.0.0.1:9"));
    assert!(!loopback_http("http://10.0.0.1:9"));
}
