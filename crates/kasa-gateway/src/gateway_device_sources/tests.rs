use super::super::tests::{account_gate, desktop_hello, fake_uplink_at, post, spawn_relay, SLUG};
use super::*;
use serde_json::{json, Value};
use std::net::SocketAddr;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as TM;

const ALLOWED: &str = "198.51.100.10";
const ALLOWED_TOO: &str = "198.51.100.20";
const ELSEWHERE: &str = "203.0.113.66";

struct Rig {
    gate: Gate,
    addr: SocketAddr,
    dir: PathBuf,
    rules: PathBuf,
    fixed: (String, String),
    other: String,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    async fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kasatest-device-sources-{}", uuid::Uuid::new_v4()));
        let rules = dir.join("device-sources.json");
        let mut gate = account_gate(&dir);
        gate.sources = Arc::new(Sources::open(Some(rules.clone())));
        let addr = spawn_relay(gate.clone()).await;
        let login = |machine: &'static str| async move {
            let v = post(addr, "/relay/login", None, json!({"account":"tester","password":"correct horse","machine_id":machine})).await.1;
            (v["device_id"].as_str().unwrap().to_string(), v["token"].as_str().unwrap().to_string())
        };
        let fixed = login("fixed-desk-1").await;
        let other = login("other-desk-1").await.1;
        Self { gate, addr, dir, rules, fixed, other }
    }

    fn allow(&self, ips: &[&str]) {
        std::fs::write(&self.rules, json!({ self.fixed.0.as_str(): ips }).to_string()).unwrap();
        self.gate.recheck_sources();
    }

    async fn get(&self, path: &str, token: &str, from: Option<&str>) -> (u16, Value) {
        let mut request = reqwest::Client::new().get(format!("http://{}{path}", self.addr)).header("authorization", format!("Bearer {token}"));
        if let Some(from) = from {
            request = request.header("cf-connecting-ip", from);
        }
        let reply = request.send().await.unwrap();
        (reply.status().as_u16(), reply.json().await.unwrap_or_default())
    }

    async fn socket(&self, path: &str, protocols: Option<String>, from: &str) -> Result<Socket, u16> {
        let mut request = format!("ws://{}{path}", self.addr).into_client_request().unwrap();
        request.headers_mut().insert("cf-connecting-ip", from.parse().unwrap());
        if let Some(protocols) = protocols {
            request.headers_mut().insert(header::SEC_WEBSOCKET_PROTOCOL, protocols.parse().unwrap());
        }
        match tokio_tungstenite::connect_async(request).await {
            Ok((ws, _)) => Ok(ws),
            Err(tokio_tungstenite::tungstenite::Error::Http(reply)) => Err(reply.status().as_u16()),
            Err(e) => panic!("{e}"),
        }
    }

    /// 업링크를 붙이고 관문의 첫 답을 준다.
    async fn uplink(&self, hello: Value, from: &str) -> (Socket, Value) {
        let mut ws = self.socket("/relay/uplink", None, from).await.unwrap();
        ws.send(TM::Text(hello.to_string().into())).await.unwrap();
        let first = next_json(&mut ws).await.unwrap();
        (ws, first)
    }

    fn hello(&self) -> Value {
        desktop_hello("fixed-desk-1", &self.fixed.1)
    }
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn next_json(ws: &mut Socket) -> Option<Value> {
    loop {
        match tokio::time::timeout(Duration::from_secs(3), ws.next()).await.ok()?? {
            Ok(TM::Text(text)) => return serde_json::from_str(&text).ok(),
            Ok(TM::Ping(_) | TM::Pong(_)) => continue,
            _ => return None,
        }
    }
}

#[tokio::test]
async fn without_settings_every_source_still_works() {
    let rig = Rig::new().await;
    for from in [None, Some(ELSEWHERE), Some("not-an-ip")] {
        assert_eq!(rig.get("/relay/whoami", &rig.fixed.1, from).await.0, 200, "{from:?}");
    }
    assert_eq!(rig.uplink(rig.hello(), ELSEWHERE).await.1["t"], "ok");
    let unset = Sources::open(None);
    assert!(!unset.reload() && !unset.active());
}

#[tokio::test]
async fn header_tokens_pass_only_from_the_allowed_sources() {
    let rig = Rig::new().await;
    rig.allow(&[ALLOWED, ALLOWED_TOO]);
    let paths = ["/relay/whoami", "/relay/devices", "/relay/account-sync", "/relay/agent-accounts", "/relay/login-vault",
        "/relay/login-vault/escrow", "/relay/browser-sync", "/relay/account-machines", "/relay/account/term/panes", "/relay/agent-chains"];
    for path in paths {
        for from in [Some(ELSEWHERE), Some(""), Some("198.51.100.1"), Some("198.51.100.10, 203.0.113.66"), None] {
            let (status, body) = rig.get(path, &rig.fixed.1, from).await;
            assert_eq!((status, body["error"].as_str()), (503, Some(REFUSED)), "{path} {from:?}");
        }
        for from in [ALLOWED, ALLOWED_TOO, "::ffff:198.51.100.10"] {
            let (_, body) = rig.get(path, &rig.fixed.1, Some(from)).await;
            assert_ne!(body["error"], REFUSED, "{path} {from}");
        }
        assert_ne!(rig.get(path, &rig.other, Some(ELSEWHERE)).await.1["error"], REFUSED, "정해 두지 않은 기기는 어디서나 쓴다");
    }
    assert_eq!(rig.get("/relay/whoami", &format!("  {} ", rig.fixed.1), Some(ELSEWHERE)).await.0, 503, "빈칸을 끼운 토큰");
    let (status, _) = post(rig.addr, "/relay/logout", Some(&rig.fixed.1), json!({})).await;
    assert_eq!(status, 503, "쓰기도 막는다");
    assert_eq!(rig.get("/relay/whoami", &rig.fixed.1, Some(ALLOWED)).await.0, 200, "거절이 기기를 폐기하지 않는다");
    assert_eq!(rig.get("/relay/whoami", "kdt_unknown", Some(ELSEWHERE)).await.0, 401, "모르는 토큰은 전처럼 401");
}

#[tokio::test]
async fn uplink_and_socket_tokens_pass_only_from_the_allowed_sources() {
    let rig = Rig::new().await;
    rig.allow(&[ALLOWED, ALLOWED_TOO]);
    assert_eq!(rig.uplink(rig.hello(), ELSEWHERE).await.1["error"], REFUSED);
    for from in [ALLOWED, ALLOWED_TOO] {
        assert_eq!(rig.uplink(rig.hello(), from).await.1["account"], "tester", "{from}");
    }
    assert_eq!(rig.uplink(desktop_hello("other-desk-1", &rig.other), ELSEWHERE).await.1["account"], "tester");
    let mut anonymous = rig.hello();
    anonymous.as_object_mut().unwrap().remove("device_token");
    let (mut ws, first) = rig.uplink(anonymous, ELSEWHERE).await;
    assert_eq!((first["t"].as_str(), first["account"].as_str()), (Some("ok"), None), "토큰 없는 앱은 전처럼 붙는다");
    // 토큰 없이 붙은 뒤 토큰을 내밀어도 그 연결에 계정이 생기지 않는다.
    ws.send(TM::Text(rig.hello().to_string().into())).await.unwrap();
    next_json(&mut ws).await.unwrap();
    assert!(rig.gate.live.lock().unwrap().values().all(|(_, up)| up.source.0 != ELSEWHERE.parse().ok()
        || up.device_id.as_deref() != Some(rig.fixed.0.as_str())));

    let protocols = |token: &str| Some(format!("kasa-relay-account, kasa-auth.{token}"));
    assert_eq!(rig.socket("/relay/account/term/ws", protocols(&rig.fixed.1), ELSEWHERE).await.err(), Some(503));
    let allowed = rig.socket("/relay/account/term/ws", protocols(&rig.fixed.1), ALLOWED).await.err();
    assert_ne!(allowed, Some(401), "허용한 곳에서는 토큰이 통한다");
}

#[tokio::test]
async fn a_changed_file_rechecks_live_connections_without_signing_the_device_out() {
    let rig = Rig::new().await;
    let _hub = fake_uplink_at(rig.addr, {
        let mut hello = desktop_hello("other-desk-1", &rig.other);
        hello["slugs"] = json!([SLUG]);
        hello["owner_slug"] = SLUG.into();
        hello
    }, |id, open, out| {
        if open["ws"] == true {
            let _ = out.send(encode(HEAD, id, br#"{"status":101}"#));
            let _ = out.send(encode(WS_TEXT, id, br#"{"t":"ready"}"#));
        }
    }).await;
    let (mut away, first) = rig.uplink(rig.hello(), ELSEWHERE).await;
    assert_eq!(first["t"], "ok");
    let (mut home, first) = rig.uplink(rig.hello(), ALLOWED_TOO).await;
    assert_eq!(first["t"], "ok");
    let watch = |from| rig.socket("/relay/account/term/ws", Some(format!("kasa-relay-account, kasa-auth.{}", rig.fixed.1)), from);
    let (mut outside, mut own) = (watch(ELSEWHERE).await.unwrap(), watch(ALLOWED).await.unwrap());
    assert_eq!(next_json(&mut outside).await.unwrap()["t"], "ready");
    assert_eq!(next_json(&mut own).await.unwrap()["t"], "ready");

    rig.allow(&[ALLOWED, ALLOWED_TOO]);
    let why = next_json(&mut away).await.expect("붙어 있던 낯선 연결이 남았다");
    assert_eq!((why["t"].as_str(), why["error"].as_str()), (Some("err"), Some(REFUSED)), "device_revoked 면 앱이 로그아웃한다");
    let closed = tokio::time::timeout(Duration::from_secs(2), outside.next()).await.expect("붙어 있던 낯선 화면 소켓이 남았다");
    assert!(matches!(closed, None | Some(Ok(TM::Close(_)) | Err(_))), "{closed:?}");
    for (name, ws) in [("업링크", &mut home), ("화면", &mut own)] {
        let quiet = tokio::time::timeout(Duration::from_millis(400), ws.next()).await;
        assert!(!matches!(quiet, Ok(None | Some(Ok(TM::Close(_)) | Err(_)))), "허용한 {name} 연결이 끊겼다");
    }

    std::fs::remove_file(&rig.rules).unwrap();
    rig.gate.recheck_sources();
    assert_eq!(rig.uplink(rig.hello(), ELSEWHERE).await.1["t"], "ok", "파일을 치우면 바로 예전대로다");
    assert_eq!(rig.get("/relay/whoami", &rig.fixed.1, Some(ELSEWHERE)).await.0, 200);
}

#[tokio::test]
async fn revoking_a_limited_device_still_says_revoked() {
    let rig = Rig::new().await;
    rig.allow(&[ALLOWED]);
    let (mut ws, first) = rig.uplink(rig.hello(), ALLOWED).await;
    assert_eq!(first["t"], "ok");
    rig.gate.revoke(&rig.fixed.0).unwrap();
    assert_eq!(next_json(&mut ws).await.unwrap()["error"], "device_revoked");
    assert_eq!(rig.get("/relay/whoami", &rig.fixed.1, Some(ALLOWED)).await.0, 401);
}

#[tokio::test]
async fn the_watcher_applies_the_file_by_itself() {
    let rig = Rig::new().await;
    rig.gate.watch_sources();
    std::fs::write(&rig.rules, json!({ rig.fixed.0.as_str(): [ALLOWED] }).to_string()).unwrap();
    let applied = tokio::time::timeout(RECHECK * 3, async {
        while rig.get("/relay/whoami", &rig.fixed.1, Some(ELSEWHERE)).await.0 != 503 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    applied.await.expect("파일을 바꿔도 규칙이 안 바뀌었다");
}

#[test]
fn a_broken_file_keeps_the_last_rules() {
    let dir = std::env::temp_dir().join(format!("kasatest-device-sources-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rules.json");
    std::fs::write(&path, r#"{"dev_a": ["198.51.100.10"]}"#).unwrap();
    let sources = Sources::open(Some(path.clone()));
    let elsewhere = Source(ELSEWHERE.parse().ok());
    for broken in ["", "{", r#"{"dev_a": []}"#, r#"{"dev_a": ["not-an-ip"]}"#, r#"{"desk": ["198.51.100.10"]}"#, r#"["dev_a"]"#] {
        std::fs::write(&path, broken).unwrap();
        assert!(!sources.reload(), "{broken}");
        assert!(sources.blocks("dev_a", elsewhere) && !sources.blocks("dev_a", Source(ALLOWED.parse().ok())), "{broken}");
        assert!(!sources.blocks("dev_b", elsewhere));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_file_that_could_not_be_read_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("kasatest-device-sources-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rules.json");
    std::fs::write(&path, r#"{"dev_a": ["198.51.100.10"]}"#).unwrap();
    let mode = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let sources = Sources::open(Some(path.clone()));
    assert!(!sources.active() && sources.loaded.lock().unwrap().trouble.is_some(), "못 읽은 것이 남아야 한다");
    mode(0o600);
    // 권한만 고치면 수정 시각과 크기는 그대로다.
    assert!(sources.reload(), "한 번 못 읽었다고 다시 안 읽었다");
    assert!(sources.blocks("dev_a", Source(ELSEWHERE.parse().ok())) && sources.loaded.lock().unwrap().trouble.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_rule_for_a_device_that_is_gone_is_reported() {
    let rig = Rig::new().await;
    assert!(rig.gate.stale_rules().is_empty());
    rig.allow(&[ALLOWED]);
    assert!(rig.gate.stale_rules().is_empty(), "살아 있는 기기");
    std::fs::write(&rig.rules, json!({ rig.fixed.0.as_str(): [ALLOWED], "dev_typo": [ALLOWED] }).to_string()).unwrap();
    rig.gate.recheck_sources();
    assert_eq!(rig.gate.stale_rules(), ["dev_typo"]);
    rig.gate.revoke(&rig.fixed.0).unwrap();
    assert_eq!(rig.gate.stale_rules().len(), 2, "폐기된 기기의 규칙도 헛돈다");
}
