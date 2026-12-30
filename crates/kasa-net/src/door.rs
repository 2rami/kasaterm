//! 링크로 보기의 입구(docs/share-link.md) — 앱 없는 브라우저가 카사넷으로 들어오는 문.
//!
//! 다른 엔드포인트와 달리 허용 목록이 없다. 처음 보는 브라우저를 받는 것이 일이라서다. 대신 기기 열쇠를 쓰지 않는다 — 링크마다 새
//! 열쇠로 세우고 링크와 함께 버리며, 여기 ALPN 하나만 받고 포트를 넘겨주지 않는다. 누구를 들일지는 안에서 링크 열쇠로 가린다
//! (`kasa_remote::share`).

use std::time::Duration;

use anyhow::{ensure, Context, Result};
use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, RelayMode, SecretKey};

/// 브라우저 짝은 `mobile/share_wasm` 이다.
pub const ALPN: &[u8] = b"kasa/share/1";
/// 공용 중계의 이름 끝. 링크에는 앞부분만 적는다.
pub const RELAY_SUFFIX: &str = ".relay.n0.iroh.link";
const ONLINE: Duration = Duration::from_secs(12);
const HANDSHAKE: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct Door {
    endpoint: Endpoint,
}

impl Door {
    /// 공용 중계에만 붙는 문. 브라우저는 중계로만 올 수 있어 UDP 를 열지 않는다.
    pub async fn open() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Default).clear_ip_transports()
            .secret_key(SecretKey::generate()).alpns(vec![ALPN.to_vec()]).bind().await?;
        let door = Self { endpoint };
        if tokio::time::timeout(ONLINE, door.endpoint.online()).await.is_err() {
            door.close().await;
            anyhow::bail!("바깥 중계에 닿지 못했어요. 인터넷을 확인해 주세요");
        }
        Ok(door)
    }

    /// 중계 없이 이 컴퓨터 안에서만 닿는 문 — 시험이 바깥 망을 타지 않게.
    pub async fn open_here() -> Result<Self> {
        let endpoint = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled).clear_ip_transports().bind_addr("127.0.0.1:0")?
            .secret_key(SecretKey::generate()).alpns(vec![ALPN.to_vec()]).bind().await?;
        Ok(Self { endpoint })
    }

    /// 이 문의 공개 열쇠. 브라우저가 이것으로 상대를 확인한다.
    pub fn id(&self) -> [u8; 32] {
        *self.endpoint.id().as_bytes()
    }

    pub fn addr(&self) -> EndpointAddr {
        self.endpoint.addr()
    }

    /// 붙어 있는 공용 중계의 앞 이름(`aps1-1`).
    pub fn relay(&self) -> Result<String> {
        let addr = self.endpoint.addr();
        let url = addr.relay_urls().next().context("붙은 중계가 없어요")?;
        let host = url.host_str().unwrap_or_default().trim_end_matches('.');
        Ok(host.strip_suffix(RELAY_SUFFIX).with_context(|| format!("모르는 중계예요: {host}"))?.to_owned())
    }

    /// 다음 손님. 문이 닫혔으면 없다. 악수가 틀어진 손님은 건너뛴다.
    pub async fn next(&self) -> Option<Guest> {
        let incoming = self.endpoint.accept().await?;
        Some(Guest(incoming))
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

/// 문 앞에 온 연결. 악수가 느린 손님이 다음 손님을 막지 않게 받는 것과 악수를 나눈다.
pub struct Guest(iroh::endpoint::Incoming);

impl Guest {
    pub async fn welcome(self) -> Result<Pipe> {
        tokio::time::timeout(HANDSHAKE, async {
            let connection = self.0.await?;
            let (send, recv) = connection.accept_bi().await?;
            Ok(Pipe { connection, send, recv, endpoint: None })
        }).await.context("악수가 늦어요")?
    }
}

/// 조각(`[길이 4][내용]`)이 차례대로 오가는 줄.
pub struct Pipe {
    /// 건 쪽이면 제 엔드포인트. 놓으면 연결도 끊긴다.
    endpoint: Option<Endpoint>,
    connection: Connection,
    send: SendStream,
    recv: RecvStream,
}

impl Pipe {
    /// 거는 쪽. 브라우저는 제 것을 쓰고 이것은 시험이 쓴다.
    pub async fn dial(to: EndpointAddr) -> Result<Self> {
        let endpoint = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled).bind().await?;
        let connection = endpoint.connect(to, ALPN).await?;
        let (send, recv) = connection.open_bi().await?;
        Ok(Self { endpoint: Some(endpoint), connection, send, recv })
    }

    pub fn split(self) -> (Sender, Receiver) {
        (Sender { _endpoint: self.endpoint, send: self.send, connection: self.connection }, Receiver { recv: self.recv })
    }
}

pub struct Sender {
    _endpoint: Option<Endpoint>,
    send: SendStream,
    connection: Connection,
}

impl Sender {
    pub async fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.send.write_all(&(bytes.len() as u32).to_be_bytes()).await?;
        Ok(self.send.write_all(bytes).await?)
    }

    /// 보낸 것이 다 건너간 뒤 끊는다 — 바로 끊으면 마지막 말(닫힌 까닭)이 버려진다.
    pub async fn finish(mut self) {
        let _ = self.send.finish();
        let _ = tokio::time::timeout(Duration::from_secs(2), self.send.stopped()).await;
        self.connection.close(0u32.into(), b"");
    }
}

pub struct Receiver {
    recv: RecvStream,
}

impl Receiver {
    /// 끊겼으면 오류다. 한 조각을 읽다 그만두면 다음 조각의 자리를 잃으니, 기다림을 그만둘 자리에서 바로 부르지 않는다.
    pub async fn recv(&mut self, max: usize) -> Result<Vec<u8>> {
        let mut len = [0u8; 4];
        self.recv.read_exact(&mut len).await?;
        let len = u32::from_be_bytes(len) as usize;
        ensure!(len <= max, "조각이 너무 커요");
        let mut bytes = vec![0u8; len];
        self.recv.read_exact(&mut bytes).await?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pieces_arrive_whole_and_in_order_and_the_last_word_is_not_lost() {
        let door = Door::open_here().await.unwrap();
        let to = door.addr();
        let (near, far) = tokio::join!(async { door.next().await.unwrap().welcome().await.unwrap() }, async {
            let pipe = Pipe::dial(to).await.unwrap();
            let (mut send, recv) = pipe.split();
            // 상대는 첫 조각이 와야 줄이 열린 것을 안다.
            send.send(b"one").await.unwrap();
            (send, recv)
        });
        let ((mut near_send, mut near_recv), (_far_send, mut far_recv)) = (near.split(), far);
        assert_eq!(near_recv.recv(10).await.unwrap(), b"one");
        near_send.send(&vec![7; 300_000]).await.unwrap();
        near_send.send(b"").await.unwrap();
        near_send.send(b"bye").await.unwrap();
        let reading = tokio::spawn(async move {
            let mut got = Vec::new();
            while let Ok(piece) = far_recv.recv(1 << 20).await { got.push(piece.len()); }
            got
        });
        near_send.finish().await;
        assert_eq!(reading.await.unwrap(), [300_000, 0, 3]);
        door.close().await;
        assert!(door.next().await.is_none());
    }

    #[tokio::test]
    async fn an_oversized_piece_is_refused_before_it_is_read() {
        let door = Door::open_here().await.unwrap();
        let to = door.addr();
        let dial = tokio::spawn(async move {
            let (mut send, recv) = Pipe::dial(to).await.unwrap().split();
            send.send(&[1; 64]).await.unwrap();
            (send, recv)
        });
        let (_send, mut recv) = door.next().await.unwrap().welcome().await.unwrap().split();
        assert!(recv.recv(16).await.is_err());
        drop(dial.await.unwrap());
    }
}
