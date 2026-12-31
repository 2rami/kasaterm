//! `kasa-relay` — 폰 관문 서버. 앱이 업링크로 붙고(`/relay/uplink`) 폰은 `/u/<slug>/…`
//! 로 들어온다 — 배관은 전부 `gateway.rs`. 배포 위치(넷버드망·클러스터)와 무관.
//!
//!   kasa-relay [--bind <주소>] [--port <n>] [--state <파일>]
//!   (기본 127.0.0.1 · 8790 · ~/.config/kasaterm/relay-state.json)
//!
//! 세션 중계(`/relay/register`·`/relay/sessions`·`/relay/send`)는 2026-09-16 에 걷어냈다.
//! 그 길은 클로드 전용 유령 명부(SendMessage)에 얹힌 것이라 코덱스가 못 탔고, 기기 간
//! 소통은 이제 `tell`(보드 주소 + `/collab/tell`) 하나다. 관문은 자격을 모른다 — 토큰도
//! 안 본다(공용 문).

use axum::{routing::get, Json, Router};
use serde_json::json;

pub fn router() -> Router {
    Router::new().route("/relay/health", get(|| async { Json(json!({ "ok": true })) }))
}

/// 기본 바인드가 loopback 인 이유: 공용 입구는 같은 기계의 cloudflared 가 loopback 으로
/// 붙는다. 0.0.0.0 으로 열면 랜·VPN 에서 TLS 없이 관문에 닿는 뒷문이 하나 더 생긴다.
pub async fn serve(bind: &str, port: u16, state: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    serve_with_database(bind, port, state, None).await
}

pub async fn serve_with_database(
    bind: &str,
    port: u16,
    state: Option<std::path::PathBuf>,
    database: Option<std::path::PathBuf>,
) -> anyhow::Result<()> {
    let (gate, _lock) = if let Some(path) = database {
        use kasa_identity::relay_db::Db;
        let state = state.ok_or_else(|| anyhow::anyhow!("SQLite mode requires a state path"))?;
        let lock = Db::lock_relay(&path)?;
        let db = Db::open(&path)?;
        (crate::gateway::Gate::with_database(state, db)?, Some(lock))
    } else {
        crate::relay_migration::ensure_legacy_mode(state.as_deref())?;
        (crate::gateway::Gate::new(state), None)
    };
    gate.retire_gmail().await;
    gate.spawn_agent_chains();
    gate.spawn_account_deletions();
    gate.watch_sources();
    let app = router().merge(crate::gateway::router(gate)).merge(crate::feedback::router())
        .layer(axum::middleware::from_fn(crate::front::settle));
    let listener = tokio::net::TcpListener::bind((bind, port)).await?;
    let addr = listener.local_addr()?;
    println!("[kasa-relay] listening on {addr}");
    // 업링크로 가는 HTTP 는 웹소켓 프레임 여럿(머리·몸·끝)으로 쪼개 간다 — Nagle 이 켜져 있으면 프레임마다 상대의
    // 지연 ACK(40ms)를 기다려 요청 하나가 80ms 늘었다(2026-10-02 서울 관문 실측).
    let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
        let _ = tcp.set_nodelay(true);
    });
    // peer 주소가 있어야 로그인 시도 제한이 「직접 붙은 연결」과 「cloudflared 뒤」를 가른다.
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await?;
    Ok(())
}
