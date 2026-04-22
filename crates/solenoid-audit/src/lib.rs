//! Hash-chained, tamper-evident audit log.
//!
//! This crate defines the [`AuditLog`] trait, the persistence-agnostic
//! [`AuditEntry`] / [`AuditEvent`] / [`AuditQuery`] / [`ChainVerification`]
//! types, and the single concrete implementation [`SqliteAuditLog`].
//!
//! The canonical byte serialization that turns an entry into a hash input
//! is documented in the [`hash`] module. It is permanent — changing it
//! would invalidate every existing chain, including the genesis row
//! pre-hashed into migration 0002. [`GENESIS_HASH`] is the SHA-256 of that
//! genesis row under the current format; the daemon refuses to start if
//! the stored genesis row does not match.

pub mod hash;
mod sqlite;

pub use sqlite::SqliteAuditLog;

use async_trait::async_trait;
use solenoid_types::{SandboxId, SessionId, TaskId, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

/// Canonical RFC 3339 timestamp stored in the genesis (sequence 0) row.
pub const GENESIS_TIMESTAMP: &str = "1970-01-01T00:00:00Z";

/// Canonical `event_kind` of the genesis row.
pub const GENESIS_EVENT_KIND: &str = "genesis";

/// SHA-256 of the genesis row under the canonical byte serialization in
/// [`hash`]. Mirrored by the hex literal in migration 0002
/// (`X'1b6b...c98b'`). If this constant and the migration literal diverge,
/// the daemon will panic on startup.
///
/// The accompanying unit test `genesis_hash_matches_computation` verifies
/// that `compute_entry_hash(&genesis_hash_input())` equals this constant,
/// so any change to the hash format fails CI before it can ship.
pub const GENESIS_HASH: [u8; 32] = [
    0x1b, 0x6b, 0xc2, 0x17, 0xc9, 0xba, 0x1c, 0xc1, 0x12, 0xcb, 0x50, 0xcb, 0x9f, 0x83, 0x66, 0xd8,
    0x4c, 0x7b, 0x54, 0xe8, 0xe8, 0x04, 0x6f, 0xc3, 0x53, 0xa4, 0x7f, 0xf2, 0xd9, 0x9b, 0xc9, 0x8b,
];

/// Build the [`hash::HashInput`] representing the genesis row.
pub fn genesis_hash_input() -> hash::HashInput<'static> {
    hash::HashInput {
        sequence: 0,
        timestamp: GENESIS_TIMESTAMP,
        event_kind: GENESIS_EVENT_KIND,
        actor_user: None,
        actor_session: None,
        actor_task: None,
        actor_sandbox: None,
        payload: &[],
        prev_hash: [0u8; 32],
    }
}

/// A persisted audit entry.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub id: Uuid,
    pub sequence: u64,
    pub timestamp: OffsetDateTime,
    pub event_kind: String,
    pub actor_user: Option<UserId>,
    pub actor_session: Option<SessionId>,
    pub actor_task: Option<TaskId>,
    pub actor_sandbox: Option<SandboxId>,
    pub payload: Vec<u8>,
}

/// An event to be appended. The log fills in `id`, `sequence`, `timestamp`,
/// `prev_hash`, and `entry_hash`.
#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub kind: String,
    pub actor_user: Option<UserId>,
    pub actor_session: Option<SessionId>,
    pub actor_task: Option<TaskId>,
    pub actor_sandbox: Option<SandboxId>,
    pub payload: Vec<u8>,
}

/// Filter criteria for [`AuditLog::query`]. Each field is AND-combined.
#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    pub since_sequence: Option<u64>,
    pub limit: Option<u32>,
    pub event_kind: Option<String>,
    pub actor_user: Option<UserId>,
    pub actor_session: Option<SessionId>,
    pub actor_task: Option<TaskId>,
    pub actor_sandbox: Option<SandboxId>,
}

/// Outcome of [`AuditLog::verify_chain`].
#[derive(Debug, Clone)]
pub struct ChainVerification {
    pub valid: bool,
    pub entries_checked: u64,
    pub first_invalid_sequence: Option<u64>,
}

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    /// Underlying SQLite / sqlx error.
    #[error("storage error: {0}")]
    Storage(#[from] sqlx::Error),
    /// A row's contents are inconsistent with the chain (malformed UUID,
    /// malformed timestamp, wrong-sized hash column, etc.).
    #[error("chain integrity violation at sequence {0}")]
    ChainBroken(u64),
}

/// Hash-chained, tamper-evident audit log.
#[async_trait]
pub trait AuditLog: Send + Sync {
    /// Append `event` to the log, computing the new entry's hash.
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError>;
    /// Query entries with the given filter.
    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError>;
    /// Walk the chain and confirm every entry's `prev_hash` and
    /// `entry_hash` are consistent. With `fast = true`, only the last
    /// 1000 entries are checked (plus the boundary entry before them).
    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use hash::compute_entry_hash;

    #[test]
    fn genesis_hash_matches_computation() {
        let computed = compute_entry_hash(&genesis_hash_input());
        assert_eq!(
            computed, GENESIS_HASH,
            "GENESIS_HASH is out of sync with the current compute_entry_hash output. \
             Either the hash format changed (update GENESIS_HASH *and* migration 0002's \
             entry_hash hex literal, in lockstep) or GENESIS_HASH is wrong. \
             Computed: {:02x?}",
            computed
        );
    }
}
