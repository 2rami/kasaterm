use super::*;
use super::super::tests::{account_gate, get_json, post, spawn_relay};
use kasa_identity::oauth_accounts::{Identity, Provider};
use kasa_identity::relay_db::Db;

#[tokio::test]
async fn deletion_revokes_before_cleanup_and_removes_only_the_authenticated_accounts_data() {
    let dir = std::env::temp_dir().join(format!("kasa-account-deletion-{}", uuid::Uuid::new_v4()));
    let legacy = dir.join("legacy");
    let state = dir.join("active");
    std::fs::create_dir_all(&state).unwrap();
    drop(account_gate(&legacy));
    let database = state.join(crate::relay_migration::DB_NAME);
    crate::relay_migration::import(&legacy, &database).unwrap();
    let db = Db::open(&database).unwrap();
    let gate = Gate::with_database(state.join("relay-state.json"), db.clone()).unwrap();
    gate.accounts.update(|file| {
        file.accounts.insert("other".into(), file.accounts["tester"].clone());
        Ok(())
    }).unwrap();
    let identity = Identity { provider: Provider::Github, subject: "44".into(), display: "fixture".into(), picture: None };
    gate.oauth.resolve(&identity, Some("tester"), |_| true).unwrap();
    for account in ["tester", "other"] {
        let patch = kasa_device::account_sync::schema::Patch {
            settings: [("theme".into(), json!("graphite"))].into(),
            ..Default::default()
        };
        gate.account_sync.patch(account, &patch).unwrap();
        std::fs::create_dir_all(state.join("conversation-archives").join(account)).unwrap();
        std::fs::write(state.join("conversation-archives").join(account).join("fixture"), b"example").unwrap();
    }

    let addr = spawn_relay(gate.clone()).await;
    let login = |account| post(addr, "/relay/login", None, json!({
        "account":account, "password":"correct horse", "kind":"phone"
    }));
    let (created, first) = login("tester").await;
    assert_eq!(created, 200);
    let (_, second) = login("tester").await;
    let (_, other) = login("other").await;
    let token = first["token"].as_str().unwrap();
    let client = reqwest::Client::new();
    let avatar = client.put(format!("http://{addr}/relay/profile/avatar")).bearer_auth(token)
        .body(b"\x89PNG\r\n\x1a\nfixture".as_slice()).send().await.unwrap();
    assert_eq!(avatar.status(), 200);
    assert!(db.avatar("tester").unwrap().is_some());

    let lock = gate.deletions.account("tester");
    let in_flight = lock.read().await;
    let receipt = uuid::Uuid::new_v4().to_string();
    assert_eq!(post(addr, REQUEST_PATH, Some(token), json!({
        "confirm":true, "password":"wrong password", "receipt":receipt
    })).await.0, 401);
    assert_eq!(get_json(addr, "/relay/whoami", token).await.0, 200);
    assert_eq!(post(addr, REQUEST_PATH, Some(token), json!({
        "confirm":true, "password":"correct horse", "receipt":receipt,
        "account":"other"
    })).await.0, 400);

    assert_eq!(post(addr, REQUEST_PATH, Some(token), json!({
        "confirm":true, "password":"correct horse", "receipt":receipt
    })).await.0, 202);
    assert_eq!(post(addr, REQUEST_PATH, Some(token), json!({
        "confirm":true, "receipt":receipt
    })).await.0, 202);
    assert_eq!(get_json(addr, "/relay/whoami", token).await.0, 401);
    assert_eq!(get_json(addr, "/relay/whoami", second["token"].as_str().unwrap()).await.0, 401);
    assert_eq!(get_json(addr, "/relay/whoami", other["token"].as_str().unwrap()).await.0, 200);
    assert_eq!(get_json(addr, "/relay/profile/delete/status", &receipt).await.0, 202);
    assert!(state.join("account-sync/tester.json").exists());
    assert_eq!(db.pending_deletions().unwrap().len(), 1);
    let refused_export = dir.join("refused-export");
    assert!(crate::relay_migration::export(&database, &refused_export).is_err());
    assert!(!refused_export.exists());

    // Starting the worker after the request exercises recovery from the durable queue.
    drop(in_flight);
    gate.spawn_account_deletions();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if get_json(addr, "/relay/profile/delete/status", &receipt).await.0 == 200 { break; }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }).await.unwrap();
    assert!(!gate.accounts.exists("tester"));
    assert!(gate.oauth.lookup(&identity).is_none());
    assert!(db.avatar("tester").unwrap().is_none());
    assert!(db.pending_deletions().unwrap().is_empty());
    assert!(!state.join("account-sync/tester.json").exists());
    assert!(!state.join("conversation-archives/tester").exists());
    assert!(state.join("account-sync/other.json").exists());
    assert!(state.join("conversation-archives/other").exists());
    assert_eq!(gate.devices.lock().unwrap().len(), 1);
}
