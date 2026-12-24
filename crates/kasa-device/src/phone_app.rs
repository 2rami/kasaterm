//! 폰 앱을 받는 주소 — 설정 「다른 기기에 설치」의 QR 과 폰 연결 안내(`/app`)의 설치 단추가 연다.
//!
//! 설치 페이지는 새 버전이 올라올 때마다 주소가 바뀌고 앞의 주소는 곧 끊긴다. 그래서 적어 두지 않고 열 때마다
//! 관문에 묻는다. 관문은 등록된 기기를 쓰는 계정에만 답하므로, 못 받으면 설정에 적힌 주소, 그것도 없으면 누구나
//! 볼 수 있는 안내로 간다.

use std::time::Duration;

/// 누구나 여는 설치 안내.
pub const SITE: &str = "https://kasa.page/";

pub async fn install_url() -> String {
    if std::env::var_os("KASATERM_APP_INSTALL_URL").is_none() {
        if let Some((credential, _)) = crate::device_auth::capture() {
            if let Some(page) = latest(&credential.relay, &credential.token).await {
                return page;
            }
        }
    }
    kasa_characters::character::app_install_url().unwrap_or_else(|| SITE.to_string())
}

/// 창을 그리는 스레드에서 부르지 않는다 — 관문을 기다린다.
pub fn install_url_blocking() -> String {
    match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime.block_on(install_url()),
        Err(_) => SITE.to_string(),
    }
}

async fn latest(relay: &str, token: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let response = client
        .get(format!("{}/relay/install/latest", relay.trim_end_matches('/')))
        .bearer_auth(token)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body: serde_json::Value = response.json().await.ok()?;
    body["release"]["page"].as_str().filter(|page| page.starts_with("https://")).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode};
    use axum::{routing::get, Json, Router};

    async fn gateway(body: serde_json::Value) -> String {
        let app = Router::new().route("/relay/install/latest", get(move |headers: HeaderMap| async move {
            if headers.get("authorization").is_some_and(|value| value == "Bearer mine") {
                (StatusCode::OK, Json(body))
            } else {
                (StatusCode::FORBIDDEN, Json(serde_json::json!({ "ok": false })))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/")
    }

    #[tokio::test]
    async fn the_gateway_hands_the_current_page_only_to_its_own_account() {
        let base = gateway(serde_json::json!({ "ok": true, "release": { "page": "https://gate.test/relay/install/abc/" } })).await;
        assert_eq!(latest(&base, "mine").await.as_deref(), Some("https://gate.test/relay/install/abc/"));
        assert_eq!(latest(&base, "guest").await, None);
    }

    #[tokio::test]
    async fn an_empty_or_odd_answer_never_becomes_a_qr() {
        for body in [serde_json::json!({ "ok": true, "release": null }), serde_json::json!({ "release": { "page": "itms-services://x" } })] {
            assert_eq!(latest(&gateway(body).await, "mine").await, None);
        }
        assert_eq!(latest("http://127.0.0.1:9", "mine").await, None);
    }
}
