//! The pending SQLite record blocks authentication before any per-account store is removed.

use super::*;
use axum::http::Method;
use kasa_identity::relay_auth::{self, token_hash};
use kasa_identity::relay_db::{Deletion, DeletionStatus};
use serde::Deserialize;
use serde_json::json;
use std::sync::Weak;

const REQUEST_PATH: &str = "/relay/profile/delete";

#[derive(Default)]
pub(super) struct Work {
    accounts: Mutex<HashMap<String, Weak<tokio::sync::RwLock<()>>>>,
    wake: tokio::sync::Notify,
}

impl Work {
    pub(super) fn wake(&self) {
        self.wake.notify_one();
    }

    pub(super) fn account(&self, account: &str) -> Arc<tokio::sync::RwLock<()>> {
        let mut accounts = self.accounts.lock().unwrap();
        if let Some(lock) = accounts.get(account).and_then(Weak::upgrade) {
            return lock;
        }
        accounts.retain(|_, lock| lock.strong_count() != 0);
        let lock = Arc::new(tokio::sync::RwLock::new(()));
        accounts.insert(account.to_string(), Arc::downgrade(&lock));
        lock
    }
}

pub(super) fn routes() -> Router<Gate> {
    Router::new()
        .route(REQUEST_PATH, axum::routing::post(request))
        .route("/relay/profile/delete/status", get(status))
}

pub(super) async fn protect_writes(
    State(gate): State<Gate>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = request.uri().path();
    if gate.db.is_none() || matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        || !path.starts_with("/relay/") || path == REQUEST_PATH
    {
        return next.run(request).await;
    }
    let Some((_, device)) = gate.any_device_of(request.headers()) else {
        return next.run(request).await;
    };
    let lock = gate.deletions.account(&device.account);
    let _guard = lock.read().await;
    if gate.account_removal_pending(&device.account) {
        return json_err(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    next.run(request).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    confirm: bool,
    receipt: String,
    password: Option<String>,
}

fn valid_receipt(receipt: &str) -> bool {
    receipt.len() == 36 && uuid::Uuid::parse_str(receipt).is_ok_and(|id| id.get_version_num() == 4)
}

fn reply(status: DeletionStatus) -> axum::response::Response {
    let (code, status) = match status {
        DeletionStatus::Pending => (StatusCode::ACCEPTED, "pending"),
        DeletionStatus::Complete => (StatusCode::OK, "complete"),
    };
    (code, [(header::CACHE_CONTROL, "no-store")], axum::Json(json!({"ok":true,"status":status}))).into_response()
}

async fn request(State(gate): State<Gate>, req: axum::extract::Request) -> axum::response::Response {
    let Some(db) = &gate.db else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "deletion_unavailable");
    };
    let device = gate.device_of(req.headers());
    let ip = client_ip(&req);
    let Ok(body) = axum::body::to_bytes(req.into_body(), 8 * 1024).await else {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");
    };
    let Ok(input) = serde_json::from_slice::<Input>(&body) else {
        return json_err(StatusCode::BAD_REQUEST, "bad_request");
    };
    if !input.confirm || !valid_receipt(&input.receipt) {
        return json_err(StatusCode::BAD_REQUEST, "bad_request");
    }
    let receipt_hash = token_hash(&input.receipt);
    match db.deletion_status(&receipt_hash) {
        Ok(Some(known)) => return reply(known),
        Ok(None) => {}
        Err(_) => return json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
    let Some((id, device)) = device else { return json_err(StatusCode::UNAUTHORIZED, "unauthorized"); };
    let account = device.account;
    if gate.accounts.exists(&account) {
        let Some(password) = input.password.filter(|password| !password.is_empty() && password.len() <= 1024) else {
            return json_err(StatusCode::BAD_REQUEST, "password_required");
        };
        if gate.limiter.allow(&account, &ip).is_err() {
            return json_err(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
        }
        let accounts = gate.accounts.clone();
        let owner = account.clone();
        let verified = tokio::task::spawn_blocking(move || accounts.check(&owner, &password)).await.unwrap_or(false);
        gate.limiter.record(&account, verified);
        if !verified {
            return json_err(StatusCode::UNAUTHORIZED, "bad_credentials");
        }
    }
    let started = {
        let devices = gate.devices.lock().unwrap();
        if !devices.get(&id).is_some_and(|current| current.revoked_at.is_none() && current.token_hash == device.token_hash)
            || !gate.account_active(&account)
        {
            return json_err(StatusCode::UNAUTHORIZED, "unauthorized");
        }
        db.begin_deletion(&Deletion { receipt_hash, account: account.clone() }, now_secs())
    };
    match started {
        Ok(true) => {
            gate.kick_devices(&devices_of(&gate, &account));
            gate.deletions.wake.notify_one();
            reply(DeletionStatus::Pending)
        }
        Ok(false) => json_err(StatusCode::CONFLICT, "deletion_pending"),
        Err(_) => json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
}

async fn status(State(gate): State<Gate>, headers: axum::http::HeaderMap) -> axum::response::Response {
    let receipt = headers.get("x-kasa-deletion-receipt").and_then(|value| value.to_str().ok())
        .or_else(|| bearer(&headers));
    let Some(receipt) = receipt.filter(|receipt| valid_receipt(receipt)) else {
        return json_err(StatusCode::UNAUTHORIZED, "unauthorized");
    };
    let Some(db) = &gate.db else {
        return json_err(StatusCode::SERVICE_UNAVAILABLE, "deletion_unavailable");
    };
    match db.deletion_status(&token_hash(receipt)) {
        Ok(Some(state)) => reply(state),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "not_found"),
        Err(_) => json_err(StatusCode::SERVICE_UNAVAILABLE, "storage_unavailable"),
    }
}

impl Gate {
    pub(super) fn account_removal_pending(&self, account: &str) -> bool {
        self.db.as_ref().is_some_and(|db| !db.account_deletion_pending(account).is_ok_and(|pending| !pending))
    }

    pub(crate) fn spawn_account_deletions(&self) {
        let Some(db) = self.db.clone() else { return; };
        let gate = self.clone();
        tokio::spawn(async move {
            loop {
                match db.pending_deletions() {
                    Ok(pending) => for deletion in pending {
                        let lock = gate.deletions.account(&deletion.account);
                        let Ok(_guard) = lock.try_write() else { continue; };
                        if let Err(store) = gate.purge_account(&deletion).await {
                            eprintln!("[gateway] account deletion will retry: {store}");
                        }
                    },
                    Err(_) => eprintln!("[gateway] account deletion queue unavailable"),
                }
                tokio::select! {
                    _ = gate.deletions.wake.notified() => {}
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                }
            }
        });
    }

    async fn purge_account(&self, deletion: &Deletion) -> Result<(), &'static str> {
        let account = &deletion.account;
        let db = self.db.as_ref().ok_or("database")?;
        let devices = devices_of(self, account);
        self.kick_devices(&devices);

        self.approvals.remove_account(account, &devices).map_err(|_| "approvals")?;
        self.kasanet_ids.remove_devices(&devices).map_err(|_| "kasanet")?;
        self.roster.remove_account(account, &devices).map_err(|_| "roster")?;
        self.push_faces.remove_account(account).map_err(|_| "push_faces")?;
        self.usage.remove_account(account).map_err(|_| "usage")?;
        self.account_sync.remove_account(account).map_err(|_| "account_sync")?;
        self.login_vault.remove_account(account).map_err(|_| "login_vault")?;
        self.browser_sync.remove_account(account).map_err(|_| "browser_sync")?;

        if let Some(service) = &self.conversations {
            service.remove_account(account.clone()).await.map_err(|_| "conversation_archives")?;
        } else {
            self.require_missing(&["conversation-archives", account])?;
        }
        if let Some(service) = &self.shared_rooms {
            service.remove_account(account.clone()).await.map_err(|_| "shared_rooms")?;
        } else {
            self.require_missing(&["shared-rooms", "rooms"])?;
        }

        let sealed = format!("{account}.sealed");
        if let Some(service) = &self.workspace {
            service.remove_account(account).map_err(|_| "workspace_assistant")?;
        } else {
            self.require_missing(&["workspace-assistant", &sealed])?;
        }
        if let Some(service) = &self.agent_chains {
            service.remove_account(account).await.map_err(|_| "agent_chains")?;
        } else {
            self.require_missing(&["agent-chains", &sealed])?;
            self.require_missing(&["agent-chains", "codex", &sealed])?;
        }
        if let Some(service) = &self.connections {
            let count = service.remove_account(account, &devices).await.map_err(|_| "connections")?;
            db.note_unconfirmed_revocations(deletion, count).map_err(|_| "deletion_audit")?;
        } else {
            self.require_missing(&["connections", &sealed])?;
        }

        self.oauth.revoke_apple(account).await.map_err(|_| "apple")?;
        self.profiles.remove_account(account).map_err(|_| "profile")?;
        self.oauth.remove_account(account).map_err(|_| "oauth")?;
        self.admins.remove_account(account);
        self.agents.lock().unwrap().remove(account);
        self.change_devices(|devices| {
            devices.retain(|_, device| device.account != *account);
            Ok(())
        }).map_err(|_| "devices")?;
        self.export_kasanet_ids();
        db.finish_deletion(deletion, relay_auth::now_secs()).map_err(|_| "deletion_audit")?;
        Ok(())
    }

    fn require_missing(&self, path: &[&str]) -> Result<(), &'static str> {
        let Some(state) = &self.state_path else { return Ok(()); };
        let root = state.with_file_name(path[0]);
        let path = path[1..].iter().fold(root, |path, name| path.join(name));
        match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err("account_store_unavailable"),
        }
    }
}

fn devices_of(gate: &Gate, account: &str) -> Vec<String> {
    gate.devices.lock().unwrap().iter()
        .filter(|(_, device)| device.account == account)
        .map(|(id, _)| id.clone())
        .collect()
}

#[cfg(test)]
#[path = "gateway_deletion/tests.rs"]
mod tests;
