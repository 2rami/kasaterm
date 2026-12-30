//! 링크의 문과 붙어 있는 연결. 줄 하나 안에서 물음과 화면 소켓 여럿을 번호로 나눠 싣는다.
//!
//! 잠긴 조각을 풀면 `[종류 1][번호 4][내용]` 이다. 브라우저 짝은 `mobile/lib/share_link.dart`.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use kasa_net::door::{Door, Pipe, Sender};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use super::door::{self, Plan};
use super::{lock, now_ms, Over, Share, Waiting};

mod kind {
    /// 컴퓨터 → 폰: 지금 상태(기다림·열림·닫힘).
    pub const STATE: u8 = 0;
    /// 폰 → 컴퓨터: 물음. 내용은 `[머리 길이 4][머리 JSON][몸통]`.
    pub const ASK: u8 = 1;
    /// 폰 → 컴퓨터: 화면 소켓 열기.
    pub const SOCKET: u8 = 2;
    pub const TEXT: u8 = 3;
    pub const BYTES: u8 = 4;
    pub const CLOSE: u8 = 5;
    /// 컴퓨터 → 폰: 답의 머리·조각·끝.
    pub const HEAD: u8 = 6;
    pub const DATA: u8 = 7;
    pub const END: u8 = 8;
    /// 조용한 연결이 끊긴 것을 서로 알게.
    pub const PING: u8 = 9;
}

/// 잠긴 조각 하나의 상한. 폰이 보내는 것은 짧은 말뿐이다.
const MAX_IN: usize = 256 * 1024;
const PIECE: usize = 48 * 1024;
const MAX_ANSWER: usize = 48 * 1024 * 1024;
const MAX_SOCKETS: usize = 8;
const MAX_ASKS: usize = 24;
/// 한 링크에 한꺼번에 붙는 수 — 같은 브라우저의 탭과 다시 붙는 중인 것.
const MAX_CONNECTIONS: usize = 6;
const SHAKE: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_secs(2);
const PING_EVERY: Duration = Duration::from_secs(20);

fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("kasa-share").enable_all().build().expect("share runtime"))
}

pub(super) fn block_on<T: Send + 'static>(work: impl std::future::Future<Output = T> + Send) -> T {
    // 부르는 쪽이 다른 런타임의 일꾼이어도 되게 새 스레드에서 기다린다.
    std::thread::scope(|scope| scope.spawn(|| rt().block_on(work)).join().expect("share worker"))
}

/// 이 컴퓨터 안 창구. 링크마다 하나씩 쓴다.
#[derive(Clone)]
pub(super) struct Desk {
    local: String,
    http: reqwest::Client,
}

impl Desk {
    pub fn new(local: &str) -> Result<Self> {
        let http = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(40)).build()?;
        Ok(Self { local: local.trim_end_matches('/').to_owned(), http })
    }

    pub async fn panes(&self) -> Result<Vec<Value>> {
        let rows = self.http.get(format!("{}/term/panes", self.local)).send().await?.error_for_status()?.json::<Value>().await?;
        match rows { Value::Array(rows) => Ok(rows), _ => bail!("칸 목록을 못 읽었어요") }
    }

    fn url(&self, path: &str, query: &[(String, String)]) -> Result<reqwest::Url> {
        let mut url = reqwest::Url::parse(&format!("{}/", self.local))?.join(path)?;
        // 이름은 `door` 가 정했다. 합쳐진 뒤에도 그 자리인지 한 번 더 본다.
        ensure!(url.path().trim_start_matches('/') == path || !path.is_ascii(), "모르는 주소예요");
        if !query.is_empty() { url.query_pairs_mut().extend_pairs(query); }
        Ok(url)
    }
}

/// 문을 지킨다 — 손님을 받고, 붙은 폰이 없어도 시간이 되면 닫고 방이 바뀌는 것을 따라간다. 링크가 끝나면 문도 없앤다.
pub(super) async fn keep(desk: Desk, share: Arc<Share>, door: Door) {
    let mut tick = tokio::time::interval(TICK);
    let mut guests = tokio::task::JoinSet::new();
    let mut turn = share.turn.subscribe();
    while share.state().over.is_none() {
        tokio::select! {
            guest = door.next() => {
                let Some(guest) = guest else { break };
                if guests.len() >= MAX_CONNECTIONS { continue; }
                let (desk, share) = (desk.clone(), share.clone());
                guests.spawn(async move {
                    let ended = async { greet(&desk, &share, guest.welcome().await?).await }.await;
                    if let Err(error) = ended { eprintln!("[share] 연결이 끝났어요: {error:#}"); }
                });
            }
            Some(_) = guests.join_next(), if !guests.is_empty() => {}
            _ = turn.changed() => {}
            _ = tick.tick() => {
                if now_ms() >= share.until_ms { share.finish(Over::Closed); }
                if let Ok(rows) = desk.panes().await { share.rows(&rows).await; }
            }
        }
    }
    share.finish(Over::Closed);
    super::shares().remove(&share.id);
    // 붙어 있던 폰이 닫힌 까닭을 듣고 나갈 틈을 준다.
    let _ = tokio::time::timeout(Duration::from_secs(3), async { while guests.join_next().await.is_some() {} }).await;
    door.close().await;
}

/// 악수하고, 묶고, 허락을 받고, 연다.
async fn greet(desk: &Desk, share: &Arc<Share>, pipe: Pipe) -> Result<()> {
    let (mut send, mut recv) = pipe.split();
    let hello = tokio::time::timeout(SHAKE, recv.recv(MAX_IN)).await.context("말이 없어요")??;
    let hello: Value = serde_json::from_slice(&hello)?;
    ensure!(hello["v"] == 1, "모르는 버전이에요");
    let point = |name: &str| lock::point(&base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(hello[name].as_str().unwrap_or_default())?);
    let (session, device) = (point("session")?, point("device")?);
    let offer = lock::offer()?;
    send.send(json!({ "keys": offer.points.iter().map(|p| super::b64(p)).collect::<Vec<_>>() }).to_string().as_bytes()).await?;
    let mut locked = lock::agree(offer, &share.key, &share.place, &session, &device)?;
    let first = tokio::time::timeout(SHAKE, recv.recv(MAX_IN)).await.context("말이 없어요")??;
    let first: Value = serde_json::from_slice(&locked.from_phone.open(first)?)?;
    let fresh = share.state().device.is_none();
    let bound = share.claim(&device, first["phone"].as_str().unwrap_or_default(), now_ms());
    let mut line = Line { send, lock: locked.to_phone };
    if let Err(over) = bound { return line.over(over).await; }
    if fresh { super::log(share, "bound"); }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let me = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    share.state().connections.push(me);
    // 조각을 읽다 그만두면 자리를 잃으므로 읽기는 따로 돌고, 푼 것만 넘겨받는다.
    let (heard, mut hearing) = mpsc::channel::<Vec<u8>>(32);
    let reading = tokio::spawn(async move {
        while let Ok(sealed) = recv.recv(MAX_IN).await {
            let Ok(plain) = locked.from_phone.open(sealed) else { break };
            if heard.send(plain).await.is_err() { break; }
        }
    });
    let ended = serve(desk, share, line, &mut hearing, locked.number, me).await;
    reading.abort();
    {
        let mut state = share.state();
        state.connections.retain(|other| *other != me);
        if state.waiting.as_ref().is_some_and(|waiting| waiting.connection == me) { state.waiting = None; }
    }
    super::notify();
    ended
}

struct Line {
    send: Sender,
    lock: lock::Sealer,
}

impl Line {
    async fn send(&mut self, frame: Vec<u8>) -> Result<()> {
        let sealed = self.lock.seal(frame)?;
        self.send.send(&sealed).await
    }

    async fn state(&mut self, state: Value) -> Result<()> {
        self.send(frame(kind::STATE, 0, state.to_string().as_bytes())).await
    }

    async fn over(mut self, over: Over) -> Result<()> {
        self.state(json!({ "state": "over", "why": over })).await?;
        self.send.finish().await;
        Ok(())
    }
}

fn frame(kind: u8, stream: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 5 + 16);
    out.push(kind);
    out.extend(stream.to_be_bytes());
    out.extend(body);
    out
}

/// 폰에게 보여 줄 지금 상태와, 끝났다면 까닭.
fn told(share: &Share, number: u8) -> std::result::Result<Value, Over> {
    let state = share.state();
    if let Some(over) = state.over { return Err(over); }
    Ok(if state.consent {
        json!({ "state": "open", "scope": share.scope, "allow": state.allow, "until_ms": share.until_ms, "now_ms": now_ms() })
    } else {
        json!({ "state": "waiting", "number": number, "scope": share.scope })
    })
}

/// 열린 화면 소켓 하나. `key` 는 그 칸의 자리 열쇠다.
struct Socket {
    key: String,
    to: mpsc::Sender<tokio_tungstenite::tungstenite::Message>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Socket {
    fn drop(&mut self) { self.task.abort(); }
}

async fn serve(desk: &Desk, share: &Arc<Share>, mut line: Line, hearing: &mut mpsc::Receiver<Vec<u8>>, number: u8, me: u64) -> Result<()> {
    let mut turn = share.turn.subscribe();
    {
        let mut state = share.state();
        if !state.consent { state.waiting = Some(Waiting { connection: me, number }); }
    }
    super::notify();
    let mut last = Value::Null;
    let (out, mut outgoing) = mpsc::channel::<Vec<u8>>(64);
    let mut sockets: HashMap<u32, Socket> = HashMap::new();
    let mut asks = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(TICK);
    let mut ping = tokio::time::interval(PING_EVERY);
    loop {
        match told(share, number) {
            Err(over) => return line.over(over).await,
            // 시각만 달라진 것은 새 소식이 아니다.
            Ok(now) if ["state", "allow"].iter().any(|at| now[*at] != last[*at]) => { last = now.clone(); line.state(now).await?; }
            Ok(_) => {}
        }
        let open = last["state"] == "open";
        tokio::select! {
            changed = turn.changed() => changed?,
            Some(piece) = outgoing.recv() => line.send(piece).await?,
            Some(_) = asks.join_next(), if !asks.is_empty() => {}
            _ = ping.tick() => line.send(frame(kind::PING, 0, &[])).await?,
            _ = tick.tick(), if !sockets.is_empty() => {
                let Some(rows) = share.rows(&desk.panes().await?).await else { continue };
                let gone: Vec<u32> = sockets.iter().filter(|(_, s)| s.task.is_finished() || !rows.iter().any(|row| row["surface_key"] == s.key.as_str())).map(|(at, _)| *at).collect();
                for at in gone { sockets.remove(&at); line.send(frame(kind::CLOSE, at, &[])).await?; }
            }
            said = hearing.recv() => {
                let Some(plain) = said else { return Ok(()) };
                ensure!(plain.len() >= 5, "조각이 짧아요");
                let (what, at, body) = (plain[0], u32::from_be_bytes(plain[1..5].try_into()?), &plain[5..]);
                // 허락 전에는 무엇을 물어도 답하지 않는다.
                if !open { continue; }
                match what {
                    kind::ASK => {
                        if asks.len() >= MAX_ASKS { line.send(refusal(at, 503)).await?; line.send(frame(kind::END, at, &[])).await?; continue; }
                        let (desk, share, out, body) = (desk.clone(), share.clone(), out.clone(), body.to_vec());
                        asks.spawn(async move {
                            if answer(&desk, &share, &out, at, &body).await.is_err() { let _ = out.send(refusal(at, 502)).await; }
                            let _ = out.send(frame(kind::END, at, &[])).await;
                        });
                    }
                    kind::SOCKET => {
                        sockets.retain(|_, socket| !socket.task.is_finished());
                        let opened = if sockets.len() < MAX_SOCKETS && !sockets.contains_key(&at) { watch_pane(desk, share, &out, at, body).await? } else { None };
                        match opened { Some(socket) => { sockets.insert(at, socket); } None => line.send(frame(kind::CLOSE, at, &[])).await? }
                    }
                    kind::TEXT | kind::BYTES => {
                        let allow = share.state().allow;
                        let Some(socket) = sockets.get(&at) else { continue };
                        let message = if what == kind::BYTES {
                            if !allow.touch { continue; }
                            tokio_tungstenite::tungstenite::Message::Binary(body.to_vec().into())
                        } else {
                            let text = String::from_utf8_lossy(body).into_owned();
                            if !door::says(&text, allow) { continue; }
                            tokio_tungstenite::tungstenite::Message::Text(text.into())
                        };
                        let _ = socket.to.try_send(message);
                    }
                    kind::CLOSE => { sockets.remove(&at); }
                    _ => {}
                }
            }
        }
    }
}

fn refusal(at: u32, status: u16) -> Vec<u8> {
    frame(kind::HEAD, at, json!({ "status": status }).to_string().as_bytes())
}

async fn answer(desk: &Desk, share: &Share, out: &mpsc::Sender<Vec<u8>>, at: u32, asked: &[u8]) -> Result<()> {
    ensure!(asked.len() >= 4, "물음이 짧아요");
    let (len, rest) = asked.split_at(4);
    let len = u32::from_be_bytes(len.try_into()?) as usize;
    ensure!(len <= rest.len(), "물음이 짧아요");
    let (head, body) = rest.split_at(len);
    let ask: door::Ask = serde_json::from_slice(head)?;
    let Some(rows) = share.rows(&desk.panes().await?).await else { return Ok(()) };
    let allow = share.state().allow;
    let (response, pane) = match door::plan(&ask, body, &rows, allow) {
        Plan::Refuse => { out.send(refusal(at, 404)).await?; return Ok(()) }
        Plan::Say(value) => return say(out, at, &value).await,
        Plan::Windows => {
            let all = desk.http.get(desk.url("windows", &[])?).send().await?.error_for_status()?.json::<Value>().await?;
            return say(out, at, &super::scope::windows(&all, &rows)).await;
        }
        Plan::Get { path, query, pane } => (desk.http.get(desk.url(&path, &query)?).send().await?, pane),
        Plan::Post { path, body, pane } => (desk.http.post(desk.url(path, &[])?).json(&body).send().await?, Some(pane)),
    };
    let status = response.status().as_u16();
    let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_owned();
    let mut stream = response.bytes_stream();
    let mut held = Vec::new();
    while let Some(piece) = stream.next().await {
        held.extend(piece?);
        ensure!(held.len() <= MAX_ANSWER, "답이 너무 커요");
    }
    // 기다리는 물음(최대 수십 초) 사이에 칸이 범위 밖으로 나갔을 수 있다.
    if let Some(id) = pane {
        let key = door::pane(&rows, &id).map(|row| row["surface_key"].clone());
        let Some(rows) = share.rows(&desk.panes().await?).await else { return Ok(()) };
        if door::pane(&rows, &id).map(|row| row["surface_key"].clone()) != key { out.send(refusal(at, 404)).await?; return Ok(()); }
    }
    send_all(out, at, status, &kind, &held).await
}

async fn say(out: &mpsc::Sender<Vec<u8>>, at: u32, value: &Value) -> Result<()> {
    send_all(out, at, 200, "application/json", value.to_string().as_bytes()).await
}

async fn send_all(out: &mpsc::Sender<Vec<u8>>, at: u32, status: u16, kind: &str, body: &[u8]) -> Result<()> {
    out.send(frame(kind::HEAD, at, json!({ "status": status, "type": kind }).to_string().as_bytes())).await?;
    for piece in body.chunks(PIECE) { out.send(frame(kind::DATA, at, piece)).await?; }
    Ok(())
}

/// 칸 하나의 화면을 잇는다. 범위 밖이면 없다.
async fn watch_pane(desk: &Desk, share: &Arc<Share>, out: &mpsc::Sender<Vec<u8>>, at: u32, asked: &[u8]) -> Result<Option<Socket>> {
    use tokio_tungstenite::tungstenite::Message as Far;
    let ask: door::Ask = serde_json::from_slice(asked)?;
    if ask.path.trim_start_matches('/') != "term/ws" { return Ok(None); }
    let Some(rows) = share.rows(&desk.panes().await?).await else { return Ok(None) };
    let Some(row) = ask.query.get("pane").and_then(|id| door::pane(&rows, id)) else { return Ok(None) };
    let (id, key) = (row["id"].as_str().unwrap_or_default().to_owned(), row["surface_key"].as_str().unwrap_or_default().to_owned());
    // 자리 열쇠를 함께 준다 — 목록을 본 뒤 붙기까지의 틈에 번호가 다른 칸의 것이 되면 창구가 끊는다.
    let query = [("pane", id.as_str()), ("surface_key", &key), ("grid", "1"), ("inline_images", "1"), ("from", "phone")].map(|(k, v)| (k.to_owned(), v.to_owned()));
    let mut url = desk.url("term/ws", &query)?;
    url.set_scheme("ws").map_err(|()| anyhow!("주소가 달라요"))?;
    let (far, _) = tokio::time::timeout(SHAKE, tokio_tungstenite::connect_async(url.as_str())).await??;
    let (mut far_tx, mut far_rx) = far.split();
    let (to, mut from_phone) = mpsc::channel::<Far>(256);
    let (out, share) = (out.clone(), share.clone());
    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                said = from_phone.recv() => match said { Some(said) => if far_tx.send(said).await.is_err() { break }, None => break },
                seen = far_rx.next() => {
                    let (what, body) = match seen {
                        Some(Ok(Far::Text(text))) => (kind::TEXT, door::without_hold(text.to_string(), share.state().allow).into_bytes()),
                        Some(Ok(Far::Binary(bytes))) => (kind::BYTES, bytes.to_vec()),
                        Some(Ok(Far::Close(_)) | Err(_)) | None => break,
                        Some(Ok(_)) => continue,
                    };
                    if out.send(frame(what, at, &body)).await.is_err() { break; }
                }
            }
        }
        let _ = out.send(frame(kind::CLOSE, at, &[])).await;
    });
    Ok(Some(Socket { key, to, task }))
}
