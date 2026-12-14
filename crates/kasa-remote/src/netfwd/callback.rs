use std::convert::Infallible;
use std::io;
use std::sync::atomic::AtomicBool;

use axum::body::Body;
use axum::http::{header, Method, Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio::task::JoinSet;

use super::*;

pub(super) const LIFETIME: Duration = Duration::from_secs(180);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Callback {
    pub(super) port: u16,
    ip: Option<IpAddr>,
    host: String,
    path: String,
    tls: bool,
}

pub(super) fn parse(raw: &str) -> Option<Callback> {
    let outer = reqwest::Url::parse(raw).ok()?;
    if !matches!(outer.scheme(), "http" | "https") || is_loopback_host(&outer) {
        return None;
    }
    outer.query_pairs().find_map(|(key, value)| {
        if !matches!(key.as_ref(), "redirect_uri" | "redirect_url" | "callback" | "oauth_callback") {
            return None;
        }
        let (url, port) = loopback_url(&value)?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let host = url.host_str()?;
        Some(Callback {
            port,
            ip: host.trim_matches(['[', ']']).parse().ok(),
            host: host.to_owned(),
            path: url.path().to_owned(),
            tls: url.scheme() == "https",
        })
    })
}

pub(super) async fn open(target: Target, callback: Callback, lifetime: Duration) -> Result<(), String> {
    let port = callback.port;
    let _gate = open_gate().lock().await;
    let mut list = forwards().lock().map_err(|_| "끌어오기 목록이 잠겼어요".to_string())?;
    if let Some(existing) = list.get(&port) {
        if existing.callback.as_ref() == Some(&callback) && same_base(&existing.target.base, &target.base) {
            return Ok(());
        }
        return Err(format!("이 기기 {port} 포트는 이미 다른 끌어오기가 쓰고 있어요"));
    }
    if list.len() >= MAX_FORWARDS {
        return Err(format!("끌어오기가 {MAX_FORWARDS}개예요 — net stop 으로 닫고 다시"));
    }

    // The CLI may start listening after it launches the browser. A preflight TCP
    // connection could also consume a slot on a server that only accepts once.
    let bound = match callback.ip {
        Some(ip) => bind_exact(ip, port),
        None => bind_local(port, true),
    }?;
    let (first, second) = bound;
    let first = adopt_listener(first).map_err(|e| format!("이 기기 {port} 포트를 열지 못했어요: {e}"))?;
    let second = second.map(adopt_listener).transpose().map_err(|e| format!("이 기기 {port} 포트를 열지 못했어요: {e}"))?;
    let v6 = first.local_addr().is_ok_and(|a| a.is_ipv6()) || second.is_some();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let active = Arc::new(AtomicUsize::new(0));
    let total = Arc::new(AtomicU64::new(0));
    let relay = Arc::new(Relay {
        target: target.clone(),
        callback: callback.clone(),
        claimed: AtomicBool::new(false),
        active: active.clone(),
        total: total.clone(),
    });
    let listener = tokio::spawn(serve(first, second, relay, stopped, lifetime));
    list.insert(port, Forward {
        target, local: port, v6, by: "oauth", callback: Some(callback), active, total, stop,
        listeners: vec![listener],
    });
    Ok(())
}

fn bind_exact(ip: IpAddr, port: u16) -> Result<(std::net::TcpListener, Option<std::net::TcpListener>), String> {
    let addr = SocketAddr::from((ip, port));
    // macOS may let a specific address shadow an existing wildcard listener.
    if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
        return Err(format!("이 기기 {port} 포트를 이미 누가 쓰고 있어요"));
    }
    std::net::TcpListener::bind(addr).map(|listener| (listener, None))
        .map_err(|e| format!("이 기기 {port} 포트를 열지 못했어요: {e}"))
}

fn adopt_listener(listener: std::net::TcpListener) -> io::Result<TcpListener> {
    listener.set_nonblocking(true)?;
    TcpListener::from_std(listener)
}

struct Relay {
    target: Target,
    callback: Callback,
    claimed: AtomicBool,
    active: Arc<AtomicUsize>,
    total: Arc<AtomicU64>,
}

impl Relay {
    async fn dial(&self) -> Result<Dialed, String> {
        dial_loopback(&self.target.current_base(), self.callback.port, self.callback.ip).await
    }

    async fn exchange(&self, mut request: Request<Incoming>) -> Result<Response<Body>, String> {
        let ws = self.dial().await?;
        let (client, bridge) = tokio::io::duplex(64 * 1024);
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(client))
            .await.map_err(|e| e.to_string())?;
        let (rd, wr) = tokio::io::split(bridge);
        tokio::spawn(async move {
            tokio::select! {
                _ = carry_dialed(rd, wr, ws) => {}
                _ = connection => {}
            }
        });
        // Keep the transport alive through the complete response, even when the
        // origin's default is HTTP keep-alive.
        request.headers_mut().insert(header::CONNECTION, header::HeaderValue::from_static("close"));
        sender.send_request(request).await.map(|res| res.map(Body::new)).map_err(|e| e.to_string())
    }

    async fn connection(&self, tcp: TcpStream) -> bool {
        self.active.fetch_add(1, Ordering::Relaxed);
        let _active = Counted(self.active.clone());
        let _ = tcp.set_nodelay(true);
        if self.callback.tls {
            // TLS remains end-to-end. An empty speculative connection cannot
            // spend the callback, and the deadline bounds a TLS keep-alive.
            if !tcp.peek(&mut [0]).await.is_ok_and(|n| n > 0) || self.claimed.swap(true, Ordering::AcqRel) {
                return false;
            }
            if let Ok(ws) = self.dial().await {
                let (rd, wr) = tcp.into_split();
                carry_dialed(rd, wr, ws).await;
            }
            return true;
        }
        let handled = AtomicBool::new(false);
        let service = hyper::service::service_fn(|request: Request<Incoming>| async {
            let host_matches = request.headers().get(header::HOST)
                .and_then(|host| host.to_str().ok())
                .and_then(|host| host.parse::<axum::http::uri::Authority>().ok())
                .is_some_and(|host| host.host().eq_ignore_ascii_case(&self.callback.host)
                    && host.port_u16().unwrap_or(80) == self.callback.port);
            let response = if !host_matches || request.uri().authority().is_some()
                || !matches!(*request.method(), Method::GET | Method::POST)
                || request.uri().path() != self.callback.path
            {
                reply(StatusCode::NOT_FOUND, "OAuth callback path not found".to_string())
            } else if self.claimed.swap(true, Ordering::AcqRel) {
                reply(StatusCode::GONE, "OAuth callback already received".to_string())
            } else {
                handled.store(true, Ordering::Relaxed);
                match self.exchange(request).await {
                    Ok(response) => response,
                    Err(error) => reply(StatusCode::BAD_GATEWAY, error),
                }
            };
            Ok::<_, Infallible>(response)
        });
        let _ = hyper::server::conn::http1::Builder::new().keep_alive(false)
            .serve_connection(TokioIo::new(tcp), service).await;
        handled.load(Ordering::Relaxed)
    }
}

fn reply(status: StatusCode, text: String) -> Response<Body> {
    (status, text).into_response()
}

async fn serve(
    first: TcpListener,
    second: Option<TcpListener>,
    relay: Arc<Relay>,
    mut stop: tokio::sync::watch::Receiver<bool>,
    lifetime: Duration,
) {
    let accept = || async {
        match &second {
            Some(second) => tokio::select! {
                stream = first.accept() => stream,
                stream = second.accept() => stream,
            },
            None => first.accept().await,
        }
    };
    let mut connections = JoinSet::new();
    let deadline = tokio::time::sleep(lifetime);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            _ = stop.changed() => break,
            Some(done) = connections.join_next(), if !connections.is_empty() => {
                if matches!(done, Ok(true)) {
                    break;
                }
            }
            Ok((tcp, _)) = accept(), if connections.len() < MAX_FORWARDS => {
                relay.total.fetch_add(1, Ordering::Relaxed);
                let relay = relay.clone();
                connections.spawn(async move { relay.connection(tcp).await });
            }
        }
    }
    drop(first);
    drop(second);
    connections.shutdown().await;
    let mut list = forwards().lock().unwrap_or_else(|e| e.into_inner());
    let port = relay.callback.port;
    // A manual stop may already have removed this entry and another open taken its number.
    if list.get(&port).is_some_and(|forward| Arc::ptr_eq(&forward.active, &relay.active)) {
        list.remove(&port);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_only_callback_parameters_and_keeps_direct_loopback_routing() {
        for key in ["redirect_uri", "redirect_url", "callback", "oauth_callback", "redirect%5Furi"] {
            let url = format!("https://example.invalid/auth?{key}=http%3A%2F%2Flocalhost%3A1455%2Fcall%2520back%3Fx%3Da%252Bb");
            let callback = parse(&url).unwrap();
            assert_eq!(callback.port, 1455);
            assert_eq!(callback.path, "/call%20back");
        }
        let ipv6 = parse("https://example.invalid/auth?callback=http%3A%2F%2F%5B%3A%3A1%5D%3A3456%2F").unwrap();
        assert_eq!(ipv6.ip, Some(Ipv6Addr::LOCALHOST.into()));
        assert_eq!(ipv6.port, 3456);
        assert_eq!(parse("https://example.invalid/auth?callback=https://localhost/callback").unwrap().port, 443);
        for url in [
            "https://example.invalid/auth?state=http://localhost:1455/callback",
            "https://example.invalid/auth?callback=http://localhost.example:1455/callback",
            "https://example.invalid/auth?callback=http://u:p@localhost:1455/callback",
            "https://example.invalid/auth?callback=http://localhost:0/callback",
            "https://example.invalid/auth#callback=http://localhost:1455/callback",
            "http://localhost:5173/?callback=http://localhost:1455/callback",
        ] {
            assert!(parse(url).is_none(), "{url}");
        }
        let direct = loopback_url("http://localhost:5173/?callback=http://localhost:1455/callback").unwrap();
        assert_eq!(direct.1, 5173);
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port()
    }

    fn login_url(port: u16) -> String {
        format!("https://example.invalid/auth?redirect_uri=http%3A%2F%2Flocalhost%3A{port}%2Fcallback&state=A%2BB")
    }

    async fn wait_closed(port: u16) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while forwards().lock().unwrap().contains_key(&port) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }).await.expect("callback listener did not close");
    }

    #[tokio::test]
    async fn http_callback_waits_for_the_request_and_the_complete_response() {
        let origin = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let origin_port = origin.local_addr().unwrap().port();
        let port = free_port();
        let original = login_url(port);
        // Both endpoints are on the test machine, so map the remote end to a second port.
        let app = axum::Router::new().route("/net/tcp", axum::routing::get(move |mut request: axum::extract::Request| async move {
            assert_eq!(port_param(request.uri().query()), Some(port));
            *request.uri_mut() = format!("/net/tcp?port={origin_port}").parse().unwrap();
            tcp_ws_handler(request).await
        }));
        let transport = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let base = format!("http://{}", transport.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(transport, app).await.unwrap() });

        assert_eq!(show_from_base(&base, &original).await.unwrap().unwrap(), original);
        assert_eq!(show_from_base(&base, &original).await.unwrap().unwrap(), original);
        let idle = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap();
        let wrong_path = client.get(format!("http://localhost:{port}/favicon.ico")).send().await.unwrap();
        assert_eq!(wrong_path.status(), StatusCode::NOT_FOUND);
        assert!(tokio::time::timeout(Duration::from_millis(30), origin.accept()).await.is_err());

        let (release, body_ready) = tokio::sync::oneshot::channel();
        let source = tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let (tcp, _) = origin.accept().await.unwrap();
            let mut tcp = tokio::io::BufReader::new(tcp);
            let mut line = String::new();
            tcp.read_line(&mut line).await.unwrap();
            assert_eq!(line, "GET /callback?code=fake%2Bcode HTTP/1.1\r\n");
            while line != "\r\n" {
                line.clear();
                assert_ne!(tcp.read_line(&mut line).await.unwrap(), 0);
            }
            tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\nhello ").await.unwrap();
            body_ready.await.unwrap();
            tcp.write_all(b"world!").await.unwrap();
        });
        let mut response = client.get(format!("http://localhost:{port}/callback?code=fake%2Bcode")).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(&response.chunk().await.unwrap().unwrap()[..], b"hello ");
        assert!(forwards().lock().unwrap().contains_key(&port));
        release.send(()).unwrap();
        assert_eq!(response.text().await.unwrap(), "world!");
        source.await.unwrap();
        wait_closed(port).await;
        drop(idle);
    }

    #[tokio::test]
    async fn refuses_a_busy_callback_port_and_expires_an_unused_one() {
        let busy = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = busy.local_addr().unwrap().port();
        let base = "http://127.0.0.1:1";
        let error = show_from_base(base, &login_url(port)).await.unwrap().unwrap_err();
        assert!(error.contains(&port.to_string()) && error.contains("이미"), "{error}");
        assert!(!forwards().lock().unwrap().contains_key(&port));
        drop(busy);

        let cb = parse(&login_url(port)).unwrap();
        let target = Target { label: "test".into(), machine: None, base: base.into(), port };
        open(target, cb, Duration::from_millis(30)).await.unwrap();
        wait_closed(port).await;
    }
}
