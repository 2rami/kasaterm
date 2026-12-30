//! 이 컴퓨터 안의 진짜 카사넷 연결로 폰 노릇을 한다. 본 창구는 물은 것을 그대로 적어 두는 가짜다 — 막아야 할 물음이 거기까지 갔는지 본다.

use std::ops::Not as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::{Message as Near, WebSocketUpgrade};
use axum::routing::{get, post};
use kasa_net::door::{Door, Pipe, Receiver, Sender};
use serde_json::{json, Value};

use super::*;

#[derive(Clone, Default)]
struct Desk {
    panes: Arc<Mutex<Vec<Value>>>,
    heard: Arc<Mutex<Vec<String>>>,
}

fn row(id: &str, key: &str, window: u64) -> Value {
    json!({ "id": id, "surface_key": key, "window": window, "room_label": format!("방{window}"), "mirror_of": null, "closed": false, "tab_of": null, "harness": "claude" })
}

impl Desk {
    fn set(&self, rows: Vec<Value>) { *self.panes.lock().unwrap() = rows; }
    fn heard(&self) -> Vec<String> { self.heard.lock().unwrap().clone() }

    async fn start(rows: Vec<Value>) -> (Self, live::Desk) {
        let desk = Desk::default();
        desk.set(rows);
        let (panes, reads, sends, keys) = (desk.panes.clone(), desk.heard.clone(), desk.heard.clone(), desk.heard.clone());
        let app = axum::Router::new()
            .route("/term/panes", get(move || async move { axum::Json(Value::Array(panes.lock().unwrap().clone())) }))
            .route("/windows", get(|| async { axum::Json(json!({ "windows": [{ "idx": 0, "name": "방0", "panes": [{ "surface": "%1" }, { "surface": "%2" }] }] })) }))
            .route("/transcript-raw", get(move |uri: axum::http::Uri| async move { reads.lock().unwrap().push(uri.to_string()); "대화".repeat(30_000) }))
            .route("/term/chat-send", post(move |body: String| async move { sends.lock().unwrap().push(body); "{\"ok\":true}" }))
            .route("/term/ws", get(move |uri: axum::http::Uri, ws: WebSocketUpgrade| async move {
                keys.lock().unwrap().push(uri.to_string());
                ws.on_upgrade(move |mut ws| async move {
                    let _ = ws.send(Near::Text("{\"t\":\"size\",\"capabilities\":{\"viewport_latest\":1}}".into())).await;
                    while let Some(Ok(said)) = ws.recv().await {
                        match said {
                            Near::Text(t) => { keys.lock().unwrap().push(t.to_string()); let _ = ws.send(Near::Text("{\"t\":\"grid\"}".into())).await; }
                            Near::Binary(b) => keys.lock().unwrap().push(format!("키 {}", String::from_utf8_lossy(&b))),
                            _ => {}
                        }
                    }
                })
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (desk, live::Desk::new(&local).unwrap())
    }

    async fn share(&self, inside: &live::Desk, scope: Scope, anchor: &str) -> Open {
        let door = Door::open_here().await.unwrap();
        let share = Share::new(scope, anchor, "시오", 60, &self.panes.lock().unwrap(), &door.id()).unwrap();
        shares().insert(share.id.clone(), share.clone());
        let at = door.clone();
        tokio::spawn(live::keep(inside.clone(), share.clone(), door));
        Open { share, at }
    }
}

struct Open {
    share: Arc<Share>,
    at: Door,
}

impl std::ops::Deref for Open {
    type Target = Arc<Share>;
    fn deref(&self) -> &Arc<Share> { &self.share }
}

struct Phone {
    send: Sender,
    recv: Receiver,
    seal: lock::Sealer,
    open: lock::Opener,
    number: u8,
}

async fn dial(link: &Open, key: &[u8]) -> Result<Phone> {
    let (mut send, mut recv) = Pipe::dial(link.at.addr()).await?.split();
    let phone = lock::Phone::new();
    send.send(json!({ "v": 1, "session": b64(&phone.session_point), "device": b64(&phone.device_point) }).to_string().as_bytes()).await?;
    let keys: Value = serde_json::from_slice(&recv.recv(4096).await?)?;
    let point = |at: usize| lock::point(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(keys["keys"][at].as_str().unwrap_or_default())?);
    let (mut seal, open, number) = phone.agree(key, &link.place, &[point(0)?, point(1)?]);
    send.send(&seal.seal(json!({ "phone": "아이폰 · 사파리" }).to_string().into_bytes())?).await?;
    Ok(Phone { send, recv, seal, open, number })
}

impl Phone {
    async fn say(&mut self, kind: u8, at: u32, body: &[u8]) {
        let mut frame = vec![kind];
        frame.extend(at.to_be_bytes());
        frame.extend(body);
        self.send.send(&self.seal.seal(frame).unwrap()).await.unwrap();
    }

    /// 다음 말. 핑은 건너뛴다. 끊겼으면 없다.
    async fn hear(&mut self) -> Option<(u8, u32, Vec<u8>)> {
        loop {
            let Ok(Ok(sealed)) = tokio::time::timeout(Duration::from_secs(6), self.recv.recv(1 << 20)).await else { return None };
            let plain = self.open.open(sealed).unwrap();
            if plain[0] != 9 { return Some((plain[0], u32::from_be_bytes(plain[1..5].try_into().unwrap()), plain[5..].to_vec())); }
        }
    }

    async fn state(&mut self) -> Value {
        loop {
            let (kind, _, body) = self.hear().await.expect("상태를 못 받았다");
            if kind == 0 { return serde_json::from_slice(&body).unwrap(); }
        }
    }

    async fn ask(&mut self, at: u32, method: &str, path: &str, query: Value, body: &str) -> (u64, Vec<u8>) {
        let head = json!({ "method": method, "path": path, "query": query }).to_string();
        let mut asked = (head.len() as u32).to_be_bytes().to_vec();
        asked.extend(head.as_bytes());
        asked.extend(body.as_bytes());
        self.say(1, at, &asked).await;
        let (mut status, mut all) = (0, Vec::new());
        while let Some((kind, stream, body)) = self.hear().await {
            if stream != at { continue; }
            match kind {
                6 => status = serde_json::from_slice::<Value>(&body).unwrap()["status"].as_u64().unwrap(),
                7 => all.extend(body),
                8 => return (status, all),
                _ => {}
            }
        }
        panic!("답이 끝나지 않았다: {path}")
    }

    async fn seen(&mut self, at: u32) -> Vec<String> {
        let (status, body) = self.ask(at, "GET", "term/panes", json!({}), "").await;
        assert_eq!(status, 200);
        serde_json::from_slice::<Vec<Value>>(&body).unwrap().iter().map(|r| r["id"].as_str().unwrap().to_owned()).collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_pane_opens_at_once_and_shows_nothing_else() {
    let (desk, entry) = Desk::start(vec![row("%1", "a", 0), row("%2", "b", 0)]).await;
    let share = desk.share(&entry, Scope::Pane, "a").await;
    let mut phone = dial(&share, &share.key).await.unwrap();
    let state = phone.state().await;
    assert_eq!((state["state"].as_str(), state["allow"]["reply"].as_bool()), (Some("open"), Some(false)));
    assert_eq!(phone.seen(1).await, ["%1"]);
    let (status, body) = phone.ask(2, "GET", "transcript-raw", json!({ "surface": "%1", "offset": "0" }), "").await;
    assert_eq!((status, body.len()), (200, "대화".len() * 30_000));
    let (status, body) = phone.ask(3, "GET", "windows", json!({}), "").await;
    assert!(status == 200 && !String::from_utf8(body).unwrap().contains("%2"));
    let before = desk.heard().len();
    for (path, query) in [("transcript-raw", json!({ "surface": "%2" })), ("settings/values", json!({})), ("term/file", json!({ "path": "/etc/passwd" }))] {
        assert_eq!(phone.ask(4, "GET", path, query, "").await.0, 404, "{path}");
    }
    assert_eq!(phone.ask(5, "POST", "term/chat-send", json!({}), r#"{"surface":"%1","text":"rm"}"#).await.0, 404);
    assert_eq!(desk.heard().len(), before, "막아야 할 물음이 안쪽까지 갔다: {:?}", desk.heard());
    share.finish(Over::Closed);
    assert_eq!(phone.state().await["why"], "closed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_viewer_sees_the_screen_but_cannot_type_until_allowed() {
    let (desk, entry) = Desk::start(vec![row("%1", "a", 0), row("%2", "b", 0)]).await;
    let share = desk.share(&entry, Scope::Pane, "a").await;
    let mut phone = dial(&share, &share.key).await.unwrap();
    phone.state().await;
    phone.say(2, 7, json!({ "path": "term/ws", "query": { "pane": "%1", "own": "1", "cwd": "/" } }).to_string().as_bytes()).await;
    let (kind, at, body) = phone.hear().await.unwrap();
    assert!(kind == 3 && at == 7 && !String::from_utf8(body).unwrap().contains("viewport_latest"));
    assert!(desk.heard()[0].contains("surface_key=a") && !desk.heard()[0].contains("own") && !desk.heard()[0].contains("cwd"), "{:?}", desk.heard());
    phone.say(4, 7, b"rm -rf\r").await;
    phone.say(3, 7, br#"{"t":"resize","force":true,"cols":20,"rows":5}"#).await;
    phone.say(3, 7, br#"{"t":"history","rows":3}"#).await;
    phone.hear().await.unwrap();
    assert_eq!(desk.heard()[1..], [r#"{"t":"history","rows":3}"#]);
    permit(&share.id, Allow { reply: false, touch: true }).unwrap();
    assert_eq!(phone.state().await["allow"]["touch"], true);
    phone.say(4, 7, b"y").await;
    phone.say(3, 7, br#"{"t":"view","cols":3}"#).await;
    phone.hear().await.unwrap();
    assert_eq!(desk.heard()[2], "키 y");
    // 빈 칸 번호는 본 창구에서 새 셸을 띄운다 — 절대 넘어가면 안 된다.
    for query in [json!({}), json!({ "pane": "" }), json!({ "pane": "%2" })] {
        phone.say(2, 8, json!({ "path": "term/ws", "query": query }).to_string().as_bytes()).await;
        assert_eq!(phone.hear().await.map(|(kind, at, _)| (kind, at)), Some((5, 8)));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_computer_waits_for_the_matching_number() {
    let (desk, entry) = Desk::start(vec![row("%1", "a", 0), row("%2", "b", 1)]).await;
    let share = desk.share(&entry, Scope::Computer, "a").await;
    let mut phone = dial(&share, &share.key).await.unwrap();
    let state = phone.state().await;
    assert_eq!((state["state"].as_str(), state["number"].as_u64()), (Some("waiting"), Some(phone.number.into())));
    // 허락 전에 물은 것은 답도 오류도 없다.
    let asked = json!({ "method": "GET", "path": "term/panes" }).to_string();
    let mut early = (asked.len() as u32).to_be_bytes().to_vec();
    early.extend(asked.as_bytes());
    phone.say(1, 1, &early).await;
    assert!(answer(&share.id, phone.number.wrapping_add(1), Some(Allow::default())).is_err());
    assert!(list().iter().any(|look| look.id == share.id && look.number == Some(phone.number) && !look.watching && look.phone == "아이폰 · 사파리"));
    answer(&share.id, phone.number, Some(Allow { reply: true, touch: false })).unwrap();
    let (kind, _, body) = phone.hear().await.unwrap();
    assert!(kind == 0 && serde_json::from_slice::<Value>(&body).unwrap()["state"] == "open", "허락 전 물음에 답했다");
    assert_eq!(phone.seen(2).await, ["%1", "%2"]);
    assert_eq!(phone.ask(3, "POST", "term/chat-send", json!({}), r#"{"surface":"%2","text":"안녕","from":"x"}"#).await.0, 200);
    let sent: Value = serde_json::from_str(desk.heard().last().unwrap()).unwrap();
    assert_eq!(sent, json!({ "surface": "%2", "text": "안녕", "from": "phone" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_phone_and_a_late_or_second_phone_get_nothing() {
    let (desk, entry) = Desk::start(vec![row("%1", "a", 0)]).await;
    let share = desk.share(&entry, Scope::Room, "a").await;
    let mut phone = dial(&share, &share.key).await.unwrap();
    phone.state().await;
    answer(&share.id, phone.number, None).unwrap();
    assert_eq!(phone.state().await["why"], "refused");

    let share = desk.share(&entry, Scope::Pane, "a").await;
    // 열쇠를 모르는 쪽은 자리를 차지하지도 못한다.
    let mut stranger = dial(&share, &[0; 32]).await.unwrap();
    assert!(stranger.hear().await.is_none());
    assert!(share.state().device.is_none());
    let mut first = dial(&share, &share.key).await.unwrap();
    assert_eq!(first.state().await["state"], "open");
    let mut second = dial(&share, &share.key).await.unwrap();
    assert_eq!(second.state().await["why"], "taken");

    let share = desk.share(&entry, Scope::Pane, "a").await;
    let device = [4; lock::POINT];
    assert_eq!(share.claim(&device, "", share.claim_by_ms), Err(Over::Closed));
    assert_eq!(share.claim(&device, "", share.opened_ms), Ok(()));
    assert_eq!(share.claim(&device, "", share.claim_by_ms), Ok(()), "묶인 폰은 다시 붙을 수 있어야 한다");
    assert_eq!(share.claim(&device, "", share.until_ms), Err(Over::Closed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pane_that_leaves_the_room_stops_showing() {
    let (desk, entry) = Desk::start(vec![row("%1", "a", 0), row("%2", "b", 0), row("%3", "c", 1)]).await;
    let share = desk.share(&entry, Scope::Room, "a").await;
    let mut phone = dial(&share, &share.key).await.unwrap();
    phone.state().await;
    answer(&share.id, phone.number, Some(Allow::default())).unwrap();
    phone.state().await;
    phone.say(2, 9, json!({ "path": "term/ws", "query": { "pane": "%2" } }).to_string().as_bytes()).await;
    assert_eq!(phone.hear().await.unwrap().0, 3);
    desk.set(vec![row("%1", "a", 0), row("%2", "b", 1), row("%3", "c", 1)]);
    assert_eq!(phone.hear().await.map(|(kind, at, _)| (kind, at)), Some((5, 9)), "옮겨 간 칸의 화면이 이어졌다");
    assert_eq!(phone.seen(1).await, ["%1"]);
    desk.set(vec![row("%3", "c", 0)]);
    assert_eq!(phone.state().await["why"], "closed");
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_link_takes_its_door_away() {
    let (desk, entry) = Desk::start(vec![row("%1", "a", 0)]).await;
    let share = desk.share(&entry, Scope::Pane, "a").await;
    close(&share.id).unwrap();
    for _ in 0..50 {
        if share.at.next().await.is_none() { break; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(tokio::time::timeout(Duration::from_secs(3), dial(&share, &share.key)).await.is_ok_and(|phone| phone.is_ok()).not());
    assert!(find(&share.id).is_err() && !list().iter().any(|look| look.id == share.id));
    assert!(Share::new(Scope::Pane, "없는칸", "", 60, &desk.panes.lock().unwrap(), &[1; 32]).is_err());
}
