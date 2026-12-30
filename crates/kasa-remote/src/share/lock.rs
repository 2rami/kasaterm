//! 링크로 여는 화면의 자물쇠. 길(카사넷)도 잠겨 있지만 그것은 컴퓨터만 확인한다 — 누가 들어오는지는 주소의 `#` 뒤에만 있는 열쇠로 가린다.
//! 브라우저 짝은 `mobile/web/share_lock.js` 다. 재료는 둘 다 가진 표준뿐이다 — P-256 ECDH · HKDF-SHA256 · AES-256-GCM.
//!
//! - 연결마다 새 열쇠를 만들어, 나중에 링크가 새도 지난 화면은 못 연다.
//! - 브라우저가 들고 있는 열쇠(`device`)도 섞는다. 링크만 아는 다른 폰은 그 열쇠를 흉내 낼 수 없다.
//! - 숫자 두 자리는 이 연결의 열쇠에서 나온다. 사이에 낀 쪽이 있으면 폰과 컴퓨터의 숫자가 어긋난다.

use anyhow::{anyhow, bail, ensure, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::hkdf::{KeyType, Salt, HKDF_SHA256};
use ring::rand::SystemRandom;

/// 압축 안 한 P-256 점. WebCrypto 의 `raw` 와 같은 모양이다.
pub(super) const POINT: usize = 65;
const PROTOCOL: &[u8] = b"kasa-share/1";

pub(super) type Point = [u8; POINT];

pub(super) fn point(bytes: &[u8]) -> Result<Point> {
    bytes.try_into().map_err(|_| anyhow!("열쇠 모양이 달라요"))
}

/// 이 연결의 컴퓨터 쪽 열쇠 둘. `ring` 의 한 번 쓰는 열쇠는 한 상대와만 섞을 수 있어 브라우저 열쇠 수만큼 둔다.
pub(super) struct Offer {
    keys: [EphemeralPrivateKey; 2],
    pub points: [Point; 2],
}

pub(super) fn offer() -> Result<Offer> {
    let rng = SystemRandom::new();
    let make = || EphemeralPrivateKey::generate(&ECDH_P256, &rng).map_err(|_| anyhow!("열쇠를 못 만들었어요"));
    let keys = [make()?, make()?];
    let shown = |key: &EphemeralPrivateKey| point(key.compute_public_key().map_err(|_| anyhow!("열쇠를 못 만들었어요"))?.as_ref());
    let points = [shown(&keys[0])?, shown(&keys[1])?];
    Ok(Offer { keys, points })
}

/// 악수를 마친 두 방향과 사람이 맞춰 볼 숫자.
pub(super) struct Locked {
    pub from_phone: Opener,
    pub to_phone: Sealer,
    pub number: u8,
}

/// `session` 은 이 연결만의 브라우저 열쇠, `device` 는 그 브라우저가 계속 들고 있는 열쇠다.
pub(super) fn agree(offer: Offer, link_key: &[u8], id: &str, session: &Point, device: &Point) -> Result<Locked> {
    let Offer { keys: [a, b], points } = offer;
    let mix = |mine: EphemeralPrivateKey, theirs: &Point| {
        agree_ephemeral(mine, &UnparsedPublicKey::new(&ECDH_P256, theirs), |shared| shared.to_vec()).map_err(|_| anyhow!("열쇠를 못 맞췄어요"))
    };
    let mut secret = mix(a, session)?;
    secret.extend(mix(b, device)?);
    schedule(&secret, link_key, &said(id, session, device, &points))
}

/// 악수에서 오간 것 모두. 하나라도 바뀌면 다른 열쇠가 나온다.
fn said(id: &str, session: &Point, device: &Point, ours: &[Point; 2]) -> Vec<u8> {
    let mut all = PROTOCOL.to_vec();
    all.push(id.len() as u8);
    all.extend(id.as_bytes());
    for part in [session, device, &ours[0], &ours[1]] { all.extend(part); }
    ring::digest::digest(&ring::digest::SHA256, &all).as_ref().to_vec()
}

fn schedule(secret: &[u8], link_key: &[u8], said: &[u8]) -> Result<Locked> {
    let root = Salt::new(HKDF_SHA256, link_key).extract(secret);
    let draw = |label: &[u8]| -> Result<[u8; 32]> {
        struct Bytes32;
        impl KeyType for Bytes32 { fn len(&self) -> usize { 32 } }
        let mut out = [0u8; 32];
        root.expand(&[said, label], Bytes32).and_then(|okm| okm.fill(&mut out)).map_err(|_| anyhow!("열쇠를 못 뽑았어요"))?;
        Ok(out)
    };
    let number = draw(b"number")?;
    Ok(Locked {
        from_phone: Opener(Way::new(&draw(b"phone")?)?),
        to_phone: Sealer(Way::new(&draw(b"computer")?)?),
        // 10~99. 앞자리가 0 이면 폰과 컴퓨터가 다르게 적을 수 있다.
        number: 10 + (u16::from_be_bytes([number[0], number[1]]) % 90) as u8,
    })
}

struct Way {
    key: LessSafeKey,
    next: u64,
}

impl Way {
    fn new(key: &[u8; 32]) -> Result<Self> {
        let key = UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow!("열쇠를 못 썼어요"))?;
        Ok(Self { key: LessSafeKey::new(key), next: 0 })
    }

    /// 같은 번호를 두 번 쓰면 잠금이 풀린다. 번호는 세기만 하고 받은 것에서 읽지 않는다 — 빠지거나 되풀이된 조각은 안 열린다.
    fn nonce(&mut self) -> Result<Nonce> {
        let Some(after) = self.next.checked_add(1) else { bail!("한 연결에서 너무 많이 보냈어요") };
        let mut bytes = [0u8; 12];
        bytes[4..].copy_from_slice(&self.next.to_be_bytes());
        self.next = after;
        Ok(Nonce::assume_unique_for_key(bytes))
    }
}

pub(super) struct Sealer(Way);
pub(super) struct Opener(Way);

impl Sealer {
    pub fn seal(&mut self, mut plain: Vec<u8>) -> Result<Vec<u8>> {
        let nonce = self.0.nonce()?;
        self.0.key.seal_in_place_append_tag(nonce, Aad::empty(), &mut plain).map_err(|_| anyhow!("못 잠갔어요"))?;
        Ok(plain)
    }
}

impl Opener {
    pub fn open(&mut self, mut sealed: Vec<u8>) -> Result<Vec<u8>> {
        ensure!(sealed.len() >= AES_256_GCM.tag_len(), "조각이 짧아요");
        let nonce = self.0.nonce()?;
        let len = self.0.key.open_in_place(nonce, Aad::empty(), &mut sealed).map_err(|_| anyhow!("열쇠가 안 맞아요"))?.len();
        sealed.truncate(len);
        Ok(sealed)
    }
}

/// 브라우저 쪽 — 시험이 같은 악수를 돌린다.
#[cfg(test)]
pub(super) struct Phone {
    session: EphemeralPrivateKey,
    device: EphemeralPrivateKey,
    pub session_point: Point,
    pub device_point: Point,
}

#[cfg(test)]
impl Phone {
    pub fn new() -> Self {
        let Offer { keys: [session, device], points: [session_point, device_point] } = offer().unwrap();
        Self { session, device, session_point, device_point }
    }

    /// 보내는 쪽과 받는 쪽이 컴퓨터와 반대다.
    pub fn agree(self, link_key: &[u8], id: &str, theirs: &[Point; 2]) -> (Sealer, Opener, u8) {
        let mix = |mine, theirs: &Point| agree_ephemeral(mine, &UnparsedPublicKey::new(&ECDH_P256, theirs), |s| s.to_vec()).unwrap();
        let mut secret = mix(self.session, &theirs[0]);
        secret.extend(mix(self.device, &theirs[1]));
        let Locked { from_phone, to_phone, number } = schedule(&secret, link_key, &said(id, &self.session_point, &self.device_point, theirs)).unwrap();
        (Sealer(from_phone.0), Opener(to_phone.0), number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shake(link: &[u8], phone_link: &[u8]) -> (Locked, (Sealer, Opener, u8)) {
        let (offer, phone) = (offer().unwrap(), Phone::new());
        let points = offer.points;
        let ours = agree(offer, link, "abc", &phone.session_point, &phone.device_point).unwrap();
        (ours, phone.agree(phone_link, "abc", &points))
    }

    #[test]
    fn both_sides_read_each_other_and_see_the_same_number() {
        let (mut ours, (mut seal, mut open, number)) = shake(&[7; 32], &[7; 32]);
        assert_eq!(ours.number, number);
        assert!((10..100).contains(&number));
        for text in ["하나", "둘", ""] {
            assert_eq!(ours.from_phone.open(seal.seal(text.into()).unwrap()).unwrap(), text.as_bytes());
            assert_eq!(open.open(ours.to_phone.seal(text.into()).unwrap()).unwrap(), text.as_bytes());
        }
    }

    #[test]
    fn without_the_link_key_nothing_opens() {
        let (mut ours, (mut seal, _, _)) = shake(&[7; 32], &[8; 32]);
        assert!(ours.from_phone.open(seal.seal(b"hi".to_vec()).unwrap()).is_err());
    }

    #[test]
    fn a_dropped_or_repeated_piece_does_not_open() {
        let (mut ours, (mut seal, _, _)) = shake(&[7; 32], &[7; 32]);
        let first = seal.seal(b"1".to_vec()).unwrap();
        ours.from_phone.open(first.clone()).unwrap();
        assert!(ours.from_phone.open(first).is_err());
        let (mut ours, (mut seal, _, _)) = shake(&[7; 32], &[7; 32]);
        seal.seal(b"lost".to_vec()).unwrap();
        assert!(ours.from_phone.open(seal.seal(b"2".to_vec()).unwrap()).is_err());
    }

    /// 브라우저 짝(`mobile/web/share_lock.js`)과 같은 값이 나와야 한다 — `mobile/test/web/share_lock.test.mjs` 가 같은 숫자를 본다.
    #[test]
    fn the_schedule_matches_the_browser() {
        let said = said("abc", &[4; POINT], &[5; POINT], &[[6; POINT], [7; POINT]]);
        let mut made = schedule(&[1; 64], &[2; 32], &said).unwrap();
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let sealed = hex(&made.to_phone.seal(b"kasa".to_vec()).unwrap());
        assert_eq!((made.number, sealed.as_str()), (63, "004d8f7127ea42a7ac4c33ca1e1db5710536f293"));
    }
}
