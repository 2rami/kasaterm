//! 링크로 보기의 브라우저 쪽 길. 브라우저는 UDP 를 못 열어 iroh 가 중계로만 잇는다 — 중계는 QUIC 으로 잠긴 조각만 나르고, 상대는
//! 링크에 적힌 공개 키로 확인한다. 조각의 뜻과 두 번째 자물쇠는 `web/share_link.js`·`web/share_lock.js` 가 안다.

use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl};
use tokio::sync::Mutex;
use wasm_bindgen::prelude::*;

/// 컴퓨터 쪽 짝은 `crates/kasa-remote/src/share/live.rs` 의 `ALPN` 이다.
const ALPN: &[u8] = b"kasa/share/1";
const MAX_IN: usize = 1024 * 1024;

fn fault(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

#[wasm_bindgen]
pub struct Line {
    /// 놓으면 연결이 끊긴다.
    _endpoint: Endpoint,
    connection: Connection,
    send: Mutex<SendStream>,
    recv: Mutex<RecvStream>,
}

#[wasm_bindgen]
impl Line {
    pub async fn dial(id: String, relay: String) -> Result<Line, JsError> {
        let id: EndpointId = id.parse().map_err(fault)?;
        let relay: RelayUrl = relay.parse().map_err(fault)?;
        let endpoint = Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Custom(relay.clone().into())).bind().await.map_err(fault)?;
        let connection = endpoint.connect(EndpointAddr::new(id).with_relay_url(relay), ALPN).await.map_err(fault)?;
        let (send, recv) = connection.open_bi().await.map_err(fault)?;
        Ok(Line { _endpoint: endpoint, connection, send: Mutex::new(send), recv: Mutex::new(recv) })
    }

    pub async fn send(&self, bytes: Vec<u8>) -> Result<(), JsError> {
        let mut to = self.send.lock().await;
        to.write_all(&(bytes.len() as u32).to_be_bytes()).await.map_err(fault)?;
        to.write_all(&bytes).await.map_err(fault)
    }

    pub async fn recv(&self) -> Result<Vec<u8>, JsError> {
        let mut from = self.recv.lock().await;
        let mut len = [0u8; 4];
        from.read_exact(&mut len).await.map_err(fault)?;
        let len = u32::from_be_bytes(len) as usize;
        if len > MAX_IN { return Err(JsError::new("조각이 너무 커요")); }
        let mut bytes = vec![0u8; len];
        from.read_exact(&mut bytes).await.map_err(fault)?;
        Ok(bytes)
    }

    pub fn close(&self) {
        self.connection.close(0u32.into(), b"");
    }
}
