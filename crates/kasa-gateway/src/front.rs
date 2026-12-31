//! 관문 앞에 둔 통로(`tools/kasa-gateway-home/front`)가 알려 준 접속자 주소와 접속한 이름.
//!
//! 관문은 루프백 상대의 `CF-Connecting-IP` 를 접속자로 본다(터널이나 앞단이 덮어쓴 값). 통로를 하나 더 거치면 그 값은 통로의 주소가 되어, 접속 횟수 제한을
//! 모두가 나눠 쓰고 정해 둔 주소에서만 받는 기기는 막힌다. 그래서 통로와 나눠 가진 열쇠(`KASA_RELAY_FRONT_KEY`)가 맞을 때만 통로가 적은 주소를 쓴다.
//! 터널 주소로 바로 들어와 같은 머리를 꾸며도 열쇠가 없으면 버린다.
//!
//! 이름도 같다. 통로는 뒤의 주소로 바꿔 부를 수밖에 없는데 관문은 `Host` 로 로그인 주소를 가른다 — 처음 부른 이름을 돌려놓지 않으면 로그인이 거절된다.

use axum::extract::Request;
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const KEY: &str = "x-kasa-front";
const ADDRESS: &str = "x-kasa-client-ip";
const HOST: &str = "x-kasa-host";
/// 이보다 짧은 열쇠는 없는 것으로 본다 — 빈 값끼리 맞아떨어지지 않게.
const SHORTEST: usize = 32;

/// 나눠 가진 열쇠를 환경에서 읽는다.
pub(crate) fn shared_key(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|k| k.trim().to_string()).filter(|k| k.len() >= SHORTEST)
}

/// 길이와 앞부분이 새지 않게 해시끼리 견준다.
pub(crate) fn same_key(shown: &[u8], key: &str) -> bool {
    Sha256::digest(shown) == Sha256::digest(key)
}

fn key() -> Option<&'static str> {
    static KEY: OnceLock<Option<String>> = OnceLock::new();
    KEY.get_or_init(|| shared_key("KASA_RELAY_FRONT_KEY")).as_deref()
}

pub(crate) async fn settle(mut request: Request, next: Next) -> Response {
    apply(request.headers_mut(), key());
    next.run(request).await
}

/// 세 머리는 맞든 틀리든 여기서 걷는다 — 데스크톱으로 넘기는 요청에 열쇠가 실려 가지 않게.
fn apply(headers: &mut HeaderMap, key: Option<&str>) {
    let (shown, address, host) = (headers.remove(KEY), headers.remove(ADDRESS), headers.remove(HOST));
    let (Some(key), Some(shown)) = (key, shown) else { return };
    if !same_key(shown.as_bytes(), key) {
        return;
    }
    if let Some(address) = address.filter(|a| a.to_str().is_ok_and(|a| a.parse::<std::net::IpAddr>().is_ok())) {
        headers.insert("cf-connecting-ip", address);
    }
    if let Some(host) = host.filter(|h| !h.is_empty()) {
        headers.insert(axum::http::header::HOST, host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_front_with_the_key_names_the_visitor() {
        let key = "k".repeat(40);
        let seen = |shown: Option<&str>, address: Option<&str>, key: Option<&str>| {
            let mut headers = HeaderMap::new();
            headers.insert("cf-connecting-ip", "198.51.100.1".parse().unwrap());
            if let Some(v) = shown { headers.insert(KEY, v.parse().unwrap()); }
            if let Some(v) = address { headers.insert(ADDRESS, v.parse().unwrap()); }
            apply(&mut headers, key);
            assert!(!headers.contains_key(KEY) && !headers.contains_key(ADDRESS), "열쇠는 안으로 더 가지 않는다");
            headers["cf-connecting-ip"].to_str().unwrap().to_string()
        };
        assert_eq!(seen(Some(&key), Some("203.0.113.9"), Some(&key)), "203.0.113.9");
        for (shown, address, key) in [
            (None, Some("203.0.113.9"), Some(key.as_str())),
            (Some("wrong"), Some("203.0.113.9"), Some(&key)),
            (Some(&key), Some("not an address"), Some(&key)),
            (Some(&key), None, Some(&key)),
            (Some(&key), Some("203.0.113.9"), None),
        ] {
            assert_eq!(seen(shown, address, key), "198.51.100.1");
        }
    }

    #[test]
    fn only_the_front_with_the_key_restores_the_name() {
        let key = "k".repeat(40);
        let seen = |shown: &str, host: Option<&str>| {
            let mut headers = HeaderMap::new();
            headers.insert("host", "origin.example".parse().unwrap());
            headers.insert(KEY, shown.parse().unwrap());
            if let Some(v) = host { headers.insert(HOST, v.parse().unwrap()); }
            apply(&mut headers, Some(&key));
            assert!(!headers.contains_key(HOST));
            headers["host"].to_str().unwrap().to_string()
        };
        assert_eq!(seen(&key, Some("gateway.example")), "gateway.example");
        assert_eq!(seen(&key, None), "origin.example");
        assert_eq!(seen("wrong", Some("gateway.example")), "origin.example");
    }
}
