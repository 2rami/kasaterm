//! 북마크·탭 동기화 열쇠 — 로그인 금고와 관계없는 무작위 열쇠. 처음 온 데스크톱이 만들어 관문에 맡기고, 같은 계정의 기기는
//! 그것을 받아 키체인에 둔다. 금고 열쇠에서 가르면 금고 열쇠가 샜을 때 북마크도 같이 열리고 따로 바꿀 수도 없다.

use crate::login_vault::crypto::VaultKey;
use crate::login_vault::engine::RemoteError;

/// 열쇠를 맡고 내주는 관문.
pub trait KeyRemote {
    /// 맡긴 열쇠. 아직 아무도 맡기지 않았으면 None.
    fn key(&self) -> Result<Option<VaultKey>, RemoteError>;
    /// 빈 보관소를 이 열쇠로 열고 함께 맡긴다. 다른 열쇠의 보관소가 있으면 `Exists`.
    fn put_key(&self, key: &VaultKey) -> Result<(), RemoteError>;
}

/// 관문의 지금 기록을 여는 열쇠를 받아 `save` 로 둔다. None 이면 다른 기기가 막 만든 기록이라 다음 바퀴에 다시 묻는다.
///
/// 관문에 열쇠가 없으면 이 기기에 있던 것을 쓰지 않고 늘 새로 만든다. 관문을 비워 새로 시작하는 것이 곧 열쇠를 바꾸는
/// 방법이라, 옛 열쇠로 다시 열면 샌 열쇠가 살아남는다.
pub fn settle(
    remote: &impl KeyRemote,
    save: &mut dyn FnMut(&VaultKey) -> Result<(), RemoteError>,
) -> Result<Option<VaultKey>, RemoteError> {
    if let Some(key) = remote.key()? {
        save(&key)?;
        return Ok(Some(key));
    }
    let key = VaultKey::generate().map_err(|_| RemoteError::Failed)?;
    // 키체인에 못 두는 기기가 보관소를 열면 다시 켰을 때 제 열쇠를 모른다.
    save(&key)?;
    match remote.put_key(&key) {
        Ok(()) => Ok(Some(key)),
        Err(RemoteError::Exists(_)) => {
            let first = remote.key()?;
            if let Some(first) = &first {
                save(first)?;
            }
            Ok(first)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::login_vault::server::{Error, Limits, Store};
    use std::cell::{Cell, RefCell};

    const ACCOUNT: &str = "kasatest-acct";

    struct Relay {
        store: Store,
        /// 다음 맡기기가 끊긴 척.
        drop_put: Cell<bool>,
        /// 다음 맡기기 바로 앞에 다른 기기가 먼저 맡긴 척.
        rival: RefCell<Option<VaultKey>>,
    }

    impl Relay {
        fn new() -> Self {
            Self { store: Store::with_limits(None, Limits { items: 100, blob: 4096, file: 1 << 20 }), drop_put: Cell::new(false), rival: RefCell::new(None) }
        }
        fn open(&self, key: &VaultKey) -> Result<(), RemoteError> {
            self.store.open_with_key(ACCOUNT, &key.to_base64(), "test", 1).map_err(|e| match e {
                Error::Exists(id) => RemoteError::Exists(id),
                _ => RemoteError::Failed,
            })
        }
    }

    impl KeyRemote for Relay {
        fn key(&self) -> Result<Option<VaultKey>, RemoteError> {
            Ok(self.store.escrow(ACCOUNT).unwrap().map(|k| VaultKey::from_base64(&k).unwrap()))
        }
        fn put_key(&self, key: &VaultKey) -> Result<(), RemoteError> {
            if let Some(rival) = self.rival.borrow_mut().take() {
                self.open(&rival).unwrap();
            }
            if self.drop_put.take() {
                return Err(RemoteError::Failed);
            }
            self.open(key)
        }
    }

    /// 기기 하나의 키체인.
    #[derive(Default)]
    struct Chain(RefCell<Option<String>>);

    impl Chain {
        fn key_id(&self) -> String {
            VaultKey::from_base64(self.0.borrow().as_deref().unwrap()).unwrap().key_id()
        }
        fn settle(&self, relay: &Relay) -> Result<Option<String>, RemoteError> {
            let key = settle(relay, &mut |key| {
                *self.0.borrow_mut() = Some(key.to_base64().to_string());
                Ok(())
            })?;
            Ok(key.map(|k| k.key_id()))
        }
    }

    #[test]
    fn the_first_desktop_makes_a_key_and_the_next_one_receives_it() {
        let (relay, first, second) = (Relay::new(), Chain::default(), Chain::default());
        let made = first.settle(&relay).unwrap().unwrap();
        assert_eq!(second.settle(&relay).unwrap().unwrap(), made);
        assert_eq!(second.key_id(), made);
        assert_eq!(first.settle(&relay).unwrap().unwrap(), made, "다시 켜도 같은 열쇠다");
    }

    #[test]
    fn an_emptied_relay_never_gets_an_old_key_back() {
        let leaked = VaultKey::generate().unwrap().subkey("browser-sync");
        let (relay, desk) = (Relay::new(), Chain::default());
        *desk.0.borrow_mut() = Some(leaked.to_base64().to_string());
        let now = desk.settle(&relay).unwrap().unwrap();
        assert_ne!(now, leaked.key_id());
        assert_eq!(desk.key_id(), now, "키체인의 옛 열쇠도 갈린다");
    }

    #[test]
    fn a_lost_connection_while_handing_over_leaves_the_relay_open_for_anyone() {
        let (relay, desk, other) = (Relay::new(), Chain::default(), Chain::default());
        relay.drop_put.set(true);
        assert_eq!(desk.settle(&relay), Err(RemoteError::Failed));
        let key = other.settle(&relay).unwrap().unwrap();
        assert_eq!(desk.settle(&relay).unwrap().unwrap(), key);
        assert_eq!(desk.key_id(), key);
    }

    #[test]
    fn the_loser_of_a_race_takes_the_winners_key() {
        let (relay, desk) = (Relay::new(), Chain::default());
        let winner = VaultKey::generate().unwrap();
        *relay.rival.borrow_mut() = Some(VaultKey::from_base64(&winner.to_base64()).unwrap());
        assert_eq!(desk.settle(&relay).unwrap().unwrap(), winner.key_id());
        assert_eq!(desk.key_id(), winner.key_id());
    }
}
