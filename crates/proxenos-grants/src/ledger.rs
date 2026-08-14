// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The use-count ledger seam (ADR 0029 decision 9).
//!
//! A grant with a `use_count` is a budget, and spending it must be
//! exactly-once under concurrency. That is a property of the *storage*, not of
//! the verify path: the real implementation rides a single conditional UPDATE
//! whose `rows_affected` decides the winner, so no lock is held across an await
//! and no two callers can both observe the last use.
//!
//! Ledgers are **seat-local by construction**. A grant names the seat it is
//! valid on, so the decrement question never crosses a machine — no distributed
//! counter, no coordination, no consensus.

use async_trait::async_trait;

/// Why a ledger operation failed. Storage faults only: a *refused* spend is
/// `Ok(false)`, since exhausting a budget is an ordinary authorization outcome
/// rather than an error.
#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    /// The backing store failed. The verify path treats this as a denial —
    /// a budget that cannot be read cannot be known to have remaining uses.
    #[error("grant ledger backend error: {0}")]
    Backend(String),
}

/// The seat-local use-count ledger.
#[async_trait]
pub trait GrantLedger: Send + Sync {
    /// Atomically consume one use of `grant_id` against a budget of `limit`,
    /// returning whether this caller got it.
    ///
    /// Implementations MUST make the read-modify-write a single atomic step.
    /// The obvious decomposition — read remaining, compare, write back — lets N
    /// concurrent callers all observe the same last use and all proceed, which
    /// is precisely the property the ledger exists to provide.
    ///
    /// `now_unix` stamps the use for the accounting tail; it never decides the
    /// outcome, because the validity window was already checked before the
    /// ledger was consulted.
    ///
    /// `expires_at_unix` is the grant's expiry, stamped on the row as the
    /// **prune key only** — it likewise never decides the outcome. Expiry
    /// *enforcement* is the verify path's window check, upstream of the
    /// ledger; carrying the expiry here is what lets a durable ledger prune
    /// rows on the retention rule ("unexpired + an accounting tail") without
    /// coupling spend correctness to any other component having run first.
    async fn try_spend(
        &self,
        grant_id: &str,
        limit: u32,
        now_unix: u64,
        expires_at_unix: u64,
    ) -> Result<bool, LedgerError>;
}

/// An in-memory [`GrantLedger`] for hermetic tests.
///
/// Behind the `test-memory-ledger` feature and deliberately unavailable to
/// production: a memory ledger loses its counts on restart, which silently
/// re-arms every spent budget. ADR 0029 decision 9 names that a defect class
/// rather than an accepted limitation, so the type cannot be reached from a
/// shipped binary at all.
#[cfg(feature = "test-memory-ledger")]
#[derive(Default)]
pub struct MemoryLedger {
    // std::sync::Mutex, not tokio's: the lock is held across a HashMap lookup
    // and an integer bump, with no await inside — the workspace's standard
    // reasoning for the in-memory test doubles.
    spent: std::sync::Mutex<std::collections::HashMap<String, u32>>,
}

#[cfg(feature = "test-memory-ledger")]
impl MemoryLedger {
    /// A ledger with nothing spent.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many uses of `grant_id` have been spent.
    pub fn spent_count(&self, grant_id: &str) -> u32 {
        self.spent
            .lock()
            .expect("ledger mutex")
            .get(grant_id)
            .copied()
            .unwrap_or(0)
    }
}

#[cfg(feature = "test-memory-ledger")]
impl std::fmt::Debug for MemoryLedger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryLedger")
            .field("grants", &self.spent.lock().map(|m| m.len()).unwrap_or(0))
            .finish()
    }
}

#[cfg(feature = "test-memory-ledger")]
#[async_trait]
impl GrantLedger for MemoryLedger {
    async fn try_spend(
        &self,
        grant_id: &str,
        limit: u32,
        _now_unix: u64,
        _expires_at_unix: u64,
    ) -> Result<bool, LedgerError> {
        let mut spent = self.spent.lock().expect("ledger mutex");
        let used = spent.entry(grant_id.to_owned()).or_insert(0);
        if *used >= limit {
            return Ok(false);
        }
        *used += 1;
        Ok(true)
    }
}
