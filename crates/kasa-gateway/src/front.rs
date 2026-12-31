//! 관문 앞에 둔 통로(`tools/kasa-gateway-home/front`)가 알려 준 접속자 주소.
//!
//! 관문은 루프백 상대의 `CF-Connecting-IP` 를 접속자로 본다(터널이나 앞단이 덮어쓴 값). 통로를 하나 더 거치면 그 값은 통로의 주소가 되어, 접속 횟수 제한을
//! 모두가 나눠 쓰고 정해 둔 주소에서만 받는 기기는 막힌다. 그래서 통로와 나눠 가진 열쇠(`KASA_RELAY_FRONT_KEY`)가 맞을 때만 통로가 적은 주소를 쓴다.
//! 터널 주소로 바로 들어와 같은 머리를 꾸며도 열쇠가 없으면 버린다.

use axum::extract::Request;
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const KEY: &str = "x-kasa-front";
const ADDRESS: &str = "x-kasa-client-ip";
/// 이보다 짧은 열쇠는 없는 것으로 본다 — 빈 값끼리 맞아떨어지지 않게.
const SHORTEST: usize = 32;

fn key() -> Option<&'static str> {
    static KEY: OnceLock<Option<String>> = OnceLock::new();
    KEY.get_or_init(|| std::env::var("KASA_RELAY_FRONT_KEY").ok().map(|k| k.trim().to_string()).filter(|k| k.len() >= SHORTEST)).as_deref()
}

pub(crate) async fn settle(mut request: Request, next: Next) -> Response {
    apply(request.headers_mut(), key());
    next.run(request).await
}

/// 두 머리는 맞든 틀리든 여기서 걷는다 — 데스크톱으로 넘기는 요청에 열쇠가 실려 가지 않게.
fn apply(headers: &mut HeaderMap, key: Option<&str>) {
    let (shown, address) = (headers.remove(KEY), headers.remove(ADDRESS));
    let (Some(key), Some(shown), Some(address)) = (key, shown, address) else { return };
    // 길이와 앞부분이 새지 않게 해시끼리 견준다.
    if Sha256::digest(shown.as_bytes()) == Sha256::digest(key) && address.to_str().is_ok_and(|a| a.parse::<std::net::IpAddr>().is_ok()) {
        headers.insert("cf-connecting-ip", address);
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
}
