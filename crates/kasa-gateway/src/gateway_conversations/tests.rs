use super::*;
use super::super::tests::{account_gate, get_json, post, spawn_relay};

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("kasa-conversations-http-{}", uuid::Uuid::new_v4()));
        drop(account_gate(&path));
        let file = path.join("relay-accounts.json");
        let mut accounts = kasa_identity::relay_auth::load_accounts(&file);
        let sample = accounts.accounts.remove("tester").unwrap();
        accounts.accounts.insert("alice".into(), sample.clone());
        accounts.accounts.insert("bob".into(), sample);
        kasa_identity::relay_auth::save_accounts(&file, &accounts).unwrap();
        Self(path)
    }
    fn gate(&self) -> Gate { Gate::new(Some(self.0.join("relay-state.json"))) }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

async fn login(addr: std::net::SocketAddr, account: &str, kind: &str) -> String {
    let (status, value) = post(addr, "/relay/login", None, json!({"account":account,"password":"correct horse", "kind":kind,"machine_id":format!("archive-{kind}")})).await;
    assert_eq!(status, 200, "{value}"); value["token"].as_str().unwrap().into()
}

fn update() -> Value {
    json!({"source":"session.jsonl","surface_key":"pane-key","title":"Stored conversation", "name":"Assistant", "harness":"claude", "cwd":"/project",
        "expected_revision":0,"from":0,"next":900,"reset":true,"caught_up":true,"raw":"first message\n"})
}

async fn enable(addr: std::net::SocketAddr, token: &str) {
    let reply = reqwest::Client::new().put(format!("http://{addr}/relay/conversations/settings"))
        .bearer_auth(token).json(&json!({"enabled":true})).send().await.unwrap();
    assert_eq!(reply.status(), 200);
}

#[tokio::test]
async fn archive_routes_are_durable_account_scoped_and_independent_of_live_desktops() {
    let fixture = Fixture::new(); let addr = spawn_relay(fixture.gate()).await;
    let desktop = login(addr, "alice", "desktop").await;
    let phone = login(addr, "alice", "phone").await;
    let other = login(addr, "bob", "phone").await;
    assert_eq!(get_json(addr, "/relay/conversations", "invalid").await.0, 401);
    assert_eq!(get_json(addr, "/relay/conversations", &phone).await.1["enabled"], false);
    assert_eq!(post(addr, "/relay/conversations", Some(&desktop), update()).await.0, 428);
    enable(addr, &phone).await;
    assert_eq!(post(addr, "/relay/conversations", Some(&phone), update()).await.0, 403);
    let mut spoof = update(); spoof["account"] = json!("bob");
    assert_eq!(post(addr, "/relay/conversations", Some(&desktop), spoof).await.0, 400);
    let (status, result) = post(addr, "/relay/conversations", Some(&desktop), update()).await;
    assert_eq!(status, 200, "{result}");
    let entry = &result["conversation"];
    assert_eq!(entry["machine_id"], "archive-desktop");
    let path = format!("/relay/conversations/{}?generation={}&offset=0&end={}", entry["id"].as_str().unwrap(), entry["generation"].as_str().unwrap(), entry["bytes"]);
    assert_eq!(get_json(addr, &path, &phone).await.1["chunk"]["raw"], "first message\n");
    assert_eq!(get_json(addr, &path, &other).await.0, 404);
    assert!(get_json(addr, "/relay/conversations", &other).await.1["conversations"].as_array().unwrap().is_empty());
    assert_eq!(post(addr, "/relay/conversations", Some(&desktop), update()).await.0, 409);
    let restarted = spawn_relay(fixture.gate()).await;
    assert_eq!(get_json(restarted, &path, &phone).await.1["chunk"]["raw"], "first message\n");
    assert_eq!(post(addr, "/relay/logout", Some(&phone), json!({})).await.0, 200);
    assert_eq!(get_json(addr, &path, &phone).await.0, 401);
}

#[tokio::test]
async fn revocation_while_the_upload_body_arrives_cannot_commit_an_archive() {
    let fixture = Fixture::new(); let addr = spawn_relay(fixture.gate()).await;
    let desktop = login(addr, "alice", "desktop").await;
    let phone = login(addr, "alice", "phone").await; enable(addr, &phone).await;
    let body = serde_json::to_vec(&update()).unwrap();
    let (send, receive) = tokio::sync::mpsc::channel::<Result<Vec<u8>, std::io::Error>>(4);
    let token = desktop.clone();
    let request = tokio::spawn(async move {
        reqwest::Client::new().post(format!("http://{addr}/relay/conversations"))
            .bearer_auth(token).header("content-type", "application/json")
            .body(reqwest::Body::wrap_stream(tokio_stream::wrappers::ReceiverStream::new(receive))).send().await.unwrap()
    });
    send.send(Ok(body[..body.len()/2].to_vec())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(post(addr, "/relay/logout", Some(&desktop), json!({})).await.0, 200);
    let _ = send.send(Ok(body[body.len()/2..].to_vec())).await; drop(send);
    assert_eq!(request.await.unwrap().status(), 401);
    assert!(get_json(addr, "/relay/conversations", &phone).await.1["conversations"].as_array().unwrap().is_empty());
}
