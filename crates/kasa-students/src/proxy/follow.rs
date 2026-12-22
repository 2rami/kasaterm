//! 작업대를 따르는 칸의 요청을 지금 작업대 계정으로 보낸다.
//!
//! 계정 전환은 작업대(claude 의 기본 자격 자리)를 갈아 끼운다. 도는 claude 가 그 자리를 다시 읽어야 새 계정이 되는데,
//! 다시 읽는 때는 claude 에 달려 있다 — 2026-12-16 맥미니에서는 작업대가 바뀐 뒤 11분 넘게 옛 토큰이 왔고, 3일 묵은 칸은
//! 떠난 계정의 주간 한도에 막혔다. 그래서 중계가 작업대를 보는 칸의 Bearer 를 지금 작업대 토큰으로 바꿔 보낸다.
//! claude 가 나중에 스스로 다시 읽으면 같은 토큰이 되어 바꿀 일이 없어진다.
//!
//! 어느 자리를 보는지는 그 claude 의 환경이 정한다. shim 이 `ANTHROPIC_CUSTOM_HEADERS` 로 [`STORE_HEADER`] 를 달고,
//! 표식이 없는 옛 프로세스는 앱이 그 칸 프로세스의 환경을 읽어 가른다. 금고(`CLAUDE_SECURESTORAGE_CONFIG_DIR`)·별도 설정
//! 폴더·환경 토큰으로 뜬 칸은 그 자격을 지킨다.

use axum::http::{header, HeaderMap, HeaderValue};
pub use futures_util::future::BoxFuture;
use std::sync::{Arc, OnceLock};

/// 그 claude 가 읽는 자격 자리. 상류로는 보내지 않는다.
pub const STORE_HEADER: &str = "x-kasaterm-claude-store";
pub const STORE_WORKBENCH: &str = "workbench";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// 작업대 — 지금 고른 계정을 따른다.
    Workbench,
    /// 금고·별도 설정 폴더·환경 토큰 — 그 자격을 지킨다.
    Own,
    Unknown,
}

pub trait Follow: Send + Sync {
    /// 표식이 없는 칸(이 버전 전에 뜬 claude)이 읽는 자리. 모르면 `Unknown` — 바꾸지 않는다.
    fn pane_store(&self, pane: &str) -> BoxFuture<'static, Store>;
    /// 칸이 보낸 `incoming` 대신 보낼 지금 작업대의 살아 있는 접근 토큰. `incoming` 이 처음 보는 값이면 claude 가 막
    /// 갱신했거나 작업대가 바뀐 것이라 캐시를 믿지 않고 다시 읽는다 — 안 그러면 갓 갱신한 토큰을 캐시의 옛 토큰으로 되돌린다.
    /// 루프백 호출자는 이미 같은 사용자 권한(작업대를 직접 읽을 수 있다)이고, 브라우저 교차 출처는 `origin_guard_mw` 가 막는다.
    fn workbench_token(&self, incoming: &str) -> BoxFuture<'static, Option<String>>;
}

static FOLLOW: OnceLock<Arc<dyn Follow>> = OnceLock::new();

pub fn install(follow: Arc<dyn Follow>) {
    let _ = FOLLOW.set(follow);
}

pub(super) fn installed() -> Option<&'static dyn Follow> {
    FOLLOW.get().map(|follow| follow.as_ref())
}

pub fn store_of(headers: &HeaderMap) -> Store {
    let mut values = headers.get_all(STORE_HEADER).iter();
    let Some(first) = values.next() else { return Store::Unknown };
    // 둘이면 누가 덧붙였는지 모른다 — 자격을 지키는 쪽으로 읽는다.
    if values.next().is_some() {
        return Store::Own;
    }
    match first.to_str().map(str::trim) {
        Ok(value) if value.eq_ignore_ascii_case(STORE_WORKBENCH) => Store::Workbench,
        _ => Store::Own,
    }
}

fn oauth_bearer(headers: &HeaderMap) -> Option<&str> {
    if headers.contains_key("x-api-key") {
        return None;
    }
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && is_oauth_access(token)).then_some(token)
}

/// 구독 로그인의 접근 토큰만 바꾼다 — API 키·다른 관문의 토큰은 그 칸이 일부러 고른 자격이다.
pub fn is_oauth_access(token: &str) -> bool {
    token.starts_with("sk-ant-oat") && token.len() <= 4096 && token.bytes().all(|b| b.is_ascii_graphic())
}

/// 상류로 보낼 머리. 표식은 늘 걷고, 작업대를 따르는 칸이 옛 토큰을 들고 왔으면 지금 작업대 토큰으로 바꾼다.
/// 바꿨으면 true.
pub async fn apply(follow: Option<&dyn Follow>, pane: &str, mut headers: HeaderMap) -> (HeaderMap, bool) {
    let store = store_of(&headers);
    headers.remove(STORE_HEADER);
    let Some(follow) = follow else { return (headers, false) };
    let Some(incoming) = oauth_bearer(&headers).map(str::to_string) else { return (headers, false) };
    let store = match store {
        Store::Unknown => follow.pane_store(pane).await,
        known => known,
    };
    if store != Store::Workbench {
        return (headers, false);
    }
    let Some(current) = follow.workbench_token(&incoming).await else { return (headers, false) };
    if current == incoming || !is_oauth_access(&current) {
        return (headers, false);
    }
    let Ok(mut value) = HeaderValue::from_str(&format!("Bearer {current}")) else { return (headers, false) };
    value.set_sensitive(true);
    headers.insert(header::AUTHORIZATION, value);
    (headers, true)
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::Mutex;

    /// 시험용 작업대 — 칸별 자리와 지금 토큰을 손으로 둔다.
    #[derive(Default)]
    pub struct FakeFollow {
        pub stores: Mutex<std::collections::HashMap<String, Store>>,
        pub token: Mutex<Option<String>>,
        pub asked: Mutex<Vec<String>>,
    }

    impl Follow for FakeFollow {
        fn pane_store(&self, pane: &str) -> BoxFuture<'static, Store> {
            let store = self.stores.lock().unwrap().get(pane).copied().unwrap_or(Store::Unknown);
            Box::pin(async move { store })
        }

        fn workbench_token(&self, incoming: &str) -> BoxFuture<'static, Option<String>> {
            self.asked.lock().unwrap().push(incoming.to_string());
            let token = self.token.lock().unwrap().clone();
            Box::pin(async move { token })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::FakeFollow;
    use super::*;

    const OLD: &str = "sk-ant-oat01-old-account-token";
    const NEW: &str = "sk-ant-oat01-new-account-token";

    fn request(token: &str, store: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {token}")).unwrap());
        if let Some(store) = store {
            headers.insert(STORE_HEADER, HeaderValue::from_str(store).unwrap());
        }
        headers
    }

    fn bearer(headers: &HeaderMap) -> &str {
        headers.get(header::AUTHORIZATION).unwrap().to_str().unwrap()
    }

    fn follow_with(token: &str) -> FakeFollow {
        let follow = FakeFollow::default();
        *follow.token.lock().unwrap() = Some(token.into());
        follow
    }

    #[tokio::test]
    async fn a_workbench_pane_sends_the_current_workbench_token() {
        let follow = follow_with(NEW);
        let (headers, swapped) = apply(Some(&follow), "3", request(OLD, Some("workbench"))).await;
        assert!(swapped);
        assert_eq!(bearer(&headers), format!("Bearer {NEW}"));
        assert!(headers.get(header::AUTHORIZATION).unwrap().is_sensitive());
        assert!(headers.get(STORE_HEADER).is_none(), "the marker never goes upstream");
    }

    #[tokio::test]
    async fn a_pane_on_its_own_credentials_keeps_them() {
        let follow = follow_with(NEW);
        for store in ["own", "vault", "workbench, own"] {
            let (headers, swapped) = apply(Some(&follow), "3", request(OLD, Some(store))).await;
            assert!(!swapped, "{store}");
            assert_eq!(bearer(&headers), format!("Bearer {OLD}"));
            assert!(headers.get(STORE_HEADER).is_none());
        }
        let mut doubled = request(OLD, Some("workbench"));
        doubled.append(STORE_HEADER, HeaderValue::from_static("workbench"));
        assert!(!apply(Some(&follow), "3", doubled).await.1, "a duplicated marker is not trusted");
    }

    #[tokio::test]
    async fn an_unmarked_pane_is_judged_by_its_process() {
        let follow = follow_with(NEW);
        follow.stores.lock().unwrap().insert("3".into(), Store::Workbench);
        follow.stores.lock().unwrap().insert("4".into(), Store::Own);
        assert!(apply(Some(&follow), "3", request(OLD, None)).await.1);
        assert!(!apply(Some(&follow), "4", request(OLD, None)).await.1);
        assert!(!apply(Some(&follow), "5", request(OLD, None)).await.1, "unknown panes keep their token");
    }

    #[tokio::test]
    async fn only_subscription_tokens_are_replaced() {
        let follow = follow_with(NEW);
        assert!(!apply(Some(&follow), "3", request("sk-ant-api03-key", Some("workbench"))).await.1);
        assert!(!apply(Some(&follow), "3", request("gateway-token", Some("workbench"))).await.1);
        let mut api_key = request(OLD, Some("workbench"));
        api_key.insert("x-api-key", HeaderValue::from_static("sk-ant-api03-key"));
        assert!(!apply(Some(&follow), "3", api_key).await.1);
        assert!(follow.asked.lock().unwrap().is_empty(), "the workbench is not read for requests it cannot change");
    }

    #[tokio::test]
    async fn nothing_changes_without_a_live_workbench_token() {
        let follow = FakeFollow::default();
        let (headers, swapped) = apply(Some(&follow), "3", request(OLD, Some("workbench"))).await;
        assert!(!swapped);
        assert_eq!(bearer(&headers), format!("Bearer {OLD}"));
        let same = follow_with(OLD);
        assert!(!apply(Some(&same), "3", request(OLD, Some("workbench"))).await.1);
        let (headers, swapped) = apply(None, "3", request(OLD, Some("workbench"))).await;
        assert!(!swapped && headers.get(STORE_HEADER).is_none());
    }
}
