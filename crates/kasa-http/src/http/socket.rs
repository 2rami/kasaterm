//! 웹 터미널 WebSocket(`/term/ws`·`/term/layout/ws`) — raw 바이트(자기 VT 파서를 든 kasaterm.js)와
//! 셀 그리드(파서 없는 웹·폰) 두 갈래, 뷰어 크기 임대, 세션 교체 감지.
//!
//! 한 라우트에 두 모드가 있다:
//!   (파라미터 없음)  웹 전용 셸을 **새로 띄운다**. 연결이 끊기면 Arc 가 떨어져
//!                    셸도 함께 끝난다 — 브라우저 탭이 곧 세션 수명이다.
//!   ?pane=%1         기존 kasaterm pane 을 **미러**한다(같은 PTY 를 함께 본다).

use super::*;
#[cfg(test)]
use super::term_assets::{term_visual_asset, term_visual_builtin};

/// pane id 를 **디코딩하지 않은 원문**으로 꺼낸다.
///
/// pane id 는 `%1` 처럼 `%` 로 시작한다. 그래서 주소창에 `?pane=%116` 을 그대로 치면
/// 퍼센트 인코딩으로 해석돼 `%11`(제어문자) + `6` 이 되고, 조회가 조용히 실패한다 —
/// 화면에는 아무것도 안 뜨고 연결만 끊겨서 원인을 짐작하기 어렵다. 사람이 흔히
/// 밟는 함정이라, 디코딩된 값으로 못 찾으면 이 원문으로 한 번 더 본다.
fn raw_pane_param(raw: Option<&str>) -> Option<String> {
    raw?.split('&')
        .find_map(|kv| kv.strip_prefix("pane="))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 다른 기기의 미러에서 이 기기 칸에 마지막으로 친 때.
static REMOTE_TYPED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// 다른 기기에서 마지막으로 친 뒤 지난 시간. 친 적이 없으면 `None`.
pub fn since_remote_typing() -> Option<std::time::Duration> {
    REMOTE_TYPED.lock().ok().and_then(|at| *at).map(|at| at.elapsed())
}

/// 거울에게 한 번에 주는 지난 줄의 상한 — 폰은 이 이상 넘겨 볼 일이 드물고, 터널 너머로
/// 한 프레임에 실리는 크기를 묶어 둔다.
const HISTORY_ROWS_MAX: usize = 2000;

#[derive(Clone, Copy, Default)]
struct GridEncoding {
    glyphs: bool,
    images: bool,
}

impl GridEncoding {
    fn encode(self, update: &kasa_screen::screen::ScreenUpdate) -> String {
        if self.images {
            kasa_screen::wire::encode_with_images(update, self.glyphs).to_string()
        } else {
            kasa_wire::gridwire::encode_with_glyphs(update, self.glyphs).to_string()
        }
    }
}

/// 웹 거울이 접을 원본 격자 — 원본 폭 그대로의 전체 행과 마지막 프레임의 나머지
/// 정보(커서·모드). 프레임은 바뀐 행만 실어 오므로 여기 얹어 전체를 유지한다.
struct WebSrc {
    cells: Vec<kasa_screen::screen::Row>,
    meta: kasa_screen::screen::ScreenUpdate,
}

impl WebSrc {
    fn from_full(u: &kasa_screen::screen::ScreenUpdate) -> Self {
        let mut s = WebSrc {
            cells: vec![
                vec![kasa_screen::screen::Cell::blank(); u.cols as usize];
                u.rows as usize
            ],
            meta: Self::meta_of(u),
        };
        s.absorb(u);
        s
    }
    fn meta_of(u: &kasa_screen::screen::ScreenUpdate) -> kasa_screen::screen::ScreenUpdate {
        let mut m = u.clone();
        m.dirty = Vec::new();
        m
    }
    fn absorb(&mut self, u: &kasa_screen::screen::ScreenUpdate) {
        if self.meta.cols != u.cols || self.meta.rows != u.rows || self.cells.len() != u.rows as usize {
            self.cells = vec![
                vec![kasa_screen::screen::Cell::blank(); u.cols as usize];
                u.rows as usize
            ];
        }
        for (r, row) in &u.dirty {
            if let Some(dst) = self.cells.get_mut(*r as usize) {
                *dst = row.clone();
            }
        }
        self.meta = Self::meta_of(u);
    }
    /// 원본 폭 그대로, 모든 행을 실은 프레임.
    fn full_raw(&self, encoding: GridEncoding) -> String {
        encoding.encode(&self.full_snapshot())
    }
    fn full_snapshot(&self) -> kasa_screen::screen::ScreenUpdate {
        let mut u = self.meta.clone();
        u.dirty = self.cells.iter().cloned().enumerate().map(|(i, r)| (i as u16, r)).collect();
        u
    }
    /// `cols` 폭으로 다시 접은 프레임 — 행 수는 접힌 줄 수(원본 행 수보다 적으면 그만큼 채움).
    fn reflowed(&self, cols: u16, encoding: GridEncoding) -> String {
        let out = kasa_screen::reflow::reflow_lines(
            &self.cells,
            self.meta.cols,
            (self.meta.cursor_row, self.meta.cursor_col),
            cols,
        );
        let mut rows = out.rows;
        let min_rows = self.meta.rows as usize;
        while rows.len() < min_rows {
            rows.push(vec![kasa_screen::screen::Cell::blank(); cols.max(4) as usize]);
        }
        let mut u = self.meta.clone();
        u.cols = cols.max(4);
        u.rows = rows.len() as u16;
        u.cursor_row = out.cursor_row.unwrap_or(0);
        u.cursor_col = out.cursor_col;
        u.dirty = rows.into_iter().enumerate().map(|(i, r)| (i as u16, r)).collect();
        // Reflow moves cells independently; source placement rectangles cannot follow.
        u.inline_images.clear();
        encoding.encode(&u)
    }
}

/// 지난 줄(스크롤백)을 실어 보낼 때 — 거울 폭이 정해져 있으면 행마다 그 폭으로 접는다
/// (이웃과 되잇지는 않는다). 오래된 순으로 준다.
fn encode_history_rows(
    rows: &[kasa_screen::screen::Row],
    src_cols: u16,
    view_cols: u16,
    glyphs: bool,
) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for r in rows.iter().rev() {
        if view_cols > 0 && view_cols != src_cols {
            for line in kasa_screen::reflow::reflow_row(r, src_cols, view_cols) {
                out.push(kasa_wire::gridwire::encode_row_with_glyphs(&line, glyphs));
            }
        } else {
            out.push(kasa_wire::gridwire::encode_row_with_glyphs(r, glyphs));
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum VisualEvent { Raw, Published, Deadline }

#[derive(Default)]
struct VisualDelivery {
    glyphs: bool,
    last_scene: Option<u64>,
    last_dimensions: Option<(u16, u16)>,
    pending_since: Option<std::time::Instant>,
    fallback: bool,
}

impl VisualDelivery {
    fn deadline(&self) -> Option<tokio::time::Instant> {
        self.pending_since.map(|since| (since + std::time::Duration::from_millis(500)).into())
    }

    fn encode(
        &mut self,
        raw: &kasa_screen::screen::ScreenUpdate,
        view_cols: u16,
        event: VisualEvent,
    ) -> Option<String> {
        let now = std::time::Instant::now();
        let dimensions = (raw.cols, raw.rows);
        if view_cols > 0 && view_cols != raw.cols {
            self.last_scene = None;
            self.last_dimensions = None;
            self.pending_since = None;
            self.fallback = false;
            let mut value: serde_json::Value = serde_json::from_str(&WebSrc::from_full(raw).reflowed(view_cols, GridEncoding { glyphs: self.glyphs, images: false })).unwrap();
            value["scene"] = serde_json::Value::Null;
            return Some(value.to_string());
        }
        let scene = kasa_wire::visual::latest_scene(&raw.pane_id, raw.cols, raw.rows);
        if let Some(scene) = scene.as_ref().filter(|scene| {
            self.last_scene.is_none_or(|revision| scene.scene_revision > revision)
        }) {
            self.last_scene = Some(scene.scene_revision);
            self.last_dimensions = Some(dimensions);
            self.fallback = false;
            // A completed frame is valid even when more PTY output is already pending.
            self.pending_since = (kasa_wire::visual::source_key(raw, 0).as_deref()
                != Some(scene.source_key.as_str())).then_some(now);
            return Some(kasa_wire::gridwire::encode_scene_with_glyphs(scene, self.glyphs).to_string());
        }
        if self.last_dimensions.is_some_and(|old| old != dimensions) {
            self.last_dimensions = Some(dimensions);
            self.last_scene = None;
            self.pending_since = Some(now);
            self.fallback = false;
            return Some(kasa_wire::gridwire::encode_raw_visual_with_glyphs(raw, self.glyphs).to_string());
        }
        if event == VisualEvent::Deadline {
            // Unchanged raw notifications do not imply that the producer has stalled.
            if scene.as_ref().is_some_and(|scene| self.last_scene == Some(scene.scene_revision)
                && kasa_wire::visual::source_key(raw, 0).as_deref() == Some(scene.source_key.as_str())) {
                self.pending_since = None;
                return None;
            }
            self.pending_since = None;
            self.fallback = true;
        }
        if self.fallback {
            if event == VisualEvent::Published { return None; }
            self.last_dimensions = Some(dimensions);
            return Some(kasa_wire::gridwire::encode_raw_visual_with_glyphs(raw, self.glyphs).to_string());
        }
        self.pending_since.get_or_insert(now);
        None
    }
}

/// 브라우저로 나가는 한 프레임. 원시 바이트(자기 VT 파서를 든 클라)와 셀 그리드
/// (파서 없이 그리는 클라)를 한 채널로 흘리려고 묶었다.
enum Frame {
    Bytes(Vec<u8>),
    TapEnded,
    Grid(Box<kasa_screen::screen::ScreenUpdate>),
    /// 거울 클라가 제 폭(`view`)을 바꿨다 — 새 프레임이 없어도 원본을 그 폭으로 다시
    /// 접어 통째로 보낸다.
    Reflow,
    Visual,
    VisualDeadline,
    /// 호스트 GUI 가 거울에게 미는 제어 JSON(`{"t":"open-url",…}` 등). 화면과
    /// 같은 채널을 타야 순서가 보장되고, 송신자(`btx`)를 등록부에 두는 것만으로
    /// 「이 pane 을 보는 거울 전부」에 닿는다.
    Control(String),
}

/// raw 구독 연결이 **자기 viewport 요청으로** 바꾼 격자. 출력 쪽은 격자가 바뀌면
/// 「남이 바꿨다」고 보고 연결을 닫아 재접속으로 스냅샷을 새로 받게 하는데, 자기가
/// 바꾼 것까지 그렇게 하면 acquire 는 소유권을 놓고 release 는 화면을 깜빡인다 —
/// 그 경우엔 입력 쪽이 같은 채널로 size+스냅샷을 넣으니 닫을 이유가 없다.
#[derive(Clone, Copy)]
enum SelfSized {
    Idle,
    /// 요청을 처리하는 중 — 격자가 바뀌어도 아직 무엇으로 바뀔지 모른다.
    Pending,
    At((u16, u16)),
}

/// pane 별 거울 제어 송신자 — `term_ws_run` 이 거울(mirrored)로 붙을 때 등록하고
/// 끝날 때 뺀다. 호스트가 「이 pane 을 누가 보고 있나」를 아는 유일한 창구다.
///
/// 쓰임: 원격(본진) 학생이 브라우저를 열면 그 기계 크롬이 아니라 **보고 있는
/// 사람의 기계**에서 열려야 한다(2026-09-02 「맥미니 세션으로 브라우저 켜면
/// 맥미니에서 켜져서 화면공유로 봐야」). VS Code Remote 의 브라우저 되돌리기와
/// 같은 원리 — 거울이 있으면 거울 쪽으로, 없으면 호스트가 직접 연다.
fn viewer_ctls(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<(u64, tokio::sync::mpsc::Sender<Frame>)>>>
{
    static V: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Vec<(u64, tokio::sync::mpsc::Sender<Frame>)>>>,
    > = std::sync::OnceLock::new();
    V.get_or_init(Default::default)
}

fn register_viewer_ctl(pane: &str, tx: tokio::sync::mpsc::Sender<Frame>) -> u64 {
    static TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let token = TOKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = viewer_ctls().lock() {
        g.entry(pane.to_string()).or_default().push((token, tx));
    }
    token
}

fn unregister_viewer_ctl(pane: &str, token: u64) {
    if let Ok(mut g) = viewer_ctls().lock() {
        if let Some(v) = g.get_mut(pane) {
            v.retain(|(t, _)| *t != token);
            if v.is_empty() {
                g.remove(pane);
            }
        }
    }
}

/// `pane` 을 거울로 보는 모든 접속에 제어 JSON 한 줄을 민다. 닿은 거울 수를
/// 돌려준다 — 0 이면 아무도 안 보고 있으니 호스트가 스스로 처리해야 한다.
pub fn push_viewer_control(pane: &str, text: &str) -> usize {
    let Ok(mut g) = viewer_ctls().lock() else { return 0 };
    let Some(v) = g.get_mut(pane) else { return 0 };
    v.retain(|(_, tx)| !tx.is_closed());
    let n = v
        .iter()
        .filter(|(_, tx)| tx.try_send(Frame::Control(text.to_string())).is_ok())
        .count();
    if v.is_empty() {
        g.remove(pane);
    }
    n
}

/// 구독 시작 시점의 "지금 화면"과 이후 스트림. 둘을 한 락에서 받아야 그 사이
/// 프레임이 유실되지 않는다(`tap_bytes_with_snapshot` 주석).
enum Tap {
    Bytes(kasa_pty::TapReceiver<Vec<u8>>, Vec<u8>, (u16, u16)),
    Grid(
        kasa_pty::TapReceiver<kasa_screen::screen::ScreenUpdate>,
        Box<kasa_screen::screen::ScreenUpdate>,
    ),
}

fn raw_tap_end_message(session: &kasa_pty::PtySession) -> Message {
    if session.output_closed() {
        Message::Text(serde_json::json!({"t":"gone"}).to_string().into())
    } else { Message::Close(None) }
}

async fn send_raw_chunks(
    socket: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    bytes: Vec<u8>,
    codec: kasa_wire::terminal_wire::Codec,
) -> Result<(), axum::Error> {
    use futures_util::SinkExt;
    // Image snapshots can exceed a WebSocket message limit; the terminal
    // parser already accepts arbitrary read boundaries, including inside APC.
    for chunk in bytes.chunks(kasa_wire::terminal_wire::CHUNK) {
        socket.send(Message::Binary(codec.encode(chunk).into())).await?;
    }
    Ok(())
}

struct ViewerViewport {
    session: Arc<kasa_pty::PtySession>,
    token: u64,
}

impl ViewerViewport {
    fn new(session: Arc<kasa_pty::PtySession>) -> Self {
        let token = session.open_viewer_size();
        Self { session, token }
    }
}

impl Drop for ViewerViewport {
    fn drop(&mut self) {
        // Cancellation can skip the normal disconnect tail; the lease must still expire.
        let _ = self.session.close_viewer_size(self.token);
    }
}

fn viewport_dimensions(v: &serde_json::Value) -> Option<(u16, u16)> {
    let cols = v.get("cols")?.as_u64()?;
    let rows = v.get("rows")?.as_u64()?;
    // Bound allocation before integer conversion; a wrapped dimension is a different request.
    if !(2..=1000).contains(&cols) || !(1..=1000).contains(&rows) {
        return None;
    }
    Some((cols as u16, rows as u16))
}

/// 방 배치 채널 — 거울이 붙어 트리를 받고 분할선 명령을 보낸다(`layout_feed`).
async fn term_layout_ws_handler(
    backend: Arc<dyn Backend>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> axum::response::Response {
    if !ws_origin_ok(&headers) {
        return (axum::http::StatusCode::FORBIDDEN, "cross-origin websocket refused").into_response();
    }
    ws.on_upgrade(move |socket| kasa_wire::layout_feed::serve(socket, backend)).into_response()
}

async fn term_ws_handler(
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    Query(q): Query<std::collections::HashMap<String, String>>,
    axum::extract::RawQuery(raw): axum::extract::RawQuery,
    drafts: Option<axum::Extension<Arc<dyn Backend>>>,
) -> axum::response::Response {
    if !ws_origin_ok(&headers) {
        eprintln!(
            "[term-ws] 교차 출처 연결을 거부했습니다: {:?}",
            headers.get(header::ORIGIN)
        );
        return (
            axum::http::StatusCode::FORBIDDEN,
            "cross-origin websocket refused",
        )
            .into_response();
    }
    let pane = q.get("pane").cloned().unwrap_or_default();
    let pane_raw = raw_pane_param(raw.as_deref());
    let cwd = q.get("cwd").cloned();
    // 셀 그리드로 받을지(웹텀 자체 렌더) 원시 바이트로 받을지.
    let grid = q.get("grid").map_or(false, |v| v == "1" || v == "true");
    let codec = kasa_wire::terminal_wire::Codec::negotiated(
        (!grid).then(|| q.get("compression").map(String::as_str)).flatten(),
    );
    let encoding = GridEncoding {
        glyphs: grid && q.get("glyphs").is_some_and(|v| v == "1" || v == "true"),
        images: grid && q.get("inline_images").is_some_and(|v| v == "1" || v == "true"),
    };
    // images=same — 받는 쪽 파서가 카사텀 그림 별칭(`kitty::SAME_KEY`)을 안다. 첫 화면에서 같은 내용의 그림을
    // 한 번만 싣는다(학생 얼굴이 답마다 새 id 라 칸마다 수십 벌 쌓였다).
    let same_images = !grid && q.get("images").is_some_and(|v| v == "same");
    // own=1 — 이 연결이 pane 의 **소유자**(원격 kasaterm GUI)다. 미러 규칙 셋이
    // 뒤집힌다: resize 를 force 없이 받고, 끊겨도 격자를 되돌리지 않으며(소유자가
    // 정한 크기가 곧 원본), kill 제어 메시지를 받는다.
    let own = q.get("own").map_or(false, |v| v == "1" || v == "true");
    let expected_surface_key = q.get("surface_key").cloned();
    // from=phone|<기기 이름> — 폰·다른 기기 미러가 친 Enter 에 출처 꼬리표를 붙인다(`enter_tag`).
    let origin = q.get("from").and_then(|f| kasa_socket::tell::origin_tag(f))
        .zip(drafts.map(|axum::Extension(b)| b));
    ws.on_upgrade(move |socket| term_ws_run(socket, pane, pane_raw, cwd, grid, own, encoding, expected_surface_key, codec, origin, same_images))
        .into_response()
}

async fn term_ws_run(
    mut socket: WebSocket,
    pane: String,
    pane_raw: Option<String>,
    cwd: Option<String>,
    want_grid: bool,
    own: bool,
    encoding: GridEncoding,
    expected_surface_key: Option<String>,
    codec: kasa_wire::terminal_wire::Codec,
    origin: Option<(String, Arc<dyn Backend>)>,
    same_images: bool,
) {
    use futures_util::{SinkExt, StreamExt};
    // 미러냐 새 셸이냐. 새 셸의 pane_id 는 kasaterm 의 "%n" 과 겹치면 안 된다
    // (레지스트리 키 충돌) — 웹 전용 접두사를 붙인다.
    let (sess, mirrored, self_id) = if pane.is_empty() {
        let id = format!("web-{}", uuid::Uuid::new_v4());
        let opts = kasa_pty::PtyOptions {
            cwd: cwd.or_else(|| kasa_socket::home_dir().map(|p| p.display().to_string())),
            cols: 80,
            rows: 24,
            pane_id: id.clone(),
            ..Default::default()
        };
        match kasa_pty::PtySession::start(opts) {
            Ok(s) => {
                let sess = std::sync::Arc::new(s);
                // 목록(`/term/panes`)에 띄우고, 연결이 끊겨도 살려 둔다. 이게 없으면
                // 탭을 닫는 순간 셸이 죽어서 폰을 덮었다 열면 처음부터다.
                kasa_pty::register_session(&id, &sess);
                kasa_pty::keep_session(&id, sess.clone());
                (sess, false, id)
            }
            Err(e) => {
                eprintln!("[term-ws] 셸을 못 띄웠습니다: {e}");
                return;
            }
        }
    } else {
        // 디코딩된 값 → 원문 순으로 본다(`raw_pane_param` 주석 참고).
        let hit = kasa_pty::lookup_session(&pane)
            .map(|s| (s, pane.clone()))
            .or_else(|| {
                pane_raw
                    .as_deref()
                    .filter(|r| *r != pane)
                    .and_then(|r| kasa_pty::lookup_session(r).map(|s| (s, r.to_string())))
            });
        match hit {
            Some((s, id)) => (s, true, id),
            None => {
                eprintln!("[term-ws] 그런 pane 이 없습니다: {pane}");
                // 원격 GUI 가 「세션이 정말 끝났다」와 「연결이 잠깐 끊겼다」를 가르는
                // 유일한 신호. 이게 없으면 재접속 루프가 죽은 id 로 영원히 돈다 —
                // 연결 즉시 닫힘만으로는 네트워크 유실과 구분되지 않는다.
                let _ = socket
                    .send(Message::Text(
                        serde_json::json!({"t": "gone"}).to_string().into(),
                    ))
                    .await;
                return;
            }
        }
    };
    // A pane number can be reused between discovery and this handshake. Bind
    // only the exact persisted surface requested by an identity-aware viewer.
    if expected_surface_key.as_ref().is_some_and(|expected| kasa_collab::surface_keys::get(&self_id).as_ref() != Some(expected)) {
        let _ = socket.send(Message::Text(serde_json::json!({
            "t": "gone", "reason": "surface_identity_changed"
        }).to_string().into())).await;
        return;
    }
    if sess.output_closed() {
        let _ = socket.send(Message::Text(serde_json::json!({"t":"gone"}).to_string().into())).await;
        return;
    }
    let viewport = ViewerViewport::new(sess.clone());
    let viewport_token = viewport.token;
    // Raw placement coordinates belong to the PTY grid, not GUI-composed cells.
    let glyphs = encoding.glyphs;
    let mut visual_subscription = (want_grid && !encoding.images && kasa_wire::visual::producer_available())
        .then(|| kasa_wire::visual::subscribe(&self_id));
    let native_scene = visual_subscription.is_some();
    // `grid=1` 이면 우리가 파싱해 둔 셀 그리드를 그대로 보낸다 — 받는 쪽에 VT 파서가
    // 필요 없다. 그리드를 ANSI 로 되돌려 보내면 브라우저가 그걸 또 파싱해야 하고, 그
    // 파서(xterm.js)가 키 입력까지 자기 방식으로 가로채 모바일 IME 를 깨뜨렸다.
    // 구독과 화면 스냅샷을 한 번에 받는다 — 둘로 나누면 그 사이 출력이 유실되거나
    // 두 번 그려진다(`tap_bytes_with_snapshot` 주석 참고).
    let tap = if want_grid {
        let (rx, snap) = sess.tap_screens_with_snapshot();
        // 데스크톱이 스크롤백을 올려다보는 중이면 그 창이 아니라 바닥 화면을 준다 —
        // 거울은 스크롤이 따로 있다(아래 루프의 같은 갈림과 짝).
        let snap = if sess.view_state().0 > 0 { sess.live_screen() } else { snap };
        Tap::Grid(rx, Box::new(snap))
    } else {
        let (rx, bytes, size) = sess.tap_bytes_with_sized_snapshot_images(same_images);
        Tap::Bytes(rx, bytes, size)
    };
    // kill 제어가 놓아 줄 대상 — self_id 는 아래 size 메시지에 실려 move 된다.
    let kill_id = self_id.clone();
    let ctl_pane = self_id.clone();
    let (mut ws_tx, mut ws_rx) = socket.split();
    // 붙자마자 현재 격자 크기를 알려 준다 — 미러는 이 크기에 자기를 맞춰야
    // 줄바꿈이 어긋나지 않는다(웹이 PTY 를 바꾸면 kasaterm 쪽이 깨지므로).
    // Captured bytes must be parsed at their capture dimensions. Reading
    // sess.size() here races a resize after subscription/snapshot capture.
    let (c, r) = match &tap {
        Tap::Bytes(_, _, size) => *size,
        Tap::Grid(_, snap) => (snap.cols, snap.rows),
    };
    // `id` 는 이 연결이 실제로 붙은 세션 — 새 셸은 서버가 지은 web-uuid 라 클라가
    // 이걸 받아야 목록에서 자기 행(「보는 중」)을 안다.
    // 식별자는 여기서 한 번 읽어 이 연결 내내 같은 값을 쓴다 — 거울은 첫 악수의
    // 값을 기억해 두고 뒤에 오는 size 마다 대조하므로, 그 사이 키가 새로 생겨
    // 다른 값이 실리면 「원본이 바뀌었다」로 읽고 끊는다(viewport 처리기의 in-band size).
    let handshake_key = kasa_collab::surface_keys::get(&self_id);
    let input_surface_key = handshake_key.clone();
    let _ = ws_tx
        .send(Message::Text(
            serde_json::json!({
                "t": "size", "cols": c, "rows": r, "mirror": mirrored, "id": self_id,
                "surface_key": handshake_key,
                "raw_compression": codec.name(),
                // 앱의 셀 픽셀 크기 — 브라우저 해석기가 그림이 차지할 칸 수를 앱과 같게 잰다.
                "cell": kasa_pty::cell_pixels().map(|(w, h)| [w, h]),
                // `viewport_latest`: the last toucher wins, a person on this machine
                // reclaims by touching the pane, and a viewer that lost is told so.
                "capabilities": if native_scene {
                    serde_json::json!({ "mirror_viewport": 1, "viewport_latest": 1, "native_scene": 1 })
                } else { serde_json::json!({ "mirror_viewport": 1, "viewport_latest": 1 }) },
            })
            .to_string()
            .into(),
        ))
        .await;
    // 이어서 현재 화면. 크기를 먼저 알린 뒤라야 클라가 격자를 맞춘 상태에서 그린다.
    // 기존 칸에 늦게 붙어도 다음 출력까지 빈 화면으로 기다리지 않게 한다.
    // 탭 recv 는 블로킹이라 tokio 워커에서 그대로 돌리면 런타임을 세운다.
    // 전용 스레드가 받아 tokio 채널로 건넨다.
    let (btx, mut brx) = tokio::sync::mpsc::channel::<Frame>(64);
    // 거울의 「지난 줄 달라」 응답도 화면과 같은 채널을 탄다 — 순서가 보장된다.
    let btx_shell = btx.clone();
    // 거울 클라가 알린 제 폭(칸 수). 0 = 원본 그대로. 원본 pane 은 resize 를 안 받으므로
    // 서버가 격자를 이 폭으로 다시 접어 보낸다(폰 앱·데스크톱 거울과 같은 규칙,
    // `kasa_screen::reflow`). 웹은 VT 파서도 접기도 없이 받은 셀을 그리기만 한다.
    let view_cols = std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0));
    let view_cols_in = view_cols.clone();
    // 접을 재료 — 원본 폭 그대로의 전체 격자. 프레임은 바뀐 행만 오므로 여기 쌓는다.
    let mut web_src: Option<WebSrc> = None;
    let mut visual_delivery = VisualDelivery { glyphs, ..Default::default() };
    // 거울(이미 있는 pane 을 보는 접속)도, 이 접속이 새로 띄운 원격 셸도 등록한다 —
    // 후자는 만든 쪽이 곧 보는 사람이라(맥북의 `mini` 창) 거기가 브라우저의 자리다.
    let ctl_token = register_viewer_ctl(&ctl_pane, btx.clone());
    let initial_raw = match tap {
        Tap::Bytes(rx, screen, _) => {
            std::thread::spawn(move || {
                while let Ok(mut chunk) = rx.recv() {
                    // 밀린 조각은 한 프레임으로 — 받는 쪽은 프레임마다 파싱하고 화면 프레임을 지어, 셸이 빨리 뱉을 때
                    // 잘게 보내면 같은 출력에 몇 배를 일한다.
                    while chunk.len() < kasa_wire::terminal_wire::CHUNK {
                        match rx.try_recv() {
                            Ok(more) => chunk.extend_from_slice(&more),
                            Err(_) => break,
                        }
                    }
                    if btx.blocking_send(Frame::Bytes(chunk)).is_err() {
                        return;
                    }
                }
                // Other control senders outlive this tap, so dropping btx does
                // not make brx.recv return None.
                let _ = btx.blocking_send(Frame::TapEnded);
            });
            Some(screen)
        }
        Tap::Grid(rx, snap) => {
            let msg = if native_scene {
                visual_delivery.encode(&sess.live_screen(), 0, VisualEvent::Raw)
            } else { Some(encoding.encode(&snap)) };
            if let Some(msg) = msg { let _ = ws_tx.send(Message::Text(msg.into())).await; }
            web_src = Some(WebSrc::from_full(&snap));
            std::thread::spawn(move || {
                while let Ok(upd) = rx.recv() {
                    if btx.blocking_send(Frame::Grid(Box::new(upd))).is_err() {
                        break;
                    }
                }
            });
            None
        }
    };

    // 브라우저가 Ping 에 자동으로 돌려주는 Pong 의 마지막 시각. 폰 탭이
    // 백그라운드로 잠들면 TCP 는 한참 살아 있어서, 이걸 봐야 끊김-복원(아래)이
    // 언젠가는 돈다 — 안 보면 폰을 주머니에 넣은 것만으로 pane 이 좁은 채 남는다.
    let last_pong = std::sync::Arc::new(std::sync::Mutex::new(std::time::Instant::now()));
    let pong_in = last_pong.clone();

    let sess_in = sess.clone();
    let sess_sz = sess.clone();
    let self_sized = Arc::new(std::sync::Mutex::new(SelfSized::Idle));
    let self_sized_in = self_sized.clone();
    let self_sized_out = self_sized.clone();
    let output_session_id = self_id.clone();
    let input_session_id = self_id.clone();
    let replaced = Arc::new(tokio::sync::Notify::new());
    let replaced_input = replaced.clone();
    let mut last_size = (c, r);
    // 이 연결이 원본 격자를 쥐었다고 뷰어에게 답한 상태. 입력 쪽이 허가 순간 세우고,
    // 출력 쪽이 남(원본의 사람·더 늦게 만진 뷰어)에게 넘어간 것을 보고 `lost` 로 알린다 —
    // 표본 추출이 아니라 깃발이라 짧게 쥐었다 잃어도 놓치지 않는다.
    let viewport_held = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let viewport_held_in = viewport_held.clone();
    let viewport_lost = move |sess: &kasa_pty::PtySession| {
        viewport_held.load(std::sync::atomic::Ordering::Acquire)
            && sess.viewer_size_owner() != Some(viewport_token)
            && viewport_held.swap(false, std::sync::atomic::Ordering::AcqRel)
    };
    let lost_notice = || Message::Text(
        serde_json::json!({"t": "viewport", "granted": false, "lost": true}).to_string().into(),
    );
    // 화면이 위로 밀려 스크롤백으로 들어간 줄을 거울에게도 흘린다(`scrolled`). 이게
    // 없으면 폰은 살아 있는 화면만 받아 위로 넘길 지난 줄이 없다.
    let mut last_hist = sess.view_state().1;
    let to_browser = tokio::spawn(async move {
        // A large first screen must not delay reading keys for the newly attached pane.
        if let Some(screen) = initial_raw {
            if send_raw_chunks(&mut ws_tx, screen, codec).await.is_err() {
                return false;
            }
        }
        // Migration/replacement preserves the pane id but installs another
        // PtySession. A quiet terminal must reconnect too; this timer is local
        // only and must not turn the 30-second keepalive into a ping flood.
        let mut session_watch = tokio::time::interval(std::time::Duration::from_millis(250));
        session_watch.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut keepalive_at = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            if !websocket_session_is_current(&output_session_id, &sess_sz) {
                // No `gone`: the pane still exists under the same id. Closing
                // makes viewers reconnect, resubscribe and receive its new snapshot.
                return ws_tx.send(Message::Close(None)).await.is_ok();
            }
            // 조용할 때 ping 을 끼운다. 터널·리버스 프록시는 유휴 WebSocket 을
            // 끊는데(Cloudflare 무료 플랜 ~100초), 터미널은 아무 출력 없는 시간이
            // 길어서 반드시 걸린다. 30초면 그 절반이라 여유가 있다.
            let visual_deadline = visual_delivery.deadline();
            let incoming = tokio::select! {
                _ = session_watch.tick() => {
                    // Raw-byte subscribers do not receive publish_full_snapshot
                    // on a quiet GUI resize. Reattach atomically to the resized
                    // parser rather than mixing a new snapshot with queued old
                    // byte deltas. Grid subscribers already receive that frame.
                    // 이 연결의 viewport 요청이 바꾼 격자면 재접속하지 않는다(SelfSized 주석).
                    if viewport_lost(&sess_sz) && ws_tx.send(lost_notice()).await.is_err() {
                        break;
                    }
                    let foreign = match *self_sized_out.lock().unwrap() {
                        SelfSized::Idle => true,
                        SelfSized::Pending => false,
                        SelfSized::At(size) => size != sess_sz.size(),
                    };
                    if !want_grid && sess_sz.size() != last_size && foreign {
                        return ws_tx.send(Message::Close(None)).await.is_ok();
                    }
                    continue;
                },
                _ = replaced.notified() => continue,
                _ = tokio::time::sleep_until(keepalive_at) => Err(()),
                frame = async {
                    if let Some(subscription) = visual_subscription.as_mut() {
                        tokio::select! {
                            frame = brx.recv() => frame,
                            changed = subscription.changed.changed() => changed.ok().map(|_| Frame::Visual),
                            _ = async {
                                if let Some(deadline) = visual_deadline {
                                    tokio::time::sleep_until(deadline).await;
                                } else { std::future::pending::<()>().await; }
                            } => Some(Frame::VisualDeadline),
                        }
                    } else {
                        brx.recv().await
                    }
                } => Ok(frame),
            };
            keepalive_at = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
            // A queued EOF or frame may belong to the previous session. Check
            // again after awaiting it so it cannot terminate the replacement.
            if !websocket_session_is_current(&output_session_id, &sess_sz) {
                return ws_tx.send(Message::Close(None)).await.is_ok();
            }
            match incoming {
                Ok(Some(chunk)) => {
                    // PTY 격자가 바뀌었으면(divider·⤢·다른 미러) 바이트보다 먼저
                    // 알린다 — 미러 터미널이 낡은 격자로 새 바이트를 그리면 글자가
                    // 한 자씩 세로로 꺾이는 그 화면이 된다. 크기 변경은 반드시
                    // full snapshot 출력을 동반하므로(chunk) 여기서 보면 놓치지 않는다.
                    let now = sess_sz.size();
                    let self_caused = {
                        let mut marker = self_sized_out.lock().unwrap();
                        match *marker {
                            SelfSized::Pending => true,
                            SelfSized::At(size) if size == now => {
                                *marker = SelfSized::Idle;
                                true
                            }
                            _ => false,
                        }
                    };
                    if viewport_lost(&sess_sz) && ws_tx.send(lost_notice()).await.is_err() {
                        break;
                    }
                    if now != last_size {
                        if !want_grid && !self_caused {
                            // A byte delta can beat the quiet-resize timer.
                            // It cannot repair already-reflowed source history,
                            // and can itself have been queued at the old width.
                            // Reattach for an atomic history+screen snapshot;
                            // do not advance last_size and bypass the timer.
                            let _ = ws_tx.send(Message::Close(None)).await;
                            break;
                        }
                        last_size = now;
                        // raw 구독자의 자기-유발 변경은 viewport 처리기가 surface_key 까지
                        // 실은 size 와 스냅샷을 이 채널에 이미 넣었다 — 여기서 또 보내면
                        // 식별자 없는 size 가 앞질러 가 거울이 「원본이 바뀌었다」고 끊는다.
                        if want_grid {
                            let msg = serde_json::json!({
                                "t": "size", "cols": now.0, "rows": now.1, "mirror": mirrored,
                            })
                            .to_string();
                            if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    // 셸이 끝났다(reader 의 EOF 센티널) — 「gone」으로 거울의 재접속을
                    // 멈추게 하고 접는다. 안 접으면 이 핸들러가 세션 Arc 를 쥔 채 남아
                    // 세션이 안 죽고, 거울은 죽은 화면을 계속 비춘다(state.rs EOF 주석).
                    if matches!(&chunk, Frame::Grid(u) if u.eof) {
                        let _ = ws_tx
                            .send(Message::Text(
                                serde_json::json!({"t": "gone"}).to_string().into(),
                            ))
                            .await;
                        break;
                    }
                    let sent = match chunk {
                        Frame::TapEnded => return ws_tx.send(raw_tap_end_message(&sess_sz)).await.is_ok(),
                        Frame::Bytes(b) => send_raw_chunks(&mut ws_tx, b, codec).await,
                        // 그리드는 텍스트 프레임 — 입력(바이너리)과 섞이지 않는다.
                        Frame::Grid(u) => {
                            let (offset, hist) = sess_sz.view_state();
                            // 데스크톱이 위로 올라가 있으면 GUI 프레임은 지난 줄 창이다 — 거울에는
                            // 입력상자·상태줄이 있는 바닥 화면을 통째로 다시 떠서 준다.
                            // A reader frame queued before resize can arrive after its full snapshot.
                            // Scene notifications can overtake queued deltas at the same dimensions.
                            let u = if native_scene || offset > 0 || (u.cols, u.rows) != sess_sz.size() {
                                Box::new(sess_sz.live_screen())
                            } else {
                                u
                            };
                            let vc = view_cols.load(std::sync::atomic::Ordering::Relaxed);
                            if hist > last_hist {
                                // 이번 프레임에 스크롤백으로 들어간 줄 — 화면보다 먼저 보내야
                                // 받는 쪽이 「지난 줄 뒤에 새 화면」 순서로 잇는다. 오래된 순.
                                let k = (hist - last_hist).min(HISTORY_ROWS_MAX);
                                let rows = sess_sz.rows_above_live(k);
                                let msg = serde_json::json!({
                                    "t": "scrolled",
                                    "rows": encode_history_rows(&rows, u.cols, vc, glyphs),
                                })
                                .to_string();
                                if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                                    break;
                                }
                            }
                            last_hist = hist;
                            let src = web_src.get_or_insert_with(|| WebSrc::from_full(&u));
                            src.absorb(&u);
                            let msg = if native_scene {
                                let Some(msg) = visual_delivery.encode(&u, vc, VisualEvent::Raw) else { continue };
                                msg
                            } else if vc > 0 && vc != u.cols {
                                src.reflowed(vc, encoding)
                            } else {
                                encoding.encode(&u)
                            };
                            ws_tx.send(Message::Text(msg.into())).await
                        }
                        Frame::Reflow => {
                            let vc = view_cols.load(std::sync::atomic::Ordering::Relaxed);
                            if native_scene || web_src.as_ref().is_some_and(|src| {
                                (src.meta.cols, src.meta.rows) != sess_sz.size()
                            }) {
                                web_src = Some(WebSrc::from_full(&sess_sz.live_screen()));
                            }
                            let Some(src) = web_src.as_ref() else { continue };
                            // 폭이 원본으로 돌아가도 통째로 보낸다 — 접힌 격자를 걷어야 한다.
                            let msg = if native_scene {
                                let Some(msg) = visual_delivery.encode(&src.full_snapshot(), vc, VisualEvent::Raw) else { continue };
                                msg
                            } else if vc > 0 && vc != src.meta.cols {
                                src.reflowed(vc, encoding)
                            } else {
                                src.full_raw(encoding)
                            };
                            ws_tx.send(Message::Text(msg.into())).await
                        }
                        Frame::Visual | Frame::VisualDeadline => {
                            let event = if matches!(chunk, Frame::VisualDeadline) {
                                VisualEvent::Deadline
                            } else { VisualEvent::Published };
                            let raw = sess_sz.live_screen();
                            let src = WebSrc::from_full(&raw);
                            let vc = view_cols.load(std::sync::atomic::Ordering::Relaxed);
                            web_src = Some(src);
                            let Some(msg) = visual_delivery.encode(&raw, vc, event) else { continue };
                            ws_tx.send(Message::Text(msg.into())).await
                        }
                        Frame::Control(s) => ws_tx.send(Message::Text(s.into())).await,
                    };
                    if sent.is_err() {
                        break;
                    }
                }
                Ok(None) => {
                    // Backpressure drops a tap while the source keeps running;
                    // EOF alone may tell mirrors to remove the session.
                    let _ = ws_tx.send(raw_tap_end_message(&sess_sz)).await;
                    break;
                }
                Err(_) => {
                    // Pong 이 두 주기 넘게 없으면 피어가 잠든 것 — TCP 가 안 끊겨도
                    // 우리가 접어야 아래 복원이 돌아 pane 크기가 돌아온다.
                    let stale = pong_in
                        .lock()
                        .map(|t| t.elapsed() > std::time::Duration::from_secs(75))
                        .unwrap_or(false);
                    if stale {
                        break;
                    }
                    if ws_tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
        false
    });
    let pong_shell = last_pong.clone();
    let tag_surface = self_id.clone();
    let to_shell = tokio::spawn(async move {
        let mut logical_viewport = false;
        let mut tagged_at: Option<std::time::Instant> = None;
        while let Some(Ok(msg)) = ws_rx.next().await {
            if !websocket_session_is_current(&input_session_id, &sess_in) {
                // Drop obsolete input/resize/kill instead of touching the old
                // session. Keep this task alive until the sender flushes Close.
                replaced_input.notify_one();
                continue;
            }
            match msg {
                // 키 입력은 binary — 텍스트 채널과 섞이지 않아 파싱이 필요 없다.
                Message::Binary(b) => {
                    if let Ok(mut at) = REMOTE_TYPED.lock() { *at = Some(std::time::Instant::now()); }
                    if b.as_ref() == b"\r" {
                        if let Some((tag, drafts)) = &origin {
                            let agent = sess_in.active_agent();
                            if agent == Some(kasa_pty::AgentKind::Codex) {
                                // 망에서 한꺼번에 닿은 마지막 글자(IME 포함)가 Codex의 붙여넣기 배치에
                                // 남아 있으면 Enter도 줄바꿈이 된다. 입력창 판독도 그 배치가 그려진 뒤에 한다.
                                if let Some(last) = sess_in.last_key() {
                                    let remaining = CODEX_RAW_ENTER_GAP.saturating_sub(last.elapsed());
                                    if !remaining.is_zero() { tokio::time::sleep(remaining).await; }
                                }
                            }
                            if !websocket_session_is_current(&input_session_id, &sess_in) {
                                replaced_input.notify_one();
                                continue;
                            }
                            let draft = || retag_allowed(tagged_at) && drafts.composer_has_draft(&tag_surface);
                            if let Some(tag) = enter_tag(&b, tag, draft) {
                                let bracketed = agent == Some(kasa_pty::AgentKind::Codex) && sess_in.live_screen().bracketed_paste;
                                let (payload, gap) = origin_tag_input(&tag, agent, bracketed);
                                let _ = sess_in.send_bytes(payload.as_bytes());
                                tokio::time::sleep(gap).await;
                                tagged_at = Some(std::time::Instant::now());
                            }
                            if !websocket_session_is_current(&input_session_id, &sess_in) {
                                replaced_input.notify_one();
                                continue;
                            }
                        }
                    }
                    let _ = sess_in.send_bytes(&b);
                }
                Message::Text(t) => {
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else {
                        continue;
                    };
                    // `{"t":"history","rows":N}` — 살아 있는 화면 위의 지난 줄 N 개(오래된 순).
                    // 붙자마자 한 번 받아 두면 그 뒤로는 `scrolled` 가 이어 준다.
                    if v.get("t").and_then(|x| x.as_str()) == Some("history") {
                        let n = v
                            .get("rows")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(300)
                            .min(HISTORY_ROWS_MAX as u64) as usize;
                        let rows = sess_in.rows_above_live(n);
                        let (src_cols, _) = sess_in.size();
                        let vc = view_cols_in.load(std::sync::atomic::Ordering::Relaxed);
                        let msg = serde_json::json!({
                            "t": "history",
                            "rows": encode_history_rows(&rows, src_cols, vc, glyphs),
                        })
                        .to_string();
                        let _ = btx_shell.send(Frame::Control(msg)).await;
                        continue;
                    }
                    // `{"t":"view","cols":N}` — 거울 클라의 제 폭. 원본은 안 건드리고 서버가
                    // 그 폭으로 다시 접어 보낸다. 0 이면 원본 그대로.
                    if v.get("t").and_then(|x| x.as_str()) == Some("view") {
                        let n = v.get("cols").and_then(|x| x.as_u64()).unwrap_or(0).min(400) as u16;
                        if logical_viewport && n != 0 {
                            continue;
                        }
                        // 같은 폭을 되풀이해 알리면 무시 — 프레임마다 다시 접어 보내는 되먹임 차단.
                        if mirrored && view_cols_in.swap(n, std::sync::atomic::Ordering::Relaxed) != n {
                            let _ = btx_shell.send(Frame::Reflow).await;
                        }
                        continue;
                    }
                    if v.get("t").and_then(|x| x.as_str()) == Some("viewport") {
                        let mut clear_reflow = false;
                        let before = sess_in.size();
                        *self_sized_in.lock().unwrap() = SelfSized::Pending;
                        let granted = match v.get("op").and_then(|x| x.as_str()) {
                            Some("acquire" | "resize") => {
                                viewport_dimensions(&v).map_or(false, |(cols, rows)| {
                                    let result = if v["op"] == "acquire" {
                                        // Legacy wrapping must not reshape a newly negotiated PTY grid.
                                        logical_viewport = true;
                                        clear_reflow = view_cols_in.swap(
                                            0, std::sync::atomic::Ordering::Relaxed,
                                        ) != 0;
                                        sess_in.acquire_viewer_size(viewport_token, cols, rows)
                                    } else {
                                        sess_in.resize_viewer_size(viewport_token, cols, rows)
                                    };
                                    result.unwrap_or(false)
                                })
                            }
                            Some("release") => {
                                let _ = sess_in.release_viewer_size(viewport_token);
                                false
                            }
                            _ => false,
                        };
                        // A refused resize means someone touched the pane after us.
                        let lost = v["op"] == "resize" && !granted
                            && viewport_held_in.load(std::sync::atomic::Ordering::Acquire);
                        viewport_held_in.store(granted, std::sync::atomic::Ordering::Release);
                        if clear_reflow {
                            let _ = btx_shell.send(Frame::Reflow).await;
                        }
                        // raw 구독자는 격자가 바뀌어도 스냅샷을 못 받는다(publish_full_snapshot
                        // 은 그리드 tap 에만 간다). 남이 바꾼 격자면 출력 쪽이 연결을 닫아
                        // 재접속으로 받게 하지만, 자기 요청(acquire·resize·release)으로 바뀐
                        // 격자는 재접속이 곧 소유권 포기(acquire)거나 헛된 깜빡임(release)이라
                        // 그 길을 못 탄다 — 그래서 여기서 직접 밀어 넣는다. size 는 첫 악수와
                        // 같은 필드(id·surface_key)를 실어야 거울이 「다른 원본」이라 오해하지
                        // 않고, `snapshot` 표식이 「스냅샷이 뒤따르니 제자리에서 받아라」다.
                        let now = sess_in.size();
                        if !want_grid && now != before {
                            *self_sized_in.lock().unwrap() = SelfSized::At(now);
                            let (bytes, (cols, rows)) = sess_in.sized_snapshot_bytes_images(same_images);
                            let size = serde_json::json!({
                                "t": "size", "cols": cols, "rows": rows, "mirror": mirrored,
                                "id": input_session_id,
                                "surface_key": input_surface_key,
                                "snapshot": true,
                                "cell": kasa_pty::cell_pixels().map(|(w, h)| [w, h]),
                            })
                            .to_string();
                            let _ = btx_shell.send(Frame::Control(size)).await;
                            let _ = btx_shell.send(Frame::Bytes(bytes)).await;
                        } else {
                            *self_sized_in.lock().unwrap() = SelfSized::Idle;
                        }
                        let mut reply = serde_json::json!({"t": "viewport", "granted": granted});
                        if lost {
                            reply["lost"] = serde_json::json!(true);
                        }
                        let _ = btx_shell.send(Frame::Control(reply.to_string())).await;
                        continue;
                    }
                    if v.get("t").and_then(|x| x.as_str()) == Some("resize") {
                        let force = v.get("force").and_then(|x| x.as_bool()).unwrap_or(false);
                        if !mirrored || force || own {
                            let c = v.get("cols").and_then(|x| x.as_u64()).unwrap_or(80)
                                .clamp(20, 1000) as u16;
                            let r = v.get("rows").and_then(|x| x.as_u64()).unwrap_or(24)
                                .clamp(5, 1000) as u16;
                            if mirrored && !own {
                                // Legacy explicit fit also gets an identity, never a size-based restore.
                                let _ = sess_in.acquire_viewer_size(viewport_token, c, r);
                            } else {
                                let _ = sess_in.resize(c, r);
                            }
                        }
                    }
                    // 소유자의 명시적 종료(원격 pane 닫기). keep_session 의 강한
                    // Arc 를 놓고 연결을 접는다 — 남은 참조(다른 미러)가 다
                    // 떨어지면 Drop 이 셸을 죽인다. detach(그냥 끊기)와 이 길을
                    // 갈라 두는 것이 「미러링이 아니라 이사」 설계의 반쪽이다.
                    if v.get("t").and_then(|x| x.as_str()) == Some("kill") && own {
                        kasa_pty::release_session(&kill_id);
                        break;
                    }
                }
                // A further read flushes Tungstenite's automatically queued close reply.
                Message::Close(_) => continue,
                // 브라우저 네트워크 스택이 우리 Ping 에 자동으로 돌려주는 응답 —
                // 이 시각이 to_browser 의 잠든-피어 판정 재료다.
                Message::Pong(_) => {
                    if let Ok(mut t) = pong_shell.lock() {
                        *t = std::time::Instant::now();
                    }
                }
                _ => {}
            }
        }
    });
    // 한쪽이 끝나면 다른 쪽도 접는다. **셸은 여기서 안 죽는다** — `keep_session` 이
    // 붙들고 있어서, 다시 붙으면 하던 작업이 그대로 있다(셸이 exit 하면 EOF 를 보고
    // 스스로 빠진다).
    finish_websocket_tasks(to_browser, to_shell, std::time::Duration::from_secs(2)).await;
    unregister_viewer_ctl(&ctl_pane, ctl_token);
    drop(viewport);
}

fn websocket_session_is_current(id: &str, session: &Arc<kasa_pty::PtySession>) -> bool {
    kasa_pty::lookup_session(id).is_some_and(|current| Arc::ptr_eq(&current, session))
}

async fn finish_websocket_tasks(
    mut output: tokio::task::JoinHandle<bool>,
    mut input: tokio::task::JoinHandle<()>,
    close_grace: std::time::Duration,
) {
    tokio::select! {
        sent_close = &mut output => {
            // Dropping the reader immediately after sending Close can reset TCP with
            // unread input. Drive the peer's close reply before releasing the socket.
            let drained = matches!(sent_close, Ok(true))
                && tokio::time::timeout(close_grace, &mut input).await.is_ok();
            if !drained {
                input.abort();
                let _ = input.await;
            }
        }
        _ = &mut input => {
            output.abort();
            let _ = output.await;
        }
    }
}

/// 꼬리표와 Enter 사이 — 하네스가 꼬리표를 다 받아 그린 뒤 Enter 를 읽게.
const TAG_ENTER_GAP: std::time::Duration = std::time::Duration::from_millis(120);
const CODEX_RAW_ENTER_GAP: std::time::Duration = std::time::Duration::from_millis(250);

fn origin_tag_input(tag: &str, agent: Option<kasa_pty::AgentKind>, bracketed: bool) -> (String, std::time::Duration) {
    if agent == Some(kasa_pty::AgentKind::Codex) {
        if bracketed {
            // Codex의 raw paste-burst Enter 억제 창은 120ms다. 송신 시각의 120ms는
            // TUI가 처리한 시각의 120ms가 아니므로, 자동 꼬리표는 명시적 붙여넣기로 구분한다.
            return (format!("\x1b[200~{tag}\x1b[201~"), TAG_ENTER_GAP);
        }
        return (tag.to_string(), CODEX_RAW_ENTER_GAP);
    }
    (tag.to_string(), TAG_ENTER_GAP)
}

/// 꼬리표를 붙여 보낸 Enter 뒤, 하네스가 입력창을 비워 다시 그릴 때까지는 화면의 입력창이 보낸 글 그대로다.
/// 그 사이 두 번째 Enter 는 빈 입력창에 닿으므로 꼬리표를 다시 붙이면 꼬리표만 한 줄로 나간다.
const RETAG_GUARD: std::time::Duration = std::time::Duration::from_millis(1500);

fn retag_allowed(tagged_at: Option<std::time::Instant>) -> bool {
    tagged_at.is_none_or(|at| at.elapsed() >= RETAG_GUARD)
}

/// 폰·미러가 보낸 키 한 덩이가 Enter 하나이고 입력창에 쓰던 글이 있으면, 그 Enter 앞에 칠 출처 꼬리표(앞 칸 띄움).
/// 승인·고르기 창·빈 입력창·슬래시 명령에는 붙이지 않는다 — 글자가 메뉴를 고르거나 명령 인자가 된다(`draft` 가 가린다).
fn enter_tag(frame: &[u8], tag: &str, draft: impl FnOnce() -> bool) -> Option<String> {
    (frame == b"\r" && draft()).then(|| format!(" {tag}"))
}

/// 이 모듈 창구의 라우트. `router` 가 한 표로 합친 뒤 공통 레이어(Origin·토큰 가드)를 두른다.
pub(super) fn routes(backend: &Arc<dyn Backend>) -> axum::Router {
    let layout_ws_backend = backend.clone();
    axum::Router::new()
        .route(
            "/term/layout/ws",
            get(move |headers: HeaderMap, ws: WebSocketUpgrade| {
                term_layout_ws_handler(layout_ws_backend.clone(), headers, ws)
            }),
        )
        .route("/term/ws", get(term_ws_handler).layer(axum::Extension(backend.clone())))
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_lone_enter_over_a_draft_gets_the_origin_tag() {
        assert_eq!(super::enter_tag(b"\r", "⟦폰⟧", || true).as_deref(), Some(" ⟦폰⟧"));
        assert_eq!(super::enter_tag(b"\r", "⟦폰⟧", || false), None, "빈 입력창·승인 창엔 안 붙인다");
        let mut asked = false;
        assert_eq!(super::enter_tag(b"a\r", "⟦폰⟧", || { asked = true; true }), None, "Enter 하나가 아니면 묻지도 않는다");
        assert!(!asked);
    }

    #[test]
    fn a_second_enter_right_after_a_tagged_one_is_not_tagged_again() {
        let now = std::time::Instant::now();
        assert!(super::retag_allowed(None));
        assert!(!super::retag_allowed(Some(now)), "보낸 글이 아직 입력창에 보이는 사이");
        assert!(super::retag_allowed(now.checked_sub(super::RETAG_GUARD)));
    }

    #[test]
    fn codex_origin_tag_is_an_explicit_paste_without_submit() {
        use kasa_pty::AgentKind;
        let tag = " ⟦미러@fixture⟧";
        let (payload, gap) = super::origin_tag_input(tag, Some(AgentKind::Codex), true);
        assert_eq!(payload, format!("\x1b[200~{tag}\x1b[201~"));
        assert!(!payload.contains('\r'));
        assert_eq!(gap, super::TAG_ENTER_GAP);
        let (payload, gap) = super::origin_tag_input(tag, Some(AgentKind::Codex), false);
        assert_eq!(payload, tag);
        assert!(gap > super::TAG_ENTER_GAP);
        for agent in [Some(AgentKind::Claude), None] {
            for bracketed in [true, false] {
                assert_eq!(super::origin_tag_input(tag, agent, bracketed), (tag.into(), super::TAG_ENTER_GAP));
            }
        }
    }

    #[tokio::test]
    async fn a_sent_close_keeps_the_reader_until_the_peer_reply() {
        let (reply, peer_reply) = tokio::sync::oneshot::channel::<()>();
        let input = tokio::spawn(async move { let _ = peer_reply.await; });
        let output = tokio::spawn(async { true });
        let mut finish = tokio::spawn(super::finish_websocket_tasks(
            output, input, std::time::Duration::from_secs(60),
        ));
        assert!(tokio::time::timeout(std::time::Duration::from_millis(20), &mut finish).await.is_err());
        reply.send(()).expect("reader was cancelled before the close reply");
        tokio::time::timeout(std::time::Duration::from_secs(1), finish).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_missing_close_reply_is_bounded_and_a_failed_sender_does_not_wait() {
        for sent_close in [true, false] {
            let (reply, peer_reply) = tokio::sync::oneshot::channel::<()>();
            let input = tokio::spawn(async move { let _ = peer_reply.await; });
            let output = tokio::spawn(async move { sent_close });
            let grace = if sent_close { std::time::Duration::ZERO } else { std::time::Duration::from_secs(60) };
            tokio::time::timeout(std::time::Duration::from_secs(1), super::finish_websocket_tasks(output, input, grace))
                .await.unwrap();
            assert!(reply.send(()).is_err(), "unfinished reader leaked after shutdown");
        }
    }

    #[tokio::test]
    async fn a_disconnected_reader_stops_a_waiting_sender() {
        let (wake, wait) = tokio::sync::oneshot::channel::<()>();
        let output = tokio::spawn(async move { let _ = wait.await; false });
        let input = tokio::spawn(async {});
        tokio::time::timeout(std::time::Duration::from_secs(1), super::finish_websocket_tasks(
            output, input, std::time::Duration::from_secs(60),
        )).await.unwrap();
        assert!(wake.send(()).is_err());
    }

    #[derive(Clone)]
    struct MirrorInput(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for MirrorInput {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    fn replacement_source(
        id: &str,
        cols: u16,
    ) -> (std::sync::Arc<kasa_pty::PtySession>, crossbeam_channel::Sender<kasa_pty::ExtEvent>, MirrorInput) {
        let (events, receiver) = crossbeam_channel::unbounded();
        let input = MirrorInput(Default::default());
        let session = std::sync::Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: id.to_string(), cols, rows: 6, ..Default::default() },
            kasa_pty::ExternalIo {
                events: receiver, writer: Box::new(input.clone()), on_resize: std::sync::Arc::new(|_, _| {}),
            },
        ).unwrap());
        (session, events, input)
    }

    #[tokio::test]
    async fn compressed_native_mirror_preserves_snapshot_updates_input_and_resize() {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message;
        let id = format!("compressed-wire-{}", uuid::Uuid::new_v4());
        let (source, events, input) = replacement_source(&id, 80);
        kasa_pty::register_session(&id, &source);
        events.send(kasa_pty::ExtEvent::Bytes("\x1b[32m한글 표 │ INITIAL\x1b[0m".as_bytes().to_vec())).unwrap();
        wait_replacement_text(&source, "INITIAL").await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let backend: std::sync::Arc<dyn super::Backend> = std::sync::Arc::new(
            kasa_backend::standalone::StandaloneBackend::new(std::env::temp_dir()),
        );
        let router = super::routes(&backend);
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let (mut legacy, _) = tokio_tungstenite::connect_async(format!("ws://{address}/term/ws?pane={id}")).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while let Some(Ok(message)) = legacy.next().await {
                if let Message::Binary(bytes) = message {
                    assert!(String::from_utf8_lossy(&bytes).contains("INITIAL"));
                    assert_eq!(bytes[0], 0x1b);
                    return;
                }
            }
            panic!("legacy snapshot missing");
        }).await.unwrap();

        let local = format!("compressed-view-{}", uuid::Uuid::new_v4());
        let mirror_local = local.clone();
        let mirror = tokio::task::spawn_blocking(move || kasa_remote::remote::connect_view(
            kasa_remote::remote::RemoteSpec { base: format!("http://{address}"), pane: Some(id), cwd: None,
                token: None, identity: Default::default() }, &mirror_local,
        )).await.unwrap().unwrap();
        wait_replacement_text(&mirror.session, "한글 표 │ INITIAL").await;
        events.send(kasa_pty::ExtEvent::Bytes(b"\x1b[2;1HUPDATE".to_vec())).unwrap();
        wait_replacement_text(&mirror.session, "UPDATE").await;
        mirror.session.send_bytes(b"UNCHANGED INPUT").unwrap();
        mirror.session.send_bytes(b"\r").unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while input.0.lock().unwrap().len() < b"UNCHANGED INPUT\r".len() { tokio::task::yield_now().await; }
        }).await.unwrap();
        assert_eq!(&*input.0.lock().unwrap(), b"UNCHANGED INPUT\r", "shell mirror must never get an origin tag or a second Enter");
        assert!(kasa_remote::remote::set_viewport(&local, 100, 8));
        assert!(kasa_remote::remote::touch_source(&local));
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while mirror.session.size() != (100, 8) { tokio::task::yield_now().await; }
        }).await.unwrap();
        events.send(kasa_pty::ExtEvent::Bytes(b"\x1b[3;1HAFTER RESIZE".to_vec())).unwrap();
        wait_replacement_text(&mirror.session, "AFTER RESIZE").await;
        drop(mirror);
        let _ = legacy.close(None).await;
        server.abort();
    }

    #[tokio::test]
    async fn raw_tap_backpressure_reconnects_but_source_eof_is_gone() {
        let (source, events, _) = replacement_source("raw-tap-close-reason", 40);
        assert!(matches!(super::raw_tap_end_message(&source), super::Message::Close(_)));
        events.send(kasa_pty::ExtEvent::Eof).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !source.output_closed() { tokio::task::yield_now().await; }
        }).await.unwrap();
        let super::Message::Text(body) = super::raw_tap_end_message(&source) else { panic!("EOF must stop reconnecting") };
        assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["t"], "gone");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn oversized_file_graphics_streams_on_live_tap_and_snapshot() {
        use base64::Engine;
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message;
        let id = format!("large-graphics-{}", uuid::Uuid::new_v4());
        let mut png = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNomLAAAANEAbF61zYUAAAAAElFTkSuQmCC").unwrap();
        let mut text = b"tEXtaudit\0".to_vec();
        text.extend(std::iter::repeat_n(b'x', 60000));
        let crc = text.iter().fold(!0u32, |mut crc, byte| {
            crc ^= *byte as u32;
            for _ in 0..8 { crc = (crc >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(crc & 1))); }
            crc
        }) ^ !0u32;
        let mut ancillary = ((text.len() - 4) as u32).to_be_bytes().to_vec();
        ancillary.extend(text);
        ancillary.extend(crc.to_be_bytes());
        png.splice(png.len() - 12..png.len() - 12, ancillary);
        let path = std::env::temp_dir().join(format!("{id}.png"));
        std::fs::write(&path, &png).unwrap();
        let source = std::sync::Arc::new(kasa_pty::PtySession::start(kasa_pty::PtyOptions {
            shell: Some("/bin/sh".into()), cols: 40, rows: 6, pane_id: id.clone(), ..Default::default()
        }).unwrap());
        kasa_pty::register_session(&id, &source);
        source.send_bytes(b"stty -echo; printf 'READY\\n'\n").unwrap();
        wait_replacement_text(&source, "READY").await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let url = format!("ws://{address}/term/ws?pane={id}&own=0");
        let mut client = tokio_tungstenite::connect_async(&url).await.unwrap().0;
        let (live, live_events, _) = replacement_source("large-graphics-live", 40);
        assert!(matches!(client.next().await.unwrap().unwrap(), Message::Text(_)));
        assert!(matches!(client.next().await.unwrap().unwrap(), Message::Binary(_)));
        let file = base64::engine::general_purpose::STANDARD.encode(path.to_str().unwrap());
        let command = format!("printf '\\033[2;3H\\033_Ga=T,t=f,f=100,i=71,p=1,c=4,r=2,C=1,q=2;%s\\033\\\\' '{file}'; printf 'PIXELS_%s' 'READY'\n");
        source.send_bytes(command.as_bytes()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(Ok(Message::Binary(bytes))) = client.next().await {
                assert!(bytes.len() <= kasa_wire::terminal_wire::CHUNK);
                live_events.send(kasa_pty::ExtEvent::Bytes(bytes.to_vec())).unwrap();
                if bytes.windows(b"PIXELS_READY".len()).any(|window| window == b"PIXELS_READY") {
                    return;
                }
            }
            panic!("raw stream ended before the output following the image");
        }).await.unwrap();
        wait_replacement_text(&live, "PIXELS_READY").await;
        let images = live.live_screen().inline_images;
        assert_eq!(images.len(), 1);
        assert_eq!(std::fs::read(&images[0].path).unwrap(), png);
        assert!(!source.output_closed());
        std::fs::remove_file(&path).unwrap();

        let (mirror, mirror_events, _) = replacement_source("large-graphics-replay", 40);
        let mut reconnected = tokio_tungstenite::connect_async(&url).await.unwrap().0;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let _ = reconnected.next().await.unwrap().unwrap();
            while let Some(Ok(Message::Binary(bytes))) = reconnected.next().await {
                assert!(bytes.len() <= kasa_wire::terminal_wire::CHUNK);
                mirror_events.send(kasa_pty::ExtEvent::Bytes(bytes.to_vec())).unwrap();
                if bytes.windows(b"PIXELS_READY".len()).any(|window| window == b"PIXELS_READY") {
                    return;
                }
            }
            panic!("reconnected snapshot omitted the output following the image");
        }).await.unwrap();
        wait_replacement_text(&mirror, "PIXELS_READY").await;
        let images = mirror.live_screen().inline_images;
        assert_eq!(images.len(), 1);
        assert_eq!(std::fs::read(&images[0].path).unwrap(), png);
        source.send_bytes(b"exit\n").unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while let Some(Ok(message)) = reconnected.next().await {
                if let Message::Text(text) = message {
                    if serde_json::from_str::<serde_json::Value>(&text).unwrap()["t"] == "gone" { return; }
                }
            }
            panic!("actual EOF did not end the mirror");
        }).await.unwrap();
        server.abort();
    }

    async fn wait_replacement_text(session: &kasa_pty::PtySession, text: &str) {
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            while !session.visible_text(6).contains(text) {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }).await.expect("replacement screen did not arrive");
    }

    #[tokio::test]
    async fn raw_resize_reconnects_before_new_size_or_delta_for_quiet_and_busy_sources() {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::Message;
        for emit_delta in [false, true] {
            let id = format!("raw-resize-http-{}", uuid::Uuid::new_v4());
            let (source, events, _) = replacement_source(&id, 26);
            events.send(kasa_pty::ExtEvent::Bytes(b"ORIGINAL".to_vec())).unwrap();
            wait_replacement_text(&source, "ORIGINAL").await;
            kasa_pty::register_session(&id, &source);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
            let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            let url = format!("ws://{addr}/term/ws?pane={id}&own=0");
            let (mut client, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(message)) = client.next().await {
                    if matches!(message, Message::Binary(ref bytes) if String::from_utf8_lossy(bytes).contains("ORIGINAL")) { return; }
                }
                panic!("initial raw snapshot missing");
            }).await.unwrap();
            // Let the watcher's initial tick run. The busy case then wakes
            // the byte branch before its next interval rather than relying
            // exclusively on quiet-resize polling.
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            source.resize(93, 6).unwrap();
            if emit_delta { events.send(kasa_pty::ExtEvent::Bytes(b"RESIZED_OUTPUT".to_vec())).unwrap(); }
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(message)) = client.next().await {
                    match message {
                        Message::Close(_) => return,
                        Message::Text(text) => assert_ne!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["t"], "size",
                            "raw size+delta bypassed authoritative history resubscription"),
                        Message::Binary(_) => panic!("queued raw delta crossed resize before snapshot"),
                        _ => {},
                    }
                }
                panic!("source did not close raw stream for resnapshot");
            }).await.unwrap();
            drop(client);
            let (mut fresh, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            let first = tokio::time::timeout(std::time::Duration::from_secs(3), fresh.next()).await.unwrap().unwrap().unwrap();
            let Message::Text(size) = first else { panic!("snapshot missing its size handshake") };
            let size: serde_json::Value = serde_json::from_str(&size).unwrap();
            assert_eq!(size["cols"], 93);
            drop(fresh);
            server.abort();
            let _ = events.send(kasa_pty::ExtEvent::Eof);
        }
    }

    #[tokio::test]
    async fn websocket_session_replacement_closes_quiet_views_without_gone_or_stale_input() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};
        type Client = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

        async fn snapshot(client: &mut Client, expected: &str) {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(message)) = client.next().await {
                    match message {
                        Message::Binary(bytes) if String::from_utf8_lossy(&bytes).contains(expected) => return,
                        Message::Text(text) if text.contains(expected) => return,
                        Message::Close(_) => panic!("closed before initial snapshot"),
                        _ => {}
                    }
                }
                panic!("missing initial snapshot");
            }).await.unwrap();
        }

        async fn replaced_close(client: &mut Client) {
            tokio::time::timeout(std::time::Duration::from_millis(750), async {
                while let Some(message) = client.next().await {
                    let message = message.expect("replacement dropped TCP before the close frame");
                    match message {
                        Message::Close(_) => return,
                        Message::Text(text) => assert_ne!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["t"], "gone"),
                        Message::Ping(_) => panic!("replacement watcher must not send keepalive pings"),
                        _ => {}
                    }
                }
                panic!("replacement did not flush a close frame");
            }).await.expect("quiet replacement was not detected promptly");
        }

        for grid in [false, true] {
            let id = format!("swap-http-test-{}", uuid::Uuid::new_v4());
            let (old, old_events, old_input) = replacement_source(&id, 21);
            let (new, new_events, new_input) = replacement_source(&id, 37);
            old_events.send(kasa_pty::ExtEvent::Bytes(b"OLD-SOURCE".to_vec())).unwrap();
            new_events.send(kasa_pty::ExtEvent::Bytes(b"NEW-SOURCE".to_vec())).unwrap();
            wait_replacement_text(&old, "OLD-SOURCE").await;
            wait_replacement_text(&new, "NEW-SOURCE").await;
            kasa_pty::register_session(&id, &old);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
            let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            let url = format!("ws://{addr}/term/ws?pane={id}&grid={}", u8::from(grid));
            let (mut quiet, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            let (mut typing, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            snapshot(&mut quiet, "OLD-SOURCE").await;
            snapshot(&mut typing, "OLD-SOURCE").await;

            kasa_pty::register_session(&id, &new);
            // The old Arc remains alive and silent. Neither EOF nor fresh PTY
            // output can accidentally provide the wakeup this test requires.
            typing.send(Message::Binary(b"STALE-KEYS".to_vec().into())).await.unwrap();
            replaced_close(&mut quiet).await;
            replaced_close(&mut typing).await;
            assert!(old_input.0.lock().unwrap().is_empty());
            assert!(new_input.0.lock().unwrap().is_empty());

            let (mut reconnected, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
            snapshot(&mut reconnected, "NEW-SOURCE").await;
            reconnected.send(Message::Binary(b"NEW-KEYS".to_vec().into())).await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while new_input.0.lock().unwrap().is_empty() {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            }).await.unwrap();
            assert_eq!(&*new_input.0.lock().unwrap(), b"NEW-KEYS");
            assert!(old_input.0.lock().unwrap().is_empty());
            let _ = quiet.close(None).await;
            let _ = typing.close(None).await;
            reconnected.close(None).await.unwrap();
            old_events.send(kasa_pty::ExtEvent::Eof).unwrap();
            new_events.send(kasa_pty::ExtEvent::Eof).unwrap();
            server.abort();
        }
    }

    #[tokio::test]
    async fn websocket_rejects_reused_number_before_any_source_frame() {
        use futures_util::StreamExt;
        let id = format!("identity-guard-{}", uuid::Uuid::new_v4());
        let (source, events, _) = replacement_source(&id, 21);
        events.send(kasa_pty::ExtEvent::Bytes(b"WRONG-SURFACE".to_vec())).unwrap();
        wait_replacement_text(&source, "WRONG-SURFACE").await;
        kasa_pty::register_session(&id, &source);
        kasa_collab::surface_keys::set(&id, "replacement-key");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (mut viewer, _) = tokio_tungstenite::connect_async(
            format!("ws://{addr}/term/ws?pane={id}&surface_key=legacy%3A%254")
        ).await.unwrap();
        let message = tokio::time::timeout(std::time::Duration::from_secs(2), viewer.next())
            .await.unwrap().unwrap().unwrap();
        let payload: serde_json::Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        assert_eq!(payload["t"], "gone");
        assert_eq!(payload["reason"], "surface_identity_changed");
        kasa_collab::surface_keys::remove(&id);
        events.send(kasa_pty::ExtEvent::Eof).unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn websocket_session_replacement_desktop_mirror_reconnects_to_new_screen_and_input() {
        let id = format!("swap-desktop-test-{}", uuid::Uuid::new_v4());
        let (old, old_events, old_input) = replacement_source(&id, 21);
        let (new, new_events, new_input) = replacement_source(&id, 37);
        old_events.send(kasa_pty::ExtEvent::Bytes(b"OLD-DESKTOP".to_vec())).unwrap();
        new_events.send(kasa_pty::ExtEvent::Bytes(b"NEW-DESKTOP".to_vec())).unwrap();
        wait_replacement_text(&old, "OLD-DESKTOP").await;
        wait_replacement_text(&new, "NEW-DESKTOP").await;
        kasa_pty::register_session(&id, &old);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let local = format!("mirror-swap-client-{}", uuid::Uuid::new_v4());
        let mirror = tokio::task::spawn_blocking(move || kasa_remote::remote::connect_view(
            kasa_remote::remote::RemoteSpec {
                base: format!("http://{addr}"), pane: Some(id), cwd: None, token: None,
                identity: kasa_remote::remote::RemoteIdentity::default(),
            }, &local,
        )).await.unwrap().unwrap();
        wait_replacement_text(&mirror.session, "OLD-DESKTOP").await;
        kasa_pty::register_session(&mirror.remote_id, &new);
        wait_replacement_text(&mirror.session, "NEW-DESKTOP").await;
        assert!(!mirror.session.visible_text(6).contains("OLD-DESKTOP"));
        mirror.session.send_bytes(b"AFTER-MOVE").unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while new_input.0.lock().unwrap().is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }).await.unwrap();
        assert_eq!(&*new_input.0.lock().unwrap(), b"AFTER-MOVE");
        assert!(old_input.0.lock().unwrap().is_empty());
        drop(mirror);
        old_events.send(kasa_pty::ExtEvent::Eof).unwrap();
        new_events.send(kasa_pty::ExtEvent::Eof).unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn websocket_glyph_segments_are_opt_in_for_full_and_delta_grids() {
        use futures_util::StreamExt;
        use serde_json::{json, Value};
        use std::sync::Arc;
        use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

        async fn next_grid(ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>) -> Value {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["t"] == "grid" { return value; }
                }
                panic!("grid stream ended");
            }).await.unwrap()
        }

        let pane = format!("glyph-http-test-{}", uuid::Uuid::new_v4());
        let (events, receiver) = crossbeam_channel::unbounded();
        let source = Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: pane.clone(), cols: 20, rows: 3, ..Default::default() },
            kasa_pty::ExternalIo {
                events: receiver, writer: Box::new(std::io::sink()), on_resize: Arc::new(|_, _| {}),
            },
        ).unwrap());
        kasa_pty::register_session(&pane, &source);
        events.send(kasa_pty::ExtEvent::Bytes("A⎿B가".as_bytes().to_vec())).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while !source.visible_text(3).contains("A⎿B가") {
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        }).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let url = format!("ws://{address}/term/ws?pane={pane}&grid=1");
        let (mut legacy, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        let (mut glyphs, _) = tokio_tungstenite::connect_async(format!("{url}&glyphs=1")).await.unwrap();
        let old = next_grid(&mut legacy).await;
        let segmented = next_grid(&mut glyphs).await;
        let old_run = old["dirty"][0][1][0].as_array().unwrap();
        let new_run = segmented["dirty"][0][1][0].as_array().unwrap();
        assert_eq!(old_run.len(), 4);
        assert_eq!(&new_run[..4], old_run);
        assert_eq!(new_run[4], json!([["A", 1], ["⎿", 1], ["B", 1], ["가", 2]]));
        events.send(kasa_pty::ExtEvent::Bytes(b"X".to_vec())).unwrap();
        assert_eq!(next_grid(&mut legacy).await["dirty"][0][1][0].as_array().unwrap().len(), 4);
        assert_eq!(next_grid(&mut glyphs).await["dirty"][0][1][0].as_array().unwrap().len(), 5);
        source.resize(30, 4).unwrap();
        assert_eq!(next_grid(&mut legacy).await["dirty"][0][1][0].as_array().unwrap().len(), 4);
        assert_eq!(next_grid(&mut glyphs).await["dirty"][0][1][0].as_array().unwrap().len(), 5);
        legacy.close(None).await.unwrap();
        glyphs.close(None).await.unwrap();
        let _ = events.send(kasa_pty::ExtEvent::Eof);
        server.abort();
    }

    #[tokio::test]
    async fn grid_images_are_opt_in_and_assets_are_scoped_to_the_source() {
        use std::sync::Arc;
        use base64::Engine;
        use futures_util::{SinkExt, StreamExt};
        use serde_json::{json, Value};
        use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

        async fn next_grid(
            ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
            accept: impl Fn(&Value) -> bool,
        ) -> Value {
            tokio::time::timeout(std::time::Duration::from_secs(4), async {
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["t"] == "grid" && accept(&value) { return value; }
                }
                panic!("grid stream ended");
            }).await.unwrap()
        }

        let pane = format!("grid-image-test-{}", uuid::Uuid::new_v4());
        let (events, receiver) = crossbeam_channel::unbounded();
        let source = Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: pane.clone(), cols: 24, rows: 8, ..Default::default() },
            kasa_pty::ExternalIo {
                events: receiver, writer: Box::new(std::io::sink()), on_resize: Arc::new(|_, _| {}),
            },
        ).unwrap());
        kasa_pty::register_session(&pane, &source);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = axum::Router::new()
            .route("/term/ws", axum::routing::get(super::term_ws_handler))
            .route("/term/grid-image", axum::routing::get(super::super::term_assets::term_grid_image));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let url = format!("ws://{address}/term/ws?pane={pane}&grid=1");
        let (mut phone, _) = tokio_tungstenite::connect_async(format!("{url}&inline_images=1")).await.unwrap();
        assert_eq!(next_grid(&mut phone, |_| true).await["images"], json!([]));
        let (mut old, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        assert!(next_grid(&mut old, |_| true).await.get("images").is_none());

        let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNomLAAAANEAbF61zYUAAAAAElFTkSuQmCC";
        let png = base64::engine::general_purpose::STANDARD.decode(b64).unwrap();
        events.send(kasa_pty::ExtEvent::Bytes(
            format!("\x1b[2;3H\x1b_Ga=T,f=100,i=71,c=4,r=2,C=1,q=2;{b64}\x1b\\").into_bytes()
        )).unwrap();
        let frame = next_grid(&mut phone, |v| v["images"].as_array().is_some_and(|a| !a.is_empty())).await;
        let image = &frame["images"][0];
        let id = image["id"].as_str().unwrap();
        assert_eq!(image["row"], 1);
        assert_eq!(image["col"], 2);
        assert_eq!(image["cols"], 4);
        assert_eq!(image["rows"], 2);
        assert_eq!(image["clip"], json!({"row":1,"col":2,"cols":4,"rows":2}));
        assert!(image.get("path").is_none());
        let client = reqwest::Client::new();
        let asset = format!("http://{address}/term/grid-image?pane={pane}&id={id}");
        let response = client.get(&asset).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["content-type"], "image/png");
        assert_eq!(response.bytes().await.unwrap().as_ref(), png.as_slice());
        for query in [format!("pane=other&id={id}"), format!("pane={pane}&id=99999"), format!("pane={pane}&id=/tmp/test")] {
            assert_eq!(client.get(format!("http://{address}/term/grid-image?{query}")).send().await.unwrap().status(), 404);
        }

        events.send(kasa_pty::ExtEvent::Bytes(
            format!("\x1b[5;2H\x1b]1337;File=name=b3Nj;width=6;inline=1:{b64}\x07").into_bytes()
        )).unwrap();
        let frame = next_grid(&mut phone, |v| v["images"].as_array().is_some_and(|a| a.len() == 2)).await;
        let osc = &frame["images"][1];
        assert_eq!(osc["row"], 4);
        assert_eq!(osc["col"], 1);
        assert_eq!(osc["cols"], 6);
        assert!(osc["clip"].is_null());
        let osc_id = osc["id"].as_str().unwrap();
        let response = client.get(format!("http://{address}/term/grid-image?pane={pane}&id={osc_id}")).send().await.unwrap();
        assert_eq!(response.bytes().await.unwrap().as_ref(), png.as_slice());

        let (mut late, _) = tokio_tungstenite::connect_async(format!("{url}&inline_images=1")).await.unwrap();
        assert_eq!(next_grid(&mut late, |_| true).await["images"], frame["images"]);
        phone.send(Message::Text(json!({"t":"view","cols":12}).to_string().into())).await.unwrap();
        assert_eq!(next_grid(&mut phone, |v| v["cols"] == 12).await["images"], json!([]));
        phone.send(Message::Text(json!({"t":"view","cols":0}).to_string().into())).await.unwrap();
        assert_eq!(next_grid(&mut phone, |v| v["cols"] == 24).await["images"], frame["images"]);
        events.send(kasa_pty::ExtEvent::Bytes(b"\x1b_Ga=d,d=I,i=71,q=2;\x1b\\".to_vec())).unwrap();
        let gone = next_grid(&mut phone, |v| v["images"].as_array().is_some_and(|a| a.len() == 1)).await;
        assert_eq!(gone["images"][0]["id"], osc_id);
        assert_eq!(client.get(asset).send().await.unwrap().status(), 404);
        let _ = events.send(kasa_pty::ExtEvent::Eof);
        server.abort();
    }

    #[tokio::test]
    async fn native_scene_websocket_is_atomic_clears_stale_output_and_scopes_assets() {
        use futures_util::StreamExt;
        use serde_json::{json, Value};
        use std::sync::Arc;
        use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

        async fn next_kind(
            ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
            kind: &str,
        ) -> Value {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["t"] == kind { return value; }
                }
                panic!("websocket ended before {kind}");
            }).await.expect("scene frame timeout")
        }

        let pane = format!("scene-http-test-{}", uuid::Uuid::new_v4());
        let (events, receiver) = crossbeam_channel::unbounded();
        let source = Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: pane.clone(), cols: 21, rows: 6, ..Default::default() },
            kasa_pty::ExternalIo {
                events: receiver, writer: Box::new(std::io::sink()), on_resize: Arc::new(|_, _| {}),
            },
        ).unwrap());
        kasa_pty::register_session(&pane, &source);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = axum::Router::new()
            .route("/term/ws", axum::routing::get(super::term_ws_handler))
            .route("/term/visual-asset", axum::routing::get(super::term_visual_asset))
            .route("/term/visual-builtin/{name}", axum::routing::get(super::term_visual_builtin));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let url = format!("ws://{address}/term/ws?pane={pane}&grid=1&glyphs=1");
        let (mut standalone, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        assert!(next_kind(&mut standalone, "size").await["capabilities"].get("native_scene").is_none());
        standalone.close(None).await.unwrap();

        kasa_wire::visual::register_producer(Arc::new(|| {}));
        let (mut ws, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        assert_eq!(next_kind(&mut ws, "size").await["capabilities"]["native_scene"], 1);
        assert!(next_kind(&mut ws, "grid").await["scene"].is_null());
        let raw = source.live_screen();
        let mut composed: Vec<_> = raw.dirty.iter().map(|(_, row)| row.clone()).collect();
        composed[0][0].ch = 'X';
        let asset = kasa_wire::visual::register_inline_asset(&pane, 7,
            Arc::from(&b"\x89PNG\r\n\x1a\nfixture"[..])).unwrap();
        assert!(kasa_wire::visual::publish(kasa_wire::visual::PaneVisualFrame {
            pane_id: pane.clone(), source_key: kasa_wire::visual::source_key(&raw, 0).unwrap(),
            raw_snapshot: raw.clone(),
            scene_revision: 1, cols: raw.cols, rows: raw.rows, offset: 0, composed_cells: composed,
            overlays: vec![kasa_wire::visual::VisualOverlay {
                id: "fixture-picture".into(), rect: kasa_wire::visual::VisualRect { x: 0.0, y: 0.0, width: 2.0, height: 2.0 },
                clip: None, z: 1, fit: "scale-down".into(), anchor: "center".into(),
                asset: kasa_wire::visual::VisualAsset::Inline { id: asset.clone() }, motion: None,
            }],
        }));
        let decorated = next_kind(&mut ws, "grid").await;
        assert_eq!(decorated["dirty"][0][1][0].as_array().unwrap().len(), 5);
        assert_eq!(decorated["dirty"][0][1][0][0], "X");
        assert_eq!(decorated["scene"]["overlays"][0]["asset"]["id"], asset);
        assert_eq!(decorated["sourceKey"], decorated["scene"]["sourceKey"]);
        assert_eq!(decorated["sceneRevision"], 1);

        // Each native composition intentionally trails one more PTY write at the same size.
        // Completed native frames must keep arriving without raw-logo frames between them.
        for revision in 2..8 {
            let marker = format!("L{revision}");
            events.send(kasa_pty::ExtEvent::Bytes(format!("\r{marker}").into_bytes())).unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while !source.visible_text(6).contains(&marker) {
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                }
            }).await.unwrap();
            let captured = source.live_screen();
            let captured_key = kasa_wire::visual::source_key(&captured, 0).unwrap();
            events.send(kasa_pty::ExtEvent::Bytes(b".".to_vec())).unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while kasa_wire::visual::source_key(&source.live_screen(), 0).as_ref() == Some(&captured_key) {
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                }
            }).await.unwrap();
            let mut next = kasa_wire::visual::latest_scene(&pane, 21, 6).unwrap().as_ref().clone();
            next.raw_snapshot = captured.clone();
            next.source_key = captured_key;
            next.scene_revision = revision;
            next.composed_cells = captured.dirty.iter().map(|(_, row)| row.clone()).collect();
            next.composed_cells[0][0].ch = 'N';
            assert!(kasa_wire::visual::publish(next));
            let rendered = next_kind(&mut ws, "grid").await;
            assert_eq!(rendered["sceneRevision"], revision, "streaming raw output displaced a completed scene");
            assert!(rendered["dirty"][0][1][0][0].as_str().unwrap().starts_with('N'));
            assert_eq!(rendered["cursor"], json!([captured.cursor_row, captured.cursor_col]),
                "composed cells must retain their own source cursor metadata");
        }

        let client = reqwest::Client::new();
        let asset_url = format!("http://{address}/term/visual-asset?pane={pane}&id={asset}");
        let response = client.get(&asset_url).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["content-type"], "image/png");
        assert_eq!(client.get(format!("http://{address}/term/visual-asset?pane=other&id={asset}"))
            .send().await.unwrap().status(), 404);
        assert_eq!(client.get(format!("http://{address}/term/visual-asset?pane={pane}&id=not-a-file"))
            .send().await.unwrap().status(), 404);
        assert_eq!(client.get(format!("http://{address}/term/visual-builtin/unknown"))
            .send().await.unwrap().status(), 404);

        events.send(kasa_pty::ExtEvent::Bytes(b"\x1b[2J\x1b[HA".to_vec())).unwrap();
        let cleared = next_kind(&mut ws, "grid").await;
        assert!(cleared["scene"].is_null());
        assert_eq!(cleared["dirty"][0][1][0][0], "A");
        assert_eq!(cleared["dirty"].as_array().unwrap().len(), 6);
        source.resize(30, 8).unwrap();
        let resized = next_kind(&mut ws, "grid").await;
        assert!(resized["scene"].is_null());
        assert_eq!((resized["cols"].clone(), resized["rows"].clone()), (json!(30), json!(8)));
        ws.close(None).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while kasa_wire::visual::subscribed_panes().contains(&pane) {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }).await.unwrap();
        let expired = client.get(&asset_url).send().await.unwrap();
        assert_eq!(expired.status(), 404);
        assert_eq!(expired.headers()["cache-control"], "no-store");
        let _ = events.send(kasa_pty::ExtEvent::Eof);
        server.abort();
    }

    #[tokio::test]
    async fn viewport_quiet_grid_tracks_acquire_resize_release_after_legacy_view() {
        use futures_util::{SinkExt, StreamExt};
        use serde_json::{json, Value};
        use std::sync::Arc;
        use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

        async fn next_grid(
            ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
        ) -> Value {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["t"] == "grid" {
                        return value;
                    }
                }
                panic!("websocket ended before grid");
            }).await.expect("quiet PTY did not publish a grid")
        }

        async fn assert_full_grid(
            ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
            cols: u16,
            rows: u16,
        ) {
            let frame = next_grid(ws).await;
            assert_eq!((frame["cols"].as_u64(), frame["rows"].as_u64()),
                (Some(cols as u64), Some(rows as u64)), "{frame}");
            let dirty = frame["dirty"].as_array().expect("grid has rows");
            assert_eq!(dirty.len(), rows as usize, "every row must arrive without PTY output");
            for (index, row) in dirty.iter().enumerate() {
                assert_eq!(row[0], index);
            }
            // A delayed reader/control frame must not undo the newly delivered dimensions.
            while let Ok(Some(Ok(Message::Text(text)))) = tokio::time::timeout(
                std::time::Duration::from_millis(60), ws.next(),
            ).await {
                let value: Value = serde_json::from_str(&text).unwrap();
                if value["t"] == "grid" {
                    assert_eq!((value["cols"].as_u64(), value["rows"].as_u64()),
                        (Some(cols as u64), Some(rows as u64)), "stale grid: {value}");
                }
            }
        }

        for legacy_cols in [0, 162] {
            let id = format!("quiet-viewport-test-{}", uuid::Uuid::new_v4());
            let (_events_tx, events_rx) = crossbeam_channel::unbounded();
            let sess = Arc::new(kasa_pty::PtySession::start_external(
                kasa_pty::PtyOptions { pane_id: id.clone(), cols: 21, rows: 6, ..Default::default() },
                kasa_pty::ExternalIo {
                    events: events_rx,
                    writer: Box::new(std::io::sink()),
                    on_resize: Arc::new(|_, _| {}),
                },
            ).unwrap());
            kasa_pty::register_session(&id, &sess);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let router = axum::Router::new()
                .route("/term/ws", axum::routing::get(super::term_ws_handler));
            let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            let (mut ws, _) = tokio_tungstenite::connect_async(
                format!("ws://{addr}/term/ws?pane={id}&grid=1"),
            ).await.unwrap();
            assert_full_grid(&mut ws, 21, 6).await;
            if legacy_cols != 0 {
                ws.send(Message::Text(json!({"t":"view", "cols":legacy_cols}).to_string().into()))
                    .await.unwrap();
                assert_full_grid(&mut ws, legacy_cols, 6).await;
            }
            for (op, cols, rows) in [("acquire", 162, 43), ("resize", 49, 45), ("release", 21, 6)] {
                ws.send(Message::Text(json!({"t":"viewport", "op":op, "cols":cols, "rows":rows})
                    .to_string().into())).await.unwrap();
                assert_full_grid(&mut ws, cols, rows).await;
            }
            ws.close(None).await.unwrap();
            server.abort();
        }
    }

    #[tokio::test]
    async fn source_touch_tells_the_holding_raw_mirror_it_lost_before_reattaching() {
        use futures_util::{SinkExt, StreamExt};
        use serde_json::{json, Value};
        use std::sync::Arc;
        use tokio_tungstenite::tungstenite::Message;

        let id = format!("viewport-latest-{}", uuid::Uuid::new_v4());
        let (_events_tx, events_rx) = crossbeam_channel::unbounded();
        let sess = Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: id.clone(), cols: 32, rows: 23, ..Default::default() },
            kasa_pty::ExternalIo {
                events: events_rx,
                writer: Box::new(std::io::sink()),
                on_resize: Arc::new(|_, _| {}),
            },
        ).unwrap());
        kasa_pty::register_session(&id, &sess);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/term/ws?pane={id}&own=0"))
            .await.unwrap();
        let mut texts = Vec::<Value>::new();
        let next_text = async |ws: &mut tokio_tungstenite::WebSocketStream<_>| -> Option<Value> {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    match ws.next().await {
                        Some(Ok(Message::Text(text))) => return Some(serde_json::from_str(&text).unwrap()),
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return None,
                        Some(Ok(_)) => {}
                    }
                }
            }).await.expect("websocket response timeout")
        };
        let size = next_text(&mut ws).await.unwrap();
        assert_eq!(size["capabilities"]["viewport_latest"], 1);
        ws.send(Message::Text(json!({"t":"viewport", "op":"acquire", "cols":180, "rows":50})
            .to_string().into())).await.unwrap();
        loop {
            let v = next_text(&mut ws).await.unwrap();
            if v["t"] == "viewport" { assert_eq!(v["granted"], true); break; }
        }
        assert_eq!(sess.size(), (180, 50));
        assert!(sess.reclaim_viewer_sizes().unwrap());
        assert_eq!(sess.size(), (32, 23));
        while let Some(v) = next_text(&mut ws).await {
            texts.push(v);
        }
        let lost = texts.iter().position(|v| v["t"] == "viewport" && v["lost"] == true);
        assert!(lost.is_some(), "the viewer must learn it lost the grid: {texts:?}");
        server.abort();
    }

    #[tokio::test]
    async fn viewport_websocket_disconnect_releases_only_its_own_lease() {
        use futures_util::{SinkExt, StreamExt};
        use serde_json::{json, Value};
        use std::sync::Arc;
        use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};

        async fn read_kind(
            ws: &mut WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
            kind: &str,
        ) -> Value {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while let Some(Ok(message)) = ws.next().await {
                    if let Message::Text(text) = message {
                        let value: Value = serde_json::from_str(&text).unwrap();
                        if value["t"] == kind {
                            return value;
                        }
                    }
                }
                panic!("websocket ended before {kind}");
            }).await.expect("websocket response timeout")
        }

        let id = format!("viewport-test-{}", uuid::Uuid::new_v4());
        let (events_tx, events_rx) = crossbeam_channel::unbounded();
        let sess = Arc::new(kasa_pty::PtySession::start_external(
            kasa_pty::PtyOptions { pane_id: id.clone(), cols: 21, rows: 6, ..Default::default() },
            kasa_pty::ExternalIo {
                events: events_rx,
                writer: Box::new(std::io::sink()),
                on_resize: Arc::new(|_, _| {}),
            },
        ).unwrap());
        kasa_pty::register_session(&id, &sess);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = axum::Router::new().route("/term/ws", axum::routing::get(super::term_ws_handler));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let url = format!("ws://{addr}/term/ws?pane={id}&grid=1");
        let (mut first, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        let size = read_kind(&mut first, "size").await;
        assert_eq!(size["capabilities"]["mirror_viewport"], 1);
        let acquire = json!({"t":"viewport", "op":"acquire", "cols":120, "rows":40});
        first.send(Message::Text(acquire.to_string().into())).await.unwrap();
        assert_eq!(read_kind(&mut first, "viewport").await["granted"], true);
        assert_eq!(sess.size(), (120, 40));

        let (mut second, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        read_kind(&mut second, "size").await;
        second.send(Message::Text(acquire.to_string().into())).await.unwrap();
        assert_eq!(read_kind(&mut second, "viewport").await["granted"], true);
        first.send(Message::Text(json!({
            "t":"viewport", "op":"resize", "cols":100, "rows":30,
        }).to_string().into())).await.unwrap();
        assert_eq!(read_kind(&mut first, "viewport").await["granted"], false);
        sess.resize(30, 8).unwrap();
        first.close(None).await.unwrap();
        second.send(Message::Text(json!({
            "t":"viewport", "op":"resize", "cols":120, "rows":40,
        }).to_string().into())).await.unwrap();
        assert_eq!(read_kind(&mut second, "viewport").await["granted"], true);
        assert_eq!(sess.size(), (120, 40));
        second.close(None).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while sess.has_viewer_size_control() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        }).await.expect("disconnect did not release the viewport");
        assert_eq!(sess.size(), (30, 8));
        events_tx.send(kasa_pty::ExtEvent::Eof).unwrap();
        server.abort();
    }

    #[test]
    fn viewport_dimensions_reject_overflow_and_unbounded_allocations() {
        use serde_json::json;
        assert_eq!(super::viewport_dimensions(&json!({"cols": 120, "rows": 40})), Some((120, 40)));
        for value in [
            json!({"cols": 65536, "rows": 40}),
            json!({"cols": 120, "rows": 65536}),
            json!({"cols": 1, "rows": 40}),
            json!({"cols": 120, "rows": 0}),
            json!({"cols": "120", "rows": 40}),
            json!({"cols": 120}),
        ] {
            assert_eq!(super::viewport_dimensions(&value), None, "{value}");
        }
    }
}

#[cfg(test)]
mod raw_pane_tests {
    use super::raw_pane_param;

    #[test]
    fn keeps_the_percent_that_query_decoding_would_eat() {
        // pane id 는 `%1` 처럼 % 로 시작한다. 디코딩된 값은 제어문자가 되어
        // 조회에 실패하므로, 원문을 그대로 들고 있어야 한다.
        assert_eq!(raw_pane_param(Some("pane=%116")).as_deref(), Some("%116"));
        assert_eq!(
            raw_pane_param(Some("t=abc&pane=%25116")).as_deref(),
            Some("%25116")
        );
    }

    #[test]
    fn none_when_absent_or_empty() {
        assert_eq!(raw_pane_param(Some("pane=")), None);
        assert_eq!(raw_pane_param(Some("cwd=/tmp")), None);
        assert_eq!(raw_pane_param(None), None);
    }
}
