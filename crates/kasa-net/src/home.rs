//! 본진 — 두 기기가 곧장 안 이어질 때 늘 켜 둔 내 기기 하나를 거쳐 잇는다(`docs/home-base.md`).
//!
//! 본진은 제 컴퓨터 안에서만 듣는 중계([`Stand`])를 띄운다. 다른 기기는 본진까지 이미 서 있는 카사넷 길 위에 그 중계로 가는
//! 통로를 낸다([`Detour`]). 두 기기는 그 중계 위에서 서로의 기기 열쇠로 QUIC 을 새로 맺으므로 본진에는 누가 누구와 얼마나
//! 주고받는지만 보이고 내용은 안 보인다. 본진에는 밖에서 들어오는 문이 필요 없다.
//!
//! 본 엔드포인트의 중계 지도에 본진을 넣지 않고 엔드포인트를 따로 두는 까닭: 가장 가까운 중계가 홈 중계가 되는데, 그것이
//! 본진이면 본진에 못 닿는 기기는 구멍 뚫기 신호까지 잃는다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use iroh::endpoint::{presets, Connection, PortmapperConfig};
use iroh::protocol::{Router, RouterBuilder};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayConfig, RelayMap, RelayMode, RelayUrl, SecretKey, TransportAddr, Watcher};
use tokio::task::JoinHandle;

use crate::link::{Link, RelayTrust};
use crate::{AllowList, Route, Via};

/// 본진의 중계를 가리키는 번호. 실제 포트가 아니라 받는 쪽(`FwdServer::offer`)이 제 로컬 포트로 바꾼다.
pub const PORT: u16 = 1;

const LOOK: Duration = Duration::from_millis(500);
/// 중계 하나를 재고 붙는 데 드는 시간보다 길게.
const KNOCK_EVERY: Duration = Duration::from_secs(3);
/// 곧장 안 이어진 채 이만큼 지나야 본진 길을 낸다 — 길을 고르는 첫 순간은 늘 비어 있다.
#[cfg(not(test))]
const DETOUR_AFTER: Duration = Duration::from_secs(2);
#[cfg(test)]
const DETOUR_AFTER: Duration = Duration::from_millis(200);
/// 직통이 이만큼 버티면 본진 길을 놓는다.
#[cfg(not(test))]
const REST_AFTER: Duration = Duration::from_secs(60);
#[cfg(test)]
const REST_AFTER: Duration = Duration::from_secs(4);

/// 이 연결이 본진을 거쳐 온 것인가. 본진의 중계는 어느 기기에서나 제 컴퓨터 안 주소로 보인다.
pub fn through(conn: &Connection) -> bool {
    conn.paths().iter().find(|p| p.is_selected()).is_some_and(|p| match p.remote_addr() {
        TransportAddr::Relay(url) => url.host_str() == Some("127.0.0.1"),
        _ => false,
    })
}

/// 본진을 거쳐 가는 길. 본진을 바꾸면 버리고 새로 연다.
pub struct Detour {
    home: EndpointId,
    tunnel: Arc<Route>,
    endpoint: Endpoint,
    _router: Option<Router>,
    url: RelayUrl,
    trust: RelayTrust,
    waker: JoinHandle<()>,
    minded: Mutex<HashMap<EndpointId, JoinHandle<()>>>,
}

impl Detour {
    /// `home` 은 본진까지의 길, `serve` 는 본진을 거쳐 온 연결을 받을 처리기들(폰처럼 걸기만 하면 `None`).
    /// tokio 런타임 안에서 부른다.
    pub async fn open<F>(key: SecretKey, allow: &AllowList, home: Link, serve: Option<F>) -> Result<Self>
    where
        F: FnOnce(RouterBuilder) -> RouterBuilder,
    {
        let id = home.id();
        let tunnel = Route::direct_only()?;
        tunnel.set_link(home, PORT);
        let url: RelayUrl = format!("http://127.0.0.1:{}", tunnel.local_addr().port()).parse().context("본진 통로 주소")?;
        let endpoint = crate::builder(presets::Minimal, key, allow)
            .relay_mode(RelayMode::Custom(RelayMap::empty()))
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind()
            .await?;
        let tunnel = Arc::new(tunnel);
        let waker = tokio::spawn(keep_attached(tunnel.clone(), endpoint.clone(), url.clone()));
        let router = serve.map(|serve| serve(Router::builder(endpoint.clone())).spawn());
        Ok(Self {
            home: id,
            tunnel,
            endpoint,
            _router: router,
            trust: RelayTrust::new([url.clone()]),
            url,
            waker,
            minded: Mutex::default(),
        })
    }

    pub fn home(&self) -> EndpointId {
        self.home
    }

    /// 본진까지 닿아 있나.
    pub fn ready(&self) -> bool {
        self.tunnel.via() == Via::Kasanet
    }

    #[cfg(test)]
    fn attached(&self) -> bool {
        self.endpoint.home_relay_status().get().iter().any(|relay| relay.is_connected())
    }

    fn addr(&self, peer: EndpointId) -> EndpointAddr {
        EndpointAddr::new(peer).with_relay_url(self.url.clone())
    }

    /// 이 상대와 곧장 안 이어지는 동안 본진 길을 걸어 준다. 같은 상대는 한 번만 돌본다. 상대 길이 버려지면 끝난다.
    pub fn mind(&self, link: &Link) {
        if link.id() == self.home || link.id() == self.endpoint.id() {
            return;
        }
        let mut minded = self.minded.lock().unwrap_or_else(|e| e.into_inner());
        if minded.get(&link.id()).is_some_and(|task| !task.is_finished()) {
            return;
        }
        let (weak, tunnel, endpoint, trust, addr) =
            (link.downgrade(), self.tunnel.clone(), self.endpoint.clone(), self.trust.clone(), self.addr(link.id()));
        let task = tokio::spawn(async move {
            let (mut held, mut since) = (None, Instant::now());
            loop {
                let Some(link) = weak.upgrade() else { return };
                let direct = link.own_state().carries_data();
                if held != Some(direct) {
                    (held, since) = (Some(direct), Instant::now());
                }
                let wanted = tunnel.via() == Via::Kasanet
                    && if link.has_detour() { !direct || since.elapsed() < REST_AFTER } else { !direct && since.elapsed() >= DETOUR_AFTER };
                if wanted != link.has_detour() {
                    link.set_detour(wanted.then(|| Link::start(endpoint.clone(), addr.clone(), trust.clone())));
                }
                drop(link);
                tokio::time::sleep(LOOK).await;
            }
        });
        minded.insert(link.id(), task);
    }

    /// 본진을 거쳐 이 상대에게 `alpn` 연결을 따로 연다.
    pub async fn connect(&self, peer: EndpointId, alpn: &[u8]) -> Result<Connection> {
        Ok(self.endpoint.connect(self.addr(peer), alpn).await?)
    }

    /// 쓰던 길을 거두고 닫는다. `links` 는 돌보던 상대들의 길이다.
    pub async fn close(&self, links: impl IntoIterator<Item = Link>) {
        for (_, task) in self.minded.lock().unwrap_or_else(|e| e.into_inner()).drain() {
            task.abort();
        }
        for link in links {
            link.set_detour(None);
        }
        self.endpoint.close().await;
    }
}

/// 본진까지 길이 서 있는데 그 중계에 안 붙어 있으면 새로 두드린다. 그냥 두면 한 번 못 붙은 중계는 20초 넘게 다시 재지 않고, 붙어 있다
/// 끊긴 중계는 점점 뜸하게 두드린다 — 본진 앱이 다시 켜질 때는 길이 먼저 서고 중계는 몇 초 뒤에 선다.
async fn keep_attached(tunnel: Arc<Route>, endpoint: Endpoint, url: RelayUrl) {
    let mut status = endpoint.home_relay_status();
    let mut knocked: Option<Instant> = None;
    loop {
        let attached = status.get().iter().any(|relay| relay.is_connected());
        if tunnel.via() != Via::Kasanet || attached {
            knocked = None;
        } else if knocked.is_none_or(|at| at.elapsed() >= KNOCK_EVERY) {
            knocked = Some(Instant::now());
            endpoint.remove_relay(&url).await;
            endpoint.insert_relay(url.clone(), Arc::new(RelayConfig::new(url.clone(), None))).await;
        }
        tokio::time::sleep(LOOK).await;
    }
}

impl Drop for Detour {
    fn drop(&mut self) {
        self.waker.abort();
        for (_, task) in self.minded.get_mut().unwrap_or_else(|e| e.into_inner()).drain() {
            task.abort();
        }
    }
}

#[cfg(feature = "home")]
pub use stand::Stand;

#[cfg(feature = "home")]
mod stand {
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    use anyhow::{Context, Result};
    use iroh_relay::server::{Access, AccessControl, ClientRequest, RelayConfig, Server, ServerConfig};

    use crate::AllowList;

    /// 본진이 띄우는 중계. `127.0.0.1` 에서만 듣고, 이 기기가 이미 믿는 기기만 받는다.
    pub struct Stand {
        server: Server,
        port: u16,
    }

    impl Stand {
        pub async fn open(allow: &AllowList) -> Result<Self> {
            let mut relay = RelayConfig::new((Ipv4Addr::LOCALHOST, 0));
            relay.access = Arc::new(Known(allow.clone()));
            let mut config = ServerConfig::default();
            config.relay = Some(relay);
            let server = Server::spawn(config).await.map_err(|e| anyhow::anyhow!("본진 중계를 못 띄움: {e:#}"))?;
            let port = server.http_addr().context("본진 중계의 주소가 없다")?.port();
            Ok(Self { server, port })
        }

        /// 붙어 있던 기기까지 끊는다. 그냥 놓으면 새로 받지만 않고 이미 붙은 연결은 남는다.
        pub async fn close(self) {
            let _ = self.server.shutdown().await;
        }

        /// 이 컴퓨터 안의 포트 — `FwdServer::offer(home::PORT, …)` 에 건다.
        pub fn port(&self) -> u16 {
            self.port
        }
    }

    #[derive(Debug)]
    struct Known(AllowList);

    impl AccessControl for Known {
        async fn on_connect(&self, request: &ClientRequest) -> Access {
            if self.0.contains(&request.endpoint_id()) {
                Access::Allow
            } else {
                Access::Deny { reason: None }
            }
        }
    }
}

#[cfg(all(test, feature = "home"))]
mod tests {
    use super::*;
    use crate::link::LinkState;
    use crate::{fwd, FwdServer};
    use std::io;
    use std::net::{Ipv4Addr, SocketAddr};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    const T: Duration = Duration::from_secs(20);

    struct Machine {
        key: SecretKey,
        allow: AllowList,
        fwd: FwdServer,
        endpoint: Endpoint,
        _router: Router,
    }

    impl Machine {
        async fn new(key: &SecretKey, friends: &[&SecretKey], ports: impl IntoIterator<Item = u16>) -> Self {
            let allow = AllowList::new(friends.iter().map(|k| k.public()));
            let fwd = FwdServer::new(ports);
            let endpoint = crate::builder(presets::Minimal, key.clone(), &allow)
                .relay_mode(RelayMode::Disabled)
                .portmapper_config(PortmapperConfig::Disabled)
                .clear_ip_transports()
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .unwrap()
                .bind()
                .await
                .unwrap();
            let router = Router::builder(endpoint.clone()).accept(fwd::ALPN, fwd.clone()).spawn();
            Self { key: key.clone(), allow, fwd, endpoint, _router: router }
        }

        fn addr(&self) -> EndpointAddr {
            let at = self.endpoint.bound_sockets().into_iter().find(SocketAddr::is_ipv4).unwrap();
            EndpointAddr::new(self.endpoint.id()).with_ip_addr(at)
        }

        fn link(&self, to: EndpointAddr) -> Link {
            Link::start(self.endpoint.clone(), to, RelayTrust::default())
        }

        async fn detour(&self, home: &Machine) -> Detour {
            let fwd = self.fwd.clone();
            Detour::open(self.key.clone(), &self.allow, self.link(home.addr()), Some(move |r: RouterBuilder| r.accept(fwd::ALPN, fwd))).await.unwrap()
        }
    }

    /// 아무도 안 듣는 주소 — 둘이 곧장 못 만나는 자리를 흉내 낸다.
    fn nowhere(id: EndpointId) -> EndpointAddr {
        EndpointAddr::new(id).with_ip_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 9)))
    }

    async fn echo() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = s.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        port
    }

    async fn ask(s: &mut TcpStream, msg: &[u8]) -> io::Result<Vec<u8>> {
        s.write_all(msg).await?;
        let mut got = vec![0; msg.len()];
        tokio::time::timeout(T, s.read_exact(&mut got)).await??;
        Ok(got)
    }

    async fn wait_until(what: &str, f: impl Fn() -> bool) {
        let start = Instant::now();
        while !f() {
            assert!(start.elapsed() < T, "{what} 이(가) 시간 안에 안 됐다");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_machines_that_cannot_meet_talk_through_home_and_leave_it_when_they_can() {
        let [h, a, b] = std::array::from_fn(|_| SecretKey::generate());
        let port = echo().await;
        let home = Machine::new(&h, &[&a, &b], []).await;
        let near = Machine::new(&a, &[&h, &b], []).await;
        let far = Machine::new(&b, &[&h, &a], [port]).await;
        let stand = Stand::open(&home.allow).await.unwrap();
        home.fwd.offer(PORT, Some(stand.port()));

        let (near_way, _far_way) = tokio::join!(near.detour(&home), far.detour(&home));
        let link = near.link(nowhere(b.public()));
        let route = Route::direct_only().unwrap();
        route.set_link(link.clone(), port);
        assert!(!link.state().carries_data());
        near_way.mind(&link);
        near_way.mind(&link);
        wait_until("본진을 거침", || matches!(link.state(), LinkState::Home { .. })).await;
        let conn = link.usable().unwrap();
        assert!(through(&conn) && conn.remote_id() == b.public(), "본진이 아니라 상대와 맺은 연결이다");

        let mut held = TcpStream::connect(route.local_addr()).await.unwrap();
        let big = vec![7u8; 200_000];
        let (mut r, mut w) = held.split();
        let (sent, got) = tokio::join!(w.write_all(&big), async {
            let mut got = vec![0; 200_000];
            tokio::time::timeout(T, r.read_exact(&mut got)).await.unwrap().unwrap();
            got
        });
        sent.unwrap();
        assert_eq!(got, big);

        // 둘이 만날 수 있게 되면 흐르던 연결까지 직통으로 옮기고 본진 길은 놓는다.
        link.set_addr(far.addr());
        wait_until("직통", || link.state().is_direct()).await;
        wait_until("옮김", || route.carried() == (0, 0)).await;
        assert!(ask(&mut held, b"x").await.is_err());
        let mut fresh = TcpStream::connect(route.local_addr()).await.unwrap();
        assert_eq!(ask(&mut fresh, b"direct").await.unwrap(), b"direct");
        wait_until("본진 길 놓음", || !link.has_detour()).await;
        assert_eq!(ask(&mut fresh, b"still").await.unwrap(), b"still", "본진 길을 놓아도 직통은 그대로");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn home_turns_away_strangers_and_a_lost_home_is_not_a_way() {
        let [h, a, b, x] = std::array::from_fn(|_| SecretKey::generate());
        let home = Machine::new(&h, &[&a, &b], []).await;
        let near = Machine::new(&a, &[&h], []).await;
        let far = Machine::new(&b, &[&h, &a], []).await;
        let stranger = Machine::new(&x, &[], []).await;
        let stand = Stand::open(&home.allow).await.unwrap();
        home.fwd.offer(PORT, Some(stand.port()));

        // 본진이 모르는 기기는 통로부터 못 낸다.
        let outside = stranger.detour(&home).await;
        // 제 컴퓨터 안에서 중계 포트를 바로 두드려도 열쇠를 본다.
        let map = RelayMap::from(format!("http://127.0.0.1:{}", stand.port()).parse::<RelayUrl>().unwrap());
        let direct = crate::builder(presets::Minimal, x.clone(), &AllowList::default())
            .relay_mode(RelayMode::Custom(map)).clear_ip_transports().bind().await.unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(2), direct.online()).await.is_err(), "모르는 열쇠는 본진 중계에 못 붙는다");
        assert!(!outside.ready());

        let (near_way, far_way) = tokio::join!(near.detour(&home), far.detour(&home));
        let link = near.link(nowhere(b.public()));
        near_way.mind(&link);
        wait_until("본진을 거침", || matches!(link.state(), LinkState::Home { .. })).await;
        home.endpoint.close().await;
        wait_until("본진 잃음", || !link.state().carries_data()).await;
        assert!(!near_way.ready());
        near_way.close([link.clone()]).await;
        far_way.close([]).await;
        assert!(!link.has_detour());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_home_whose_relay_starts_late_is_still_found() {
        let [h, a, b] = std::array::from_fn(|_| SecretKey::generate());
        let home = Machine::new(&h, &[&a, &b], []).await;
        let near = Machine::new(&a, &[&h], []).await;
        let far = Machine::new(&b, &[&h, &a], []).await;
        let (near_way, far_way) = tokio::join!(near.detour(&home), far.detour(&home));
        let link = near.link(nowhere(b.public()));
        near_way.mind(&link);
        wait_until("본진까지", || near_way.ready()).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!link.state().carries_data());
        let stand = Stand::open(&home.allow).await.unwrap();
        home.fwd.offer(PORT, Some(stand.port()));
        let start = Instant::now();
        wait_until("본진을 거침", || matches!(link.state(), LinkState::Home { .. })).await;
        assert!(start.elapsed() < Duration::from_secs(12), "{:?}", start.elapsed());

        // 본진 앱만 다시 켜진 것처럼 중계를 갈아 끼운다.
        stand.close().await;
        wait_until("중계 잃음", || !near_way.attached() && !far_way.attached()).await;
        let again = Stand::open(&home.allow).await.unwrap();
        home.fwd.offer(PORT, Some(again.port()));
        let start = Instant::now();
        wait_until("다시 본진을 거침", || near_way.attached() && far_way.attached()).await;
        assert!(start.elapsed() < Duration::from_secs(12), "{:?}", start.elapsed());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_forgotten_machine_loses_the_connection_it_opened() {
        let [h, a] = std::array::from_fn(|_| SecretKey::generate());
        let port = echo().await;
        let home = Machine::new(&h, &[&a], [port]).await;
        let guest = Machine::new(&a, &[&h], []).await;
        let link = guest.link(home.addr());
        wait_until("직통", || link.state().is_direct()).await;
        let conn = link.usable().unwrap();
        assert!(fwd::open(&conn, port).await.is_ok());
        assert!(home.fwd.held().is_empty(), "폰이 아닌 기기는 폰 길 기록에 안 섞인다");
        home.allow.remove(&a.public());
        home.fwd.forget(&a.public());
        tokio::time::timeout(T, conn.closed()).await.unwrap();
    }
}
