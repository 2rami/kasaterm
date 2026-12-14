//! Shared account identity, OAuth and sealed credentials for device clients and the gateway.

pub mod relay_auth;
#[cfg(feature = "relay-sqlite")]
pub mod relay_db;
pub mod sealed;
pub mod oauth_accounts;
pub mod connections;
pub mod approval_text;
