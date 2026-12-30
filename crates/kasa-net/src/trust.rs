//! 기기 명단 — 「이 기기를 들였다」「끊었다」를 기기 열쇠로 서명한 줄들. 가운데 서버는 이 줄을 나르기만 하고, 믿을지는
//! 받은 기기가 서명을 보고 정한다. 그래서 계정이나 서버가 뚫려도 허락 없이 기기가 끼어들지 못한다.
//!
//! - 줄 하나 = [`Statement`]. 서명 대상은 계정·한 일·상대 id·종류·기계 id·이름·때·서명한 기기 모두다.
//! - 믿음의 뿌리는 이 기기 자신과, 이 기기를 처음 들인 기기다([`Ledger::roots`]). 뿌리에서 서명을 따라 닿는 기기만 든다.
//! - 끊긴 기기의 서명은 끊긴 때까지만 통한다. 끊긴 뒤 날짜를 앞당겨 써도 [`Ledger::merge`] 가 처음 보는 줄이면 버린다.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use iroh::{EndpointId, SecretKey, Signature};
use serde::{Deserialize, Serialize};

pub const MAX_STATEMENTS: usize = 256;
/// 기기마다 시계가 조금 다르다 — 막 들어온 기기가 쓴 줄이 들인 때보다 이만큼 앞서도 받는다.
const CLOCK_SLACK: u64 = 600;
const DOMAIN: &str = "kasa/device-trust/1";
const JOIN_DOMAIN: &str = "kasa/device-join/1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    Add,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Desktop,
    Phone,
    /// 화면만 보는 앱.
    Viewer,
}

/// 들이거나 끊을 기기.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    pub id: EndpointId,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Statement {
    pub act: Act,
    #[serde(flatten)]
    pub subject: Subject,
    /// 유닉스 초.
    pub at: u64,
    pub by: EndpointId,
    /// 128자 16진.
    pub sig: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn signature(text: &str) -> Option<Signature> {
    let bytes = text.as_bytes();
    if bytes.len() != Signature::LENGTH * 2 || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0u8; Signature::LENGTH];
    for (at, pair) in bytes.chunks(2).enumerate() {
        out[at] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(Signature::from_bytes(&out))
}

/// 서명할 글. 배열 JSON 이라 칸 경계가 섞이지 않는다.
fn body(account: &str, act: Act, subject: &Subject, at: u64, by: &EndpointId) -> Vec<u8> {
    serde_json::json!([
        DOMAIN, account, act, subject.id.to_string(), subject.kind, subject.machine_id, subject.label, at, by.to_string()
    ])
    .to_string()
    .into_bytes()
}

impl Statement {
    pub fn sign(key: &SecretKey, account: &str, act: Act, subject: Subject, at: u64) -> Self {
        let by = key.public();
        let sig = hex(&key.sign(&body(account, act, &subject, at, &by)).to_bytes());
        Self { act, subject, at, by, sig }
    }

    pub fn valid(&self, account: &str) -> bool {
        signature(&self.sig)
            .is_some_and(|sig| self.by.verify(&body(account, self.act, &self.subject, self.at, &self.by), &sig).is_ok())
    }
}

/// 로그인한 기기가 이 카사넷 열쇠를 정말 쥐고 있다는 증명. `device` 는 관문이 준 기기 id 라 다른 로그인에 다시 못 쓴다.
pub fn prove(key: &SecretKey, account: &str, device: &str) -> String {
    hex(&key.sign(&join_body(account, device)).to_bytes())
}

pub fn proven(id: &str, account: &str, device: &str, proof: &str) -> bool {
    let (Ok(id), Some(sig)) = (EndpointId::from_str(id), signature(proof)) else { return false };
    id.verify(&join_body(account, device), &sig).is_ok()
}

fn join_body(account: &str, device: &str) -> Vec<u8> {
    serde_json::json!([JOIN_DOMAIN, account, device]).to_string().into_bytes()
}

/// 이 기기가 들고 있는 명단.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    pub account: String,
    /// 이 기기를 들인 기기들 — 이 기기 자신은 적지 않는다.
    #[serde(default)]
    pub roots: BTreeSet<EndpointId>,
    #[serde(default)]
    pub statements: Vec<Statement>,
}

/// 명단을 풀어 본 결과.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    /// 지금 들어와 있는 기기. 이 기기 자신과, 명단에 줄이 없는 뿌리는 빠진다.
    pub members: BTreeMap<EndpointId, Subject>,
    pub removed: BTreeSet<EndpointId>,
}

/// 들어와 있던 동안 `(부터, 까지)`. 까지가 없으면 지금도다.
type Spans = BTreeMap<EndpointId, Vec<(u64, Option<u64>)>>;

fn inside(spans: &Spans, id: &EndpointId, at: u64) -> bool {
    spans.get(id).is_some_and(|list| {
        list.iter().any(|(from, to)| at.saturating_add(CLOCK_SLACK) >= *from && to.is_none_or(|to| at <= to))
    })
}

impl Ledger {
    pub fn new(account: &str) -> Self {
        Self { account: account.into(), ..Self::default() }
    }

    fn trusts(&self, me: &EndpointId, spans: &Spans, by: &EndpointId, at: u64) -> bool {
        by == me || inside(spans, by, at)
    }

    fn walk(&self, me: &EndpointId) -> (Spans, BTreeMap<EndpointId, Subject>) {
        let mut ordered: Vec<&Statement> = self.statements.iter().collect();
        ordered.sort_by(|a, b| (a.at, a.act as u8, &a.sig).cmp(&(b.at, b.act as u8, &b.sig)));
        let start: Spans = self.roots.iter().map(|id| (*id, vec![(0, None)])).collect();
        let mut spans = start.clone();
        let mut subjects = BTreeMap::new();
        // 서명한 기기가 나중 줄에서 들어올 수 있어, 더 달라지지 않을 때까지 다시 푼다.
        for _ in 0..=ordered.len() {
            let mut next = start.clone();
            subjects.clear();
            for s in &ordered {
                if s.subject.id == *me || !self.trusts(me, &spans, &s.by, s.at) {
                    continue;
                }
                let list = next.entry(s.subject.id).or_default();
                let open = list.last_mut().filter(|(_, to)| to.is_none());
                match (s.act, open) {
                    (Act::Add, open) => {
                        if open.is_none() {
                            list.push((s.at, None));
                        }
                        subjects.insert(s.subject.id, s.subject.clone());
                    }
                    (Act::Remove, Some(span)) => {
                        span.1 = Some(s.at);
                        subjects.remove(&s.subject.id);
                    }
                    (Act::Remove, None) => {}
                }
            }
            if next == spans {
                break;
            }
            spans = next;
        }
        (spans, subjects)
    }

    pub fn standing(&self, me: &EndpointId) -> Standing {
        let (spans, members) = self.walk(me);
        let removed = spans
            .iter()
            .filter(|(_, list)| list.last().is_some_and(|(_, to)| to.is_some()))
            .map(|(id, _)| *id)
            .collect();
        Standing { members, removed }
    }

    /// 받은 줄을 합친다. 새로 든 것이 있으면 true. 서명이 틀린 것, 앞날의 것, 이미 끊긴 기기가 쓴 처음 보는 줄은 버린다.
    /// 빈 명단은 지난 줄을 통째로 받는다 — 이 기기가 들어오기 전에 끊긴 기기가 들인 기기도 있다.
    pub fn merge(&mut self, me: &EndpointId, incoming: &[Statement], now: u64) -> bool {
        let first = self.statements.is_empty();
        let (spans, _) = self.walk(me);
        let mut changed = false;
        for s in incoming.iter().take(MAX_STATEMENTS) {
            if self.statements.len() >= MAX_STATEMENTS || self.statements.iter().any(|have| have.sig == s.sig) {
                continue;
            }
            let gone = !first && s.by != *me && spans.get(&s.by).is_some_and(|list| list.last().is_some_and(|(_, to)| to.is_some()));
            if gone || s.at > now.saturating_add(CLOCK_SLACK) || !s.valid(&self.account) {
                continue;
            }
            self.statements.push(s.clone());
            changed = true;
        }
        changed
    }

    /// 이 기기를 들인 기기를 뿌리로 삼는다. 처음 한 번만 — 뿌리가 있으면 나중에 온 줄이 믿음을 옮기지 못한다.
    pub fn adopt(&mut self, me: &EndpointId) -> bool {
        if !self.roots.is_empty() {
            return false;
        }
        let first = self.statements.iter().filter(|s| s.act == Act::Add && s.subject.id == *me && s.by != *me).min_by_key(|s| s.at);
        let Some(by) = first.map(|s| s.by) else { return false };
        self.roots.insert(by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCOUNT: &str = "acct";

    fn subject(key: &SecretKey, label: &str) -> Subject {
        Subject { id: key.public(), kind: Kind::Desktop, machine_id: Some(format!("machine-{label}")), label: label.into() }
    }

    fn add(by: &SecretKey, who: &SecretKey, at: u64) -> Statement {
        Statement::sign(by, ACCOUNT, Act::Add, subject(who, "x"), at)
    }

    fn remove(by: &SecretKey, who: &SecretKey, at: u64) -> Statement {
        Statement::sign(by, ACCOUNT, Act::Remove, subject(who, "x"), at)
    }

    fn keys<const N: usize>() -> [SecretKey; N] {
        std::array::from_fn(|_| SecretKey::generate())
    }

    fn has(ledger: &Ledger, me: &SecretKey, who: &SecretKey) -> bool {
        ledger.standing(&me.public()).members.contains_key(&who.public())
    }

    #[test]
    fn a_changed_field_or_account_breaks_the_signature() {
        let [a, b, c] = keys();
        let s = add(&a, &b, 100);
        assert!(s.valid(ACCOUNT) && !s.valid("other"));
        for tampered in [
            Statement { at: 101, ..s.clone() },
            Statement { act: Act::Remove, ..s.clone() },
            Statement { by: c.public(), ..s.clone() },
            Statement { subject: Subject { label: "y".into(), ..s.subject.clone() }, ..s.clone() },
            Statement { subject: Subject { kind: Kind::Phone, ..s.subject.clone() }, ..s.clone() },
            Statement { subject: Subject { id: c.public(), ..s.subject.clone() }, ..s.clone() },
            Statement { sig: "zz".into(), ..s.clone() },
        ] {
            assert!(!tampered.valid(ACCOUNT), "{tampered:?}");
        }
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Statement>(&text).unwrap(), s);
    }

    #[test]
    fn only_devices_vouched_for_from_my_own_roots_get_in() {
        let [me, office, home, stranger, friend] = keys();
        let mut ledger = Ledger::new(ACCOUNT);
        // 집 맥북이 들인 기기의 줄이 집 맥북을 들인 줄보다 먼저 와도 풀린다.
        let list = [add(&home, &friend, 200), add(&office, &home, 150), add(&me, &office, 100), add(&stranger, &stranger, 90), add(&stranger, &friend, 95)];
        assert!(ledger.merge(&me.public(), &list, 1000));
        assert!([&office, &home, &friend].iter().all(|k| has(&ledger, &me, k)));
        assert!(!has(&ledger, &me, &stranger), "아무도 안 들인 기기는 스스로 들어올 수 없다");
        assert!(!ledger.merge(&me.public(), &list, 1000), "같은 줄은 다시 쌓지 않는다");
    }

    #[test]
    fn a_new_device_trusts_the_one_that_let_it_in_and_only_that_one() {
        let [me, office, home, stranger] = keys();
        let mut ledger = Ledger::new(ACCOUNT);
        ledger.merge(&me.public(), &[add(&office, &home, 50), add(&office, &me, 100)], 1000);
        assert!(!has(&ledger, &me, &home));
        assert!(ledger.adopt(&me.public()));
        assert!(has(&ledger, &me, &home));
        ledger.merge(&me.public(), &[add(&stranger, &me, 10), add(&stranger, &stranger, 11)], 1000);
        assert!(!ledger.adopt(&me.public()), "나중에 온 줄이 뿌리를 바꾸지 못한다");
        assert!(!has(&ledger, &me, &stranger));
    }

    #[test]
    fn a_removed_device_cannot_sign_itself_back_in() {
        let [me, home, stolen, thief] = keys();
        let mut ledger = Ledger::new(ACCOUNT);
        ledger.merge(&me.public(), &[add(&me, &stolen, 100), add(&stolen, &home, 200)], 1000);
        ledger.merge(&me.public(), &[remove(&me, &stolen, 5000)], 9000);
        let standing = ledger.standing(&me.public());
        assert!(standing.removed.contains(&stolen.public()) && !standing.members.contains_key(&stolen.public()));
        assert!(has(&ledger, &me, &home), "끊기 전에 들인 기기는 남는다");
        // 끊긴 뒤의 줄도, 끊기기 전 날짜로 꾸민 줄도 안 통한다.
        ledger.merge(&me.public(), &[add(&stolen, &stolen, 9100), add(&stolen, &thief, 9100), add(&stolen, &thief, 300)], 9200);
        assert!(!has(&ledger, &me, &stolen) && !has(&ledger, &me, &thief));
        ledger.merge(&me.public(), &[add(&me, &stolen, 9500)], 9600);
        assert!(has(&ledger, &me, &stolen), "다시 허락하면 들어온다");
    }

    #[test]
    fn the_root_that_let_me_in_can_be_cut_off_but_i_cannot() {
        let [me, office, thief] = keys();
        let mut ledger = Ledger::new(ACCOUNT);
        ledger.merge(&me.public(), &[add(&office, &me, 100)], 1000);
        ledger.adopt(&me.public());
        ledger.merge(&me.public(), &[remove(&me, &office, 2000)], 2000);
        ledger.merge(&me.public(), &[add(&office, &thief, 3000), remove(&office, &me, 3000)], 3000);
        assert!(!has(&ledger, &me, &thief));
        assert!(ledger.standing(&me.public()).removed.contains(&office.public()));
        ledger.merge(&me.public(), &[add(&me, &thief, 3100)], 3200);
        assert!(has(&ledger, &me, &thief), "내 서명은 늘 통한다");
    }

    #[test]
    fn a_far_future_statement_is_ignored() {
        let [me, home] = keys();
        let mut ledger = Ledger::new(ACCOUNT);
        assert!(!ledger.merge(&me.public(), &[add(&me, &home, 1_000_000)], 1000));
    }

    #[test]
    fn a_join_proof_is_bound_to_the_login() {
        let [a, b] = keys();
        let id = a.public().to_string();
        let proof = prove(&a, ACCOUNT, "dev_1");
        assert!(proven(&id, ACCOUNT, "dev_1", &proof));
        assert!(!proven(&id, ACCOUNT, "dev_2", &proof));
        assert!(!proven(&id, "other", "dev_1", &proof));
        assert!(!proven(&b.public().to_string(), ACCOUNT, "dev_1", &proof));
    }
}
