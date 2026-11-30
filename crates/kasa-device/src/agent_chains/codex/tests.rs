use super::*;
use crate::agent_chains::testing::{
    codex_access, codex_doc, codex_id, codex_key, codex_offer, codex_service, codex_sign, seen_calls, CODEX_A, CODEX_B,
    CODEX_TWIN, HOUR,
};

const OWNER: &str = "one";

fn no_secret(text: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(!text.contains(secret), "secret leaked");
    }
}

#[tokio::test]
async fn sealing_verifies_the_openai_signature_and_keeps_the_refresh_token_on_the_gateway() {
    let (service, calls, dir) = codex_service().await;
    let offer = codex_offer(CODEX_A, 200 * HOUR, "rt-a-1");
    let sealed = service.codex_seal(OWNER, "dev_a", offer.clone()).await.unwrap();
    assert_eq!(sealed["key"], codex_key(CODEX_A));
    assert_eq!(sealed["held"], false);
    assert_eq!(sealed["user_id"], CODEX_A.0);
    assert_eq!(sealed["access"]["access_token"], offer.access_token.as_str());
    assert_eq!(sealed["access"]["account_id"], CODEX_A.1);
    assert_eq!(seen_calls(&calls, "jwks").len(), 1, "the key set is fetched once and cached");

    let listed = service.codex_list(OWNER).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].state, "ok");
    assert_eq!(listed[0].who, Who::new(CODEX_A.0, CODEX_A.1).unwrap());
    let wire = serde_json::to_string(&listed).unwrap() + &sealed.to_string();
    no_secret(&wire, &["rt-a-1"]);

    for entry in walk(&dir) {
        let raw = std::fs::read(&entry).unwrap();
        let text = String::from_utf8_lossy(&raw);
        no_secret(&text, &["rt-a-1", &offer.access_token]);
    }
    let audit = std::fs::read_to_string(dir.join("agent-chains/audit.jsonl")).unwrap();
    assert!(audit.contains("\"sealed\""));
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[tokio::test]
async fn tokens_that_openai_did_not_sign_for_codex_are_refused() {
    let (service, _, _) = codex_service().await;
    let good = codex_offer(CODEX_A, 200 * HOUR, "rt-a-1");

    // Body swapped after signing: claims another person.
    let forged_body = codex_access(CODEX_B, 200 * HOUR, "x").split('.').nth(1).unwrap().to_string();
    let parts: Vec<&str> = good.access_token.split('.').collect();
    let forged = format!("{}.{}.{}", parts[0], forged_body, parts[2]);
    let offer = Offer { access_token: forged, ..good.clone() };
    assert_eq!(service.codex_seal(OWNER, "dev_a", offer).await.unwrap_err(), Error::Rejected);

    // Unsigned token.
    let unsigned = format!("eyJhbGciOiJub25lIn0.{}.", parts[1]);
    let offer = Offer { access_token: unsigned, ..good.clone() };
    assert!(service.codex_seal(OWNER, "dev_a", offer).await.is_err());

    // Signed, but issued to another OAuth client.
    let now = now_ms() / 1000;
    let other_client = codex_sign(&json!({"iss":"https://auth.openai.com","client_id":"app_other","exp":now + 3600 * 200,
        "https://api.openai.com/auth":{"chatgpt_user_id":CODEX_A.0,"chatgpt_account_id":CODEX_A.1},
        "https://api.openai.com/profile":{"email":CODEX_A.2}}));
    let offer = Offer { access_token: other_client, ..good.clone() };
    assert_eq!(service.codex_seal(OWNER, "dev_a", offer).await.unwrap_err(), Error::Rejected);

    // The id token belongs to someone else.
    let offer = Offer { id_token: codex_id(CODEX_B, "x"), ..good.clone() };
    assert_eq!(service.codex_seal(OWNER, "dev_a", offer).await.unwrap_err(), Error::Rejected);

    // Expired access token.
    let offer = Offer { access_token: codex_access(CODEX_A, 0, "old"), ..good.clone() };
    assert!(service.codex_seal(OWNER, "dev_a", offer).await.is_err());

    assert!(service.codex_list(OWNER).await.unwrap().is_empty());
    assert_eq!(service.codex_seal(OWNER, "dev_a", good).await.unwrap()["held"], false);
}

#[tokio::test]
async fn a_second_login_of_the_same_account_is_held_and_a_different_person_with_the_same_key_conflicts() {
    let (service, _, _) = codex_service().await;
    let first = codex_offer(CODEX_A, 200 * HOUR, "rt-a-1");
    service.codex_seal(OWNER, "dev_a", first.clone()).await.unwrap();

    let second = service.codex_seal(OWNER, "dev_b", codex_offer(CODEX_A, 230 * HOUR, "rt-a-other")).await.unwrap();
    assert_eq!(second["held"], true);
    assert_eq!(second["access"]["access_token"], first.access_token.as_str());
    assert_eq!(service.codex_chain_refresh(OWNER, &codex_key(CODEX_A)), "rt-a-1");

    let twin = service.codex_seal(OWNER, "dev_c", codex_offer(CODEX_TWIN, 200 * HOUR, "rt-twin")).await;
    assert_eq!(twin.unwrap_err(), Error::Conflict);
    assert_eq!(service.codex_chain_refresh(OWNER, &codex_key(CODEX_A)), "rt-a-1");

    // Another gateway account never sees this chain.
    assert!(service.codex_list("two").await.unwrap().is_empty());
}

#[tokio::test]
async fn the_gateway_rotates_due_chains_and_marks_refused_ones_for_relogin() {
    let (service, calls, _) = codex_service().await;
    service.codex_seal(OWNER, "dev_a", codex_offer(CODEX_A, 200 * HOUR, "rt-a-1")).await.unwrap();
    service.codex_seal(OWNER, "dev_a", codex_offer(CODEX_B, 200 * HOUR, "rt-dead-b")).await.unwrap();

    let (refreshed, notices, changed) = service.codex_refresh_due().await;
    assert_eq!((refreshed, notices.len(), changed.len()), (0, 0, 0), "nothing is due right after sealing");

    service.codex_age(OWNER, 48 * HOUR);
    let (refreshed, notices, changed) = service.codex_refresh_due().await;
    assert_eq!(refreshed, 1);
    assert_eq!(changed, vec![OWNER.to_string()]);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].key, codex_key(CODEX_B));
    no_secret(&format!("{}{}", notices[0].title, notices[0].body), &["rt-dead-b"]);

    let bodies = seen_calls(&calls, "token");
    assert!(bodies.iter().all(|b| b.contains(CLIENT_ID) && b.contains("\"grant_type\":\"refresh_token\"")));
    assert_eq!(service.codex_chain_refresh(OWNER, &codex_key(CODEX_A)), "rt-a-1+");

    let listed = service.codex_list(OWNER).await.unwrap();
    let a = listed.iter().find(|c| c.key == codex_key(CODEX_A)).unwrap();
    let b = listed.iter().find(|c| c.key == codex_key(CODEX_B)).unwrap();
    assert_eq!(a.state, "ok");
    assert!(a.access.as_ref().unwrap().expires_at > now_ms() + 200 * HOUR);
    assert_eq!(b.state, "reconnect_required");
    assert!(b.access.is_none());

    // A fresh login of the broken account replaces the dead chain.
    let again = service.codex_seal(OWNER, "dev_b", codex_offer(CODEX_B, 200 * HOUR, "rt-b-2")).await.unwrap();
    assert_eq!(again["held"], false);
    assert_eq!(service.codex_chain_refresh(OWNER, &codex_key(CODEX_B)), "rt-b-2");
}

#[tokio::test]
async fn transient_failures_wait_and_a_refresh_for_someone_else_is_not_handed_out() {
    let (service, calls, _) = codex_service().await;
    service.codex_seal(OWNER, "dev_a", codex_offer(CODEX_A, 200 * HOUR, "rt-busy-a")).await.unwrap();
    service.codex_age(OWNER, 48 * HOUR);
    let (refreshed, notices, _) = service.codex_refresh_due().await;
    assert_eq!((refreshed, notices.len()), (0, 0));
    let (refreshed, _, _) = service.codex_refresh_due().await;
    assert_eq!(refreshed, 0);
    assert_eq!(seen_calls(&calls, "token").len(), 1, "a transient failure rests before the next try");
    assert_eq!(service.codex_list(OWNER).await.unwrap()[0].state, "ok");
    // Under a day left and still failing: tell the person once, keep the chain.
    service.codex_age(OWNER, 20 * HOUR);
    let (_, notices, _) = service.codex_refresh_due().await;
    assert_eq!(notices.len(), 1);
    assert!(notices[0].title.contains("막혔어요"));
    service.codex_age(OWNER, 20 * HOUR);
    assert!(service.codex_refresh_due().await.1.is_empty(), "warned once until a refresh succeeds");
    assert_eq!(service.codex_list(OWNER).await.unwrap()[0].state, "ok");

    let (service, _, _) = codex_service().await;
    service.codex_seal(OWNER, "dev_a", codex_offer(CODEX_A, 200 * HOUR, "rt-swap-a")).await.unwrap();
    service.codex_age(OWNER, 48 * HOUR);
    let (_, notices, _) = service.codex_refresh_due().await;
    assert_eq!(notices.len(), 1);
    let listed = service.codex_list(OWNER).await.unwrap();
    assert_eq!(listed[0].state, "reconnect_required");
    assert!(listed[0].access.is_none());
}

#[test]
fn refusals_follow_the_openai_error_codes() {
    assert!(refused(401, &json!({"error":{"code":"invalid_refresh_token"}})));
    assert!(refused(400, &json!({"error":{"code":"refresh_token_reused"}})));
    assert!(refused(400, &json!({"error":"invalid_grant"})));
    assert!(!refused(400, &json!({"error":{"code":"invalid_request"}})));
    assert!(!refused(429, &json!({})));
    assert!(!refused(503, &Value::Null));
}

#[test]
fn device_documents_keep_an_empty_refresh_token_and_drop_this_logins_ownership() {
    let access = codex_access(CODEX_A, 200 * HOUR, "n");
    let doc = codex_doc(&access, &codex_id(CODEX_A, "n"), "rt-a-1");
    let mine = mine(&doc).unwrap();
    assert_eq!(mine.key, codex_key(CODEX_A));
    assert!(offer_of(&doc, now_ms()).is_some());
    assert!(offer_of(&codex_doc(&codex_access(CODEX_A, HOUR / 2, "n"), "id", "rt"), now_ms()).is_none(),
        "codex is about to refresh this one itself");

    let incoming = Access {
        access_token: codex_access(CODEX_A, 230 * HOUR, "m"),
        id_token: codex_id(CODEX_A, "m"),
        expires_at: now_ms() + 230 * HOUR,
        account_id: CODEX_A.1.into(),
    };
    let written = with_access(Some(&doc), &incoming, 0);
    assert_eq!(written["tokens"]["refresh_token"], "");
    assert_eq!(written["tokens"]["account_id"], CODEX_A.1);
    assert_eq!(written["tokens"]["access_token"], incoming.access_token.as_str());
    assert!(written["tokens"].get("login_owner_id").is_none());
    assert!(written["tokens"].get("oauth_provenance").is_none());
    assert_eq!(written["auth_mode"], "chatgpt");
    assert_eq!(written["last_refresh"], "1970-01-01T00:00:00Z");
    assert!(offer_of(&written, now_ms()).is_none());
    assert!(!wants_fill(Some(&doc), &incoming, now_ms()), "a slot with its own chain waits to be sealed");
    let older = Access { access_token: codex_access(CODEX_A, HOUR, "old"), expires_at: now_ms() + HOUR, ..incoming.clone() };
    assert!(wants_fill(Some(&with_access(Some(&doc), &older, 0)), &incoming, now_ms()));
    assert!(!wants_fill(Some(&with_access(Some(&doc), &incoming, 0)), &older, now_ms()), "never trade for an older token");
    assert!(!wants_fill(Some(&written), &incoming, now_ms()), "already the gateway token");
    assert!(!wants_fill(Some(&json!({"auth_mode":"apikey","OPENAI_API_KEY":"sk-fixture"})), &incoming, now_ms()));
    assert!(wants_fill(None, &incoming, now_ms()));
}

#[test]
fn last_refresh_is_rfc3339() {
    assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339(951_782_400_000), "2000-02-29T00:00:00Z");
    assert_eq!(rfc3339(1_796_083_199_000), "2026-11-30T23:59:59Z");
}

#[cfg(unix)]
#[test]
fn file_writes_compare_under_the_codex_lock_and_land_behind_symlinks() {
    let dir = crate::agent_chains::testing::state_dir();
    let real = dir.join("slot");
    std::fs::create_dir_all(&real).unwrap();
    let pane = dir.join("pane");
    std::fs::create_dir_all(&pane).unwrap();
    let path = real.join("auth.json");
    let first = json!({"tokens":{"refresh_token":"rt"}});
    std::fs::write(&path, first.to_string()).unwrap();
    std::os::unix::fs::symlink(&path, pane.join("auth.json")).unwrap();

    let next = json!({"tokens":{"refresh_token":""}});
    assert!(!write_file(&pane.join("auth.json"), Some(&next), &next), "stale expectation");
    assert!(write_file(&pane.join("auth.json"), Some(&first), &next));
    assert!(std::fs::symlink_metadata(pane.join("auth.json")).unwrap().file_type().is_symlink());
    let read: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(read, next);
    use std::os::unix::fs::PermissionsExt as _;
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(write_file(&dir.join("fresh/auth.json"), None, &next));
    assert!(!write_file(&dir.join("fresh/auth.json"), None, &next), "absent expectation no longer holds");
}

#[test]
fn slots_are_the_default_home_and_registered_codex_accounts() {
    let settings = json!({"codex_accounts":[{"id":"codex-1","label":"team"},{"id":"../escape","label":"x"}]});
    let slots = local_slots(&settings, Some(Path::new("/cfg")), Some(Path::new("/home/me")));
    let ids: Vec<_> = slots.iter().map(|s| (s.id.as_str(), s.path.to_string_lossy().into_owned())).collect();
    assert_eq!(ids, vec![
        ("", "/home/me/.codex/auth.json".to_string()),
        ("codex-1", "/cfg/codex-accounts/codex-1/auth.json".to_string()),
    ]);

    let home = crate::agent_chains::testing::state_dir();
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    for (config, kept) in [
        ("model = \"gpt-5\"\n", true),
        ("cli_auth_credentials_store = \"file\"\n", true),
        ("cli_auth_credentials_store = \"keyring\"\n", false),
        ("cli_auth_credentials_store='auto'\n", false),
        ("[profiles.x]\ncli_auth_credentials_store = \"keyring\"\n", true),
    ] {
        std::fs::write(home.join(".codex/config.toml"), config).unwrap();
        let slots = local_slots(&json!({}), None, Some(&home));
        assert_eq!(slots.iter().any(|s| s.id.is_empty()), kept, "{config}");
    }
}

#[test]
fn an_api_key_login_is_never_replaced() {
    let incoming = Access {
        access_token: codex_access(CODEX_A, 230 * HOUR, "m"),
        id_token: codex_id(CODEX_A, "m"),
        expires_at: now_ms() + 230 * HOUR,
        account_id: CODEX_A.1.into(),
    };
    for doc in [json!({"OPENAI_API_KEY":"sk-fixture"}), json!({"auth_mode":"apikey","OPENAI_API_KEY":"sk-fixture"}), json!({})] {
        assert!(!wants_fill(Some(&doc), &incoming, now_ms()), "{doc}");
    }
}
