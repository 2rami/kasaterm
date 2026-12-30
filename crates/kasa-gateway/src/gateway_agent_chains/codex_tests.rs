use super::*;
use kasa_device::agent_chains::codex::{sync_once, Slot, Stores};
use kasa_device::agent_chains::testing::{
    codex_doc, codex_endpoints, codex_id, codex_key, codex_offer, codex_access, codex_slot, openai, state_dir, CodexDocs,
    Seen, CODEX_A, CODEX_B, HOUR,
};
use kasa_device::agent_chains::{Read, SyncError};
use serde_json::Value;
use std::collections::BTreeMap;

async fn rig() -> (String, reqwest::Client, String, String, Gate, Seen) {
    let dir = state_dir();
    let mut accounts = kasa_identity::relay_auth::AccountsFile::default();
    for name in ["one", "two"] {
        accounts.accounts.insert(name.into(), kasa_identity::relay_auth::Account {
            pbkdf2_sha256: kasa_identity::relay_auth::hash_password_with("fixture", 1),
            disabled: false,
            created: 1,
            login: None,
        });
    }
    kasa_identity::relay_auth::save_accounts(&dir.join("accounts.json"), &accounts).unwrap();
    let mut gate = Gate::with_accounts(Some(dir.join("state.json")), Some(dir.join("accounts.json")));
    // Reopen with the fake OpenAI endpoints; the gateway's own store holds the single-writer lock.
    gate.agent_chains = None;
    let mut service = kasa_device::agent_chains::Service::open(Some(&dir.join("state.json"))).unwrap();
    let (provider, calls) = openai().await;
    Arc::get_mut(&mut service).unwrap().codex_endpoints = codex_endpoints(&provider);
    gate.agent_chains = Some(service);
    let token = kasa_identity::relay_auth::new_token();
    let other = kasa_identity::relay_auth::new_token();
    for (id, account, hash) in [
        ("dev_desktop_one", "one", kasa_identity::relay_auth::token_hash(&token)),
        ("dev_desktop_two", "two", kasa_identity::relay_auth::token_hash(&other)),
        ("dev_mini_one", "one", kasa_identity::relay_auth::token_hash(&format!("{token}b"))),
        ("dev_spare_one", "one", kasa_identity::relay_auth::token_hash(&format!("{token}c"))),
    ] {
        gate.devices.lock().unwrap().insert(id.into(), DeviceRec {
            token_hash: hash,
            account: account.into(),
            kind: "desktop".into(),
            machine_id: Some(format!("machine-{account}")),
            label: "Laptop".into(),
            created: 1,
            last_seen: 1,
            revoked_at: None, waiting: None,
        });
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let served = gate.clone();
    tokio::spawn(async move { axum::serve(listener, router(served)).await.unwrap() });
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    (format!("http://{address}"), client, token, other, gate, calls)
}

fn docs(entries: &[(&str, Value)]) -> CodexDocs {
    CodexDocs(std::sync::Mutex::new(entries.iter().map(|(id, doc)| (id.to_string(), doc.clone())).collect()))
}

fn logged_in(who: kasa_device::agent_chains::testing::CodexId, left_ms: u64, refresh: &str) -> Value {
    codex_doc(&codex_access(who, left_ms, refresh), &codex_id(who, refresh), refresh)
}

fn tokens(store: &CodexDocs, id: &str) -> Value {
    store.0.lock().unwrap().get(id).map_or(Value::Null, |doc| doc["tokens"].clone())
}

fn dump(stores: &[&CodexDocs]) -> String {
    stores.iter().map(|s| serde_json::to_string(&*s.0.lock().unwrap()).unwrap()).collect()
}

#[tokio::test]
async fn devices_share_one_codex_chain_and_only_the_gateway_rotates_it() {
    let (base, client, token, other, gate, calls) = rig().await;
    let allow = || true;
    let (mini_token, spare_token) = (format!("{token}b"), format!("{token}c"));
    let laptop = kasa_device::agent_chains::Gateway::new(&base, &token);
    let mini = kasa_device::agent_chains::Gateway::new(&base, &mini_token);
    let spare = kasa_device::agent_chains::Gateway::new(&base, &spare_token);
    let key_a = codex_key(CODEX_A);

    // The laptop's default login hands its chain over and keeps the access token with an empty refresh token.
    let laptop_slots = [codex_slot("")];
    let laptop_store = docs(&[("", logged_in(CODEX_A, 200 * HOUR, "rt-a-1"))]);
    let before = tokens(&laptop_store, "")["access_token"].clone();
    let (learned, chains) = sync_once(&laptop, &laptop_slots, &BTreeMap::new(), &laptop_store, &allow, &[]).await.unwrap();
    assert_eq!(learned, BTreeMap::from([(String::new(), key_a.clone())]));
    assert_eq!(chains.unwrap().len(), 1);
    assert_eq!(tokens(&laptop_store, "")["refresh_token"], "");
    assert_eq!(tokens(&laptop_store, "")["access_token"], before);
    assert!(tokens(&laptop_store, "").get("login_owner_id").is_none());

    // The mini logged in separately: the gateway keeps its own chain and the mini drops its refresh token.
    // A team slot of another account is sealed as its own chain and never touched by the first.
    let mini_slots = [codex_slot("codex-1"), codex_slot("codex-2")];
    let mini_store = docs(&[
        ("codex-1", logged_in(CODEX_A, 230 * HOUR, "rt-a-mini")),
        ("codex-2", logged_in(CODEX_B, 200 * HOUR, "rt-b-1")),
    ]);
    sync_once(&mini, &mini_slots, &BTreeMap::new(), &mini_store, &allow, &[]).await.unwrap();
    assert_eq!(tokens(&mini_store, "codex-1")["access_token"], before, "the mini follows the gateway chain");
    assert_eq!(tokens(&mini_store, "codex-1")["refresh_token"], "");
    assert_eq!(tokens(&mini_store, "codex-2")["refresh_token"], "");
    assert_eq!(payload_email(&tokens(&mini_store, "codex-2")), CODEX_B.2);

    // A device with no login only fills a slot that a person chose for that account.
    let spare_slots = [codex_slot("codex-1"), codex_slot("codex-9")];
    let spare_store = docs(&[]);
    let adopted = BTreeMap::from([("codex-1".to_string(), key_a.clone())]);
    sync_once(&spare, &spare_slots, &adopted, &spare_store, &allow, &[]).await.unwrap();
    assert_eq!(tokens(&spare_store, "codex-1")["access_token"], before);
    assert_eq!(tokens(&spare_store, "codex-9"), Value::Null);

    // Nothing on any device holds a refresh token any more, and the gateway's never left it.
    let all = dump(&[&laptop_store, &mini_store, &spare_store]);
    for secret in ["rt-a-1", "rt-a-mini", "rt-b-1"] {
        assert!(!all.contains(secret), "a refresh token stayed on a device");
    }

    // The gateway rotates; every device picks the new token up and still holds no refresh token.
    let service = gate.agent_chains.clone().unwrap();
    service.codex_age("one", 48 * HOUR);
    let (refreshed, _, changed) = service.refresh_due().await;
    assert_eq!((refreshed, changed), (2, vec!["one".to_string()]));
    for (device, slots, store, map) in [
        (&laptop, &laptop_slots[..], &laptop_store, BTreeMap::from([(String::new(), key_a.clone())])),
        (&mini, &mini_slots[..], &mini_store, BTreeMap::new()),
        (&spare, &spare_slots[..], &spare_store, adopted.clone()),
    ] {
        sync_once(device, slots, &map, store, &allow, &[]).await.unwrap();
    }
    let rotated = tokens(&laptop_store, "")["access_token"].clone();
    assert_ne!(rotated, before);
    assert_eq!(tokens(&mini_store, "codex-1")["access_token"], rotated);
    assert_eq!(tokens(&spare_store, "codex-1")["access_token"], rotated);
    let all = dump(&[&laptop_store, &mini_store, &spare_store]);
    assert!(!all.contains("rt-a-1+") && !all.contains("rt-b-1+"));
    let refreshes = kasa_device::agent_chains::testing::seen_calls(&calls, "token");
    assert_eq!(refreshes.len(), 2, "one refresh per chain, all from the gateway");

    // The other gateway account sees none of it.
    let listed = client.get(format!("{base}/relay/agent-chains")).bearer_auth(&other).send().await.unwrap();
    assert_eq!(listed.status(), 200);
    let listed: Value = listed.json().await.unwrap();
    assert_eq!(listed["codex"], serde_json::json!([]));
}

fn payload_email(tokens: &Value) -> String {
    use base64::Engine as _;
    let jwt = tokens["access_token"].as_str().unwrap();
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1).unwrap()).unwrap();
    let claims: Value = serde_json::from_slice(&raw).unwrap();
    claims["https://api.openai.com/profile"]["email"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_slot_is_only_filled_with_its_own_accounts_chain() {
    let (base, _, token, _, _, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(),
        &docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-a-1"))]), &|| true, &[]).await.unwrap();

    // Account B's gateway-fed slot, wrongly mapped to A, keeps B's token; an API key login is never touched.
    let mut b_fed = logged_in(CODEX_B, 30 * HOUR, "rt-b-x");
    b_fed["tokens"]["refresh_token"] = Value::String(String::new());
    let api = serde_json::json!({"auth_mode":"apikey","OPENAI_API_KEY":"sk-fixture"});
    let store = docs(&[("codex-2", b_fed.clone()), ("codex-3", api.clone())]);
    let map = BTreeMap::from([
        ("codex-2".to_string(), codex_key(CODEX_A)),
        ("codex-3".to_string(), codex_key(CODEX_A)),
    ]);
    sync_once(&device, &[codex_slot("codex-2"), codex_slot("codex-3")], &map, &store, &|| true, &[]).await.unwrap();
    assert_eq!(store.0.lock().unwrap()["codex-2"], b_fed);
    assert_eq!(store.0.lock().unwrap()["codex-3"], api);
}

#[tokio::test]
async fn a_stale_expired_login_joins_its_accounts_live_chain() {
    let (base, _, token, _, _, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(),
        &docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-a-1"))]), &|| true, &[]).await.unwrap();

    // Weeks-old logins that codex never ran again: they cannot be sealed, so the live chain of the same owner takes over.
    let stale_a = logged_in(CODEX_A, 0, "rt-a-old");
    let stale_b = logged_in(CODEX_B, 0, "rt-b-old");
    let live_a = logged_in(CODEX_A, 20 * HOUR, "rt-a-mine");
    let store = docs(&[("codex-1", stale_a), ("codex-2", stale_b.clone()), ("codex-3", live_a.clone())]);
    let mini_token = format!("{token}b");
    let mini = kasa_device::agent_chains::Gateway::new(&base, &mini_token);
    let slots = [codex_slot("codex-1"), codex_slot("codex-2"), codex_slot("codex-3")];
    sync_once(&mini, &slots, &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    let filled = tokens(&store, "codex-1");
    assert_eq!(filled["refresh_token"], "");
    assert_eq!(jti(&filled), "rt-a-1", "the stale slot now carries the gateway's token");
    assert_eq!(store.0.lock().unwrap()["codex-2"], stale_b, "no chain for B, so its stale login stays");
    assert_eq!(tokens(&store, "codex-3")["refresh_token"], "", "a live login with its own refresh token is still sealed, not filled");
}

#[tokio::test]
async fn a_login_replaced_while_sealing_is_kept_and_unknown_gateways_change_nothing() {
    let (base, _, token, _, _, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);

    // codex signed in again between the offer and the write: the new login must survive.
    struct Relogin(CodexDocs, std::sync::atomic::AtomicUsize);
    impl Stores for Relogin {
        fn read(&self, slot: &Slot) -> Read {
            if self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                self.0.0.lock().unwrap().insert(slot.id.clone(), logged_in(CODEX_A, 239 * HOUR, "rt-a-relogin"));
            }
            self.0.read(slot)
        }
        fn compare_and_write(&self, slot: &Slot, expected: Option<&Value>, doc: &Value) -> bool {
            self.0.compare_and_write(slot, expected, doc)
        }
        fn same(&self, _: &Slot) -> bool {
            true
        }
    }
    let store = Relogin(docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-a-1"))]), Default::default());
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    assert_eq!(tokens(&store.0, "codex-1")["refresh_token"], "rt-a-relogin");

    // A gateway without the route: nothing changes.
    let old = kasa_device::agent_chains::Gateway::new(&format!("{base}/nowhere"), &token);
    let store = docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-a-1"))]);
    let before = store.0.lock().unwrap().clone();
    let result = sync_once(&old, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await;
    assert_eq!(result.err(), Some(SyncError::Unsupported));
    assert_eq!(*store.0.lock().unwrap(), before);

    // A gateway that knows Claude chains but not Codex: no Codex field, nothing changes.
    let app = axum::Router::new()
        .route("/relay/agent-chains", axum::routing::get(|| async { axum::Json(serde_json::json!({"ok":true,"chains":[]})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let claude_only = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let claude_gateway = kasa_device::agent_chains::Gateway::new(&claude_only, &token);
    let (learned, chains) = sync_once(&claude_gateway, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    assert!(learned.is_empty() && chains.is_none());
    assert_eq!(*store.0.lock().unwrap(), before);
}

#[tokio::test]
async fn the_seal_route_needs_a_device_and_never_echoes_the_refresh_token() {
    let (base, client, token, _, gate, _) = rig().await;
    let url = format!("{base}/relay/agent-chains/codex/seal");
    let offer = codex_offer(CODEX_A, 200 * HOUR, "rt-a-1");
    assert_eq!(client.post(&url).json(&offer).send().await.unwrap().status(), 401);
    let sealed = client.post(&url).bearer_auth(&token).json(&offer).send().await.unwrap();
    assert_eq!(sealed.status(), 200);
    assert_eq!(sealed.headers()["cache-control"], "no-store");
    let body = sealed.text().await.unwrap();
    assert!(!body.contains("rt-a-1"));
    let listed = client.get(format!("{base}/relay/agent-chains")).bearer_auth(&token).send().await.unwrap().text().await.unwrap();
    assert!(listed.contains(&offer.access_token) && !listed.contains("rt-a-1"));

    let forged = kasa_device::agent_chains::codex::Offer { id_token: codex_id(CODEX_B, "x"), ..offer.clone() };
    assert_eq!(client.post(&url).bearer_auth(&token).json(&forged).send().await.unwrap().status(), 422);
    assert_eq!(client.post(&url).bearer_auth(&token).body("{}").send().await.unwrap().status(), 400);

    gate.devices.lock().unwrap().get_mut("dev_desktop_one").unwrap().revoked_at = Some(2);
    assert_eq!(client.post(&url).bearer_auth(&token).json(&offer).send().await.unwrap().status(), 401);
}

fn jti(tokens: &Value) -> String {
    use base64::Engine as _;
    let jwt = tokens["access_token"].as_str().unwrap();
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1).unwrap()).unwrap();
    serde_json::from_slice::<Value>(&raw).unwrap()["jti"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_newer_login_replaces_a_chain_only_when_the_provider_rejects_its_token() {
    let (base, _, token, _, gate, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    let service = gate.agent_chains.clone().unwrap();
    let key = codex_key(CODEX_A);
    let seal = |refresh: &'static str, left: u64| {
        let device = &device;
        async move {
            let store = docs(&[("codex-1", logged_in(CODEX_A, left, refresh))]);
            sync_once(device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
            tokens(&store, "codex-1")
        }
    };

    // A healthy chain keeps its place against a later login, and that device runs on the chain's token.
    seal("rt-a-live", 200 * HOUR).await;
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let later = seal("rt-a-later", 239 * HOUR).await;
    assert_eq!(kasa_device::agent_chains::testing::codex_chain_refresh(&service, "one", &key), "rt-a-live");
    assert_eq!((jti(&later), later["refresh_token"].clone()), ("rt-a-live".to_string(), Value::String(String::new())));

    // The provider revoked the chain's token: the person's new login must win instead of being overwritten by it.
    let (base, _, token, _, gate, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    let service = gate.agent_chains.clone().unwrap();
    let store = docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-a-revoked"))]);
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let store = docs(&[("codex-1", logged_in(CODEX_A, 239 * HOUR, "rt-a-fresh"))]);
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    assert_eq!(kasa_device::agent_chains::testing::codex_chain_refresh(&service, "one", &key), "rt-a-fresh");
    assert_eq!(jti(&tokens(&store, "codex-1")), "rt-a-fresh");

    // An old copy cannot be newer than the chain's current token, so even a dead chain is not replaced by it.
    let (base, _, token, _, gate, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    let service = gate.agent_chains.clone().unwrap();
    let stale = logged_in(CODEX_A, 200 * HOUR, "rt-a-stale");
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(),
        &docs(&[("codex-1", logged_in(CODEX_A, 239 * HOUR, "rt-a-revoked-2"))]), &|| true, &[]).await.unwrap();
    sync_once(&device, &[codex_slot("codex-2")], &BTreeMap::new(), &docs(&[("codex-2", stale)]), &|| true, &[]).await.unwrap();
    assert_eq!(kasa_device::agent_chains::testing::codex_chain_refresh(&service, "one", &key), "rt-a-revoked-2");
}

#[tokio::test]
async fn a_rejected_token_report_refreshes_the_chain_or_asks_for_a_new_login() {
    // Revoked access token, live refresh token: one report rotates the chain and every device gets the new token.
    let (base, _, token, _, gate, calls) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    let service = gate.agent_chains.clone().unwrap();
    let store = docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-a-revoked"))]);
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    service.codex_age("one", 200 * HOUR);
    let rejected = ["codex-1".to_string()];
    let (_, chains) = sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &rejected).await.unwrap();
    assert_eq!(chains.unwrap()[0].state, "ok");
    assert_eq!(jti(&tokens(&store, "codex-1")), "rt-a-revoked+");
    assert_eq!(kasa_device::agent_chains::testing::codex_chain_refresh(&service, "one", &codex_key(CODEX_A)), "rt-a-revoked+");

    // Asked again right away: the gateway does not ask the provider again.
    let asked = calls.lock().unwrap().iter().filter(|(what, _)| what == "usage").count();
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &rejected).await.unwrap();
    assert_eq!(calls.lock().unwrap().iter().filter(|(what, _)| what == "usage").count(), asked);

    // The refresh token is dead too: the chain is marked so every device shows "log in again".
    let (base, _, token, _, gate, _) = rig().await;
    let device = kasa_device::agent_chains::Gateway::new(&base, &token);
    let service = gate.agent_chains.clone().unwrap();
    let store = docs(&[("codex-1", logged_in(CODEX_A, 200 * HOUR, "rt-dead-revoked"))]);
    sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &[]).await.unwrap();
    service.codex_age("one", 200 * HOUR);
    let (_, chains) = sync_once(&device, &[codex_slot("codex-1")], &BTreeMap::new(), &store, &|| true, &rejected).await.unwrap();
    assert_eq!(chains.unwrap()[0].state, "reconnect_required");
}
