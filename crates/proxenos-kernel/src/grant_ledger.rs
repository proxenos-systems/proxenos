// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The store-backed [`GrantLedger`]: migration 0007's `grant_use_ledger`
//! table behind the ADR 0029 decision-9 seam.
//!
//! A grant with a `use_count` is a budget, and this type is what makes
//! spending it exactly-once under concurrency AND durable across a daemon
//! restart: the spend is a single conditional upsert whose `rows_affected`
//! decides the winner, and the count lives in `<state_dir>/state.db` — a
//! memory ledger re-arms every spent budget on restart, which decision 9
//! names a defect class rather than an accepted limitation.
//!
//! The row stores `spent`, never remaining: the limit arrives per-call from
//! the verified grant record, and a stored copy must never outrank the
//! signed one.

use async_trait::async_trait;
use proxenos_grants::{GrantLedger, LedgerError};
use sqlx::SqlitePool;
use std::time::Duration;

/// How long a row outlives its grant's expiry before [`SqliteGrantLedger::prune_expired`]
/// may remove it — the incident-review window ("rows live while the grant is
/// unexpired plus an accounting tail"). 30 days; becomes a config knob only
/// if ever asked for.
pub const GRANT_LEDGER_ACCOUNTING_TAIL_SECS: u64 = 30 * 24 * 60 * 60;

// Upper bound on a single spend's database round trip. Sits strictly ABOVE
// sqlx's 5 s default busy_timeout (Store::open does not override it) so lock
// contention surfaces as its own SQLite error rather than being masked by
// this bound. A timeout that fires after SQLite committed burns a use nobody
// observed — the fail-closed direction the verify path already accepts.
const SPEND_TIMEOUT: Duration = Duration::from_secs(10);

// The whole spend in one statement: the INSERT arm claims the first use of a
// lazily-created row; the conflict arm's WHERE admits the increment only
// while spent has not reached the limit, so `rows_affected` IS the verdict.
// No BEGIN IMMEDIATE — that idiom is for multi-statement writes.
// `first_used_unix` is deliberately absent from the UPDATE set; the expiry
// stamp refreshes so a re-issued grant with a longer life keeps its prune
// key honest.
const SPEND_SQL: &str = "\
INSERT INTO grant_use_ledger (grant_id, spent, expires_at_unix, first_used_unix, last_used_unix)
VALUES (?1, 1, ?2, ?3, ?3)
ON CONFLICT(grant_id) DO UPDATE SET
    spent = spent + 1, last_used_unix = excluded.last_used_unix,
    expires_at_unix = excluded.expires_at_unix
WHERE grant_use_ledger.spent < ?4";

/// The durable, seat-local [`GrantLedger`] over the store's SQLite pool.
///
/// Constructed from a cloned pool (the `SqliteAuditLog` idiom) rather than a
/// `Store`; migration 0007 has already created the table by the time any
/// pool exists. Wired ahead of its consumer — the daemon's enforcement path
/// gains the `Kernel` field in a later chunk.
#[derive(Debug)]
pub struct SqliteGrantLedger {
    pool: SqlitePool,
}

impl SqliteGrantLedger {
    /// A ledger over `pool` (clone of the store's pool).
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Delete rows whose grant expired more than
    /// [`GRANT_LEDGER_ACCOUNTING_TAIL_SECS`] ago, returning how many were
    /// removed.
    ///
    /// Deliberately an inherent method, NOT part of [`GrantLedger`]: the
    /// trait is the verify seam and verify never prunes. Keying the delete
    /// on *expiry* is what keeps pruning sound — a last-use key would delete
    /// the row of a still-valid partially-spent grant and re-arm its budget
    /// (the decision-9 defect class). Unbounded (no timeout): this runs on a
    /// sweep, never on the verify path.
    pub async fn prune_expired(&self, now_unix: u64) -> Result<u64, LedgerError> {
        let cutoff = to_i64(now_unix.saturating_sub(GRANT_LEDGER_ACCOUNTING_TAIL_SECS))?;
        let outcome = sqlx::query("DELETE FROM grant_use_ledger WHERE expires_at_unix <= ?1")
            .bind(cutoff)
            .execute(&self.pool)
            .await
            .map_err(|e| LedgerError::Backend(e.to_string()))?;
        Ok(outcome.rows_affected())
    }
}

#[async_trait]
impl GrantLedger for SqliteGrantLedger {
    async fn try_spend(
        &self,
        grant_id: &str,
        limit: u32,
        now_unix: u64,
        expires_at_unix: u64,
    ) -> Result<bool, LedgerError> {
        // The INSERT arm would otherwise grant the FIRST spend on a zero
        // budget (the conflict WHERE only guards increments). The grant
        // format refuses `use_count = Some(0)` upstream, but a security
        // counter doesn't inherit a parse invariant.
        if limit == 0 {
            return Ok(false);
        }
        let spend = sqlx::query(SPEND_SQL)
            .bind(grant_id)
            .bind(to_i64(expires_at_unix)?)
            .bind(to_i64(now_unix)?)
            .bind(i64::from(limit))
            .execute(&self.pool);
        let outcome = tokio::time::timeout(SPEND_TIMEOUT, spend)
            .await
            .map_err(|_| {
                LedgerError::Backend(format!(
                    "spend timed out after {}s",
                    SPEND_TIMEOUT.as_secs()
                ))
            })?
            .map_err(|e| LedgerError::Backend(e.to_string()))?;
        Ok(outcome.rows_affected() == 1)
    }
}

// SQLite stores INTEGER as i64; a timestamp past i64::MAX is a caller bug
// surfaced as a backend fault (verify maps it to a denial), never a wrap.
fn to_i64(v: u64) -> Result<i64, LedgerError> {
    i64::try_from(v).map_err(|_| LedgerError::Backend(format!("value out of i64 range: {v}")))
}
