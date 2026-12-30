//! 두 기기와 시험용 관문으로 한 바퀴씩. 브라우저는 kasabrowser `bookmarks.Tree.Apply` 와 같은 규칙으로 흉내 낸다.
//! 모음 이름·주소는 시험용(`kasatest-…`, `kasa-test.example`)만 쓴다.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use super::browser::{Browser, BrowserError, Collection, Device, Mark, Op, Read, Room, RoomOp, Rooms, Status, Tab, Workspace};
use super::engine::{Counts, Engine, SyncError};
use super::state::State;
use crate::login_vault::crypto::VaultKey;
use crate::login_vault::engine::{Remote, RemoteError};
use crate::login_vault::server::{self, Fetched, Limits, Put, PutOutcome};

const ACCOUNT: &str = "kasatest-acct";
const KEY: &str = "kasatest-sync@example.test";

struct Relay {
    store: server::Store,
    now: Cell<u64>,
}

impl Relay {
    fn new() -> Self {
        Self { store: server::Store::with_limits(None, Limits { items: 20_000, blob: 96 * 1024, file: 64 << 20 }), now: Cell::new(1_000_000) }
    }
}

impl Remote for Relay {
    fn init(&self, key_id: &str, sign_pub: &str) -> Result<(), RemoteError> {
        self.store.init(ACCOUNT, key_id, sign_pub, "test", self.now.get()).map_err(|e| match e {
            server::Error::Exists(k) => RemoteError::Exists(k),
            _ => RemoteError::Failed,
        })
    }
    fn fetch(&self, since: u64) -> Result<Fetched, RemoteError> {
        self.store.fetch(ACCOUNT, since, self.now.get()).map_err(|_| RemoteError::Failed)
    }
    fn put(&self, key_id: &str, puts: &[Put], sig: &str) -> Result<Vec<PutOutcome>, RemoteError> {
        self.store.put(ACCOUNT, key_id, puts, sig, self.now.get()).map_err(|e| match e {
            server::Error::KeyMismatch => RemoteError::KeyMismatch,
            server::Error::BadSignature => RemoteError::BadSignature,
            _ => RemoteError::Failed,
        })
    }
}

/// 브라우저 흉내. 모음마다 트리와 저장 횟수, 내 탭, 받은 다른 기기 탭.
#[derive(Default)]
struct FakeBrowser {
    marks: RefCell<Vec<Mark>>,
    rev: Cell<u64>,
    tabs: RefCell<Vec<Workspace>>,
    shown: RefCell<Vec<Device>>,
    away: Cell<bool>,
    /// 다음 apply 앞에 사람이 고친 척.
    edit_before_apply: RefCell<Option<Box<dyn Fn(&mut Vec<Mark>)>>>,
    /// 이 브라우저의 모음 이름, 비면 `KEY`.
    key: RefCell<String>,
    accounts_asked: RefCell<Vec<Vec<String>>>,
    /// 나누는 설정. 비어 있으면 옛 브라우저처럼 `settings` 를 안 준다.
    settings: RefCell<std::collections::BTreeMap<String, serde_json::Value>>,
    settings_rev: Cell<u64>,
    /// 다음 put_settings 앞에 사람이 설정을 고친 척.
    before_put: RefCell<Option<Box<dyn Fn(&mut std::collections::BTreeMap<String, serde_json::Value>)>>>,
    /// 사람의 방, 순서대로. `accounts` 면 계정 모드다.
    rooms: RefCell<Vec<Room>>,
    rooms_rev: Cell<u64>,
    accounts_mode: Cell<bool>,
}

fn locate<'a>(marks: &'a mut Vec<Mark>, id: &str) -> Option<(&'a mut Vec<Mark>, usize)> {
    if let Some(i) = marks.iter().position(|m| m.id == id) {
        return Some((marks, i));
    }
    for m in marks.iter_mut() {
        if let Some(found) = locate(&mut m.children, id) {
            return Some(found);
        }
    }
    None
}

fn contains(marks: &[Mark], id: &str) -> bool {
    marks.iter().any(|m| m.id == id || contains(&m.children, id))
}

fn children<'a>(marks: &'a mut Vec<Mark>, parent: &str) -> Result<&'a mut Vec<Mark>, String> {
    if parent.is_empty() {
        return Ok(marks);
    }
    let (list, i) = locate(marks, parent).ok_or("no parent")?;
    if !list[i].folder() {
        return Err("not a folder".into());
    }
    Ok(&mut list[i].children)
}

fn insert(list: &mut Vec<Mark>, index: i64, m: Mark) {
    let at = if index < 0 || index as usize > list.len() { list.len() } else { index as usize };
    list.insert(at, m);
}

impl FakeBrowser {
    fn op(marks: &mut Vec<Mark>, op: &Op) -> Result<(), String> {
        match op.op.as_str() {
            "add" => {
                if contains(marks, &op.id) {
                    return Err("id is taken".into());
                }
                let url = op.url.clone().unwrap_or_default();
                if op.folder == !url.is_empty() {
                    return Err("folder or address".into());
                }
                let m = Mark { id: op.id.clone(), title: op.title.clone().unwrap_or_default(), url, added: op.added, children: vec![] };
                insert(children(marks, &op.parent)?, op.index, m);
            }
            "edit" => {
                let (list, i) = locate(marks, &op.id).ok_or("no mark")?;
                if let Some(t) = &op.title {
                    list[i].title = t.clone();
                }
                if let Some(u) = &op.url {
                    list[i].url = u.clone();
                }
            }
            "move" => {
                let (list, i) = locate(marks, &op.id).ok_or("no mark")?;
                if op.parent == op.id || contains(&list[i].children, &op.parent) {
                    return Err("into itself".into());
                }
                let m = list.remove(i);
                insert(children(marks, &op.parent)?, op.index, m);
            }
            "remove" => {
                let (list, i) = locate(marks, &op.id).ok_or("no mark")?;
                list.remove(i);
            }
            _ => return Err("op".into()),
        }
        Ok(())
    }

    fn rev(&self) -> String {
        format!("e.{}", self.rev.get())
    }

    fn key(&self) -> String {
        let key = self.key.borrow();
        if key.is_empty() { KEY.into() } else { key.clone() }
    }

    /// 사람이 고친다 — 저장 횟수가 오른다.
    fn edit(&self, change: impl FnOnce(&mut Vec<Mark>)) {
        change(&mut self.marks.borrow_mut());
        self.rev.set(self.rev.get() + 1);
    }
}

impl Browser for FakeBrowser {
    fn status(&self) -> Result<Status, BrowserError> {
        Ok(Status { rev: self.rev(), ..Status::default() })
    }
    fn read(&self) -> Result<Read, BrowserError> {
        if self.away.get() {
            return Err(BrowserError::NotRunning);
        }
        let tabs = self.tabs.borrow().clone();
        let settings = self.settings.borrow().clone();
        Ok(Read {
            collections: vec![Collection { key: self.key(), rev: self.rev(), marks: self.marks.borrow().clone() }],
            tabs_rev: format!("{:?}", tabs).len().to_string() + &tabs.iter().map(|w| w.tabs.len()).sum::<usize>().to_string(),
            tabs,
            settings: (!settings.is_empty()).then_some(settings),
            settings_rev: format!("s.{}", self.settings_rev.get()),
            rooms: Some(Rooms {
                mode: if self.accounts_mode.get() { "accounts".into() } else { "rooms".into() },
                rev: format!("r.{}", self.rooms_rev.get()),
                list: if self.accounts_mode.get() { Vec::new() } else { self.rooms.borrow().clone() },
            }),
        })
    }
    fn apply(&self, collection: &str, base_rev: &str, ops: &[Op]) -> Result<String, BrowserError> {
        assert_eq!(collection, self.key());
        if let Some(edit) = self.edit_before_apply.borrow_mut().take() {
            self.edit(|m| edit(m));
        }
        if base_rev != self.rev() {
            return Err(BrowserError::Stale);
        }
        let mut next = self.marks.borrow().clone();
        for op in ops {
            Self::op(&mut next, op).map_err(|e| BrowserError::Failed(format!("{e}: {op:?}")))?;
        }
        *self.marks.borrow_mut() = next;
        self.rev.set(self.rev.get() + 1);
        Ok(self.rev())
    }
    fn put_accounts(&self, accounts: &[String]) -> Result<Vec<String>, BrowserError> {
        self.accounts_asked.borrow_mut().push(accounts.to_vec());
        Ok(accounts.to_vec())
    }
    fn put_tabs(&self, devices: &[Device]) -> Result<(), BrowserError> {
        *self.shown.borrow_mut() = devices.to_vec();
        Ok(())
    }
    fn put_settings(&self, base_rev: &str, values: &std::collections::BTreeMap<String, serde_json::Value>) -> Result<String, BrowserError> {
        if let Some(edit) = self.before_put.borrow_mut().take() {
            edit(&mut self.settings.borrow_mut());
            self.settings_rev.set(self.settings_rev.get() + 1);
        }
        if base_rev != format!("s.{}", self.settings_rev.get()) {
            return Err(BrowserError::Stale);
        }
        self.settings.borrow_mut().extend(values.clone());
        self.settings_rev.set(self.settings_rev.get() + 1);
        Ok(format!("s.{}", self.settings_rev.get()))
    }
    /// kasabrowser `state.ApplyRooms` 처럼 한 묶음을 통째로 하거나 안 한다. 마지막 방은 못 지운다.
    fn apply_rooms(&self, base_rev: &str, ops: &[RoomOp]) -> Result<String, BrowserError> {
        if self.accounts_mode.get() {
            return Err(BrowserError::Failed("SYNC_MODE".into()));
        }
        if base_rev != format!("r.{}", self.rooms_rev.get()) {
            return Err(BrowserError::Stale);
        }
        let mut next = self.rooms.borrow().clone();
        for op in ops {
            let at = next.iter().position(|r| r.id == op.id);
            match (op.op.as_str(), at) {
                ("add", None) => next.push(Room { id: op.id.clone(), name: op.name.clone(), color: op.color.clone() }),
                ("edit", Some(i)) => {
                    if !op.name.is_empty() {
                        next[i].name = op.name.clone();
                    }
                    if !op.color.is_empty() {
                        next[i].color = op.color.clone();
                    }
                }
                ("remove", Some(i)) if next.len() > 1 => {
                    next.remove(i);
                }
                ("order", _) => {
                    let mut ordered = Vec::new();
                    for id in &op.ids {
                        ordered.push(next.iter().find(|r| &r.id == id).cloned().ok_or_else(|| BrowserError::Failed("order".into()))?);
                    }
                    if ordered.len() != next.len() {
                        return Err(BrowserError::Failed("order".into()));
                    }
                    next = ordered;
                }
                _ => return Err(BrowserError::Failed(format!("room op {op:?}"))),
            }
        }
        *self.rooms.borrow_mut() = next;
        self.rooms_rev.set(self.rooms_rev.get() + 1);
        Ok(format!("r.{}", self.rooms_rev.get()))
    }
}

struct Side {
    id: &'static str,
    key: VaultKey,
    browser: FakeBrowser,
    state: State,
    now: u64,
    send_tabs: bool,
}

impl Side {
    fn new(id: &'static str, vault: &VaultKey) -> Self {
        VAULTS.with(|v| v.borrow_mut().insert(id, vault.to_base64().to_string()));
        let key = VaultKey::from_base64(&vault.to_base64()).unwrap().subkey("browser-sync");
        Self { id, key, browser: FakeBrowser::default(), state: State::default(), now: 1_000_000, send_tabs: true }
    }

    /// 한 바퀴. 기기 시계는 1분씩 간다. `remote` 는 시험 관문이나 그것을 감싼 고장 난 관문이다.
    fn try_round(&mut self, remote: &dyn Remote, relay: &Relay, allowed: &BTreeSet<String>) -> Result<Counts, SyncError> {
        self.now += 60_000;
        relay.now.set(self.now);
        // 빈 관문은 앱에서 `key::settle` 이 채운다.
        let _ = relay.init(&self.key.key_id(), &self.key.sign_pub());
        let engine = Engine {
            account: ACCOUNT,
            device: self.id,
            device_name: self.id,
            key: &self.key,
            browser: &self.browser,
            remote,
            now_ms: self.now,
            allowed_deletions: allowed,
            sync_bookmarks: true,
            send_tabs: self.send_tabs,
        };
        engine.round(&mut self.state)
    }

    /// `allow` 면 보류 중인 지우기를 사람이 확인한 것으로 돈다.
    fn round_with(&mut self, relay: &Relay, allow: bool) -> Counts {
        let allowed = if allow { self.state.pending_deletions.clone() } else { BTreeSet::new() };
        self.try_round(relay, relay, &allowed).unwrap()
    }

    fn round(&mut self, relay: &Relay) -> Counts {
        self.round_with(relay, false)
    }

    fn marks(&self) -> Vec<Mark> {
        self.browser.marks.borrow().clone()
    }
}

fn mark(id: &str, title: &str) -> Mark {
    Mark { id: id.into(), title: title.into(), url: format!("https://{id}.kasa-test.example/"), ..Mark::default() }
}

fn folder(id: &str, title: &str, children: Vec<Mark>) -> Mark {
    Mark { id: id.into(), title: title.into(), children, ..Mark::default() }
}

fn titles(marks: &[Mark]) -> Vec<String> {
    let mut out = Vec::new();
    for m in marks {
        if m.folder() {
            out.push(format!("{}[{}]", m.title, titles(&m.children).join(",")));
        } else {
            out.push(m.title.clone());
        }
    }
    out
}

/// 둘이 같아질 때까지 번갈아 돈다.
fn settle(a: &mut Side, b: &mut Side, relay: &Relay) {
    for _ in 0..3 {
        a.round(relay);
        b.round(relay);
    }
}

fn pair() -> (Side, Side, Relay) {
    let vault = VaultKey::generate().unwrap();
    (Side::new("kasatest-a", &vault), Side::new("kasatest-b", &vault), Relay::new())
}

#[test]
fn two_devices_end_with_the_same_bookmarks() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![folder("f1", "읽을 것", vec![mark("m1", "하나"), mark("m2", "둘")]), mark("m3", "셋")]);
    settle(&mut a, &mut b, &relay);
    assert_eq!(b.marks(), a.marks(), "같은 id 와 순서로");

    b.browser.edit(|m| {
        let two = m[0].children.remove(1);
        m.insert(0, two);
        m[2].title = "셋 고침".into();
    });
    settle(&mut a, &mut b, &relay);
    assert_eq!(titles(&a.marks()), vec!["둘", "읽을 것[하나]", "셋 고침"]);
    assert_eq!(a.marks(), b.marks());
}

#[test]
fn a_rename_and_a_move_made_apart_both_stay() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![folder("f1", "폴더", vec![]), mark("m1", "원래")]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m[1].title = "이름 바꿈".into());
    b.browser.edit(|m| {
        let one = m.remove(1);
        m[0].children.push(one);
    });
    settle(&mut a, &mut b, &relay);
    assert_eq!(titles(&a.marks()), vec!["폴더[이름 바꿈]"]);
    assert_eq!(a.marks(), b.marks());
}

#[test]
fn a_later_edit_brings_back_what_another_device_deleted() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "원래")]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m.clear());
    a.round(&relay);
    b.now = a.now + 120_000;
    b.browser.edit(|m| m[0].title = "나중 고침".into());
    // b 는 a 의 지우기를 받기 전에 고쳤다 — 고침이 나중이라 되살아난다.
    settle(&mut b, &mut a, &relay);
    assert_eq!(titles(&a.marks()), vec!["나중 고침"]);
    assert_eq!(a.marks(), b.marks());
}

#[test]
fn a_mark_added_into_a_folder_deleted_elsewhere_moves_to_the_top() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![folder("f1", "폴더", vec![mark("m1", "안")])]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m.clear());
    b.browser.edit(|m| m[0].children.push(mark("m2", "새것")));
    settle(&mut a, &mut b, &relay);
    assert_eq!(titles(&a.marks()), vec!["새것"], "지운 폴더의 다른 것은 같이 지워지고, 그 뒤 더한 것은 맨 위로");
    assert_eq!(a.marks(), b.marks());
}

#[test]
fn folders_moved_into_each_other_end_without_a_cycle() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![folder("x", "X", vec![]), folder("y", "Y", vec![])]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| {
        let x = m.remove(0);
        m[0].children.push(x);
    });
    b.now = a.now + 30_000;
    b.browser.edit(|m| {
        let y = m.remove(1);
        m[0].children.push(y);
    });
    settle(&mut a, &mut b, &relay);
    assert_eq!(a.marks(), b.marks());
    assert_eq!(a.marks().len(), 1, "하나가 다른 하나 안에");
}

#[test]
fn the_same_imported_bookmarks_are_not_doubled() {
    let (mut a, mut b, relay) = pair();
    // 같은 Chrome 북마크를 가져온 두 기기 — 주소·제목·폴더는 같고 브라우저 id 만 다르다.
    let same = |id: String, title: &str, url: &str| Mark { id, title: title.into(), url: url.into(), ..Mark::default() };
    let imported = |p: &str| {
        vec![folder(&format!("{p}f"), "가져옴", vec![
            same(format!("{p}1"), "하나", "https://one.kasa-test.example/"),
            same(format!("{p}2"), "둘", "https://two.kasa-test.example/"),
        ])]
    };
    a.browser.edit(|m| *m = imported("a"));
    b.browser.edit(|m| {
        *m = imported("b");
        m.push(mark("b3", "b 에만"));
    });
    settle(&mut a, &mut b, &relay);
    assert_eq!(titles(&a.marks()), vec!["가져옴[하나,둘]", "b 에만"]);
    assert_eq!(titles(&b.marks()), titles(&a.marks()));
}

#[test]
fn a_sudden_mass_deletion_waits_for_the_person() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = (0..40).map(|i| mark(&format!("m{i}"), &format!("{i}"))).collect());
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m.truncate(5));
    let counts = a.round(&relay);
    assert_eq!(counts.deletions_held, 35);
    b.round(&relay);
    assert_eq!(b.marks().len(), 40, "다른 기기는 그대로");
    assert_eq!(a.marks().len(), 5, "이 기기에 되돌려 놓지도 않는다");
    a.round_with(&relay, true);
    b.round(&relay);
    assert_eq!(b.marks().len(), 5);
}

#[test]
fn an_edit_between_read_and_apply_is_kept() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나")]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m.push(mark("m2", "둘")));
    a.round(&relay);
    *b.browser.edit_before_apply.borrow_mut() = Some(Box::new(|m: &mut Vec<Mark>| m.push(mark("m3", "사람이 방금"))));
    let counts = b.round(&relay);
    assert_eq!(counts.stale, 1);
    assert_eq!(titles(&b.marks()), vec!["하나", "사람이 방금"], "사람 고침을 덮지 않았다");
    settle(&mut a, &mut b, &relay);
    assert_eq!(titles(&b.marks()), titles(&a.marks()));
    assert_eq!(b.marks().len(), 3);
}

#[test]
fn a_device_shows_the_others_tabs_and_hides_them_when_turned_off() {
    let (mut a, mut b, relay) = pair();
    *a.browser.tabs.borrow_mut() = vec![Workspace {
        id: "w".into(),
        name: "개인".into(),
        tabs: vec![Tab { url: "https://tab.kasa-test.example/".into(), title: "탭".into(), ..Tab::default() }],
        ..Workspace::default()
    }];
    a.round(&relay);
    b.round(&relay);
    let shown = b.browser.shown.borrow().clone();
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].id.as_str(), shown[0].workspaces[0].tabs[0].url.as_str()), ("kasatest-a", "https://tab.kasa-test.example/"));
    assert!(a.browser.shown.borrow().is_empty(), "제 탭은 저에게 안 보인다");
    a.send_tabs = false;
    a.round(&relay);
    b.round(&relay);
    assert!(b.browser.shown.borrow().is_empty(), "탭 보내기를 끄면 다른 기기에서도 사라진다");
}

#[test]
fn a_closed_browser_leaves_the_state_alone() {
    let (mut a, _, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나")]);
    a.round(&relay);
    let before = a.state.clone();
    a.browser.away.set(true);
    let counts = a.round(&relay);
    assert!(counts.browser_away);
    assert_eq!(a.state, before);
}

#[test]
fn moving_one_mark_uploads_only_that_one() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = (0..10).map(|i| mark(&format!("m{i}"), &format!("{i}"))).collect());
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| {
        let last = m.pop().unwrap();
        m.insert(0, last);
    });
    let counts = a.round(&relay);
    assert_eq!(counts.uploaded, 1, "옮긴 하나만 새 자리를 받는다");
    b.round(&relay);
    assert_eq!(titles(&b.marks())[0], "9");
}

#[test]
fn a_blob_from_another_vault_is_not_taken() {
    let (mut a, _, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나")]);
    a.round(&relay);
    let mut stranger = Side::new("kasatest-c", &VaultKey::generate().unwrap());
    let engine = Engine {
        account: ACCOUNT,
        device: stranger.id,
        device_name: stranger.id,
        key: &stranger.key,
        browser: &stranger.browser,
        remote: &relay,
        now_ms: a.now,
        allowed_deletions: &BTreeSet::new(),
        sync_bookmarks: true,
        send_tabs: false,
    };
    assert!(engine.round(&mut stranger.state).is_err(), "다른 열쇠는 이 관문 기록을 쓰지 못한다");
    assert!(stranger.marks().is_empty());
}

#[test]
fn an_empty_relay_is_not_filled_with_the_key_at_hand() {
    let a = Side::new("kasatest-a", &VaultKey::generate().unwrap());
    let relay = Relay::new();
    let engine = Engine {
        account: ACCOUNT,
        device: a.id,
        device_name: a.id,
        key: &a.key,
        browser: &a.browser,
        remote: &relay,
        now_ms: a.now,
        allowed_deletions: &BTreeSet::new(),
        sync_bookmarks: true,
        send_tabs: true,
    };
    assert_eq!(engine.round(&mut State::default()), Err(SyncError::NoStore));
    assert!(relay.fetch(0).unwrap().key_id.is_empty());
}

/// 관문을 비우고 새 열쇠로 다시 시작하는 날.
#[test]
fn a_fresh_relay_with_a_new_key_keeps_every_bookmark_once() {
    let (mut a, mut b, relay) = pair();
    let many = |n: usize| -> Vec<Mark> {
        let mut marks: Vec<Mark> = (0..n).map(|i| mark(&format!("m{i}"), &format!("{i}"))).collect();
        marks.push(folder("f", "모음", vec![mark("in1", "안 하나"), folder("ff", "안쪽", vec![mark("in2", "안 둘")])]));
        marks
    };
    a.browser.edit(|m| *m = many(60));
    for _ in 0..2 {
        a.round(&relay);
        b.round(&relay);
    }
    let before = titles(&a.marks());
    assert_eq!(titles(&b.marks()), before);

    let relay = Relay::new();
    let fresh = VaultKey::generate().unwrap();
    for side in [&mut a, &mut b] {
        side.key = VaultKey::from_base64(&fresh.to_base64()).unwrap();
    }
    b.browser.edit(|m| m.push(mark("late", "바꾸는 사이 더한 것")));
    for _ in 0..3 {
        for side in [&mut a, &mut b] {
            let counts = side.round(&relay);
            assert_eq!((counts.deletions_held, counts.failed, counts.undecryptable), (0, 0, 0));
        }
    }
    let mut after = titles(&a.marks());
    assert_eq!(titles(&b.marks()), after);
    after.sort();
    let mut want = before;
    want.push("바꾸는 사이 더한 것".into());
    want.sort();
    assert_eq!(after, want, "하나도 안 사라지고 두 벌도 안 생긴다");
}

#[test]
fn many_bookmarks_go_up_in_batches_the_relay_takes() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = (0..450).map(|i| mark(&format!("m{i}"), &format!("{i}"))).collect());
    let counts = a.round(&relay);
    assert_eq!(counts.uploaded, 451, "북마크 450개와 내 탭 한 항목을 200개씩 나눠 올린다");
    b.round(&relay);
    assert_eq!(b.marks(), a.marks());
}


/// 쓰기만 끊기는 관문 — 받기는 되고 올리기가 시간 초과로 실패한 바퀴를 흉내 낸다.
struct Flaky<'a> {
    inner: &'a Relay,
    fail: Cell<bool>,
}

impl Remote for Flaky<'_> {
    fn init(&self, key_id: &str, sign_pub: &str) -> Result<(), RemoteError> {
        self.inner.init(key_id, sign_pub)
    }
    fn fetch(&self, since: u64) -> Result<Fetched, RemoteError> {
        self.inner.fetch(since)
    }
    fn put(&self, key_id: &str, puts: &[Put], sig: &str) -> Result<Vec<PutOutcome>, RemoteError> {
        if self.fail.get() {
            return Err(RemoteError::Failed);
        }
        self.inner.put(key_id, puts, sig)
    }
}

/// 검수 1: 올리기가 끊긴 바퀴에 생긴 변경도 다음 바퀴에 올라간다.
#[test]
fn a_change_whose_upload_failed_goes_up_on_a_later_round() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나")]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m.push(mark("m2", "둘")));
    let flaky = Flaky { inner: &relay, fail: Cell::new(true) };
    assert!(a.try_round(&flaky, &relay, &BTreeSet::new()).is_err());
    settle(&mut a, &mut b, &relay);
    assert_eq!(titles(&b.marks()), vec!["하나", "둘"]);
    // 모음을 비우면 먼저 보류되고, 사람이 확인한 바퀴의 올리기가 끊겨도 그 묘비는 다음 바퀴에 올라간다.
    a.browser.edit(|m| m.clear());
    assert_eq!(a.round(&relay).deletions_held, 2);
    let allowed = a.state.pending_deletions.clone();
    flaky.fail.set(true);
    assert!(a.try_round(&flaky, &relay, &allowed).is_err());
    a.round(&relay);
    b.round(&relay);
    assert!(b.marks().is_empty(), "끊긴 바퀴의 지우기(묘비)도 다음에 올라간다");
}

/// 검수 3: 관문 기록이 비면 아는 것을 다시 올려, 새 기기가 받는다.
#[test]
fn an_emptied_relay_is_filled_again_for_a_new_device() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나"), mark("m2", "둘")]);
    settle(&mut a, &mut b, &relay);
    let fresh = Relay::new();
    settle(&mut a, &mut b, &fresh);
    let mut c = Side::new("kasatest-c", &VaultKey::from_base64(&a_vault_of(&a)).unwrap());
    c.round(&fresh);
    assert_eq!(titles(&c.marks()), vec!["하나", "둘"]);
}

/// 시험 쪽 Side 는 갈래 열쇠만 든다 — 새 기기도 같은 갈래를 쓰도록 금고 열쇠를 함께 둔다.
fn a_vault_of(side: &Side) -> String {
    VAULTS.with(|v| v.borrow().get(side.id).cloned().unwrap())
}

thread_local! {
    static VAULTS: RefCell<std::collections::HashMap<&'static str, String>> = RefCell::new(Default::default());
}

#[test]
fn turning_tabs_off_takes_them_away_at_once() {
    let (mut a, mut b, relay) = pair();
    *a.browser.tabs.borrow_mut() = vec![Workspace {
        id: "w".into(),
        tabs: vec![Tab { url: "https://tab.kasa-test.example/".into(), ..Tab::default() }],
        ..Workspace::default()
    }];
    a.round(&relay);
    b.round(&relay);
    assert_eq!(b.browser.shown.borrow().len(), 1);
    a.send_tabs = false;
    a.now -= 59_000; // 마지막 올림 1초 뒤에 끈다 — 30초 묶음을 기다리지 않는다.
    a.round(&relay);
    assert_eq!(a.state.tabs_sent, "off");
    b.round(&relay);
    assert!(b.browser.shown.borrow().is_empty());
}

#[test]
fn a_small_collection_emptied_at_once_waits_for_the_person() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나"), mark("m2", "둘"), mark("m3", "셋")]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| m.clear());
    assert_eq!(a.round(&relay).deletions_held, 3, "모음이 통째로 비면 개수와 상관없이 보류");
    b.round(&relay);
    assert_eq!(b.marks().len(), 3);
    // 확인한 뒤 더 사라진 것은 다시 묻는다 — 여기선 확인한 세 개만 지운다.
    a.round_with(&relay, true);
    b.round(&relay);
    assert!(b.marks().is_empty());
    assert!(a.state.pending_deletions.is_empty());
}

#[test]
fn deletions_noticed_right_after_turning_back_on_wait_for_the_person() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나"), mark("m2", "둘"), mark("m3", "셋"), mark("m4", "넷")]);
    settle(&mut a, &mut b, &relay);
    a.browser.edit(|m| {
        m.remove(0);
    });
    a.state.rejoin = true;
    assert_eq!(a.round(&relay).deletions_held, 1, "다시 켠 첫 바퀴의 지우기는 하나라도 보류");
    assert!(!a.state.rejoin);
    b.round(&relay);
    assert_eq!(b.marks().len(), 4);
}

#[test]
fn a_device_that_lost_its_state_keeps_its_bookmarks_identity() {
    let (mut a, mut b, relay) = pair();
    a.browser.edit(|m| *m = vec![mark("m1", "하나")]);
    settle(&mut a, &mut b, &relay);
    a.state = State::default();
    a.browser.edit(|m| m[0].title = "상태 잃은 사이 고침".into());
    settle(&mut a, &mut b, &relay);
    assert_eq!(a.marks().len(), 1);
    assert_eq!(b.marks().len(), 1, "같은 북마크가 새 id 로 두 벌이 되지 않는다");
    assert_eq!(a.marks()[0].id, b.marks()[0].id);
}

#[test]
fn a_bookmark_too_large_to_seal_is_counted_and_the_rest_go() {
    let (mut a, mut b, relay) = pair();
    let huge = Mark { id: "big".into(), title: "큰 것".into(), url: format!("https://kasa-test.example/{}", "x".repeat(8000)), ..Mark::default() };
    a.browser.edit(|m| *m = vec![huge, mark("m1", "하나")]);
    assert_eq!(a.round(&relay).too_large, 1);
    assert_eq!(a.round(&relay).too_large, 1, "바퀴마다 다시 세어 화면에 남는다");
    b.round(&relay);
    assert_eq!(titles(&b.marks()), vec!["하나"]);
}

/// 다른 기기가 맞추는 계정이 이 기기 브라우저에 없으면 빈 계정 폴더를 만들게 한다. 이메일이 아닌 모음 이름이나
/// 이미 있는 계정은 묻지 않는다.
#[test]
fn an_account_only_the_relay_has_gets_a_folder_in_this_browser() {
    let (mut a, mut b, relay) = pair();
    *a.browser.key.borrow_mut() = "other-account@example.test".into();
    a.browser.edit(|m| m.push(mark("x", "다른 계정의 북마크")));
    a.round(&relay);
    let counts = b.round(&relay);
    assert_eq!(*b.browser.accounts_asked.borrow(), vec![vec!["other-account@example.test".to_string()]]);
    assert_eq!(counts.accounts_made, 1);
    assert!(a.browser.accounts_asked.borrow().is_empty(), "its own account is already there");

    let (mut c, mut d, relay) = pair();
    *c.browser.key.borrow_mut() = "default".into();
    c.browser.edit(|m| m.push(mark("y", "계정 없는 프로필")));
    c.round(&relay);
    d.round(&relay);
    assert!(d.browser.accounts_asked.borrow().is_empty(), "not an account name");
}

fn set(side: &Side, values: &[(&str, serde_json::Value)]) {
    let mut settings = side.browser.settings.borrow_mut();
    for (key, value) in values {
        settings.insert((*key).into(), value.clone());
    }
    side.browser.settings_rev.set(side.browser.settings_rev.get() + 1);
}

fn setting(side: &Side, key: &str) -> serde_json::Value {
    side.browser.settings.borrow().get(key).cloned().unwrap_or_default()
}

fn room(id: &str, name: &str) -> Room {
    Room { id: id.into(), name: name.into(), color: "#4c6ef5".into() }
}

fn room_names(side: &Side) -> Vec<String> {
    side.browser.rooms.borrow().iter().map(|r| r.name.clone()).collect()
}

/// 사람이 방을 바꾼다 — 저장 횟수가 오른다.
fn edit_rooms(side: &Side, change: impl FnOnce(&mut Vec<Room>)) {
    change(&mut side.browser.rooms.borrow_mut());
    side.browser.rooms_rev.set(side.browser.rooms_rev.get() + 1);
}

#[test]
fn a_new_device_takes_the_accounts_settings_and_both_keep_their_own_changes() {
    let (mut a, mut b, relay) = pair();
    set(&a, &[("theme", "dark".into()), ("sidebarWidth", 260.into()), ("home.greeting", "".into())]);
    a.round(&relay);
    set(&b, &[("theme", "light".into()), ("sidebarWidth", 300.into()), ("home.greeting", "".into())]);
    b.round(&relay);
    assert_eq!((setting(&b, "theme"), setting(&b, "sidebarWidth")), ("dark".into(), 260.into()), "처음 붙는 기기는 계정 값을 따른다");

    // 두 기기가 서로 다른 칸을 같은 때 바꿔도 둘 다 남는다 — 기기마다 제 항목에 쓰기 때문이다.
    set(&a, &[("theme", "light".into())]);
    set(&b, &[("home.greeting", "안녕".into())]);
    a.round(&relay);
    b.round(&relay);
    settle(&mut a, &mut b, &relay);
    for side in [&a, &b] {
        assert_eq!((setting(side, "theme"), setting(side, "home.greeting")), ("light".into(), "안녕".into()));
    }
    // 같은 칸이면 나중 것이 이긴다.
    set(&b, &[("theme", "system".into())]);
    b.round(&relay);
    a.now = b.now + 60_000;
    set(&a, &[("theme", "dark".into())]);
    settle(&mut a, &mut b, &relay);
    assert_eq!((setting(&a, "theme"), setting(&b, "theme")), ("dark".into(), "dark".into()));
}

#[test]
fn an_edit_between_read_and_put_keeps_the_settings_for_the_next_round() {
    let (mut a, mut b, relay) = pair();
    set(&a, &[("theme", "dark".into()), ("home.greeting", "".into())]);
    set(&b, &[("theme", "dark".into()), ("home.greeting", "".into())]);
    settle(&mut a, &mut b, &relay);
    set(&a, &[("theme", "light".into())]);
    a.round(&relay);
    // 엔진이 읽은 뒤 사람이 다른 칸을 고쳤다 — 그 바퀴의 넣기는 거절되고, 받은 설정은 버려지지 않는다.
    let human = std::rc::Rc::new(std::cell::Cell::new(false));
    let late = human.clone();
    b.browser.before_put.replace(Some(Box::new(move |settings| {
        settings.insert("home.greeting".into(), "사람".into());
        late.set(true);
    })));
    assert_eq!(b.round(&relay).stale, 1);
    assert!(human.get());
    settle(&mut a, &mut b, &relay);
    for side in [&a, &b] {
        assert_eq!((setting(side, "theme"), setting(side, "home.greeting")), ("light".into(), "사람".into()));
    }
}

#[test]
fn rooms_match_by_name_then_follow_renames_orders_and_deletions() {
    let (mut a, mut b, relay) = pair();
    edit_rooms(&a, |r| *r = vec![room("wa1", "내 공간"), room("wa2", "공간 2")]);
    a.round(&relay);
    // 계정 모드 기기는 기다린다 — 받은 것은 쌓아 둔다.
    b.browser.accounts_mode.set(true);
    edit_rooms(&b, |r| *r = vec![room("wb1", "내 공간")]);
    assert!(b.round(&relay).rooms_paused);
    a.round(&relay);
    b.browser.accounts_mode.set(false);
    settle(&mut a, &mut b, &relay);
    assert_eq!(room_names(&b), ["내 공간", "공간 2"], "이름이 같은 방은 짝짓고 나머지는 합친다");
    assert_eq!(room_names(&a), ["내 공간", "공간 2"]);
    assert_eq!(b.browser.rooms.borrow()[0].id, "wb1", "짝지은 방은 그 기기의 작업공간 그대로다");

    edit_rooms(&a, |r| {
        r[1].name = "업무".into();
        r.swap(0, 1);
    });
    settle(&mut a, &mut b, &relay);
    assert_eq!(room_names(&b), ["업무", "내 공간"]);

    edit_rooms(&b, |r| {
        r.remove(0);
    });
    settle(&mut a, &mut b, &relay);
    assert_eq!(room_names(&a), ["내 공간"]);
}

#[test]
fn a_device_without_rooms_waits_and_its_new_room_joins_the_rest() {
    let (mut a, mut b, relay) = pair();
    edit_rooms(&a, |r| *r = vec![room("wa1", "내 공간"), room("wa2", "공간 2")]);
    edit_rooms(&b, |r| *r = vec![room("wb1", "내 공간")]);
    settle(&mut a, &mut b, &relay);
    assert_eq!(room_names(&b), ["내 공간", "공간 2"]);

    // 에이전트 공간만 남기고 방을 다 닫았다 — 다른 기기의 방은 그대로, 이 기기에 되살리지도 않는다.
    edit_rooms(&b, |r| r.clear());
    assert!(b.round(&relay).rooms_paused);
    settle(&mut a, &mut b, &relay);
    assert!(room_names(&b).is_empty());
    assert_eq!(room_names(&a), ["내 공간", "공간 2"]);

    edit_rooms(&b, |r| *r = vec![room("wb9", "새 방")]);
    settle(&mut a, &mut b, &relay);
    let mut on_b = room_names(&b);
    on_b.sort();
    assert_eq!(on_b, ["공간 2", "내 공간", "새 방"], "다시 생긴 방은 지운 것으로 치지 않고 합친다");
    assert_eq!(room_names(&a).len(), 3);
}

/// 설정·방 항목을 모르는 옛 kasaterm 이 받는 차례에도 풀리는 항목(탭)이 함께 있다 — 「안 풀림」으로 멈추지 않는다.
#[test]
fn every_round_sending_settings_or_rooms_sends_tabs_an_older_kasaterm_can_open() {
    let (mut a, _, relay) = pair();
    *a.browser.tabs.borrow_mut() = vec![Workspace { id: "w".into(), name: "내 공간".into(), tabs: vec![Tab { url: "https://kasa-test.example/".into(), ..Tab::default() }], ..Workspace::default() }];
    a.round(&relay);
    for theme in ["dark", "light"] {
        let before = relay.store.fetch(ACCOUNT, 0, relay.now.get()).unwrap().revision;
        set(&a, &[("theme", theme.into())]);
        a.round(&relay);
        let fetched = relay.store.fetch(ACCOUNT, before, relay.now.get()).unwrap();
        let opened: Vec<bool> = fetched.items.iter().map(|item| serde_json::from_slice::<serde_json::Value>(&a.key.open_padded(ACCOUNT, &item.id, &item.blob, 256).unwrap()).unwrap()["kind"].is_null()).collect();
        assert!(!opened.is_empty() && opened.iter().any(|old| *old), "이전 버전이 푸는 항목이 같은 차례에 있다: {opened:?}");
    }
}

/// 진짜 카사브라우저(격리 실행, `KASATERM_BROWSER_DATA_DIR`)를 한 기기로, 흉내 브라우저를 다른 기기로 맞춘다 — 설정·방의
/// JSON 이 두 레포에서 같은지 본다. 처음 붙는 진짜 브라우저는 계정 값을 따르고, 방은 이름이 다르니 합쳐진다.
#[test]
#[ignore]
fn a_real_browser_shares_settings_and_rooms() {
    use super::bridge::{data_dir, Bridge};
    let vault = VaultKey::generate().unwrap();
    let relay = Relay::new();
    let mut fake = Side::new("kasatest-fake", &vault);
    set(&fake, &[("theme", "dark".into()), ("home.greeting", "kasatest".into())]);
    edit_rooms(&fake, |r| *r = vec![room("kasatest-room", "kasatest 방")]);
    fake.round(&relay);

    let real = Bridge::new(data_dir().expect("KASATERM_BROWSER_DATA_DIR"));
    let key = VaultKey::from_base64(&vault.to_base64()).unwrap().subkey("browser-sync");
    let mut state = State::default();
    let mut now = fake.now;
    let mut round = |state: &mut State| {
        now += 60_000;
        relay.now.set(now);
        let allowed = BTreeSet::new();
        let engine = Engine {
            account: ACCOUNT,
            device: "kasatest-real",
            device_name: "kasatest-real",
            key: &key,
            browser: &real,
            remote: &relay,
            now_ms: now,
            allowed_deletions: &allowed,
            sync_bookmarks: false,
            send_tabs: false,
        };
        engine.round(state).unwrap()
    };
    round(&mut state);
    let read = real.read().unwrap();
    let settings = read.settings.expect("settings");
    assert_eq!((settings["theme"].as_str(), settings["home.greeting"].as_str()), (Some("dark"), Some("kasatest")), "처음 붙는 기기는 계정 값을 따른다");
    let rooms = read.rooms.expect("rooms");
    assert_eq!(rooms.mode, "rooms");
    assert!(rooms.list.iter().any(|r| r.id == "kasatest-room" && r.name == "kasatest 방"), "{rooms:?}");

    fake.now = now;
    fake.round(&relay);
    let fake_rooms = room_names(&fake);
    assert!(fake_rooms.len() > 1 && fake_rooms.contains(&"kasatest 방".to_string()), "{fake_rooms:?}");
}
