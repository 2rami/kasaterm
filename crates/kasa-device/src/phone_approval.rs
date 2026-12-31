//! 이 기기의 프로그램이 사람에게 묻는 승인 하나 — 계정의 폰·태블릿에서 허락하거나 거절한다(docs/remote-approval.md).
//!
//! 관문 `/relay/approvals` 에 요청을 열고 사람이 고를 때까지 기다린다. 답은 물어본 쪽에만 돌려주고 여기서는 아무것도
//! 하지 않는다. 허락은 관문이 준 지문 그대로일 때만 허락이다.

use serde_json::{json, Value};
use std::time::Duration;

/// 관문이 요청 하나를 열어 두는 가장 긴 시간(초).
pub const LONGEST: u64 = 120;
/// 관문이 답을 붙들고 있는 시간(초). HTTP 한도는 이보다 길어야 한다.
const HOLD: u64 = 25;

/// 사람이 볼 요청. `input` 의 칸은 이름과 값이 그대로 승인 화면에 나온다.
pub struct Ask {
    pub who: String,
    pub pane: String,
    pub title: String,
    pub input: Value,
    pub seconds: u64,
}

/// 묻고 기다린다. 답은 `{state: allowed|denied|expired|cancelled, by?}`.
pub fn ask(ask: Ask) -> anyhow::Result<Value> {
    // 소켓 핸들러는 동기라 따로 스레드를 세워 그 안에서만 런타임을 돌린다.
    std::thread::spawn(move || -> anyhow::Result<Value> {
        let (credential, _) = crate::device_auth::capture().ok_or_else(|| anyhow::anyhow!("login_required"))?;
        tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(run(
            credential.relay.trim_end_matches('/'),
            &credential.token,
            &ask,
        ))
    })
    .join()
    .map_err(|_| anyhow::anyhow!("approval_failed"))?
}

async fn run(base: &str, token: &str, ask: &Ask) -> anyhow::Result<Value> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(HOLD + 10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let seconds = ask.seconds.clamp(5, LONGEST);
    let url = format!("{base}/relay/approvals");
    let opened = client
        .post(&url)
        .bearer_auth(token)
        .json(&json!({ "student": ask.who, "pane": ask.pane, "tool": ask.title, "input": ask.input, "ttl": seconds }))
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("gateway_unreachable"))?;
    let status = opened.status();
    let value: Value = opened.json().await.unwrap_or_default();
    if status.as_u16() == 401 && value["error"] == "unauthorized" {
        crate::device_auth::reject_token(token);
    }
    if !status.is_success() {
        anyhow::bail!("{}", value["error"].as_str().unwrap_or("request_failed"));
    }
    let (Some(id), Some(digest)) = (value["approval"]["id"].as_str(), value["approval"]["digest"].as_str()) else {
        anyhow::bail!("invalid_response");
    };
    // 관문이 만료를 정한다. 여기 한도는 관문이 답하지 못할 때만 쓰인다.
    let until = tokio::time::Instant::now() + Duration::from_secs(seconds + 5);
    while tokio::time::Instant::now() < until {
        let held = client.get(format!("{url}/{id}?wait={HOLD}")).bearer_auth(token).send();
        let view: Value = match tokio::time::timeout_at(until, held).await {
            Ok(Ok(response)) if response.status().is_success() => response.json().await.unwrap_or_default(),
            // 관문이 요청을 잊었다(다시 켜졌다) — 더 기다려도 답은 오지 않는다.
            Ok(Ok(response)) if response.status().as_u16() == 404 => anyhow::bail!("approval_lost"),
            _ => {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let view = &view["approval"];
        match view["state"].as_str() {
            Some("pending") | None => {}
            Some(_) if view["digest"].as_str() != Some(digest) => anyhow::bail!("digest_mismatch"),
            Some(state) => return Ok(json!({ "state": state, "by": view["by"]["label"] })),
        }
    }
    let _ = client
        .post(format!("{url}/{id}/cancel"))
        .bearer_auth(token)
        .json(&json!({ "reason": "timeout" }))
        .send()
        .await;
    Ok(json!({ "state": "expired" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Path, routing::get, routing::post, Json, Router};
    use std::sync::{Arc, Mutex};

    /// 요청을 받아 적고, 두 번째 물음에 `closed` 로 답하는 관문.
    async fn gateway(closed: Value) -> (String, Arc<Mutex<Vec<Value>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (opened, asked) = (seen.clone(), Arc::new(Mutex::new(0)));
        let app = Router::new()
            .route(
                "/relay/approvals",
                post(move |Json(body): Json<Value>| async move {
                    opened.lock().unwrap().push(body);
                    Json(json!({"ok": true, "approval": {"id": "apv_1", "digest": "d1", "state": "pending"}}))
                }),
            )
            .route(
                "/relay/approvals/{id}",
                get(move |Path(id): Path<String>| async move {
                    assert_eq!(id, "apv_1");
                    let mut asked = asked.lock().unwrap();
                    *asked += 1;
                    let pending = json!({"id": "apv_1", "digest": "d1", "state": "pending"});
                    Json(json!({"ok": true, "approval": if *asked == 1 { pending } else { closed.clone() }}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (base, seen)
    }

    fn sample() -> Ask {
        Ask {
            who: "카사브라우저".into(),
            pane: String::new(),
            title: "1Password 로그인".into(),
            input: json!({"사이트": "accounts.example.com"}),
            seconds: 600,
        }
    }

    #[tokio::test]
    async fn waits_until_the_person_answers() {
        let (base, seen) = gateway(json!({"id": "apv_1", "digest": "d1", "state": "allowed", "by": {"label": "아이패드"}})).await;
        let answer = run(&base, "kasa_test", &sample()).await.unwrap();
        assert_eq!(answer, json!({"state": "allowed", "by": "아이패드"}));
        let asked = seen.lock().unwrap();
        assert_eq!(asked.len(), 1, "폰은 한 번만 울린다");
        assert_eq!(asked[0]["tool"], "1Password 로그인");
        assert_eq!(asked[0]["input"]["사이트"], "accounts.example.com");
        assert_eq!(asked[0]["ttl"], LONGEST, "관문이 받는 길이를 넘기지 않는다");
    }

    #[tokio::test]
    async fn a_no_is_an_answer_and_another_requests_yes_is_not() {
        let (base, _) = gateway(json!({"id": "apv_1", "digest": "d1", "state": "denied", "by": {"label": "폰"}})).await;
        assert_eq!(run(&base, "kasa_test", &sample()).await.unwrap()["state"], "denied");
        let (base, _) = gateway(json!({"id": "apv_1", "digest": "other", "state": "allowed"})).await;
        assert_eq!(run(&base, "kasa_test", &sample()).await.unwrap_err().to_string(), "digest_mismatch");
    }
}
