//! Offline import and rollback of account state. Online backups use SQLite's snapshot API.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use anyhow::{Context, Result, bail};
use kasa_identity::{
    oauth_accounts::OAuth,
    relay_auth::{self, AccountsFile},
    relay_db::{Db, Section},
};
use serde_json::{Value, json};

use crate::gateway::{normalize_legacy_state, profile};

pub const DB_NAME: &str = "relay.sqlite3";
const ACCOUNTS: &str = "relay-accounts.json";
const OAUTH: &str = "relay-oauth-identities.json";
const PROFILES: &str = "relay-profiles.json";
const STATE: &str = "relay-state.json";
const AVATARS: &str = "relay-avatars";

const LEGACY: [(Section, &str); 4] = [
    (Section::Accounts, ACCOUNTS),
    (Section::OAuth, OAUTH),
    (Section::Profiles, PROFILES),
    (Section::Devices, STATE),
];

pub fn ensure_legacy_mode(state: Option<&Path>) -> Result<()> {
    if let Some(path) = state {
        match fs::symlink_metadata(path.with_file_name(DB_NAME)) {
            Ok(_) => bail!("SQLite database exists alongside the state file. Select it with --database."),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn read_legacy(path: &Path, missing: &str) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(raw) => Ok(raw),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(missing.into()),
        Err(error) => Err(error).with_context(|| format!("read {}", path.display())),
    }
}

fn decode<T: serde::de::DeserializeOwned>(raw: &str, file: &str) -> Result<T> {
    // serde errors can include the rejected value, including credential hashes.
    serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("invalid legacy {file}"))
}

pub fn import(directory: &Path, database: &Path) -> Result<()> {
    anyhow::ensure!(directory.is_dir(), "legacy directory does not exist");
    let accounts: AccountsFile = decode(&read_legacy(&directory.join(ACCOUNTS), "{}")?, ACCOUNTS)?;
    let oauth = OAuth::normalize_legacy_book(decode(&read_legacy(&directory.join(OAUTH), "{}")?, OAUTH)?)
        .map_err(|_| anyhow::anyhow!("invalid legacy {OAUTH}"))?;
    let (profiles, avatars) = profile::import_legacy(
        decode(&read_legacy(&directory.join(PROFILES), "{}")?, PROFILES)?,
        &directory.join(AVATARS),
    ).map_err(|_| anyhow::anyhow!("invalid legacy {PROFILES} or its referenced avatars"))?;
    let state = normalize_legacy_state(&read_legacy(
        &directory.join(STATE),
        r#"{"version":2,"slugs":{}}"#,
    )?).map_err(|_| anyhow::anyhow!("invalid legacy {STATE}"))?;
    let documents = [
        (Section::Accounts, json!(accounts)),
        (Section::OAuth, oauth),
        (Section::Profiles, profiles),
        (Section::Devices, state),
    ];
    Db::import(database, &documents, avatars)
}

pub fn export(database: &Path, directory: &Path) -> Result<()> {
    let (documents, avatars) = Db::open(database)?.export(&LEGACY.map(|(section, _)| section))?;
    private_dir(directory)?;
    for ((_, filename), document) in LEGACY.into_iter().zip(documents) {
        relay_auth::write_private(&directory.join(filename), &serde_json::to_string_pretty::<Value>(&document)?)?;
    }
    let avatar_dir = directory.join(AVATARS);
    private_dir(&avatar_dir)?;
    for (account, bytes) in avatars {
        profile::write_private_bytes(&profile::avatar_path(&avatar_dir, &account), &bytes)?;
    }
    #[cfg(unix)]
    {
        fs::File::open(avatar_dir)?.sync_all()?;
        fs::File::open(directory)?.sync_all()?;
    }
    Ok(())
}

fn private_dir(path: &Path) -> io::Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(path)
}
