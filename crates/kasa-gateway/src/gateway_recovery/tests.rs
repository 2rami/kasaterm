use super::*;
use super::super::tests::{account_gate, get_json, post, spawn_relay};
use serde_json::Value;

#[tokio::test]
async fn verified_recovery_mail_resets_once_and_revokes_previous_devices() {
    let sent = Arc::new(Mutex::new(Vec::<Value>::new()));
    let mail = Router::new()
        .route("/emails", axum::routing::post(|State(sent): State<Arc<Mutex<Vec<Value>>>>, axum::Json(body): axum::Json<Value>| async move {
            sent.lock().unwrap().push(body);
            axum::Json(json!({"id":"fixture-mail"}))
        }))
        .with_state(sent.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mail_addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, mail).await.unwrap() });

    let dir = std::env::temp_dir().join(format!("kasa-recovery-{}", uuid::Uuid::new_v4()));
    drop(account_gate(&dir));
    let database = dir.join(crate::relay_migration::DB_NAME);
    crate::relay_migration::import(&dir, &database).unwrap();
    let db = Db::open(&database).unwrap();
    let mut gate = Gate::with_database(dir.join("relay-state.json"), db.clone()).unwrap();
    gate.recovery = Some(Arc::new(Mail {
        key: "fixture-provider-key".into(),
        from: DEFAULT_FROM.into(),
        origin: DEFAULT_ORIGIN.into(),
        url: format!("http://{mail_addr}/emails"),
        http: reqwest::Client::new(),
    }));
    let addr = spawn_relay(gate).await;
    let login = |password| post(addr, "/relay/login", None, json!({"account":"tester","password":password,"kind":"phone"}));
    let (code, signed_in) = login("correct horse").await;
    assert_eq!(code, 200);
    let session = signed_in["token"].as_str().unwrap();
    let (_, two) = login("correct horse").await;
    let other_device = two["token"].as_str().unwrap();

    let (code, _) = post(addr, "/relay/recovery/request", None, json!({"login":"tester"})).await;
    assert_eq!(code, 202);
    let (code, _) = post(addr, "/relay/profile/recovery-email", Some(session), json!({
        "email":"recovery@example.test","password":"correct horse"
    })).await;
    assert_eq!(code, 202);
    assert_eq!(db.recovery_email("tester").unwrap(), None);
    let verification = mail_token(&sent, 0, "verify");
    assert_eq!(post(addr, "/relay/recovery/verify", None, json!({"token":verification})).await.0, 200);
    assert_eq!(post(addr, "/relay/recovery/verify", None, json!({"token":verification})).await.0, 400);
    assert_eq!(db.recovery_email("tester").unwrap().as_deref(), Some("recovery@example.test"));

    let past = now_secs().saturating_sub(90);
    let expired = secret();
    assert!(db.issue_recovery_token("tester", RecoveryPurpose::ResetPassword, "recovery@example.test",
        &token_hash(&expired), past, 1).unwrap());
    assert_eq!(post(addr, "/relay/recovery/reset", None, json!({"token":expired,"password":"new-password"})).await.0, 400);
    let unknown = post(addr, "/relay/recovery/request", None, json!({"login":"unknown"})).await;
    let known = post(addr, "/relay/recovery/request", None, json!({"login":"tester"})).await;
    assert_eq!(known, unknown);
    tokio::time::timeout(Duration::from_secs(3), async {
        while sent.lock().unwrap().len() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await.unwrap();
    let token = mail_token(&sent, 1, "reset");
    assert_eq!(post(addr, "/relay/recovery/reset", None, json!({"token":token,"password":"short"})).await.0, 400);
    let result = post(addr, "/relay/recovery/reset", None, json!({"token":token,"password":"new-password"})).await;
    assert_eq!(result.0, 200);
    assert_eq!(post(addr, "/relay/recovery/reset", None, json!({"token":token,"password":"another-password"})).await.0, 400);
    assert_eq!(login("correct horse").await.0, 401);
    assert_eq!(login("new-password").await.0, 200);
    for legacy in [session, other_device] {
        assert_eq!(get_json(addr, "/relay/whoami", legacy).await.0, 401);
    }
    assert_eq!(sent.lock().unwrap().len(), 2);
}

fn mail_token(sent: &Mutex<Vec<Value>>, index: usize, mode: &str) -> String {
    let mail = sent.lock().unwrap();
    let message = &mail[index];
    assert_eq!(message["to"], json!(["recovery@example.test"]));
    let text = message["text"].as_str().unwrap();
    let (_, token) = text.split_once(&format!("{DEFAULT_ORIGIN}/relay/recovery#{mode}=")).unwrap();
    token.lines().next().unwrap().to_string()
}
