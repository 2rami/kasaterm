//! 웹 터미널 페이지와 정적 자산 — kasaterm.js·그리드·크롬·아이콘·그림 자산·학생 얼굴.
//!
//! kasaterm.js 는 `web/kasaterm-js` 의 빌드 결과를 assets/term 에 실은 것이다(`node build.mjs`).
//! CDN 을 쓰면 오프라인에서 죽고 사내망 정책에도 걸린다 — 바이너리에 박아 넣으면 서버 하나로 자족한다.

use super::*;
use super::auth::html_with_token_cookie;

async fn term_page_handler(
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    html_with_token_cookie(include_str!("../../assets/term/index.html"), &q)
}

/// 터미널 폰트. claude code 의 Nerd Font 아이콘(사설영역)과 박스드로잉이 폰
/// 시스템 폰트에는 없어서, 안 내려주면 두부(□)와 끊긴 선으로 보인다.
///
/// 번들 CascadiaCodeNF 를 실제로 쓰는 범위만 남겨 서브셋했다(2.4MB → 356KB).
/// 한글은 일부러 뺐다 — 이 폰트에 애초에 없고, 넣으면 몇 MB가 된다. 폰에는 한글
/// 폰트가 이미 있으므로 폴백에 맡긴다.
async fn term_asset_font() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "font/woff2"),
            // 내용이 바뀌지 않으므로 길게 캐시한다 — 폰이 열 때마다 356KB 를
            // 다시 받으면 터널 너머에서 특히 아프다.
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        include_bytes!("../../assets/term/font.woff2").as_slice(),
    )
}

/// 브라우저 안 VT 파서·렌더러. 앱과 같은 바이트에 같은 화면을 낸다(`web/kasaterm-js/README.md`).
async fn term_asset_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        include_str!("../../assets/term/kasaterm.js"),
    )
}

/// 셀 그리드 렌더러. kasaterm.js 와 달리 VT 파서가 없다 — 서버가 파싱한 그리드를
/// 그대로 그린다(`gridwire.rs`).
async fn term_grid_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        include_str!("../../assets/term/grid.js"),
    )
}

async fn term_viewport_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        include_str!("../../assets/term/viewport.js"),
    )
}

async fn term_chrome_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        include_str!("../../assets/term/chrome.js"),
    )
}

async fn term_chrome_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../assets/term/chrome.css"),
    )
}

async fn term_icon(AxPath(name): AxPath<String>) -> axum::response::Response {
    match icon_source(&name) {
        Some(icon) => ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], icon).into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

fn icon_source(name: &str) -> Option<&'static str> {
    Some(match name {
        "claude.svg" => include_str!("../../../../app/kasaterm/assets/icons/claude.svg"),
        "codex.svg" => include_str!("../../../../app/kasaterm/assets/icons/codex.svg"),
        "terminal.svg" => include_str!("../../../../app/kasaterm/assets/icons/terminal.svg"),
        "server.svg" => include_str!("../../../../app/kasaterm/assets/icons/server.svg"),
        "laptop.svg" => include_str!("../../../../app/kasaterm/assets/icons/laptop.svg"),
        _ => return None,
    })
}


pub(super) async fn term_visual_builtin(AxPath(name): AxPath<String>) -> axum::response::Response {
    match kasa_wire::visual::builtin_asset(&name) {
        Some((bytes, mime)) => ([(header::CONTENT_TYPE, mime)], bytes).into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

pub(super) async fn term_visual_asset(
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let missing = || (
        axum::http::StatusCode::NOT_FOUND,
        [(header::CACHE_CONTROL, "no-store")],
    ).into_response();
    let Some(pane) = query.get("pane") else {
        return missing();
    };
    let Some(id) = query.get("id") else {
        return missing();
    };
    if kasa_pty::lookup_session(pane).is_none() {
        return missing();
    }
    match kasa_wire::visual::inline_asset(pane, id) {
        Some((bytes, mime)) => (
            [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")],
            bytes.to_vec(),
        ).into_response(),
        None => missing(),
    }
}

pub(super) async fn term_grid_image(
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let missing = || (axum::http::StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response();
    let Some(pane) = query.get("pane") else { return missing() };
    let Some(id) = query.get("id").and_then(|id| id.parse::<u64>().ok()) else { return missing() };
    let Some(session) = kasa_pty::lookup_session(pane) else { return missing() };
    let Ok(Some(bytes)) = tokio::task::spawn_blocking(move || session.inline_image_png(id)).await else {
        return missing();
    };
    // IDs are session-local; a later session may reuse the same pane number.
    ([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")], bytes).into_response()
}

async fn term_grid_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../assets/term/grid.css"),
    )
}

async fn term_grid_page(
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    html_with_token_cookie(include_str!("../../assets/term/grid.html"), &q)
}

/// agent 이름(`kasa_kaze-p151-1uc`)의 앞 토막이 캐릭터 슬러그다.
///
/// ⚠️ 이름→슬러그 표(`theme::character_slug`)를 여기 복제하지 않는다. 그건 인박스
/// 파일명을 정하는 정본이라 두 벌이 되면 어긋나고, 어긋나도 오류가 안 난다. 우리는
/// 이미 만들어진 결과를 되읽기만 한다 — 표에 없는 커스텀 캐릭터는 해시 슬러그로
/// 떨어져 여기서 `None` 이 되고, 프사 없이 이름만 뜬다.
pub(super) fn avatar_slug(agent_name: &str) -> Option<String> {
    let head = agent_name.split('-').next()?;
    // 번들 슬러그 목록은 **번들 프사가 있느냐**의 답일 뿐이다. 테마 학생의 슬러그는
    // 거기 없어 전부 떨어졌고(노을·별솔·여울 → `null`), 그 목록을 읽는 쪽에서
    // 이사 간 학생만 얼굴이 비었다. 아는 명부 전부에 물어본다 — 그림 실재는
    // `term_avatar` 가 따로 판정한다.
    kasa_characters::character::known_slug(head)
        .or_else(|| kasa_characters::bundled::portrait(head).map(|_| head.to_owned()))
}

/// `GET /term/avatar/<slug>.png` — pane 칩에 띄울 학생 프사.
///
/// kasaterm 은 pane 헤더에 프사를 그리는데 미러는 PTY 바이트만 받으므로 그게 없다.
/// 폰에서 「누구 화면인가」가 이름 한 줄로만 남으면 눈에 안 들어와서, 같은 그림을
/// 웹에도 준다. 자산은 GUI 가 쓰는 것 그대로다(따로 복제하지 않는다).
async fn term_avatar(axum::extract::Path(slug): axum::extract::Path<String>) -> impl IntoResponse {
    // 번들 그림은 버전이 바뀌기 전엔 안 변하니 영구 캐시. 디스크 그림은 사람이
    // 갈아 끼울 수 있고 **같은 슬러그가 다른 테마를 가리키게 되기도 한다** — 그걸
    // immutable 로 굳히면 브라우저가 옛 얼굴을 계속 쥔다.
    match avatar_lookup(&slug) {
        Some((b, disk)) => (
            axum::http::StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, if disk { "public, max-age=60" } else { "public, max-age=31536000, immutable" }),
            ],
            b,
        ),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            [
                (header::CONTENT_TYPE, "text/plain"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            Vec::new(),
        ),
    }
}

/// 학생 얼굴 — 계정 폰 알림이 관문에 맡기는 그림도 이것이다(`kasa_device::push::face`).
pub(crate) fn avatar_png(slug: &str) -> Option<Vec<u8>> {
    avatar_lookup(slug).map(|(png, _)| png)
}

/// 슬러그(또는 학생 이름) → (그림, 디스크에서 왔나).
fn avatar_lookup(slug: &str) -> Option<(Vec<u8>, bool)> {
    // 대화 보기의 쪽지는 보낸 학생 이름(`⟦쿠모⟧`)만 안다 — 슬러그가 아니면 명부에서 이름으로 찾는다.
    let raw = slug.trim_end_matches(".png");
    let slug = if raw.is_ascii() {
        raw.to_string()
    } else {
        kasa_characters::character::slug_for_any(raw).unwrap_or_default()
    };
    if let Some(disk) = kasa_characters::character::profile_png_on_disk(&slug) {
        return Some((disk, true));
    }
    kasa_characters::bundled::portrait(&slug).map(|bytes| (bytes.to_vec(), false))
}

/// `GET /term/walk/<slug>.png` — 일하는 학생의 걷는 그림. 프레임을 가로로 이은 한 장이고
/// 프레임 수·간격은 헤더로 준다 — 폰이 PC 상수를 따로 들면 PC 가 바뀔 때 조용히 갈린다.
/// 그림이 없으면 404 이고, 폰은 그때(이 길이 없는 옛 서버도) 얼굴로 선다.
async fn term_walk(
    backend: Arc<dyn Backend>,
    axum::extract::Path(slug): axum::extract::Path<String>,
) -> axum::response::Response {
    sprite_sheet(backend.student_walk_sheet(slug.trim_end_matches(".png")))
}

/// `GET /term/pose/<몸짓>/<slug>.png` — 손 흔들기(`wave`)·만세(`cheer`). 답의 모양은 걷기와 같다. 걷기 길에 질의로
/// 얹지 않는 까닭: 질의를 모르는 이전 버전이 걷는 그림을 주면 폰이 승인을 기다리는 학생을 걷게 한다.
async fn term_pose(
    backend: Arc<dyn Backend>,
    axum::extract::Path((motion, slug)): axum::extract::Path<(String, String)>,
) -> axum::response::Response {
    let known = matches!(motion.as_str(), "wave" | "cheer");
    sprite_sheet(known.then(|| backend.student_pose_sheet(slug.trim_end_matches(".png"), &motion)).flatten())
}

fn sprite_sheet(sheet: Option<(Vec<u8>, usize, u32)>) -> axum::response::Response {
    let Some((png, frames, frame_ms)) = sheet else {
        return (
            axum::http::StatusCode::NOT_FOUND,
            [(header::CACHE_CONTROL, "no-store")],
            Vec::new(),
        )
            .into_response();
    };
    (
        axum::http::StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/png".to_string()),
            // 테마를 갈아입으면 같은 주소가 다른 학생 그림이 된다 — 얼굴의 디스크 그림과 같은 짧은 캐시.
            (header::CACHE_CONTROL, "public, max-age=60".to_string()),
            (header::ACCESS_CONTROL_EXPOSE_HEADERS, "x-kasa-walk-frames, x-kasa-walk-ms".to_string()),
            (axum::http::HeaderName::from_static("x-kasa-walk-frames"), frames.to_string()),
            (axum::http::HeaderName::from_static("x-kasa-walk-ms"), frame_ms.to_string()),
        ],
        png,
    )
        .into_response()
}

/// 이 모듈 창구의 라우트. `router` 가 한 표로 합친 뒤 공통 레이어(Origin·토큰 가드)를 두른다.
pub(super) fn routes(backend: &Arc<dyn Backend>) -> axum::Router {
    let (walk_backend, pose_backend) = (backend.clone(), backend.clone());
    axum::Router::new()
        // 웹 터미널 — 브라우저에서 독립으로 여는 셸.
        .route("/term", get(term_page_handler))
        .route("/term/kasaterm.js", get(term_asset_js))
        .route("/term/grid", get(term_grid_page))
        .route("/term/grid.js", get(term_grid_js))
        .route("/term/viewport.js", get(term_viewport_js))
        .route("/term/chrome.js", get(term_chrome_js))
        .route("/term/chrome.css", get(term_chrome_css))
        .route("/term/icon/{name}", get(term_icon))
        .route("/term/visual-builtin/{name}", get(term_visual_builtin))
        .route("/term/visual-asset", get(term_visual_asset))
        .route("/term/grid-image", get(term_grid_image))
        .route("/term/grid.css", get(term_grid_css))
        .route("/term/font.woff2", get(term_asset_font))
        .route("/term/avatar/{slug}", get(term_avatar))
        .route(
            "/term/walk/{slug}",
            get(move |slug: axum::extract::Path<String>| term_walk(walk_backend.clone(), slug)),
        )
        .route(
            "/term/pose/{motion}/{slug}",
            get(move |path: axum::extract::Path<(String, String)>| term_pose(pose_backend.clone(), path)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    struct WalkDesk;

    impl Backend for WalkDesk {
        fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> { Ok(vec![]) }
        fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> { Ok(None) }
        fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> { Ok(vec![]) }
        fn focus_surface(&self, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
        fn split_surface(&self, _: kasa_socket::SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> { anyhow::bail!("unexpected") }
        fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
        fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
        fn student_walk_sheet(&self, slug: &str) -> Option<(Vec<u8>, usize, u32)> {
            (slug == "kasa_suzu").then(|| (b"\x89PNG-sheet".to_vec(), 6, 140))
        }
        fn student_pose_sheet(&self, slug: &str, motion: &str) -> Option<(Vec<u8>, usize, u32)> {
            (slug == "kasa_suzu").then(|| (motion.as_bytes().to_vec(), 4, 250))
        }
    }

    async fn get(path: &str) -> axum::response::Response {
        let backend: Arc<dyn Backend> = Arc::new(WalkDesk);
        let request = axum::http::Request::builder().uri(path).body(axum::body::Body::empty()).unwrap();
        routes(&backend).oneshot(request).await.unwrap()
    }

    /// 폰은 시트 폭을 헤더의 프레임 수로 나눠 자른다 — 헤더가 빠지면 PC 와 다른 박자로 걷거나
    /// 프레임이 섞인다. 그림이 없는 학생은 404 여야 폰이 얼굴로 돌아간다.
    #[tokio::test]
    async fn walk_sheet_carries_frame_count_and_pace() {
        let response = get("/term/walk/kasa_suzu.png").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(response.headers()["x-kasa-walk-frames"], "6");
        assert_eq!(response.headers()["x-kasa-walk-ms"], "140");
        let body = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"\x89PNG-sheet");
        assert_eq!(get("/term/walk/nobody.png").await.status(), axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn pose_sheets_serve_only_the_known_motions() {
        let response = get("/term/pose/wave/kasa_suzu.png").await;
        assert_eq!(response.headers()["x-kasa-walk-frames"], "4");
        let body = axum::body::to_bytes(response.into_body(), 64).await.unwrap();
        assert_eq!(&body[..], b"wave");
        for path in ["/term/pose/cheer/nobody.png", "/term/pose/idle/kasa_suzu.png"] {
            assert_eq!(get(path).await.status(), axum::http::StatusCode::NOT_FOUND, "{path}");
        }
    }
}
