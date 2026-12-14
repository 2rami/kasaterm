use super::*;

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS relay_account_deletions (
        receipt_hash TEXT PRIMARY KEY,
        account TEXT UNIQUE,
        requested_at INTEGER NOT NULL,
        completed_at INTEGER,
        provider_revocations_unconfirmed INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
";

#[derive(Clone)]
pub struct Deletion {
    pub account: String,
    pub receipt_hash: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeletionStatus {
    Pending,
    Complete,
}

impl Db {
    pub fn begin_deletion(&self, deletion: &Deletion, now: u64) -> Result<bool> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let changed = conn.execute(
            "INSERT INTO relay_account_deletions (receipt_hash, account, requested_at) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
            params![deletion.receipt_hash, deletion.account, now],
        )?;
        Ok(changed == 1)
    }

    pub fn account_deletion_pending(&self, account: &str) -> Result<bool> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let mut query = conn.prepare_cached("SELECT 1 FROM relay_account_deletions WHERE account = ?1")?;
        Ok(query.exists([account])?)
    }

    pub fn pending_deletions(&self) -> Result<Vec<Deletion>> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let mut query = conn.prepare(
            "SELECT account, receipt_hash FROM relay_account_deletions WHERE account IS NOT NULL ORDER BY requested_at",
        )?;
        let rows = query.query_map([], |row| Ok(Deletion { account: row.get(0)?, receipt_hash: row.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn deletion_status(&self, receipt_hash: &str) -> Result<Option<DeletionStatus>> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let mut query = conn.prepare_cached("SELECT completed_at IS NOT NULL FROM relay_account_deletions WHERE receipt_hash = ?1")?;
        let status = query.query_row([receipt_hash], |row| row.get::<_, bool>(0)).optional()?;
        Ok(status.map(|done| if done { DeletionStatus::Complete } else { DeletionStatus::Pending }))
    }

    pub fn note_unconfirmed_revocations(&self, deletion: &Deletion, count: u32) -> Result<()> {
        let conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        conn.execute(
            "UPDATE relay_account_deletions
             SET provider_revocations_unconfirmed = provider_revocations_unconfirmed + ?1
             WHERE receipt_hash = ?2 AND account = ?3",
            params![count, deletion.receipt_hash, deletion.account],
        )?;
        Ok(())
    }

    pub fn finish_deletion(&self, deletion: &Deletion, now: u64) -> Result<()> {
        let mut conn = self.0.lock().map_err(|_| anyhow::anyhow!("relay database lock unavailable"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM relay_records WHERE section = 'accounts' AND collection = 'accounts' AND key = ?1",
            [&deletion.account],
        )?;
        super::recovery::remove_account(&tx, &deletion.account)?;
        let changed = tx.execute(
            "UPDATE relay_account_deletions SET account = NULL, completed_at = ?1 WHERE receipt_hash = ?2 AND account = ?3",
            params![now, deletion.receipt_hash, deletion.account],
        )?;
        ensure!(changed == 1, "account deletion request unavailable");
        tx.commit()?;
        Ok(())
    }
}
