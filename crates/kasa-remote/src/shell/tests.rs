use super::*;
use kasa_socket::shell_wire::From;

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn host() -> String {
    let app = axum::Router::new().route("/shell/run", axum::routing::get(run_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn begin(base: &str, what: What, cwd: Option<&Path>) -> Socket {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/shell/run", crate::netfwd::ws_base(base))).await.unwrap();
    let start = Start { what, cwd: cwd.map(|p| p.to_string_lossy().into_owned()), from: From::default() };
    ws.send(WsMessage::Text(serde_json::to_string(&start).unwrap().into())).await.unwrap();
    ws
}

async fn say(ws: &mut Socket, which: u8, body: &[u8]) {
    ws.send(WsMessage::Binary([&[which], body].concat().into())).await.unwrap();
}

struct Seen {
    out: Vec<u8>,
    err: String,
    end: std::result::Result<Value, String>,
}

async fn finish(ws: &mut Socket) -> Seen {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    loop {
        let message = tokio::time::timeout(Duration::from_secs(20), ws.next()).await.expect("끝이 안 왔다").expect("끊겼다").unwrap();
        let WsMessage::Binary(b) = message else { continue };
        match b[0] {
            kind::STDOUT => out.extend_from_slice(&b[1..]),
            kind::STDERR => err.extend_from_slice(&b[1..]),
            kind::EXIT => return Seen { out, err: String::from_utf8(err).unwrap(), end: Ok(serde_json::from_slice(&b[1..]).unwrap()) },
            kind::ERROR => return Seen { out, err: String::from_utf8(err).unwrap(), end: Err(String::from_utf8(b[1..].to_vec()).unwrap()) },
            other => panic!("모르는 틀 {other}"),
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kasa-shell-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[cfg(unix)]
#[tokio::test]
async fn output_error_input_and_exit_code_come_back_apart() {
    let base = host().await;
    let mut ws = begin(&base, What::Line("cat; echo bad >&2; exit 7".into()), None).await;
    say(&mut ws, kind::STDIN, "가나\n".as_bytes()).await;
    say(&mut ws, kind::STDIN, b"last").await;
    say(&mut ws, kind::EOF, &[]).await;
    let seen = finish(&mut ws).await;
    assert_eq!((String::from_utf8(seen.out).unwrap().as_str(), seen.end.unwrap()["code"].as_i64()), ("가나\nlast", Some(7)));
    assert!(seen.err.ends_with("bad\n"), "{}", seen.err);
}

#[cfg(unix)]
#[tokio::test]
async fn words_reach_the_program_unsplit_and_unexpanded() {
    let base = host().await;
    let words = ["printf", "[%s]", "두 낱말", "$HOME", "a'b", "*", ""].map(String::from).to_vec();
    let mut ws = begin(&base, What::Words(words), None).await;
    say(&mut ws, kind::EOF, &[]).await;
    assert_eq!(String::from_utf8(finish(&mut ws).await.out).unwrap(), "[두 낱말][$HOME][a'b][*][]");
}

/// 앱이 물려받은 열쇠와 칸 표지가 명령에 새지 않고, 폴더는 부른 대로다.
#[cfg(unix)]
#[tokio::test]
async fn a_command_starts_in_its_folder_without_the_apps_environment() {
    std::env::set_var("KASATERM_SHELL_TEST_LEAK", "secret");
    let (base, dir) = (host().await, scratch("cwd"));
    let mut ws = begin(&base, What::Line("pwd; env | grep -c KASATERM_SHELL_TEST_LEAK".into()), Some(&dir)).await;
    let seen = finish(&mut ws).await;
    assert_eq!(String::from_utf8(seen.out).unwrap(), format!("{}\n0\n", dir.display()));
    let mut ws = begin(&base, What::Line("pwd".into()), Some(Path::new("/없는/폴더"))).await;
    assert!(finish(&mut ws).await.end.unwrap_err().contains("폴더가 없어요"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 뒤에 남긴 일이 출력을 쥐고 있어도 끝나고, 그 일은 계속 돈다.
#[cfg(unix)]
#[tokio::test]
async fn a_job_left_behind_does_not_hold_the_answer() {
    let (base, dir) = (host().await, scratch("behind"));
    let mark = dir.join("mark");
    let began = std::time::Instant::now();
    let mut ws = begin(&base, What::Line(format!("(sleep 2; touch '{}') & echo ok", mark.display())), None).await;
    let seen = finish(&mut ws).await;
    assert_eq!((seen.out.as_slice(), seen.end.unwrap()["code"].as_i64()), (&b"ok\n"[..], Some(0)));
    assert!(began.elapsed() < Duration::from_millis(1900), "{:?}", began.elapsed());
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(mark.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 부른 쪽이 끊기면(Ctrl-C) 셸이 띄운 것까지 함께 멈춘다.
#[cfg(unix)]
#[tokio::test]
async fn hanging_up_stops_the_whole_command() {
    let (base, dir) = (host().await, scratch("hangup"));
    let mark = dir.join("mark");
    let mut ws = begin(&base, What::Line(format!("echo up; sh -c 'sleep 2; touch {}'; echo never", mark.display())), None).await;
    loop {
        if let Some(Ok(WsMessage::Binary(b))) = ws.next().await { if b[0] == kind::STDOUT { break; } }
    }
    drop(ws);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(!mark.exists(), "끊긴 뒤에도 돌았다");
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn a_folder_goes_over_whole_and_never_lands_on_another_by_surprise() {
    let (base, from, to) = (host().await, scratch("from"), scratch("to"));
    std::fs::create_dir_all(from.join("결과/안")).unwrap();
    std::fs::write(from.join("결과/안/a.txt"), "one").unwrap();
    std::fs::write(from.join("결과/b.txt"), "two").unwrap();

    let mut ws = begin(&base, What::Pack { paths: vec![from.join("결과").to_string_lossy().into_owned()] }, None).await;
    let packed = finish(&mut ws).await;
    assert_eq!(packed.end.unwrap()["code"], 0);

    let unpack = |merge| What::Unpack { dest: to.to_string_lossy().into_owned(), names: vec!["결과".into()], merge };
    let mut ws = begin(&base, unpack(false), None).await;
    say(&mut ws, kind::STDIN, &packed.out).await;
    say(&mut ws, kind::EOF, &[]).await;
    assert_eq!(finish(&mut ws).await.end.unwrap()["path"], to.to_string_lossy().as_ref());
    assert_eq!(std::fs::read_to_string(to.join("결과/안/a.txt")).unwrap(), "one");

    std::fs::write(to.join("결과/내것.txt"), "keep").unwrap();
    let mut ws = begin(&base, unpack(false), None).await;
    assert!(finish(&mut ws).await.end.unwrap_err().contains("이미 있어요"));
    let mut ws = begin(&base, unpack(true), None).await;
    say(&mut ws, kind::STDIN, &packed.out).await;
    say(&mut ws, kind::EOF, &[]).await;
    assert_eq!(finish(&mut ws).await.end.unwrap()["code"], 0);
    assert_eq!(std::fs::read_to_string(to.join("결과/내것.txt")).unwrap(), "keep");

    // 도중에 깨진 것은 반쯤 온 폴더도, 임시 자리도 남기지 않는다.
    std::fs::remove_dir_all(to.join("결과")).unwrap();
    let mut ws = begin(&base, unpack(false), None).await;
    say(&mut ws, kind::STDIN, b"not a tar at all, just words that go on for a while").await;
    say(&mut ws, kind::EOF, &[]).await;
    assert!(finish(&mut ws).await.end.is_err());
    let mut ws = begin(&base, unpack(false), None).await;
    say(&mut ws, kind::STDIN, &packed.out).await;
    drop(ws);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);

    for bad in ["../밖", "..", ""] {
        let what = What::Unpack { dest: to.to_string_lossy().into_owned(), names: vec![bad.into()], merge: false };
        assert!(finish(&mut begin(&base, what, None).await).await.end.is_err(), "{bad:?}");
    }
    let _ = (std::fs::remove_dir_all(from), std::fs::remove_dir_all(to));
}

/// 앱이 연 문은 열쇠를 아는 첫 연결만 잇는다. 열쇠가 다르면 그 기기에 아무 명령도 가지 않는다.
#[cfg(unix)]
#[tokio::test]
async fn the_local_door_needs_its_key_and_carries_both_ways() {
    let base = host().await;
    let start = || Start { what: What::Line("cat; exit 3".into()), cwd: None, from: From::default() };
    let door = |key: &'static str| {
        let base = base.clone();
        async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let far = dial(&base).await.unwrap();
            let task = tokio::spawn(async move { bridge(listener.accept().await.unwrap().0, "0123456789abcdef", far, "시험", start()).await });
            let mut tcp = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            tcp.write_all(key.as_bytes()).await.unwrap();
            (tcp, task)
        }
    };
    let (_tcp, task) = door("fedcba9876543210").await;
    assert!(task.await.unwrap().is_err());

    let (mut tcp, task) = door("0123456789abcdef").await;
    tcp.write_all(&[kind::STDIN, 0, 0, 0, 2, b'h', b'i', kind::EOF, 0, 0, 0, 0]).await.unwrap();
    let mut all = Vec::new();
    tcp.read_to_end(&mut all).await.unwrap();
    task.await.unwrap().unwrap();
    assert_eq!(&all[..7], &[kind::STDOUT, 0, 0, 0, 2, b'h', b'i']);
    assert_eq!((all[7], &all[12..]), (kind::EXIT, &br#"{"code":3}"#[..]));
}

/// 못 닿은 것만 다른 길로 돌아설 수 있다. 그 기기가 거절한 것은 거절로 끝난다.
#[tokio::test]
async fn a_refusal_is_not_an_unreached_machine() {
    let answering = |status: axum::http::StatusCode| async move {
        let app = axum::Router::new().route("/shell/run", axum::routing::get(move || async move { status }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        dial(&base).await.map(|_| ()).unwrap_err()
    };
    use axum::http::StatusCode;
    for refused in [StatusCode::FORBIDDEN, StatusCode::TOO_MANY_REQUESTS] {
        assert!(matches!(answering(refused).await, NoWay::Refused(_)), "{refused}");
    }
    for unreached in [StatusCode::NOT_FOUND, StatusCode::BAD_GATEWAY] {
        assert!(matches!(answering(unreached).await, NoWay::Unreached(_)), "{unreached}");
    }
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert!(matches!(dial(&format!("http://{closed}")).await, Err(NoWay::Unreached(_))));
}

#[tokio::test]
async fn a_web_page_cannot_open_the_shell() {
    let base = host().await;
    let mut req = format!("{}/shell/run", crate::netfwd::ws_base(&base)).into_client_request().unwrap();
    req.headers_mut().insert("origin", "https://evil.example".parse().unwrap());
    match tokio_tungstenite::connect_async(req).await.unwrap_err() {
        tokio_tungstenite::tungstenite::Error::Http(r) => assert_eq!(r.status(), 403),
        other => panic!("{other}"),
    }
}
