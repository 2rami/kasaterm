//! SQLite storage for the relay account and device state.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

mod deletion;
mod recovery;

pub use deletion::{Deletion, DeletionStatus};
pub use recovery::RecoveryPurpose;

const SCHEMA_VERSION: i32 = 3;

#[derive(Clone, Copy)]
pub enum Section {
    Accounts,
    OAuth,
    Profiles,
    Devices,
}

impl Section {
    fn spec(self) -> (&'static str, &'static [&'static str], Option<u32>) {
        match self {
            Self::Accounts => ("accounts", &["accounts"], Some(1)),
            Self::OAuth => ("oauth", &["accounts", "identities", "labels", "profiles"], None),
            Self::Profiles => ("profiles", &["accounts"], None),
            Self::Devices => ("devices", &["slugs", "devices", "agent_accounts"], Some(2)),
        }
    }
}

#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

pub enum AvatarChange<'a> {
    Keep,
    Set(&'a [u8]),
    Remove,
}

pub type Avatars = Vec<(String, Vec<u8>)>;

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self(Arc::new(Mutex::new(open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?))))
    }

    /// The relay's live device and OAuth state has one in-process owner.
    pub fn lock_relay(path: &Path) -> Result<File> {
        let lock_path = path.with_extension("relay-lock");
        let lock = private_options().create(true).open(&lock_path)?;
        lock.try_lock().with_context(|| format!("relay lock {}", lock_path.display()))?;
        Ok(lock)
    }

    pub fn read<T: DeserializeOwned>(&self, section: Section) -> Result<T> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        serde_json::from_value(read_section(&conn, section)?)
            .map_err(|_| anyhow::anyhow!("invalid {} records", section.spec().0))
    }

    pub fn password_account(&self, key: &str) -> Result<Option<crate::relay_auth::Account>> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let raw: Option<String> = conn
            .prepare_cached("SELECT value FROM relay_records WHERE section = 'accounts' AND collection = 'accounts' AND key = ?1")?
            .query_row([key], |row| row.get(0)).optional()?;
        raw.map(|raw| serde_json::from_str(&raw)).transpose()
            .map_err(|_| anyhow::anyhow!("invalid password account record"))
    }

    pub fn write(&self, section: Section, value: &impl Serialize) -> Result<()> {
        let value = serde_json::to_value(value)?;
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        write_section(&tx, section, &value)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update<T: DeserializeOwned + Serialize>(
        &self,
        section: Section,
        change: impl FnOnce(&mut T) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let unavailable = |_| "storage_unavailable";
        let mut conn = self.0.lock().map_err(|_| "storage_unavailable")?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|_| "storage_unavailable")?;
        let prior = read_section(&tx, section).map_err(unavailable)?;
        let mut data = T::deserialize(&prior).map_err(|_| "storage_unavailable")?;
        change(&mut data)?;
        let data = serde_json::to_value(data).map_err(|_| "storage_unavailable")?;
        write_section(&tx, section, &data).map_err(unavailable)?;
        if matches!(section, Section::Accounts) {
            if let Some(accounts) = prior["accounts"].as_object() {
                for (key, account) in accounts {
                    let next = &data["accounts"][key];
                    if next.is_null() || account["pbkdf2_sha256"] != next["pbkdf2_sha256"] || next["disabled"] == true {
                        recovery::clear_tokens(&tx, key).map_err(|_| "storage_unavailable")?;
                    }
                }
            }
        }
        tx.commit().map_err(|_| "storage_unavailable")
    }

    pub fn avatar(&self, account: &str) -> Result<Option<Vec<u8>>> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let mut statement = conn.prepare_cached("SELECT body FROM relay_avatars WHERE account = ?1")?;
        Ok(statement.query_row([account], |row| row.get(0)).optional()?)
    }

    pub fn write_profile(&self, book: &impl Serialize, account: &str, avatar: AvatarChange<'_>) -> Result<()> {
        let book = serde_json::to_value(book)?;
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        write_section(&tx, Section::Profiles, &book)?;
        match avatar {
            AvatarChange::Keep => {}
            AvatarChange::Set(bytes) => put_avatar(&tx, account, bytes)?,
            AvatarChange::Remove => {
                tx.execute("DELETE FROM relay_avatars WHERE account = ?1", [account])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn export(&self, sections: &[Section]) -> Result<(Vec<Value>, Avatars)> {
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction()?;
        let pending = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM relay_account_deletions WHERE account IS NOT NULL)",
            [],
            |row| row.get::<_, bool>(0),
        )?;
        ensure!(!pending, "legacy export requires all account deletions to finish");
        let sections = sections.iter().map(|section| read_section(&tx, *section)).collect::<Result<_>>()?;
        let mut statement = tx.prepare("SELECT account, body FROM relay_avatars")?;
        let avatars = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok((sections, avatars))
    }

    pub fn import(path: &Path, sections: &[(Section, Value)], avatars: Avatars) -> Result<()> {
        publish_database(path, |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(
                "CREATE TABLE relay_records (
                   section TEXT NOT NULL,
                   collection TEXT NOT NULL,
                   key TEXT NOT NULL,
                   value TEXT NOT NULL CHECK (json_valid(value)),
                   PRIMARY KEY (section, collection, key)
                 ) WITHOUT ROWID;
                 CREATE TABLE relay_avatars (
                   account TEXT PRIMARY KEY,
                   body BLOB NOT NULL
                 ) WITHOUT ROWID;",
            )?;
            tx.execute_batch(deletion::SCHEMA)?;
            tx.execute_batch(recovery::SCHEMA)?;
            for (section, value) in sections {
                write_section(&tx, *section, value)?;
            }
            for (account, avatar) in avatars {
                put_avatar(&tx, &account, &avatar)?;
            }
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn backup(source: &Path, destination: &Path) -> Result<()> {
        let source = open(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        publish_database(destination, |destination| {
            let backup = rusqlite::backup::Backup::new(&source, destination)?;
            let started = std::time::Instant::now();
            loop {
                use rusqlite::backup::StepResult;
                match backup.step(256)? {
                    StepResult::Done => return Ok(()),
                    StepResult::Busy | StepResult::Locked => std::thread::sleep(Duration::from_millis(50)),
                    _ => {}
                }
                ensure!(started.elapsed() < Duration::from_secs(60), "database backup timed out");
            }
        })
    }

    pub fn check(path: &Path) -> Result<()> {
        integrity(&open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?)
    }
}

fn put_avatar(conn: &Connection, account: &str, body: &[u8]) -> Result<()> {
    conn.execute(
        "INSERT INTO relay_avatars(account,body) VALUES (?1,?2)
         ON CONFLICT(account) DO UPDATE SET body = excluded.body",
        params![account, body],
    )?;
    Ok(())
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    options
}

fn check_file(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).with_context(|| format!("open database {}", path.display()))?;
    ensure!(meta.is_file(), "relay database must be a regular file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(meta.permissions().mode() & 0o077 == 0, "relay database must have private permissions");
    }
    Ok(())
}

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    check_file(path)?;
    let mut conn = Connection::open_with_flags(path, flags)?;
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    ensure!((1..=SCHEMA_VERSION).contains(&version), "unsupported relay database version {version}");
    conn.busy_timeout(Duration::from_secs(3))?;
    if flags.contains(OpenFlags::SQLITE_OPEN_READ_WRITE) {
        conn.pragma_update(None, "secure_delete", true)?;
        if version < SCHEMA_VERSION {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(deletion::SCHEMA)?;
            tx.execute_batch(recovery::SCHEMA)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
    }
    Ok(conn)
}

fn integrity(conn: &Connection) -> Result<()> {
    let result: String = conn.pragma_query_value(None, "integrity_check", |row| row.get(0))?;
    ensure!(result == "ok", "relay database integrity check failed");
    Ok(())
}

fn publish_database(path: &Path, build: impl FnOnce(&mut Connection) -> Result<()>) -> Result<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    match fs::symlink_metadata(path) {
        Ok(_) => bail!("database already exists at {}", path.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let temporary = parent.join(format!(".relay-db-{}", uuid::Uuid::new_v4()));
    private_options().create_new(true).open(&temporary)?;
    let result = (|| -> Result<()> {
        let mut conn = Connection::open(&temporary)?;
        build(&mut conn)?;
        integrity(&conn)?;
        drop(conn);
        File::open(&temporary)?.sync_all()?;
        fs::hard_link(&temporary, path)?;
        #[cfg(unix)]
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    fs::remove_file(&temporary)?;
    result
}

fn read_section(conn: &Connection, section: Section) -> Result<Value> {
    let (name, collections, version) = section.spec();
    let mut statement = conn.prepare_cached(
        "SELECT key, value FROM relay_records WHERE section = ?1 AND collection = ?2",
    )?;
    let mut data = Map::new();
    if let Some(version) = version {
        data.insert("version".into(), version.into());
    }
    for collection in collections {
        let mut rows = statement.query(params![name, collection])?;
        let mut values = Map::new();
        while let Some(row) = rows.next()? {
            let value: String = row.get(1)?;
            values.insert(row.get(0)?, serde_json::from_str(&value)?);
        }
        data.insert((*collection).into(), Value::Object(values));
    }
    Ok(Value::Object(data))
}

fn write_section(conn: &Connection, section: Section, value: &Value) -> Result<()> {
    let (name, collections, _) = section.spec();
    let mut insert = conn.prepare_cached(
        "INSERT INTO relay_records(section,collection,key,value) VALUES (?1,?2,?3,?4)
         ON CONFLICT(section,collection,key) DO UPDATE SET value = excluded.value
         WHERE value <> excluded.value",
    )?;
    let mut remove = conn.prepare_cached(
        "DELETE FROM relay_records WHERE section = ?1 AND collection = ?2
         AND key NOT IN (SELECT key FROM json_each(?3))",
    )?;
    for collection in collections {
        let records = value.get(*collection).and_then(Value::as_object)
            .with_context(|| format!("invalid {name}.{collection} collection"))?;
        remove.execute(params![name, collection, serde_json::to_string(records)?])?;
        for (key, value) in records {
            insert.execute(params![name, collection, key, serde_json::to_string(value)?])?;
        }
    }
    Ok(())
}
