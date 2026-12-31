//! 본진 배선(`docs/home-base.md`) — 이 기기가 본진이면 중계를 띄우고, 아니면 본진을 거치는 길을 열어 곧장 안 이어지는 기기에 건다.
//! 어느 기기가 본진인지는 명단(`crate::roster`)이 정해 [`set`] 으로 알린다.

use kasa_net::home::{Detour, Stand, PORT};
use kasa_net::iroh::protocol::RouterBuilder;

use super::*;

enum Role {
    None,
    /// 이 기기가 본진이다.
    Here { stand: Stand, _awake: fit::Awake },
    /// 다른 기기가 본진이다.
    Away(Arc<Detour>),
}

static ROLE: Mutex<Role> = Mutex::new(Role::None);
/// 바꾸는 일은 한 번에 하나 — 엔드포인트를 여닫는 동안 다음 것이 끼어들지 않게.
static CHANGING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn role() -> std::sync::MutexGuard<'static, Role> {
    ROLE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 이 기기가 본진이면 중계의 로컬 포트.
pub(super) fn standing() -> Option<u16> {
    match &*role() {
        Role::Here { stand, .. } => Some(stand.port()),
        _ => None,
    }
}

pub(super) fn detour() -> Option<Arc<Detour>> {
    match &*role() {
        Role::Away(way) => Some(way.clone()),
        _ => None,
    }
}

/// 이 기기에서 본진까지 지금 닿나. 본진이 없거나 이 기기가 본진이면 None.
pub fn reached() -> Option<bool> {
    detour().map(|way| way.ready())
}

/// 이 상대가 곧장 안 이어지는 동안 본진 길을 건다. tokio 런타임 밖에서도 부른다.
pub(super) fn mind(link: &Link) {
    if let (Some(way), Some(n)) = (detour(), NODE.get()) {
        let _rt = n.handle.enter();
        way.mind(link);
    }
}

fn links(n: &Node) -> Vec<Link> {
    n.links.lock().map(|links| links.values().cloned().collect()).unwrap_or_default()
}

/// 본진을 `home` 으로 맞춘다. 같으면 새로 배운 상대만 돌본다. 본진과 이은 길을 아직 모르면 다음 부름에서 다시 본다.
pub(crate) async fn set(home: Option<EndpointId>) {
    let Some(n) = NODE.get() else { return };
    let _one = CHANGING.lock().await;
    let same = match &*role() {
        Role::None => home.is_none(),
        Role::Here { .. } => home == Some(n.endpoint.id()),
        Role::Away(way) => home == Some(way.home()),
    };
    if !same {
        let old = std::mem::replace(&mut *role(), Role::None);
        n.fwd.offer(PORT, None);
        match old {
            Role::Away(way) => way.close(links(n)).await,
            Role::Here { stand, .. } => {
                stand.close().await;
                eprintln!("[home] 본진에서 내려옴");
            }
            Role::None => {}
        }
        match open(n, home).await {
            Ok(next) => *role() = next,
            Err(why) => eprintln!("[home] 본진 길을 못 엶: {why:#}"),
        }
        phones(n);
    }
    for link in links(n) {
        mind(&link);
    }
}

async fn open(n: &Node, home: Option<EndpointId>) -> anyhow::Result<Role> {
    let Some(home) = home else { return Ok(Role::None) };
    if home == n.endpoint.id() {
        let stand = Stand::open(&n.allow).await?;
        n.fwd.offer(PORT, Some(stand.port()));
        eprintln!("[home] 이 기기가 본진");
        return Ok(Role::Here { stand, _awake: fit::Awake::hold() });
    }
    let Some(link) = links(n).into_iter().find(|link| link.id() == home) else { return Ok(Role::None) };
    let fwd = n.fwd.clone();
    let serve = move |router: RouterBuilder| router.accept(fwd::ALPN, fwd).accept(SCREEN_ALPN, ScreenAccept);
    let way = Detour::open(n.endpoint.secret_key().clone(), &n.allow, link, Some(serve)).await?;
    eprintln!("[home] 본진 {} 을 거치는 길 준비", home.fmt_short());
    Ok(Role::Away(Arc::new(way)))
}

/// 이미 등록된 폰에게도 본진 중계를 내주거나 거둔다.
fn phones(n: &Node) {
    let Some(ingress) = PHONE_INGRESS.get() else { return };
    let ids: Vec<EndpointId> = n.phones.lock().map(|p| p.keys().copied().collect()).unwrap_or_default();
    for id in ids {
        n.fwd.redirect(id, phone_ports(n, *ingress));
    }
}
