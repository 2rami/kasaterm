//! 칸 읽기 창구 — 화면 엿보기·명령 블록·대화 기록(transcript)·서브에이전트·배치(`/layout`·`/windows`).

use super::*;

/// `GET /peek?surface=%N&lines=40[&ansi=1]` — a pane's visible screen text.
/// `ansi=1` returns SGR-encoded color/attribute sequences so a viewer can
/// render terminal colors. Without `ansi`, returns plain text (default).
/// Polling-friendly by design: one lock + visible-text copy, no transcript IO.
async fn peek_handler(
    backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let body = if surface.is_empty() {
        serde_json::json!({ "ok": false, "error": "surface=%N required" })
    } else {
        let lines = params
            .get("lines")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(40);
        let ansi = params.get("ansi").map_or(false, |v| v == "1" || v == "true");
        let result = if ansi {
            backend.peek_ansi(surface, lines)
        } else {
            backend.peek(surface, lines)
        };
        match result {
            Ok(text) => serde_json::json!({
                "ok": true,
                "surface_id": surface,
                "text": text,
                "ansi": ansi,
            }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        }
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

/// `GET /blocks?surface=%N&limit=50` — a plain terminal pane's Warp-style
/// command blocks (OSC 133 C/D delimited: command, output, exit code,
/// duration). Newest last. Backs the web workspace's command-block stack.
async fn blocks_handler(
    backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let body = if surface.is_empty() {
        serde_json::json!({ "ok": false, "error": "surface=%N required" })
    } else {
        let limit = params
            .get("limit")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(50);
        match backend.pane_blocks(surface, limit) {
            Ok(blocks) => serde_json::json!({
                "ok": true,
                "surface_id": surface,
                "blocks": blocks,
            }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        }
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

/// `GET /transcript?surface=%N&turns=20` — a pane's structured dialogue
/// (user prompts + assistant replies, including off-screen turns). Unlike
/// `/peek` (raw rendered screen), this is the clean conversation for the
/// classroom "click a student → see the chat" view; tool_use/tool_result
/// noise is already stripped by `parse_turn`.
async fn transcript_handler(
    backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let body = if surface.is_empty() {
        serde_json::json!({ "ok": false, "error": "surface=%N required" })
    } else {
        let turns = params
            .get("turns")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(20);
        match backend.transcript_tail(surface, turns) {
            Ok(ts) => serde_json::json!({ "ok": true, "surface_id": surface, "turns": ts }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        }
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

const TRANSCRIPT_FILE_TICK: std::time::Duration = std::time::Duration::from_millis(250);

/// `GET /transcript-raw?surface=%N&offset=<n>` — a pane's bound transcript jsonl,
/// raw and *incremental*. `offset=0` (or omitted) returns the tail window with
/// `reset:true`; `offset>0` returns only whole lines appended since that byte
/// (`reset:false`, empty when unchanged). The web workspace accumulates `offset` and
/// appends, instead of re-parsing the whole (multi-MB) file every poll. Response
/// `{ ok, surface_id, raw, offset, reset, source }` — send `source` back with the
/// next `offset`; when the pane's file is no longer that one, the answer is the new
/// file's tail with `reset:true` instead of bytes from the old file's offset.
async fn transcript_raw_handler(
    backend: Arc<dyn Backend>,
    headers: HeaderMap,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let offset = params.get("offset").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    // 이 칸 대화를 지금 보는 쪽이 있다는 표시 — 대화 보관 바퀴가 자라는 기록을 1초로 올린다.
    let _watching = (!surface.is_empty()).then(|| kasa_remote::conversation_archive::sync::watching(surface));
    // `wait_ms` — 새 줄이 없으면 그 칸의 mod 가 대화 행을 알릴 때까지 쥐었다가 다시 읽는다(긴 폴링).
    // mod 없는 칸은 바로 답한다. 행은 mod 가 알린 직후 파일에 닿으므로 한 박자 늦춰 읽는다.
    let wait = params
        .get("wait_ms")
        .and_then(|s| s.parse::<u64>().ok())
        .map(|ms| std::time::Duration::from_millis(ms.min(25_000)));
    let seen = wait.and_then(|_| kasa_students::claude_mod::row_count(surface));
    let held = params.get("source").map(String::as_str).unwrap_or("");
    // `history=1` — 꼬리 대신 기록 처음부터, 대화 칸에 안 쓰이는 무게는 걷어서(PC 대화 보기). 모르는 옛 원본은 꼬리로 답한다.
    let history = params.get("history").is_some_and(|v| v == "1");
    // `page=1` — 처음부터 다 보내는 대신 끝 쪽 한 쪽, `before=<n>` 이면 그 앞 한 쪽(PC 그려서 보기가 위로 올릴 때).
    if history && params.get("page").is_some_and(|v| v == "1") {
        let ask = kasa_socket::backend::HistoryAsk {
            offset,
            before: params.get("before").and_then(|s| s.parse::<u64>().ok()),
            held: held.to_string(),
        };
        let body = match (!surface.is_empty()).then(|| backend.transcript_history_page(surface, &ask)) {
            None => serde_json::json!({ "ok": false, "error": "surface=%N required" }),
            Some(Ok(p)) => serde_json::json!({
                "ok": true, "surface_id": surface, "raw": p.chunk.raw, "offset": p.chunk.offset,
                "reset": p.chunk.reset, "source": p.chunk.source, "start": p.start,
            }),
            Some(Err(e)) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        };
        return ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], packed_json(&headers, &body));
    }
    let kind = if history {
        Rows::History
    } else if params.get("pictures").is_some_and(|v| v == "ref") {
        Rows::Marked
    } else {
        Rows::Raw
    };
    let read = || read_for_source(backend.as_ref(), surface, offset, held, kind);
    let mut chunk = (!surface.is_empty()).then(read);
    if let (Some(wait), Some(mut seen)) = (wait, seen) {
        // 행 알림만 기다리면 행이 아닌 줄(작업 중에 보낸 말의 큐 기록·사진 첨부)이 다음 행까지
        // 묶여 폰에 몇 초씩 늦게 떴다. 짧은 박자로 파일이 자랐는지도 본다 — 안 바뀌면 stat 하나다.
        let deadline = tokio::time::Instant::now() + wait;
        while matches!(&chunk, Some(Ok(c)) if c.raw.is_empty() && !c.reset) {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                break;
            }
            kasa_students::claude_mod::wait_rows(surface, seen, left.min(TRANSCRIPT_FILE_TICK)).await;
            let rows = kasa_students::claude_mod::row_count(surface);
            if let Some(n) = rows.filter(|&n| n > seen) {
                seen = n;
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            }
            chunk = Some(read());
            // mod 가 떠난 칸은 wait_rows 가 곧바로 돌아온다 — 헛돌지 않고 지금 것으로 답한다.
            if rows.is_none() {
                break;
            }
        }
    }
    let body = match chunk {
        None => serde_json::json!({ "ok": false, "error": "surface=%N required" }),
        Some(chunk) => match chunk {
            Ok(c) => serde_json::json!({
                "ok": true, "surface_id": surface,
                "raw": c.raw, "offset": c.offset, "reset": c.reset, "source": c.source,
            }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        },
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], packed_json(&headers, &body))
}

/// 기록 줄을 어떤 모양으로 주나 — 원문, 그림만 자리표로 바꾼 것(폰), 처음부터 걸러 낸 것(PC 대화 보기).
#[derive(Clone, Copy)]
enum Rows { Raw, Marked, History }

/// `held` 는 클라이언트가 쥔 `offset` 의 파일. 그 칸이 다른 파일로 옮겨 갔으면 그 자리는 새 파일과
/// 상관없다 — 새 파일 꼬리를 처음부터로 준다. 빈 새 파일이어도 `reset` 이어야 옛 대화가 걷힌다.
fn read_for_source(
    backend: &dyn Backend,
    surface: &str,
    offset: u64,
    held: &str,
    rows: Rows,
) -> anyhow::Result<kasa_socket::backend::TranscriptChunk> {
    let read = |offset| match rows {
        Rows::Raw => backend.transcript_raw(surface, offset),
        Rows::Marked => backend.transcript_live(surface, offset),
        Rows::History => backend.transcript_history(surface, offset),
    };
    let chunk = read(offset)?;
    if held.is_empty() || chunk.source.is_empty() || chunk.source == held {
        return Ok(chunk);
    }
    let mut fresh = if offset == 0 { chunk } else { read(0)? };
    fresh.reset = true;
    Ok(fresh)
}

/// `GET /transcript-picture?surface=%N&source=<기록 파일>&at=<줄 자리>&n=<차례>` — 대화의 자리표가 가리키는 그림 한 장.
async fn transcript_picture_handler(backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>) -> axum::response::Response {
    let text = |key: &str| params.get(key).cloned().unwrap_or_default();
    let (surface, source) = (text("surface"), text("source"));
    let place = text("at").parse::<u64>().ok().zip(text("n").parse::<usize>().ok());
    let picture = match place.filter(|_| !surface.is_empty()) {
        Some((at, n)) => tokio::task::spawn_blocking(move || backend.transcript_picture(&surface, &source, at, n)).await.ok().and_then(Result::ok),
        None => None,
    };
    let kind = match picture.as_deref() {
        Some([0x89, b'P', b'N', b'G', ..]) => "image/png",
        Some([0xff, 0xd8, 0xff, ..]) => "image/jpeg",
        Some([b'G', b'I', b'F', b'8', ..]) => "image/gif",
        Some([b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..]) => "image/webp",
        _ => return axum::http::StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-store"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
        picture.unwrap_or_default()).into_response()
}

async fn conversation_archive_handler(backend: Arc<dyn Backend>, headers: HeaderMap,
    Query(params): Query<std::collections::HashMap<String, String>>) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let offset = params.get("offset").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let held = params.get("source").map(String::as_str).unwrap_or("");
    // `page=1` — 처음부터 대신 끝 쪽 한 쪽, `before=<n>` 이면 그 앞 한 쪽(`start` 가 실린다). 모르는 옛 원본은
    // 처음부터 조각으로 답하고 `start` 가 없다 — 폰은 그것을 보고 처음부터 받기로 물러선다.
    if params.get("page").is_some_and(|v| v == "1") {
        let ask = kasa_socket::backend::HistoryAsk {
            offset,
            before: params.get("before").and_then(|s| s.parse::<u64>().ok()),
            held: held.to_string(),
        };
        let result = (|| {
            anyhow::ensure!(!surface.is_empty(), "surface is required");
            let identity = backend.collab_pane_identity(surface)?;
            let page = backend.transcript_archive_page(surface, &ask)?;
            anyhow::ensure!(backend.collab_pane_identity(surface)? == identity, "conversation changed");
            Ok::<_, anyhow::Error>(serde_json::json!({"ok":true,"archive_version":1,"raw":page.chunk.raw,"offset":page.chunk.offset,
                "reset":page.chunk.reset,"source":page.chunk.source,"start":page.start,"address":identity,
                "machine_name":kasa_device::machines::self_label()}))
        })();
        let body = result.unwrap_or_else(|_| serde_json::json!({"ok":false,"error":"conversation_archive_unavailable"}));
        return ([(header::CACHE_CONTROL, "no-store")], packed_json(&headers, &body));
    }
    let result = (|| {
        anyhow::ensure!(!surface.is_empty(), "surface is required");
        let identity = backend.collab_pane_identity(surface)?;
        let mut chunk = backend.transcript_archive(surface, offset)?;
        if !held.is_empty() && chunk.source != held {
            chunk = backend.transcript_archive(surface, 0)?;
            chunk.reset = true;
        }
        anyhow::ensure!(backend.collab_pane_identity(surface)? == identity, "conversation changed");
        Ok::<_, anyhow::Error>(serde_json::json!({"ok":true,"archive_version":1,"raw":chunk.raw,"offset":chunk.offset,
            "reset":chunk.reset,"source":chunk.source,"address":identity,"machine_name":kasa_device::machines::self_label()}))
    })();
    let body = result.unwrap_or_else(|_| serde_json::json!({"ok":false,"error":"conversation_archive_unavailable"}));
    ([(header::CACHE_CONTROL, "no-store")], packed_json(&headers, &body))
}

/// 이보다 짧은 답(긴 폴링이 실어 오는 덧붙은 몇 줄)은 줄여 봐야 얻는 게 없다.
const PACK_FROM: usize = 16 << 10;

/// 대화 기록 답. 기록은 JSON 줄 글이라 gzip 이 5~6배 준다 — 중계 너머 폰은 받는 바이트가 곧 기다리는 시간이다
/// (앞 대화 한 쪽 1.4MB 가 250KB, 2026-12-11 실측). 받는 쪽이 gzip 을 받겠다고 할 때만 줄인다 — 데스크톱끼리의
/// 원격 읽기(reqwest, gzip 기능 없음)는 그 머리를 안 보내 그대로 받는다.
fn packed_json(headers: &HeaderMap, body: &serde_json::Value) -> axum::response::Response {
    let bytes = serde_json::to_vec(body).unwrap_or_default();
    let packed = (bytes.len() >= PACK_FROM && accepts_gzip(headers)).then(|| {
        use std::io::Write as _;
        let mut out = flate2::write::GzEncoder::new(Vec::with_capacity(bytes.len() / 4), flate2::Compression::default());
        out.write_all(&bytes).and_then(|()| out.finish()).ok()
    }).flatten();
    let gzip = packed.is_some();
    let mut response = packed.unwrap_or(bytes).into_response();
    let h = response.headers_mut();
    h.insert(header::CONTENT_TYPE, axum::http::HeaderValue::from_static("application/json"));
    h.insert(header::VARY, axum::http::HeaderValue::from_static("accept-encoding"));
    if gzip {
        h.insert(header::CONTENT_ENCODING, axum::http::HeaderValue::from_static("gzip"));
    }
    response
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers.get_all(header::ACCEPT_ENCODING).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).any(|item| {
        let mut parts = item.split(';');
        parts.next().is_some_and(|coding| coding.trim().eq_ignore_ascii_case("gzip"))
            && !parts.any(|p| p.trim().strip_prefix("q=").and_then(|q| q.trim().parse::<f32>().ok()) == Some(0.0))
    })
}

/// `GET /session-transcript-raw?id=<uuid>&cwd=<abs>` — a *past* (offline)
/// session's transcript jsonl, raw and unparsed, addressed by its session uuid
/// + the cwd it ran in (no live pane needed). The web workspace's resume picker reads
/// this to preview a recent session read-only before the user decides to resume.
async fn session_transcript_raw_handler(
    backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let id = params.get("id").map(String::as_str).unwrap_or("");
    let cwd = params.get("cwd").filter(|s| !s.is_empty()).map(String::as_str);
    let body = if id.is_empty() {
        serde_json::json!({ "ok": false, "error": "id=<uuid> required" })
    } else {
        match backend.session_transcript_raw(id, cwd) {
            Ok(raw) => serde_json::json!({ "ok": true, "id": id, "raw": raw }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        }
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

/// `GET /subagents?surface=%N` — the subagents (Task/Agent) a pane's claude has
/// spawned, newest first, from its `subagents/agent-*.meta.json` sidecars. The
/// web workspace lists these so the user can drill into a subagent's full dialogue.
async fn subagents_handler(
    backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let body = if surface.is_empty() {
        serde_json::json!({ "ok": false, "error": "surface=%N required" })
    } else {
        match backend.subagents(surface) {
            Ok(list) => serde_json::json!({ "ok": true, "surface_id": surface, "subagents": list }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        }
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

/// `GET /subagent-transcript-raw?surface=%N&agentId=<id>` — one subagent's
/// transcript jsonl, raw and unparsed. Same `{ raw }` shape as `/transcript-raw`;
/// the web workspace renders it with the same per-tool path.
async fn subagent_transcript_raw_handler(
    backend: Arc<dyn Backend>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let surface = params.get("surface").map(String::as_str).unwrap_or("");
    let agent_id = params.get("agentId").map(String::as_str).unwrap_or("");
    let body = if surface.is_empty() || agent_id.is_empty() {
        serde_json::json!({ "ok": false, "error": "surface=%N and agentId=<id> required" })
    } else {
        match backend.subagent_transcript_raw(surface, agent_id) {
            Ok(raw) => serde_json::json!({ "ok": true, "surface_id": surface, "agent_id": agent_id, "raw": raw }),
            Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
        }
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

/// `GET /layout` — 현재 윈도우의 pane split 배치(% rect 배열, window_layout 재활용).
/// web workspace 가 이걸로 터미널 분할을 그대로 미러한 그리드를 그린다(각 pane = 세션 뷰어 칸).
/// rect 가 이미 % 좌표라 프론트는 position:absolute 로 배치만 하면 된다.
/// 방(윈도우)마다의 배치 — 폰 허브 미니맵. 보고 있는 방은 `/layout` 과 같은 사각형이고,
/// 안 보는 방은 데스크톱이 창 크기로 펴 둔 배치의 비율이다.
async fn windows_handler(backend: Arc<dyn Backend>) -> impl IntoResponse {
    let body = match backend.windows_overview() {
        Ok(windows) => serde_json::json!({ "ok": true, "windows": windows }),
        Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

async fn layout_handler(backend: Arc<dyn Backend>) -> impl IntoResponse {
    let body = match backend.window_layout() {
        Ok(panes) => serde_json::json!({ "ok": true, "panes": panes }),
        Err(e) => serde_json::json!({ "ok": false, "error": e.to_string() }),
    };
    ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(body))
}

/// 이 모듈 창구의 라우트. `router` 가 한 표로 합친 뒤 공통 레이어(Origin·토큰 가드)를 두른다.
pub(super) fn routes(backend: &Arc<dyn Backend>) -> axum::Router {
    let peek_backend = backend.clone();
    let blocks_backend = backend.clone();
    let transcript_backend = backend.clone();
    let transcript_raw_backend = backend.clone();
    let picture_backend = backend.clone();
    let archive_backend = backend.clone();
    let session_transcript_raw_backend = backend.clone();
    let subagents_backend = backend.clone();
    let subagent_transcript_raw_backend = backend.clone();
    let layout_backend = backend.clone();
    let windows_backend = backend.clone();
    axum::Router::new()
        .route(
            "/transcript",
            get(move |q: Query<std::collections::HashMap<String, String>>| {
                transcript_handler(transcript_backend.clone(), q)
            }),
        )
        .route(
            "/transcript-raw",
            get(move |h: HeaderMap, q: Query<std::collections::HashMap<String, String>>| {
                transcript_raw_handler(transcript_raw_backend.clone(), h, q)
            }),
        )
        .route("/transcript-picture", get(move |q: Query<std::collections::HashMap<String, String>>| {
            transcript_picture_handler(picture_backend.clone(), q)
        }))
        .route("/conversation-archive", get(move |h: HeaderMap, q: Query<std::collections::HashMap<String, String>>| {
            conversation_archive_handler(archive_backend.clone(), h, q)
        }))
        .route(
            "/session-transcript-raw",
            get(move |q: Query<std::collections::HashMap<String, String>>| {
                session_transcript_raw_handler(session_transcript_raw_backend.clone(), q)
            }),
        )
        .route(
            "/subagents",
            get(move |q: Query<std::collections::HashMap<String, String>>| {
                subagents_handler(subagents_backend.clone(), q)
            }),
        )
        .route(
            "/subagent-transcript-raw",
            get(move |q: Query<std::collections::HashMap<String, String>>| {
                subagent_transcript_raw_handler(subagent_transcript_raw_backend.clone(), q)
            }),
        )
        .route(
            "/layout",
            get(move || layout_handler(layout_backend.clone())),
        )
        .route(
            "/windows",
            get(move || windows_handler(windows_backend.clone())),
        )
        .route(
            "/peek",
            get(move |q: Query<std::collections::HashMap<String, String>>| {
                peek_handler(peek_backend.clone(), q)
            }),
        )
        .route(
            "/blocks",
            get(move |q: Query<std::collections::HashMap<String, String>>| {
                blocks_handler(blocks_backend.clone(), q)
            }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `long` 이면 쪽마다 긴 기록을 준다 — 줄여 보내기가 창구까지 이어졌나 본다.
    struct Archive { long: bool }
    impl Backend for Archive {
        fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> { Ok(vec![]) }
        fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> { Ok(None) }
        fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> { Ok(vec![]) }
        fn focus_surface(&self, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
        fn split_surface(&self, _: kasa_socket::SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> { anyhow::bail!("unexpected") }
        fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
        fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
        fn collab_pane_identity(&self, _: &str) -> anyhow::Result<serde_json::Value> { Ok(serde_json::json!({"surface_key": "key"})) }
        fn transcript_archive(&self, _: &str, offset: u64) -> anyhow::Result<kasa_socket::backend::TranscriptChunk> {
            Ok(kasa_socket::backend::TranscriptChunk { raw: "first\n".into(), offset: offset + 10, reset: offset == 0, source: "s.jsonl".into() })
        }
        fn transcript_archive_page(&self, _: &str, ask: &kasa_socket::backend::HistoryAsk) -> anyhow::Result<kasa_socket::backend::HistoryPage> {
            let end = ask.before.unwrap_or(900);
            let raw = if self.long { "{\"type\":\"user\"}\n".repeat(4096) } else { format!("before {end}\n") };
            Ok(kasa_socket::backend::HistoryPage {
                chunk: kasa_socket::backend::TranscriptChunk { raw, offset: end, reset: ask.before.is_none(), source: "s.jsonl".into() },
                start: Some(end.saturating_sub(300)),
            })
        }
    }

    /// 자리표를 청한 쪽에만 자리표로 답하고, 그 자리의 그림만 내준다 — 그림이 아닌 바이트는 나가지 않는다.
    #[tokio::test]
    async fn a_marked_transcript_hands_over_only_pictures() {
        use tower::ServiceExt as _;
        struct Desk;
        impl Backend for Desk {
            fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> { Ok(vec![]) }
            fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> { Ok(None) }
            fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> { Ok(vec![]) }
            fn focus_surface(&self, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn split_surface(&self, _: kasa_socket::SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> { anyhow::bail!("unexpected") }
            fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn transcript_raw(&self, _: &str, _: u64) -> anyhow::Result<kasa_socket::backend::TranscriptChunk> {
                Ok(kasa_socket::backend::TranscriptChunk { raw: "bytes\n".into(), offset: 6, reset: true, source: "s.jsonl".into() })
            }
            fn transcript_live(&self, _: &str, _: u64) -> anyhow::Result<kasa_socket::backend::TranscriptChunk> {
                Ok(kasa_socket::backend::TranscriptChunk { raw: "marks\n".into(), offset: 6, reset: true, source: "s.jsonl".into() })
            }
            fn transcript_picture(&self, surface: &str, source: &str, at: u64, n: usize) -> anyhow::Result<Vec<u8>> {
                anyhow::ensure!((surface, source, at) == ("%1", "s.jsonl", 40));
                Ok(if n == 0 { b"\x89PNG\r\n".to_vec() } else { b"plain words".to_vec() })
            }
        }
        async fn get(path: &str) -> (axum::http::StatusCode, Option<String>, Vec<u8>) {
            let backend: Arc<dyn Backend> = Arc::new(Desk);
            let response = routes(&backend).oneshot(axum::http::Request::get(path).body(axum::body::Body::empty()).unwrap()).await.unwrap();
            let kind = response.headers().get(header::CONTENT_TYPE).map(|v| v.to_str().unwrap().to_string());
            (response.status(), kind, axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap().to_vec())
        }
        for (path, want) in [("/transcript-raw?surface=%251", "bytes\n"), ("/transcript-raw?surface=%251&pictures=ref", "marks\n")] {
            let body: serde_json::Value = serde_json::from_slice(&get(path).await.2).unwrap();
            assert_eq!(body["raw"], want);
        }
        let (status, kind, bytes) = get("/transcript-picture?surface=%251&source=s.jsonl&at=40&n=0").await;
        assert_eq!((status.as_u16(), kind.as_deref(), &bytes[..4]), (200, Some("image/png"), &b"\x89PNG"[..]));
        for path in [
            "/transcript-picture?surface=%251&source=s.jsonl&at=40&n=1",
            "/transcript-picture?surface=%251&source=old.jsonl&at=40&n=0",
            "/transcript-picture?surface=%251&source=s.jsonl&at=x&n=0",
            "/transcript-picture?source=s.jsonl&at=40&n=0",
        ] {
            let (status, _, bytes) = get(path).await;
            assert_eq!((status.as_u16(), bytes.len()), (404, 0), "{path}");
        }
    }

    async fn archive(query: &[(&str, &str)]) -> serde_json::Value {
        let params = query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let response = conversation_archive_handler(Arc::new(Archive { long: false }), HeaderMap::new(), Query(params)).await.into_response();
        serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap()
    }

    /// 폰이 위로 올릴 때 받는 한 쪽 — 앞 쪽 자리를 실어야 그 앞을 다시 물을 수 있다. `page` 를 안 주면 예전 그대로다.
    #[tokio::test]
    async fn an_archive_page_carries_its_start_and_the_old_request_stays_from_the_start() {
        let end = archive(&[("surface", "%1"), ("page", "1")]).await;
        assert_eq!((end["raw"].as_str(), end["offset"].as_u64(), end["start"].as_u64(), end["reset"].as_bool()),
            (Some("before 900\n"), Some(900), Some(600), Some(true)));
        let older = archive(&[("surface", "%1"), ("page", "1"), ("before", "600"), ("source", "s.jsonl")]).await;
        assert_eq!((older["raw"].as_str(), older["start"].as_u64(), older["reset"].as_bool()), (Some("before 600\n"), Some(300), Some(false)));
        assert_eq!(older["archive_version"], 1);
        let whole = archive(&[("surface", "%1"), ("offset", "0")]).await;
        assert_eq!((whole["raw"].as_str(), whole.get("start")), (Some("first\n"), None));
    }

    /// 중계 너머 폰은 받는 바이트가 곧 기다림이다 — gzip 을 받겠다는 쪽에만, 긴 답만 줄인다.
    #[tokio::test]
    async fn a_long_transcript_answer_is_gzipped_only_for_a_client_that_takes_gzip() {
        use std::io::Read as _;
        use tower::ServiceExt as _;
        async fn ask(long: bool, encoding: Option<&str>) -> (Option<String>, Vec<u8>) {
            let backend: Arc<dyn Backend> = Arc::new(Archive { long });
            let mut request = axum::http::Request::get("/conversation-archive?surface=%251&page=1");
            if let Some(encoding) = encoding { request = request.header(header::ACCEPT_ENCODING, encoding); }
            let response = routes(&backend).oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap();
            let coding = response.headers().get(header::CONTENT_ENCODING).map(|v| v.to_str().unwrap().to_string());
            (coding, axum::body::to_bytes(response.into_body(), 1 << 20).await.unwrap().to_vec())
        }
        let (coding, packed) = ask(true, Some("deflate, gzip;q=0.8, br")).await;
        assert_eq!(coding.as_deref(), Some("gzip"));
        let mut text = String::new();
        flate2::read::GzDecoder::new(&packed[..]).read_to_string(&mut text).unwrap();
        let page: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(page["raw"].as_str().map(str::len), Some(4096 * 16));
        assert!(packed.len() < 4096);

        for (long, encoding) in [(true, None), (true, Some("gzip;q=0, br")), (false, Some("gzip"))] {
            let (coding, plain) = ask(long, encoding).await;
            assert_eq!(coding, None);
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&plain).unwrap()["ok"], true);
        }
    }

    /// 칸 번호는 다음 칸이 물려받고, 칸은 세션을 갈아탄다 — 옛 파일의 자리로 새 파일을 읽으면 중간부터 이어
    /// 붙어 옛 대화 밑에 새 기록이 쌓였다(10-13, codex 줄엔 sessionId 가 없어 폰이 못 알아챘다).
    #[test]
    fn a_held_offset_into_another_file_restarts_from_the_new_tail() {
        struct Desk { len: u64 }
        impl Backend for Desk {
            fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> { Ok(vec![]) }
            fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> { Ok(None) }
            fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> { Ok(vec![]) }
            fn focus_surface(&self, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn split_surface(&self, _: kasa_socket::SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> { anyhow::bail!("unexpected") }
            fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn transcript_raw(&self, _: &str, offset: u64) -> anyhow::Result<kasa_socket::backend::TranscriptChunk> {
                let source = "new.jsonl".to_string();
                Ok(if offset == 0 && self.len > 0 {
                    kasa_socket::backend::TranscriptChunk { raw: "tail\n".into(), offset: self.len, reset: true, source }
                } else if offset < self.len {
                    kasa_socket::backend::TranscriptChunk { raw: "middle\n".into(), offset: self.len, reset: false, source }
                } else {
                    kasa_socket::backend::TranscriptChunk { raw: String::new(), offset: self.len, reset: false, source }
                })
            }
        }
        let desk = Desk { len: 900 };
        let moved = read_for_source(&desk, "%9", 400, "old-rollout.jsonl", Rows::Raw).unwrap();
        assert_eq!((moved.raw.as_str(), moved.reset, moved.source.as_str()), ("tail\n", true, "new.jsonl"));
        let same = read_for_source(&desk, "%9", 400, "new.jsonl", Rows::Raw).unwrap();
        assert_eq!((same.raw.as_str(), same.reset), ("middle\n", false));
        // 옛 폰은 source 를 안 보낸다 — 예전 그대로.
        let unknown = read_for_source(&desk, "%9", 400, "", Rows::Raw).unwrap();
        assert_eq!((unknown.raw.as_str(), unknown.reset), ("middle\n", false));
        // 막 뜬 칸의 빈 새 파일이어도 옛 대화를 걷으라고 알린다.
        let empty = read_for_source(&Desk { len: 0 }, "%9", 400, "old-rollout.jsonl", Rows::Raw).unwrap();
        assert_eq!((empty.raw.as_str(), empty.reset), ("", true));
    }
}
