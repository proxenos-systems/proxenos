// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Canonical byte serialization and SHA-256 hashing for audit entries.
//!
//! # Byte layout
//!
//! The canonical serialization of a [`HashInput`] is produced by
//! concatenating the fields below in order. The SHA-256 of this byte
//! string is the entry's `entry_hash`.
//!
//! ```text
//! sequence         u64 big-endian             8 bytes
//! timestamp_len    u32 big-endian             4 bytes
//! timestamp        UTF-8 bytes                timestamp_len bytes
//! event_kind_len   u32 big-endian             4 bytes
//! event_kind       UTF-8 bytes                event_kind_len bytes
//! actor_user       0x00 | 0x01 + [u8; 16]     1 or 17 bytes
//! actor_session    0x00 | 0x01 + [u8; 16]     1 or 17 bytes
//! actor_task       0x00 | 0x01 + [u8; 16]     1 or 17 bytes
//! actor_sandbox    0x00 | 0x01 + [u8; 16]     1 or 17 bytes
//! payload_len      u32 big-endian             4 bytes
//! payload          raw bytes                  payload_len bytes
//! prev_hash        [u8; 32]                   32 bytes
//! ```
//!
//! Actor fields use a presence byte: `0x00` = absent (UUID bytes omitted),
//! `0x01` = present (followed by the 16 raw UUID bytes). `prev_hash` has no
//! length prefix because it is always exactly 32 bytes.
//!
//! # Stability
//!
//! This layout is **load-bearing and permanent**. Any change invalidates
//! every existing chain — including the genesis row embedded as a hex
//! literal in migration `0002_audit_log.sql`. If a newer format is ever
//! required, introduce a second table (for example `audit_entries_v2`)
//! rather than editing this function.
//!
//! The `timestamp` bytes committed to the hash MUST equal the UTF-8 bytes
//! stored in the `timestamp` column of `audit_entries`. The canonical
//! producer is `OffsetDateTime::now_utc().format(&Rfc3339)`, which emits
//! the `Z` suffix (e.g. `1970-01-01T00:00:00Z`). A `debug_assert_eq!` in
//! the append path round-trips this value as a formatter-drift trap.

use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Fields that participate in the audit hash, in canonical order.
///
/// See the module-level docs for the exact byte layout.
#[derive(Debug, Clone)]
pub struct HashInput<'a> {
    /// Monotonic sequence number. Genesis row is 0.
    pub sequence: u64,
    /// RFC 3339 UTC timestamp, `Z`-suffixed form.
    pub timestamp: &'a str,
    /// Event kind string (e.g. `"session.opened"`).
    pub event_kind: &'a str,
    /// Optional user actor.
    pub actor_user: Option<UserId>,
    /// Optional session actor.
    pub actor_session: Option<SessionId>,
    /// Optional task actor (forward-declared; Phase 5).
    pub actor_task: Option<TaskId>,
    /// Optional sandbox actor (forward-declared; Phase 4).
    pub actor_sandbox: Option<SandboxId>,
    /// Event-specific payload bytes (protobuf-encoded at the caller).
    pub payload: &'a [u8],
    /// The previous entry's `entry_hash`, or all zeros for the genesis row.
    pub prev_hash: [u8; 32],
}

/// Compute the canonical SHA-256 over `input`.
///
/// See the module-level docs for the authoritative byte layout.
pub fn compute_entry_hash(input: &HashInput<'_>) -> [u8; 32] {
    let mut h = Sha256::new();

    h.update(input.sequence.to_be_bytes());

    let ts = input.timestamp.as_bytes();
    h.update((ts.len() as u32).to_be_bytes());
    h.update(ts);

    let kind = input.event_kind.as_bytes();
    h.update((kind.len() as u32).to_be_bytes());
    h.update(kind);

    write_actor(&mut h, input.actor_user.map(|id| id.0));
    write_actor(&mut h, input.actor_session.map(|id| id.0));
    write_actor(&mut h, input.actor_task.map(|id| id.0));
    write_actor(&mut h, input.actor_sandbox.map(|id| id.0));

    h.update((input.payload.len() as u32).to_be_bytes());
    h.update(input.payload);

    h.update(input.prev_hash);

    h.finalize().into()
}

fn write_actor(h: &mut Sha256, id: Option<Uuid>) {
    match id {
        None => h.update([0x00]),
        Some(uuid) => {
            h.update([0x01]);
            h.update(uuid.as_bytes());
        }
    }
}
