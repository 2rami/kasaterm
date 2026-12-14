use super::*;
use crate::relay_auth::PwHash;

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS relay_recovery_emails (
        account TEXT PRIMARY KEY,
        email TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS relay_recovery_tokens (
        digest TEXT PRIMARY KEY,
        account TEXT NOT NULL,
        purpose INTEGER NOT NULL,
        email TEXT NOT NULL,
        issued_at INTEGER NOT NULL,
        expires_at INTEGER NOT NULL,
        UNIQUE (account, purpose)
    ) WITHOUT ROWID;
";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RecoveryPurpose {
    VerifyEmail = 1,
    ResetPassword = 2,
}

impl Db {
    pub fn recovery_email(&self, account: &str) -> Result<Option<String>> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let mut query = conn.prepare_cached("SELECT email FROM relay_recovery_emails WHERE account = ?1")?;
        Ok(query.query_row([account], |row| row.get(0)).optional()?)
    }

    pub fn issue_recovery_token(
        &self,
        account: &str,
        purpose: RecoveryPurpose,
        email: &str,
        digest: &str,
        now: u64,
        lifetime: u64,
    ) -> Result<bool> {
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if password_account_value(&tx, account)?.is_none() || pending_deletion(&tx, account)? {
            return Ok(false);
        }
        if purpose == RecoveryPurpose::ResetPassword {
            let verified = tx.query_row("SELECT email FROM relay_recovery_emails WHERE account = ?1", [account], |row| row.get::<_, String>(0))
                .optional()?;
            if verified.as_deref() != Some(email) {
                return Ok(false);
            }
        }
        tx.execute("DELETE FROM relay_recovery_tokens WHERE expires_at <= ?1", [now])?;
        let changed = tx.execute(
            "INSERT INTO relay_recovery_tokens (digest, account, purpose, email, issued_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(account, purpose) DO UPDATE SET digest=excluded.digest, email=excluded.email,
                  issued_at=excluded.issued_at, expires_at=excluded.expires_at
             WHERE relay_recovery_tokens.issued_at <= ?7",
            params![digest, account, purpose as u32, email, now, now.saturating_add(lifetime), now.saturating_sub(60)],
        )?;
        tx.commit()?;
        Ok(changed == 1)
    }

    pub fn cancel_recovery_token(&self, digest: &str) -> Result<()> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        conn.execute("DELETE FROM relay_recovery_tokens WHERE digest = ?1", [digest])?;
        Ok(())
    }

    pub fn verify_recovery_email(&self, digest: &str, now: u64) -> Result<bool> {
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((account, email)) = live_token(&tx, digest, RecoveryPurpose::VerifyEmail, now)? else { return Ok(false); };
        if password_account_value(&tx, &account)?.is_none() || pending_deletion(&tx, &account)? {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO relay_recovery_emails (account, email) VALUES (?1, ?2)
             ON CONFLICT(account) DO UPDATE SET email=excluded.email",
            params![account, email],
        )?;
        clear_tokens(&tx, &account)?;
        tx.commit()?;
        Ok(true)
    }

    pub fn reset_account(&self, digest: &str, now: u64) -> Result<Option<String>> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        Ok(live_token(&conn, digest, RecoveryPurpose::ResetPassword, now)?.map(|(account, _)| account))
    }

    pub fn complete_password_reset(&self, digest: &str, account: &str, hash: PwHash, now: u64) -> Result<bool> {
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((owner, email)) = live_token(&tx, digest, RecoveryPurpose::ResetPassword, now)? else { return Ok(false); };
        if owner != account || pending_deletion(&tx, account)? {
            return Ok(false);
        }
        let verified = tx.query_row("SELECT email FROM relay_recovery_emails WHERE account = ?1", [account], |row| row.get::<_, String>(0))
            .optional()?;
        if verified.as_deref() != Some(email.as_str()) {
            return Ok(false);
        }
        let Some(mut credential) = password_account_value(&tx, account)? else { return Ok(false); };
        credential.pbkdf2_sha256 = hash;
        tx.execute(
            "UPDATE relay_records SET value=?1 WHERE section='accounts' AND collection='accounts' AND key=?2",
            params![serde_json::to_string(&credential)?, account],
        )?;
        tx.execute(
            "UPDATE relay_records SET value=json_set(value, '$.revoked_at', ?1)
             WHERE section='devices' AND collection='devices' AND json_extract(value,'$.account')=?2
               AND json_extract(value,'$.revoked_at') IS NULL",
            params![now, account],
        )?;
        clear_tokens(&tx, account)?;
        tx.commit()?;
        Ok(true)
    }
}

pub(super) fn clear_tokens(conn: &Connection, account: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM relay_recovery_tokens WHERE account = ?1", [account])?;
    Ok(())
}

pub(super) fn remove_account(conn: &Connection, account: &str) -> rusqlite::Result<()> {
    clear_tokens(conn, account)?;
    conn.execute("DELETE FROM relay_recovery_emails WHERE account = ?1", [account])?;
    Ok(())
}

fn pending_deletion(conn: &Connection, account: &str) -> rusqlite::Result<bool> {
    conn.prepare_cached("SELECT 1 FROM relay_account_deletions WHERE account=?1")?.exists([account])
}

fn password_account_value(conn: &Connection, account: &str) -> Result<Option<crate::relay_auth::Account>> {
    let raw: Option<String> = conn.prepare_cached(
        "SELECT value FROM relay_records WHERE section='accounts' AND collection='accounts' AND key=?1",
    )?.query_row([account], |row| row.get(0)).optional()?;
    let value: Option<crate::relay_auth::Account> = raw.map(|raw| serde_json::from_str(&raw)).transpose()
        .map_err(|_| anyhow::anyhow!("invalid password account record"))?;
    Ok(value.filter(|credential| !credential.disabled))
}

fn live_token(conn: &Connection, digest: &str, purpose: RecoveryPurpose, now: u64) -> rusqlite::Result<Option<(String, String)>> {
    conn.prepare_cached(
        "SELECT account, email FROM relay_recovery_tokens WHERE digest=?1 AND purpose=?2 AND expires_at>?3",
    )?.query_row(params![digest, purpose as u32, now], |row| Ok((row.get(0)?, row.get(1)?))).optional()
}
