use super::super::tests::{account_gate, desktop_hello, get_json, post, spawn_relay};
use super::*;
use kasa_net::iroh::SecretKey;
use kasa_net::trust::{Act, Kind, Subject};
use tokio_tungstenite::tungstenite::Message as TM;

struct Rig {
    addr: std::net::SocketAddr,
    gate: Gate,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn gate_at(dir: &std::path::Path, required: bool) -> Gate {
    let mut gate = account_gate(dir);
    Arc::get_mut(&mut gate.roster).unwrap().required = required;
    gate
}

async fn rig(required: bool) -> Rig {
    rig_with(required, |_, _| {}).await
}

async fn rig_with(required: bool, change: impl FnOnce(&mut Gate, &std::path::Path)) -> Rig {
    let dir = std::env::temp_dir().join(format!("kasa-roster-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut gate = gate_at(&dir, required);
    change(&mut gate, &dir);
    Rig { addr: spawn_relay(gate.clone()).await, gate, dir }
}

struct Device {
    id: String,
    token: String,
    waiting: bool,
    key: SecretKey,
}

impl Rig {
    async fn login(&self, kind: &str, machine: &str) -> Device {
        self.login_with(kind, machine, SecretKey::generate()).await
    }

    async fn login_with(&self, kind: &str, machine: &str, key: SecretKey) -> Device {
        let (status, v) = post(self.addr, "/relay/login", None, json!({
            "account": "tester", "password": "correct horse", "kind": kind, "label": machine, "machine_id": machine,
        })).await;
        assert_eq!(status, 200, "{v}");
        Device { id: v["device_id"].as_str().unwrap().into(), token: v["token"].as_str().unwrap().into(), waiting: v["waiting"].as_bool().unwrap(), key }
    }

    async fn report(&self, d: &Device) -> (u16, Value) {
        let node = json!({"id": d.key.public().to_string(), "port": 8765, "addrs": ["192.0.2.1:4000"], "junk": 1});
        post(self.addr, "/relay/roster/node", Some(&d.token), json!({"node": node, "proof": trust::prove(&d.key, "tester", &d.id)})).await
    }

    async fn roster(&self, d: &Device) -> (u16, Value) {
        get_json(self.addr, "/relay/roster", &d.token).await
    }

    async fn allow(&self, by: &Device, who: &Device, allow: bool) -> (u16, Value) {
        let act = if allow { Act::Add } else { Act::Remove };
        post(self.addr, &format!("/relay/roster/devices/{}", who.id), Some(&by.token), json!({"allow": allow, "statement": statement(by, who, act)})).await
    }
}

fn statement(by: &Device, who: &Device, act: Act) -> Statement {
    let subject = Subject { id: who.key.public(), kind: Kind::Desktop, machine_id: None, label: "x".into() };
    Statement::sign(&by.key, "tester", act, subject, now_secs())
}

#[tokio::test]
async fn a_second_device_reaches_nothing_until_a_member_allows_it() {
    let rig = rig(true).await;
    let first = rig.login("desktop", "machine-first").await;
    assert!(!first.waiting, "계정의 첫 기기는 눌러 줄 기기가 없다");
    let (mut up, hello) = uplink(rig.addr, "machine-first", &first.token).await;
    assert_eq!(hello["t"], "ok");

    for (kind, machine) in [("phone", "machine-phone"), ("desktop", "machine-second")] {
        let new = rig.login(kind, machine).await;
        assert!(new.waiting);
        for path in ["/relay/devices", "/relay/account-sync", "/relay/account-machines", "/relay/account/version",
            "/relay/account/m/~machine-first/version", "/relay/agent-accounts", "/relay/login-vault", "/relay/profile"] {
            let (status, v) = get_json(rig.addr, path, &new.token).await;
            assert_eq!((status, v["error"].as_str()), (503, Some(PENDING)), "{path}");
        }
        for (path, body) in [("/relay/kasanet/ids", json!({"ids": []})), ("/relay/roster/statements", json!({"statements": []})),
            (&*format!("/relay/roster/devices/{}", new.id), json!({"allow": true})), (&*format!("/relay/devices/{}/revoke", first.id), json!({}))] {
            let (status, v) = post(rig.addr, path, Some(&new.token), body).await;
            assert_eq!((status, v["error"].as_str()), (503, Some(PENDING)), "{path}");
        }
        assert_eq!(uplink(rig.addr, machine, &new.token).await.1["error"], PENDING);
        assert_eq!(get_json(rig.addr, "/relay/whoami", &new.token).await.1["waiting"], true);
        let (_, asked) = rig.roster(&new).await;
        assert_eq!((asked["state"].as_str(), asked["asked"][0]["label"].as_str(), asked["asked"][0]["online"].as_bool()),
            (Some("waiting"), Some("machine-first"), Some(true)));
        assert!(asked.get("devices").is_none() && asked.get("statements").is_none(), "명단은 들어온 뒤에만 보인다");

        // 쓰던 컴퓨터에 바로 알린다.
        let told = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if let Some(Ok(TM::Text(t))) = up.next().await {
                    if t.as_str().contains("\"roster\"") { break }
                }
            }
        }).await;
        assert!(told.is_ok());
        let (_, list) = rig.roster(&first).await;
        let row = list["devices"].as_array().unwrap().iter().find(|d| d["device_id"] == new.id.as_str()).unwrap().clone();
        assert!(row["waiting"].is_u64());
        assert_eq!(rig.report(&first).await.0, 200);
        assert_eq!(rig.report(&new).await.1["waiting"], true, "열쇠를 증명해도 처음 보는 열쇠면 기다린다");
        assert_eq!(rig.allow(&first, &new, true).await.0, 200);
        assert_eq!(get_json(rig.addr, "/relay/devices", &new.token).await.0, 200);
        assert_eq!(rig.roster(&new).await.1["state"], "member");
    }
}

#[tokio::test]
async fn denying_logs_the_new_device_out_and_it_must_ask_again() {
    let rig = rig(true).await;
    let first = rig.login("desktop", "machine-first").await;
    rig.report(&first).await;
    let new = rig.login("desktop", "machine-second").await;
    rig.report(&new).await;
    assert_eq!(rig.allow(&first, &new, false).await.0, 200);
    assert_eq!(rig.roster(&new).await.0, 401);
    let again = rig.login_with("desktop", "machine-second", new.key.clone()).await;
    assert_eq!(rig.report(&again).await.1["waiting"], true);
}

#[tokio::test]
async fn an_allowed_device_comes_back_with_its_key_but_not_after_being_cut() {
    let rig = rig(true).await;
    let first = rig.login("desktop", "machine-first").await;
    rig.report(&first).await;
    let phone = rig.login("phone", "machine-phone").await;
    rig.report(&phone).await;
    rig.allow(&first, &phone, true).await;
    assert_eq!(post(rig.addr, "/relay/logout", Some(&phone.token), json!({})).await.0, 200);
    assert!(!rig.gate.roster.book.lock().unwrap().nodes.contains_key(&phone.id), "나간 기기의 주소는 남기지 않는다");

    let back = rig.login_with("phone", "machine-phone", phone.key.clone()).await;
    assert!(back.waiting);
    let stolen = json!({"node": {"id": phone.key.public().to_string(), "port": 1}, "proof": trust::prove(&SecretKey::generate(), "tester", &back.id)});
    assert_eq!(post(rig.addr, "/relay/roster/node", Some(&back.token), stolen).await.0, 403, "열쇠 없이 id 만 대면 안 된다");
    assert_eq!(rig.report(&back).await.1["waiting"], false);
    assert_eq!(get_json(rig.addr, "/relay/devices", &back.token).await.0, 200);

    assert_eq!(rig.allow(&first, &back, false).await.0, 200);
    let cut = rig.login_with("phone", "machine-phone", phone.key.clone()).await;
    assert_eq!(rig.report(&cut).await.1["waiting"], true);
}

#[tokio::test]
async fn the_only_computer_can_log_in_again() {
    let rig = rig(true).await;
    let first = rig.login("desktop", "machine-first").await;
    let again = rig.login("desktop", "machine-first").await;
    assert!(!again.waiting);
    assert_eq!(rig.roster(&first).await.0, 401);
}

#[tokio::test]
async fn a_statement_must_come_from_the_callers_own_key_and_name_the_device_shown() {
    let rig = rig(true).await;
    let first = rig.login("desktop", "machine-first").await;
    let new = rig.login("desktop", "machine-second").await;
    let url = format!("/relay/roster/devices/{}", new.id);
    let ask = |s: Statement| json!({"allow": true, "statement": s});
    rig.report(&new).await;
    assert_eq!(post(rig.addr, &url, Some(&first.token), ask(statement(&first, &new, Act::Add))).await.1["error"], "node_required");
    rig.report(&first).await;
    assert_eq!(post(rig.addr, &url, Some(&first.token), ask(statement(&new, &new, Act::Add))).await.1["error"], "bad_statement");
    assert_eq!(post(rig.addr, &url, Some(&first.token), ask(statement(&first, &first, Act::Add))).await.1["error"], "node_changed");
    assert_eq!(post(rig.addr, &url, Some(&first.token), ask(statement(&first, &new, Act::Remove))).await.1["error"], "node_changed");
    assert_eq!(rig.roster(&new).await.1["state"], "waiting", "틀린 줄로는 들어오지 않는다");
    assert_eq!(rig.allow(&first, &new, true).await.0, 200);
    let (_, list) = rig.roster(&new).await;
    assert_eq!(list["statements"].as_array().unwrap().len(), 1);
    let row = list["devices"].as_array().unwrap().iter().find(|d| d["device_id"] == first.id.as_str()).unwrap();
    assert_eq!(row["node"], json!({"id": first.key.public().to_string(), "port": 8765, "addrs": ["192.0.2.1:4000"]}));
}

#[tokio::test]
async fn a_lost_owner_gets_in_after_a_week_only_if_no_old_device_showed_up() {
    let rig = rig(true).await;
    let first = rig.login("desktop", "machine-first").await;
    let new = rig.login("phone", "machine-phone").await;
    let week_ago = now_secs() - ALONE_SECS - 10;
    let set = |id: &str, waiting: Option<u64>, seen: u64| {
        let mut devices = rig.gate.devices.lock().unwrap();
        let d = devices.get_mut(id).unwrap();
        (d.waiting, d.last_seen) = (waiting, seen);
    };
    set(&new.id, Some(week_ago), now_secs());
    set(&first.id, None, week_ago + 5);
    assert_eq!(rig.roster(&new).await.1["state"], "waiting", "쓰던 기기가 나타났으면 그 기기가 정한다");
    set(&first.id, None, week_ago - 5);
    assert_eq!(rig.roster(&new).await.1["state"], "member");
    assert_eq!(rig.roster(&first).await.0, 401, "옛 기기는 로그아웃된다");
}

#[tokio::test]
async fn waiting_logins_do_not_pile_up() {
    let rig = rig(true).await;
    rig.login("desktop", "machine-first").await;
    let mut asked = Vec::new();
    for n in 0..MAX_PENDING + 2 {
        asked.push(rig.login("phone", &format!("machine-phone-{n}")).await);
    }
    let live = rig.gate.devices.lock().unwrap().values().filter(|d| d.revoked_at.is_none() && d.waiting.is_some()).count();
    assert_eq!(live, MAX_PENDING);
}

#[tokio::test]
async fn a_device_kept_away_from_the_keys_cannot_let_anyone_in() {
    let rig = rig_with(true, |gate, dir| {
        let list = dir.join("sync-deny.json");
        std::fs::write(&list, r#"["machine-old-mini"]"#).unwrap();
        gate.sync_deny = Arc::new(super::super::login_vault::Deny::at(list));
    }).await;
    let mini = rig.login("desktop", "machine-old-mini").await;
    rig.report(&mini).await;
    let phone = rig.login("phone", "machine-phone").await;
    rig.report(&phone).await;
    let line = json!({"statements": [statement(&mini, &phone, Act::Add)]});
    for (path, body) in [(format!("/relay/roster/devices/{}", phone.id), json!({"allow": true})), ("/relay/roster/statements".into(), line)] {
        let (status, v) = post(rig.addr, &path, Some(&mini.token), body).await;
        assert_eq!((status, v["error"].as_str()), (403, Some("vouch_not_allowed")), "{path}");
    }
    assert_eq!(rig.roster(&phone).await.1["state"], "waiting");
    let office = rig.login("desktop", "machine-office").await;
    rig.report(&office).await;
    rig.gate.admit_device(&office.id).unwrap();
    let mini_home = json!({"id": mini.key.public().to_string()});
    let (status, v) = post(rig.addr, "/relay/roster/home", Some(&mini.token), mini_home.clone()).await;
    assert_eq!((status, v["error"].as_str()), (403, Some("vouch_not_allowed")));
    let (status, v) = post(rig.addr, "/relay/roster/home", Some(&office.token), mini_home).await;
    assert_eq!((status, v["error"].as_str()), (403, Some("home_not_allowed")), "본진이 되지도 못한다");
    std::fs::write(rig.dir.join("sync-deny.json"), "broken").unwrap();
    assert_eq!(rig.allow(&mini, &phone, true).await.0, 403, "목록을 못 읽으면 아무도 못 들인다");
    std::fs::write(rig.dir.join("sync-deny.json"), "[]").unwrap();
    assert_eq!(rig.allow(&mini, &phone, true).await.0, 200);
}

#[tokio::test]
async fn the_home_is_a_member_computer_and_follows_its_key() {
    let rig = rig(true).await;
    let office = rig.login("desktop", "machine-office").await;
    rig.report(&office).await;
    let desk = rig.login("desktop", "machine-home").await;
    rig.report(&desk).await;
    let phone = rig.login("phone", "machine-phone").await;
    rig.report(&phone).await;
    let choose = |by: &Device, id: Option<String>| {
        let token = by.token.clone();
        async move { post(rig.addr, "/relay/roster/home", Some(&token), json!({"id": id})).await }
    };
    let home = |by: &Device| {
        let token = by.token.clone();
        async move { get_json(rig.addr, "/relay/roster", &token).await.1["home"].clone() }
    };
    let id = |d: &Device| Some(d.key.public().to_string());
    assert!(home(&office).await.is_null());
    assert_eq!(choose(&office, id(&desk)).await.0, 404, "허락을 기다리는 기기는 본진이 못 된다");
    assert_eq!(choose(&desk, id(&desk)).await.0, 503, "기다리는 기기는 고르지도 못한다");
    rig.allow(&office, &desk, true).await;
    rig.allow(&office, &phone, true).await;
    assert_eq!(choose(&office, id(&phone)).await.0, 404, "폰은 늘 켜져 있지 않다");
    assert_eq!(choose(&phone, id(&desk)).await.0, 200);
    assert_eq!(home(&office).await, desk.key.public().to_string());

    let again = rig.login_with("desktop", "machine-home", desk.key.clone()).await;
    rig.report(&again).await;
    assert_eq!(home(&again).await, desk.key.public().to_string(), "같은 기기가 다시 로그인해도 본진이다");
    rig.allow(&office, &again, false).await;
    assert!(home(&office).await.is_null(), "끊은 기기는 본진에서도 내려온다");
    assert_eq!(choose(&office, id(&office)).await.0, 200);
    assert_eq!(choose(&office, None).await.0, 200);
    assert!(home(&office).await.is_null());
}

#[tokio::test]
async fn repeated_logins_ring_the_phone_once_a_minute() {
    let rig = rig(true).await;
    let start = Instant::now();
    assert!(rig.gate.roster.ring("tester", start) && rig.gate.roster.ring("other", start));
    assert!(!rig.gate.roster.ring("tester", start + Duration::from_secs(59)));
    assert!(rig.gate.roster.ring("tester", start + Duration::from_secs(61)));
}

#[tokio::test]
async fn off_by_default_and_the_roster_survives_a_restart() {
    let rig = rig(false).await;
    let first = rig.login("desktop", "machine-first").await;
    let new = rig.login("desktop", "machine-second").await;
    assert!(!new.waiting);
    rig.report(&first).await;
    rig.report(&new).await;
    assert_eq!(rig.allow(&first, &new, true).await.0, 200);
    let again = gate_at(&rig.dir, true);
    let addr = spawn_relay(again).await;
    let (_, list) = get_json(addr, "/relay/roster", &new.token).await;
    assert_eq!((list["state"].as_str(), list["required"].as_bool()), (Some("member"), Some(true)));
    assert_eq!(list["statements"].as_array().unwrap().len(), 1);
    assert!(list["devices"].as_array().unwrap().iter().all(|d| d["node"]["id"].is_string()));
}

async fn uplink(addr: std::net::SocketAddr, machine: &str, token: &str) -> (super::super::tests::Ws, Value) {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/relay/uplink")).await.unwrap();
    ws.send(TM::Text(desktop_hello(machine, token).to_string().into())).await.unwrap();
    let first = ws.next().await.unwrap().unwrap();
    let v = serde_json::from_str(first.to_text().unwrap()).unwrap();
    (ws, v)
}
