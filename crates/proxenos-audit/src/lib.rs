// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Hash-chained, tamper-evident audit log.
//!
//! This crate defines the [`AuditLog`] trait, the persistence-agnostic
//! [`AuditEntry`] / [`AuditEvent`] / [`AuditQuery`] / [`ChainVerification`]
//! types, and the single concrete implementation [`SqliteAuditLog`].
//!
//! The canonical byte serialization that turns an entry into a hash input
//! is documented in the [`hash`] module. It is permanent — changing it
//! would invalidate every existing chain, including the genesis row
//! pre-hashed into `0001_initial.sql`. [`GENESIS_HASH`] is the SHA-256 of that
//! genesis row under the current format; the daemon refuses to start if
//! the stored genesis row does not match.
//!
//! Chain verification checks persisted entries, not completeness of event
//! emission. An append that fails before persistence need not leave a sequence
//! gap. Callers choose whether an append error aborts their operation (propagate
//! [`AuditLog::append`]'s error) or is only reported to operational logs
//! ([`AuditLogExt::append_or_log`]). Neither a valid chain nor an operational
//! error log establishes a complete record of actions and outcomes.

#![deny(missing_docs)]

pub mod hash;
mod sqlite;

pub use sqlite::SqliteAuditLog;

use async_trait::async_trait;
use proxenos_types::{SandboxId, SessionId, TaskId, UserId};
use time::OffsetDateTime;
use uuid::Uuid;

/// Canonical RFC 3339 timestamp stored in the genesis (sequence 0) row.
pub const GENESIS_TIMESTAMP: &str = "1970-01-01T00:00:00Z";

/// Canonical `event_kind` of the genesis row.
pub const GENESIS_EVENT_KIND: &str = "genesis";

/// SHA-256 of the genesis row under the canonical byte serialization in
/// [`hash`]. Mirrored by the hex literal in `0001_initial.sql`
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
    /// Row identifier (UUID v7, time-ordered).
    pub id: Uuid,
    /// Monotonic sequence assigned at append time. Genesis is 0.
    pub sequence: u64,
    /// RFC 3339 UTC timestamp; the same UTF-8 bytes are committed to the
    /// hash input — see [`hash`].
    pub timestamp: OffsetDateTime,
    /// Free-form event kind string (e.g. `"session.opened"`); for kinds
    /// in [`REGISTERED_AUDIT_KINDS`], `payload` decodes as the
    /// corresponding [`AuditPayload`] type.
    pub event_kind: String,
    /// User responsible for the event, when applicable.
    pub actor_user: Option<UserId>,
    /// Session in which the event occurred, when applicable.
    pub actor_session: Option<SessionId>,
    /// Task that produced the event (forward-declared; Phase 5).
    pub actor_task: Option<TaskId>,
    /// Sandbox the actor was running in (forward-declared; Phase 4).
    pub actor_sandbox: Option<SandboxId>,
    /// Event-specific payload bytes; typically protobuf-encoded.
    pub payload: Vec<u8>,
}

/// An event to be appended. The log fills in `id`, `sequence`, `timestamp`,
/// `prev_hash`, and `entry_hash`.
#[derive(Debug, Clone)]
pub struct AuditEvent {
    /// Event kind string. Use [`build_event`] to derive this from the
    /// payload type's [`AuditPayload::KIND`] and avoid drift.
    pub kind: String,
    /// User responsible for the event, when applicable.
    pub actor_user: Option<UserId>,
    /// Session in which the event occurred, when applicable.
    pub actor_session: Option<SessionId>,
    /// Task that produced the event (forward-declared; Phase 5).
    pub actor_task: Option<TaskId>,
    /// Sandbox the actor was running in (forward-declared; Phase 4).
    pub actor_sandbox: Option<SandboxId>,
    /// Event-specific payload bytes; typically protobuf-encoded.
    pub payload: Vec<u8>,
}

/// Filter criteria for [`AuditLog::query`]. Each field is AND-combined.
#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    /// Return entries with `sequence > since_sequence`. `None` means no
    /// lower bound.
    pub since_sequence: Option<u64>,
    /// Cap on the number of entries returned. Implementations may also
    /// apply a server-side ceiling.
    pub limit: Option<u32>,
    /// Restrict to entries with this `event_kind`. `None` means any.
    pub event_kind: Option<String>,
    /// Restrict to entries attributed to this user.
    pub actor_user: Option<UserId>,
    /// Restrict to entries attributed to this session.
    pub actor_session: Option<SessionId>,
    /// Restrict to entries attributed to this task.
    pub actor_task: Option<TaskId>,
    /// Restrict to entries attributed to this sandbox.
    pub actor_sandbox: Option<SandboxId>,
}

/// The most that an entry takes on the wire beside its kind and its payload: the ids,
/// the sequence, the time, the actors, and the tags and lengths around them. The
/// kernel, which builds the wire form, checks it.
pub const ENTRY_FRAME_BYTES: usize = 320;

/// The first part of a query's entries, as much as one answer holds.
#[derive(Debug, Clone, Default)]
pub struct AuditPage {
    /// The entries, in order.
    pub rows: Vec<AuditPageRow>,
    /// Whether matching entries stand after the last row, as of the same read.
    pub more: bool,
}

/// One entry of an [`AuditPage`].
#[derive(Debug, Clone)]
pub struct AuditPageRow {
    /// The entry as it is in the log, except for a payload that was left out.
    pub entry: AuditEntry,
    /// The payload's size, when it alone is too large for one answer. The entry's
    /// payload is empty then.
    pub payload_bytes_left_out: Option<u64>,
}

/// Fills an [`AuditPage`] up to its two bounds.
struct PageCut {
    page: AuditPage,
    max_rows: usize,
    bytes_left: usize,
    max_bytes: usize,
}

impl PageCut {
    fn new(max_rows: u32, max_bytes: usize) -> Self {
        Self {
            page: AuditPage::default(),
            max_rows: max_rows as usize,
            bytes_left: max_bytes,
            max_bytes,
        }
    }

    /// Take the next entry. `false`: the page is full, and this entry is not in it.
    /// An entry that would not fit an empty page either comes without its payload, so
    /// a reader always gets past it.
    fn take(&mut self, mut entry: AuditEntry) -> bool {
        let mut size = ENTRY_FRAME_BYTES + entry.event_kind.len() + entry.payload.len();
        let mut left_out = None;
        if size > self.max_bytes {
            size -= entry.payload.len();
            left_out = Some(entry.payload.len() as u64);
            entry.payload = Vec::new();
        }
        if self.page.rows.len() == self.max_rows || size > self.bytes_left {
            self.page.more = true;
            return false;
        }
        self.bytes_left -= size;
        self.page.rows.push(AuditPageRow {
            entry,
            payload_bytes_left_out: left_out,
        });
        true
    }
}

/// Outcome of [`AuditLog::verify_chain`].
#[derive(Debug, Clone)]
pub struct ChainVerification {
    /// `true` iff every entry walked has a hash consistent with its
    /// stored `prev_hash` and the canonical byte layout.
    pub valid: bool,
    /// Number of entries actually walked. With `fast = true`, this is
    /// bounded by the fast-start window.
    pub entries_checked: u64,
    /// Sequence of the first entry that failed verification, or `None`
    /// when the chain is intact.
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
    /// The event's kind is in [`RETIRED_KINDS`]: `append` refused it before
    /// writing, so the chain and its sequence numbers are unchanged. Only a
    /// bug in our own code builds such an event.
    #[error("audit kind {0} is retired; no new row may carry it")]
    RetiredKind(String),
}

/// Hash-chained, tamper-evident audit log.
#[async_trait]
pub trait AuditLog: Send + Sync {
    /// Append `event` to the log, computing the new entry's hash.
    /// [`SqliteAuditLog`] refuses an event whose kind is in [`RETIRED_KINDS`]
    /// with [`AuditError::RetiredKind`] and writes nothing; an implementor
    /// that stores rows must do the same. A test fake that implements
    /// `AuditLog` without the log behind it does not refuse.
    async fn append(&self, event: AuditEvent) -> Result<AuditEntry, AuditError>;
    /// Query entries with the given filter.
    async fn query(&self, filter: AuditQuery) -> Result<Vec<AuditEntry>, AuditError>;
    /// The first entries of `filter`, at most its `limit` (none: every one) and at most
    /// `max_bytes` on the wire, each counted with [`ENTRY_FRAME_BYTES`].
    /// [`SqliteAuditLog`] takes no entry after the first that does not fit; SQLx may have
    /// fetched some more rows by then. This default, for a test fake, asks its `query`
    /// for all of them first.
    async fn query_page(
        &self,
        filter: AuditQuery,
        max_bytes: usize,
    ) -> Result<AuditPage, AuditError> {
        let mut cut = PageCut::new(filter.limit.unwrap_or(u32::MAX), max_bytes);
        let one_more = AuditQuery {
            limit: filter.limit.map(|limit| limit.saturating_add(1)),
            ..filter
        };
        for entry in self.query(one_more).await? {
            if !cut.take(entry) {
                break;
            }
        }
        Ok(cut.page)
    }
    /// Walk the chain and confirm every entry's `prev_hash` and
    /// `entry_hash` are consistent. With `fast = true`, only the last
    /// 1000 entries are checked (plus the boundary entry before them).
    async fn verify_chain(&self, fast: bool) -> Result<ChainVerification, AuditError>;
}

/// Best-effort append for emission sites that must proceed whether or not
/// the audit write lands. The append is awaited; failures are logged at
/// ERROR (with the event kind) but are not returned to the caller. This
/// preserves the caller's existing allow/deny decision, not audit completeness:
/// a failed append need not leave a sequence gap or a durable loss marker.
/// Fail-closed paths — where an append failure must abort the operation —
/// keep calling [`AuditLog::append`] and propagating its error.
#[async_trait]
pub trait AuditLogExt: AuditLog {
    /// Append `event`, logging (rather than returning) any failure.
    async fn append_or_log(&self, event: AuditEvent) {
        let kind = event.kind.clone();
        match self.append(event).await {
            Ok(_) => {}
            Err(AuditError::RetiredKind(_)) => tracing::error!(
                kind = %kind,
                "audit append REFUSED: the kind is retired (a code bug); no row written"
            ),
            Err(e) => {
                tracing::error!(error = %e, kind = %kind, "audit append FAILED; record lost");
            }
        }
    }
}

// Blanket impl: coherence forbids any other impl, so no implementor can
// override (and weaken) the loss-logging policy. A caller that must know
// whether its row landed calls `append` itself and logs the failure with its
// own text (`proxenos-daemon`'s `grants::install::audit_rejection`).
impl<T: AuditLog + ?Sized> AuditLogExt for T {}

/// Binding between an audit event kind string and its canonical
/// protobuf payload type.
///
/// Each kind that can appear in `audit_entries.event_kind` must have
/// exactly one `AuditPayload` impl: the type that a consumer should
/// `prost::Message::decode` the row's payload bytes as. The `// AUDITED:
/// kind = "..."` marker in `proto/audit_events.proto` is the other half
/// of the registration; the test
/// `proto_audited_markers_match_registered_kinds` asserts the two lists
/// agree, so drifting one out of sync fails CI before it ships.
pub trait AuditPayload: prost::Message {
    /// The `event_kind` string used for entries carrying this payload.
    const KIND: &'static str;
}

impl AuditPayload for proxenos_proto::audit::SessionOpenedPayload {
    const KIND: &'static str = "session.opened";
}

impl AuditPayload for proxenos_proto::audit::SessionClosedPayload {
    const KIND: &'static str = "session.closed";
}

impl AuditPayload for proxenos_proto::audit::SessionExpiredPayload {
    const KIND: &'static str = "session.expired";
}

impl AuditPayload for proxenos_proto::audit::UserCreatedPayload {
    const KIND: &'static str = "user.created";
}

impl AuditPayload for proxenos_proto::audit::CapabilityIssuedPayload {
    const KIND: &'static str = "capability.issued";
}

impl AuditPayload for proxenos_proto::audit::CapabilityAttenuatedPayload {
    const KIND: &'static str = "capability.attenuated";
}

impl AuditPayload for proxenos_proto::audit::CapabilityRevokedPayload {
    const KIND: &'static str = "capability.revoked";
}

impl AuditPayload for proxenos_proto::audit::CapabilityCheckedPayload {
    const KIND: &'static str = "capability.checked";
}

impl AuditPayload for proxenos_proto::audit::CapabilityDeniedPayload {
    const KIND: &'static str = "capability.denied";
}

impl AuditPayload for proxenos_proto::audit::CredentialEnrolledPayload {
    const KIND: &'static str = "credential.enrolled";
}

impl AuditPayload for proxenos_proto::audit::CredentialRotatedPayload {
    const KIND: &'static str = "credential.rotated";
}

impl AuditPayload for proxenos_proto::audit::CredentialRevokedPayload {
    const KIND: &'static str = "credential.revoked";
}

impl AuditPayload for proxenos_proto::audit::HandleIssuedPayload {
    const KIND: &'static str = "handle.issued";
}

impl AuditPayload for proxenos_proto::audit::HandleRevokedPayload {
    const KIND: &'static str = "handle.revoked";
}

impl AuditPayload for proxenos_proto::audit::HandleUsedPayload {
    const KIND: &'static str = "handle.used";
}

impl AuditPayload for proxenos_proto::audit::HandleUseDeniedPayload {
    const KIND: &'static str = "handle.use_denied";
}

// v1.0/phase-5 daemon-internal credential resolution (5.2). Emitted per
// resolution (store egress), not per probe; see the payload's proto
// comment and CREDENTIAL_RESOLVE_CONSUMERS below.
impl AuditPayload for proxenos_proto::audit::CredentialResolvedPayload {
    const KIND: &'static str = "credential.resolved";
}

// Phase 4 sandbox lifecycle (milestone 4.4).
impl AuditPayload for proxenos_proto::audit::SandboxCreatedPayload {
    const KIND: &'static str = "sandbox.created";
}

impl AuditPayload for proxenos_proto::audit::SandboxCreateFailedPayload {
    const KIND: &'static str = "sandbox.create_failed";
}

impl AuditPayload for proxenos_proto::audit::SandboxExecStartedPayload {
    const KIND: &'static str = "sandbox.exec_started";
}

impl AuditPayload for proxenos_proto::audit::SandboxExecCompletedPayload {
    const KIND: &'static str = "sandbox.exec_completed";
}

impl AuditPayload for proxenos_proto::audit::SandboxExecFailedPayload {
    const KIND: &'static str = "sandbox.exec_failed";
}

impl AuditPayload for proxenos_proto::audit::SandboxSignalSentPayload {
    const KIND: &'static str = "sandbox.signal_sent";
}

impl AuditPayload for proxenos_proto::audit::SandboxDestroyedPayload {
    const KIND: &'static str = "sandbox.destroyed";
}

impl AuditPayload for proxenos_proto::audit::SandboxUnexpectedTerminationPayload {
    const KIND: &'static str = "sandbox.unexpected_termination";
}

impl AuditPayload for proxenos_proto::audit::SandboxOrphanReconciledPayload {
    const KIND: &'static str = "sandbox.orphan_reconciled";
}

// v1.0/phase-3 network policy egress (v1.0/3.1).
//
// Reason-string discriminants for NetworkConnectionDeniedPayload are
// append-only. The set is `NETWORK_DENIAL_REASONS`, below; it is documented in
// `proto/audit_events.proto` and exercised by the smoke test
// `network_denial_reason_strings_round_trip`.
impl AuditPayload for proxenos_proto::audit::NetworkConnectionAttemptedPayload {
    const KIND: &'static str = "network.connection_attempted";
}

impl AuditPayload for proxenos_proto::audit::NetworkConnectionAllowedPayload {
    const KIND: &'static str = "network.connection_allowed";
}

impl AuditPayload for proxenos_proto::audit::NetworkConnectionDeniedPayload {
    const KIND: &'static str = "network.connection_denied";
}

impl AuditPayload for proxenos_proto::audit::NetworkConnectionClosedPayload {
    const KIND: &'static str = "network.connection_closed";
}

impl AuditPayload for proxenos_proto::audit::BackendRegisteredPayload {
    const KIND: &'static str = "backend.registered";
}

impl AuditPayload for proxenos_proto::audit::BackendRemovedPayload {
    const KIND: &'static str = "backend.removed";
}

impl AuditPayload for proxenos_proto::audit::BackendReachabilityChangedPayload {
    const KIND: &'static str = "backend.reachability_changed";
}

impl AuditPayload for proxenos_proto::audit::PoolDiscoveredPayload {
    const KIND: &'static str = "pool.discovered";
}

impl AuditPayload for proxenos_proto::audit::PoolRemovedPayload {
    const KIND: &'static str = "pool.removed";
}

impl AuditPayload for proxenos_proto::audit::PoolOverrideSetPayload {
    const KIND: &'static str = "pool.override_set";
}

impl AuditPayload for proxenos_proto::audit::PoolEnablementChangedPayload {
    const KIND: &'static str = "pool.enablement_changed";
}

// v1.0/phase-4 harness recipes (4.2 registry kinds + the 4.3 launch
// kind). All operator/session-attributed.
impl AuditPayload for proxenos_proto::audit::RecipeRegisteredPayload {
    const KIND: &'static str = "recipe.registered";
}

impl AuditPayload for proxenos_proto::audit::RecipeRemovedPayload {
    const KIND: &'static str = "recipe.removed";
}

impl AuditPayload for proxenos_proto::audit::RecipeLaunchedPayload {
    const KIND: &'static str = "recipe.launched";
}

// release-readiness T13 (0268): the diff of an in-place recipe update.
impl AuditPayload for proxenos_proto::audit::RecipeUpdatedPayload {
    const KIND: &'static str = "recipe.updated";
}

// v1.0/phase-6 routing — the route-alias registry kinds (6.1).
// Operator/session-attributed (the pool.override_set precedent).
impl AuditPayload for proxenos_proto::audit::RouteAliasSetPayload {
    const KIND: &'static str = "route.alias_set";
}

impl AuditPayload for proxenos_proto::audit::RouteAliasRemovedPayload {
    const KIND: &'static str = "route.alias_removed";
}

// route.decided: the per-decision kind (6.3). Emitted by the kernel on every
// decide() — dry-run, no-eligible, and unresolved included. Requestor-attributed
// (the calling session rides the AuditEvent envelope).
impl AuditPayload for proxenos_proto::audit::RouteDecidedPayload {
    const KIND: &'static str = "route.decided";
}

// mesh.*: the byzantion/2.1 daemon-side mesh lifecycle kinds —
// coordinator-delivered membership makes mesh lifecycle
// production-consequential on the seat (the M1.3 deferral's named trigger).
// Kernel-initiated (all-None actors) until byzantion/phase-3 threads
// Requestor::FleetPeer; emitted by the daemon's audit pump off the
// supervisor's MeshEvent channel (proxenos-mesh stays audit-free — agora
// shares that machinery and must never write a seat chain).
impl AuditPayload for proxenos_proto::audit::MeshSnapshotInstalledPayload {
    const KIND: &'static str = "mesh.snapshot_installed";
}
impl AuditPayload for proxenos_proto::audit::MeshSnapshotRejectedPayload {
    const KIND: &'static str = "mesh.snapshot_rejected";
}
impl AuditPayload for proxenos_proto::audit::MeshPeerRemovedPayload {
    const KIND: &'static str = "mesh.peer_removed";
}

// mesh.a2a_* / mesh.envelope_*: the byzantion/3.2 mesh-ingress kinds — the
// discharge of "all-None actors until Requestor::FleetPeer". The snapshot
// pump events above legitimately STAY kernel-initiated (they ARE kernel
// work); THESE carry the requestor: mesh.a2a_requested rides real local
// actors (the delegating session), mesh.a2a_served carries
// Requestor::FleetPeer via append-only payload fields (the actor columns
// stay reserved for local principals), mesh.envelope_denied reasons are
// append-only from birth. Emitted by the kernel dispatch arm (requested)
// and the daemon's kernel-wrapping StoaHandler (served/denied).
//
// The two mesh.a2a_* kinds are RETIRED (release-readiness t13/104): still
// registered and counted, so rows that carry them still decode; the audit log
// refuses to write them (`RETIRED_KINDS`, `AuditError::RetiredKind`). The
// fleet operations write the mesh.stoa_* pair below in their place, field for
// field.
impl AuditPayload for proxenos_proto::audit::MeshA2aRequestedPayload {
    const KIND: &'static str = "mesh.a2a_requested";
}
impl AuditPayload for proxenos_proto::audit::MeshA2aServedPayload {
    const KIND: &'static str = "mesh.a2a_served";
}

/// The retired audit kinds: each stays in [`REGISTERED_AUDIT_KINDS`] and
/// keeps its [`AuditPayload`] impl, so rows that carry it still decode and
/// verify, and [`SqliteAuditLog`]'s `append` refuses a new event of it with
/// [`AuditError::RetiredKind`]. The list only grows: a retired name never
/// takes a new meaning.
pub const RETIRED_KINDS: &[&str] = &[
    <proxenos_proto::audit::MeshA2aRequestedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshA2aServedPayload as AuditPayload>::KIND,
];

impl AuditPayload for proxenos_proto::audit::MeshStoaRequestedPayload {
    const KIND: &'static str = "mesh.stoa_requested";
}
impl AuditPayload for proxenos_proto::audit::MeshStoaServedPayload {
    const KIND: &'static str = "mesh.stoa_served";
}
impl AuditPayload for proxenos_proto::audit::MeshEnvelopeDeniedPayload {
    const KIND: &'static str = "mesh.envelope_denied";
}

// mesh.inference_*: the byzantion/4.3 fleet-inference data-plane kinds —
// per-STREAM serving records on the mesh.a2a_served attribution shape
// (FleetPeer rides append-only payload fields; actor columns all-None BY
// DESIGN), and per-event denials whose reason vocabulary is the envelope
// strings + the four fast-rejects, append-only from birth. Emitted by the
// daemon's serve-core-wrapping InferenceHandler; the requester side
// deliberately adds NO kind (route.decided already fires per request and
// carries the remote attribution fields).
impl AuditPayload for proxenos_proto::audit::MeshInferenceServedPayload {
    const KIND: &'static str = "mesh.inference_served";
}
impl AuditPayload for proxenos_proto::audit::MeshInferenceDeniedPayload {
    const KIND: &'static str = "mesh.inference_denied";
}

// grant.*: the gortyn/1.1 factor-grant plane's SET-LIFECYCLE kinds (ADR 0029)
// — the boot posture and the two install-gate dispositions. All three are
// kernel-initiated (all-`None` actors) on the `mesh.snapshot_*` precedent: no
// session drives them, and the grant plane's own subject rides
// `GrantPostureResolvedPayload.subject_user` rather than the actor columns.
impl AuditPayload for proxenos_proto::audit::GrantPostureResolvedPayload {
    const KIND: &'static str = "grant.posture_resolved";
}
impl AuditPayload for proxenos_proto::audit::GrantSetInstalledPayload {
    const KIND: &'static str = "grant.set_installed";
}
impl AuditPayload for proxenos_proto::audit::GrantSetRejectedPayload {
    const KIND: &'static str = "grant.set_rejected";
}

// The gortyn/1.1 VERDICT kinds — what the enforcement points record. Also
// all-`None` actors, and for a sharper reason than the lifecycle kinds: the
// `MeshInferenceDeniedPayload` discipline. Two of the three enforcement points
// act for a FOREIGN principal whose identity the actor columns cannot express
// (they are reserved for local principals), and the third acts on a host
// listener whose one key names no caller, by design — so attribution
// rides append-only payload fields on all three, uniformly, rather than
// half-filling columns on one point and not the others.
//
// `enforcement_point` is one append-only field rather than three kinds: the
// verdict is the event, the point is where it happened.
impl AuditPayload for proxenos_proto::audit::GrantAllowedPayload {
    const KIND: &'static str = "grant.allowed";
}
impl AuditPayload for proxenos_proto::audit::GrantDeniedPayload {
    const KIND: &'static str = "grant.denied";
}
impl AuditPayload for proxenos_proto::audit::GrantSetAgingPayload {
    const KIND: &'static str = "grant.set_aging";
}

impl AuditPayload for proxenos_proto::audit::SshStreamClosedPayload {
    const KIND: &'static str = "ssh.stream_closed";
}

impl AuditPayload for proxenos_proto::audit::AgentRequestPayload {
    const KIND: &'static str = "agent.request";
}
impl AuditPayload for proxenos_proto::audit::AgentConnectionClosedPayload {
    const KIND: &'static str = "agent.connection_closed";
}

/// All audit event kinds that have a registered [`AuditPayload`] type
/// at compile time. Kept in lockstep with the `// AUDITED` markers in
/// `proto/audit_events.proto`; see
/// `proto_audited_markers_match_registered_kinds`.
pub const REGISTERED_AUDIT_KINDS: &[&str] = &[
    <proxenos_proto::audit::SessionOpenedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SessionClosedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SessionExpiredPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::UserCreatedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CapabilityIssuedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CapabilityAttenuatedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CapabilityRevokedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CapabilityCheckedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CapabilityDeniedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CredentialEnrolledPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CredentialRotatedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CredentialRevokedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::HandleIssuedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::HandleRevokedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::HandleUsedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::HandleUseDeniedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::CredentialResolvedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxCreatedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxCreateFailedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxExecStartedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxExecCompletedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxExecFailedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxSignalSentPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxDestroyedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxUnexpectedTerminationPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SandboxOrphanReconciledPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::NetworkConnectionAttemptedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::NetworkConnectionAllowedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::NetworkConnectionDeniedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::NetworkConnectionClosedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::BackendRegisteredPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::BackendRemovedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::BackendReachabilityChangedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::PoolDiscoveredPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::PoolRemovedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::PoolOverrideSetPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::PoolEnablementChangedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RecipeRegisteredPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RecipeRemovedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RecipeLaunchedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RecipeUpdatedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RouteAliasSetPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RouteAliasRemovedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::RouteDecidedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshSnapshotInstalledPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshSnapshotRejectedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshPeerRemovedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshA2aRequestedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshA2aServedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshStoaRequestedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshStoaServedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshEnvelopeDeniedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshInferenceServedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::MeshInferenceDeniedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::GrantPostureResolvedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::GrantSetInstalledPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::GrantSetRejectedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::GrantAllowedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::GrantDeniedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::GrantSetAgingPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::SshStreamClosedPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::AgentRequestPayload as AuditPayload>::KIND,
    <proxenos_proto::audit::AgentConnectionClosedPayload as AuditPayload>::KIND,
];

/// Append-only reason-string set for
/// [`proxenos_proto::audit::NetworkConnectionDeniedPayload`]. Mirrors
/// the comment block in `proto/audit_events.proto`. Adding a reason
/// here is permitted; renaming or removing is forbidden by the
/// audit-stability invariant.
pub const NETWORK_DENIAL_REASONS: &[&str] = &[
    "destination_not_in_policy",
    "protocol_not_allowed",
    "capability_revoked",
    "capability_expired",
    "policy_disagrees_with_capability",
    "mitm_with_brokered_credentials",
    "bandwidth_exceeded",
    "dns_resolution_failed",
    "destination_unreachable",
    "internal",
    // gortyn/5.1 P5-2a: a `.mesh` CONNECT that passed the policy has no
    // seam to dial through (the mesh dialer unset, or before gortyn/5.3).
    "mesh_unavailable",
    // gortyn/5.3 P5-2c: the `.mesh` branch's local rungs, each refused
    // before `allowed` with no mesh contact — the target is this seat's own
    // device; the host's pin store holds no key for the seat.
    "mesh_self_target",
    "mesh_seat_unpinned",
    // gortyn/5.3 P5-7: the sandbox already holds its cap of concurrent
    // `.mesh` streams (`MESH_STREAM_LIMIT`).
    "mesh_stream_limit",
    // future/0158 (release-readiness egress hardening, 2026-10-29): the
    // resolved-address floor, judged after the capability rows and before
    // `allowed` — an answer holding an always-deny address (loopback,
    // `0/8`, link-local, multicast, broadcast, and their IPv6, mapped and
    // NAT64 forms), or a private address no admitting destination opts in
    // to (`allow_private_addresses`).
    "destination_address_forbidden",
    "destination_address_private",
    // future/0165: all sandboxes of this seat together already hold the cap of
    // concurrent `.mesh` streams to that target (`MESH_TARGET_STREAM_LIMIT`).
    "mesh_target_stream_limit",
];

/// Append-only reason-string set for
/// [`proxenos_proto::audit::GrantDeniedPayload`] (gortyn/1.1, ADR 0029) —
/// exactly the `proxenos_grants::DenyReason::as_str()` vocabulary.
///
/// Unlike its [`NETWORK_DENIAL_REASONS`] sibling this set has a SOURCE in
/// code, so the tripwire beside it does more than round-trip the strings: it
/// reads `proxenos-grants`'s own `as_str` match arms and asserts set-equality.
/// That is the one defect worth catching here — a new `DenyReason` variant
/// landing with no audit registration, which a const-only mirror cannot see
/// and which would put an unregistered string on the hash chain the first time
/// the new failure mode fired in production.
///
/// The check reads the file rather than depending on the crate: an audit ->
/// grants dependency edge would exist solely for a test, and `proxenos-audit`
/// is a leaf every other crate takes.
pub const GRANT_DENIAL_REASONS: &[&str] = &[
    "subject_user_unknown",
    "no_grant_set",
    "grant_set_stale",
    "no_matching_grant",
    "grant_expired",
    "peer_not_member",
    "subject_seat_not_member",
    "class_window_exceeded",
    "budget_exhausted",
    "ledger_unavailable",
    "prompt_unavailable",
    "grant_set_scope_mismatch",
    // future/0284: the admission refuses before anything is spent.
    "target_service_unverified",
    // coordinator-roles part 1 (E1): the enforcing seat, or the peer the
    // operation names, is a member with an empty capability slot.
    "no_capability_key",
    // gortyn/phase-6: the four approval outcomes — LOCAL-ONLY, see
    // [`LOCAL_ONLY_REASONS`].
    "approval_timeout",
    "approval_declined",
    "approval_failed",
    "approval_withdrawn",
];

/// The registered reasons only THIS seat can author (gortyn/phase-6, PRD
/// decision 3): the four outcomes of an approval ask on the local agent door.
/// **Append-only**, and a subset of [`GRANT_DENIAL_REASONS`] (so of
/// [`AGENT_REQUEST_REASONS`] too).
///
/// Why they are local-only: an approval is asked only at the local door of the
/// seat holding the enrolled factor, for that seat's own sandboxes (decision
/// 2). The `proxenos/ssh-agent/1` tenant never prompts, and neither does admission
/// or inference egress (decision 7), so no peer can honestly author one — and
/// a forged `approval_declined` would read on the relaying seat's chain as a
/// human's decision. So both REGISTRY-GATED relays of a peer's refusal reason
/// refuse them, reading this ONE list so they cannot drift: the dialing seat's
/// agent relay gate (`relayed_reason`, beside its `DOOR_AUTHORED_REASONS`)
/// turns each into `unregistered_refusal_reason`, so its accepted set does not
/// grow with them (38 today); and the fleet-SSH dial door (tag 102,
/// `relayable_deny_reason`) does the same for a target's admission refusal,
/// so it relays gortyn/1.1's twelve, `target_service_unverified` and
/// `no_capability_key`. Two peer-refusal paths consult no registry and so not
/// this list either: the stoa peer-audit
/// refusal (an IPC error message) and the fleet inference dial (a WARN line
/// and the error body) print the peer's own words, attributed to the peer,
/// and neither writes the reason to this seat's chain (the gortyn/phase-6
/// security review's S12).
///
/// Scrape-proved (`local_only_reasons_are_exactly_the_approval_outcomes`): the
/// list equals exactly the `approval_*` arms of `DenyReason::as_str`, so a fifth
/// approval outcome cannot land unclassified, and the shared verify path
/// constructs none of them.
pub const LOCAL_ONLY_REASONS: &[&str] = &[
    "approval_timeout",
    "approval_declined",
    "approval_failed",
    "approval_withdrawn",
];

/// Append-only `enforcement_point` discriminant set for
/// [`proxenos_proto::audit::GrantAllowedPayload`] /
/// [`proxenos_proto::audit::GrantDeniedPayload`] (gortyn/1.1) — spike gate
/// G1's three call sites on the one shared verify path. Adding a point is
/// permitted; renaming or removing one is forbidden.
pub const GRANT_ENFORCEMENT_POINTS: &[&str] = &["inference_egress", "ssh_admission", "ssh_signing"];

/// Append-only reason-string set for
/// [`proxenos_proto::audit::AgentRequestPayload`] (gortyn/4.2, P4-29) — every
/// string an `agent.request` row's `reason` can carry, on either seat.
///
/// Three producers, one registry. The ssh-agent broker crate's own refusal
/// vocabulary (40 strings, the union of four `as_str` tables and its literal
/// refusal sites — among them all eighteen `DenyReason` strings, which a sign
/// refusal relays); the daemon door's `capability_denied`, which the broker
/// never emits; and gortyn/4.2's six, produced by the mesh tenant and by the
/// dialing door's own mapping. Registering them HERE is what the dialing
/// seat's relay gate reads: a remote reason is recorded verbatim iff it is in
/// this array AND is neither one the dialing door itself authors nor one only
/// a local ask can author, and otherwise becomes the one fixed string
/// `unregistered_refusal_reason` — so version skew stays visible, no
/// remote-authored text enters the local chain, and no remote can write that
/// seat's own verdict, its own account of the path, or a human's approval
/// decision (gortyn/4.4's amendment to P4-41; the door's five are declared
/// beside the gate as `DOOR_AUTHORED_REASONS`, and gortyn/phase-6 excludes the
/// four [`LOCAL_ONLY_REASONS`], leaving 38 accepted of the 47).
/// [`GRANT_DENIAL_REASONS`] is a strict subset of this array, so the gate does
/// not consult it separately.
///
/// Two strings a reader will look for and not find, both deliberate:
/// `malformed` as an OPEN-frame refusal and `peer_stream_limit` are refused by
/// the mesh layer before any handler is consulted, so the key-holding seat
/// writes no row for either. (`malformed` IS in the array — the broker emits
/// it as an inner-message refusal — while `peer_stream_limit` is here only for
/// the dialer's relay gate.)
pub const AGENT_REQUEST_REASONS: &[&str] = &[
    // The broker crate's frozen vocabulary (gortyn/3.1).
    "forbidden_type",
    "unknown_type",
    "unsupported_extension",
    "malformed",
    "tainted",
    "bind_malformed",
    "bind_forwarding",
    "bind_session_id_empty",
    "bind_session_id_too_long",
    "already_bound",
    "bind_signature_invalid",
    "bind_signature_unsupported",
    "hostkey_certificate_unsupported",
    "unsupported_hostkey_algorithm",
    "hostkey_invalid",
    "hostkey_weak",
    "bind_session_mismatch",
    "destination_disagreement",
    "bound_connection_non_userauth",
    "key_not_covered",
    // The fourteen grant-plane deny reasons, which a sign refusal relays.
    "subject_user_unknown",
    "no_grant_set",
    "grant_set_stale",
    "no_matching_grant",
    "grant_expired",
    "peer_not_member",
    "subject_seat_not_member",
    "class_window_exceeded",
    "budget_exhausted",
    "ledger_unavailable",
    "prompt_unavailable",
    "grant_set_scope_mismatch",
    "target_service_unverified",
    "no_capability_key",
    "upstream_unavailable",
    "upstream_failed",
    // The daemon door's own, which the broker crate never emits.
    "capability_denied",
    // gortyn/4.2 — the key-holding seat's three.
    "self_dial",
    "peer_stream_limit",
    "sign_capacity",
    // gortyn/4.2 — the dialing door's mapping (gortyn/4.3's producer).
    "unregistered_refusal_reason",
    "peer_unreachable",
    "stream_lost",
    // gortyn/phase-6 — the four approval outcomes: grant-plane deny reasons
    // like the fourteen above, which the broker relays verbatim from a local
    // verdict, and LOCAL-ONLY ([`LOCAL_ONLY_REASONS`]).
    "approval_timeout",
    "approval_declined",
    "approval_failed",
    "approval_withdrawn",
];

/// The fixed gloss each [`AGENT_REQUEST_REASONS`] member carries into a
/// sandbox's refusal notice (gortyn/6.2, P6-8): the `meaning="…"` field of
/// each line in `/run/proxenos/agent-refusal`, the file an agent inside the
/// sandbox reads to learn why the brokered agent refused it (the ssh-agent protocol's
/// FAILURE carries no text). Each gloss says what happened and what to do,
/// and never invites a blind retry where retrying cannot help.
///
/// A BIJECTION with [`AGENT_REQUEST_REASONS`], held at compile time: a
/// registered reason with no gloss, a gloss for an unregistered reason, a
/// duplicate, or a gloss outside the content rule (non-empty, at most
/// [`AGENT_REFUSAL_GLOSS_MAX_BYTES`] bytes of printable ASCII, no `"` or `\`,
/// so it quotes safely and carries no free text an LLM reader could take
/// for data) fails the BUILD — never a blank at runtime. So a reason append
/// (gortyn/6.4a's four approval reasons, say) cannot land without its gloss.
/// Order is free; the entries follow the registry's for review.
///
/// The words are UI copy, changeable without a version bump (the notice is
/// versioned by its first token, not by these), and every one is the
/// operator's: the PRD drafted `prompt_unavailable`'s and the four approval
/// glosses, gortyn/6.2 drafted the rest, and the operator ruled on the whole
/// set on 2026-10-05, re-voicing nine and keeping the other 36 verbatim;
/// `approval_declined`'s was ruled on again on 2026-12-27 (`future/0214`),
/// `bind_signature_unsupported`'s on 2026-12-28 (`future/0106`). Two
/// roles, each always spelled the same: "the operator" approves and holds the
/// SSH agent; "your user" is whom the agent asks. A grant is "reissued",
/// never renewed (decision 11's vocabulary).
pub const AGENT_REFUSAL_GLOSSES: &[(&str, &str)] = &[
    (
        "forbidden_type",
        "this agent never adds, removes or locks keys; only listing keys and signing are available",
    ),
    (
        "unknown_type",
        "this agent does not know this request type; only listing keys and signing are available",
    ),
    (
        "unsupported_extension",
        "this agent does not support this protocol extension; only session-bind and query are available",
    ),
    (
        "malformed",
        "the request did not parse (a client bug, or an unsupported key or data format); resending it unchanged fails again",
    ),
    (
        "tainted",
        "this agent connection saw agent forwarding and now refuses every request; use a new connection without forwarding",
    ),
    (
        "bind_malformed",
        "the session-bind message did not parse, so this connection's destination is not proven",
    ),
    (
        "bind_forwarding",
        "agent forwarding (ssh -A or ForwardAgent) is not allowed through this sandbox; this connection now refuses everything",
    ),
    (
        "bind_session_id_empty",
        "the session-bind carried an empty session id, so this connection's destination is not proven",
    ),
    (
        "bind_session_id_too_long",
        "the session-bind carried a session id over 128 bytes, so this connection's destination is not proven",
    ),
    (
        "already_bound",
        "this agent connection is already bound to an SSH session; use one agent connection per SSH session",
    ),
    (
        "bind_signature_invalid",
        "the server's host key signature in the session-bind did not verify, so the destination is not proven",
    ),
    (
        "bind_signature_unsupported",
        "the session-bind signature cannot be checked (SHA-1 ssh-rsa, a mismatched algorithm, or an RSA key outside 2048 to 4096 bits); the destination is not proven",
    ),
    (
        "hostkey_certificate_unsupported",
        "the server's host key is a certificate, which this agent does not accept as a destination",
    ),
    (
        "unsupported_hostkey_algorithm",
        "the server's host key type is not supported (ed25519, ecdsa-nistp256/384/521 and ssh-rsa are)",
    ),
    (
        "hostkey_invalid",
        "the server's host key is malformed, so the destination is not proven",
    ),
    (
        "hostkey_weak",
        "the server's host key is a weak key, a forgery signal; the destination is refused",
    ),
    (
        "bind_session_mismatch",
        "the sign request names a different SSH session than this connection is bound to; use one agent connection per SSH session",
    ),
    (
        "destination_disagreement",
        "the sign request names a different server than this connection is bound to",
    ),
    (
        "bound_connection_non_userauth",
        "this connection is bound to an SSH login and signs only that login; use a new agent connection for other signing",
    ),
    (
        "key_not_covered",
        "no grant lets this sandbox use this key; ask your user",
    ),
    (
        "subject_user_unknown",
        "this seat has no owner user to hold grants yet; ask your user",
    ),
    (
        "no_grant_set",
        "this seat has no grant set installed; ask your user",
    ),
    (
        "grant_set_stale",
        "this seat's grants are out of date and refuse until a fresh set installs; retry later or ask your user",
    ),
    (
        "no_matching_grant",
        "no grant covers this key for this destination, user or signing namespace; ask your user",
    ),
    (
        "grant_expired",
        "the grant covering this request has expired; ask your user to have it reissued",
    ),
    (
        "peer_not_member",
        "the requesting seat is not a current fleet member; ask your user",
    ),
    (
        "subject_seat_not_member",
        "this seat is not bound in its fleet membership, so its grants cannot apply; ask your user",
    ),
    (
        "class_window_exceeded",
        "the grant covering this request is valid for longer than its class allows and must be reissued; ask your user",
    ),
    // The operator's words (2026-10-05; the PRD's gloss list left this one to
    // the operator). True for a counted standing grant as well as an
    // allowance, so it names the grant.
    (
        "budget_exhausted",
        "the grant covering this request has no uses left; do not retry until it is reissued; ask your user",
    ),
    (
        "ledger_unavailable",
        "the use ledger could not be read, so nothing was signed; retry shortly",
    ),
    (
        "prompt_unavailable",
        "this sandbox may not ask for approval; the request is outside what was pre-approved",
    ),
    (
        "grant_set_scope_mismatch",
        "the installed grant set is scoped to a different seat, so it cannot apply; ask your user",
    ),
    // The operator's words (2026-12-23). An admission refuses with it, never a
    // sign request, so the person who dials reads it: the SSH dial door prints it
    // after the reason.
    (
        "target_service_unverified",
        "this seat could not confirm that the SSH server (sshd) holds the port, so it did not connect you.",
    ),
    // The operator's words (2026-12-25). It may be read on either seat, and
    // either one may lack the key, so it names neither.
    (
        "no_capability_key",
        "a seat in this request has no capability key in the fleet membership, so no grant can apply; ask your user",
    ),
    (
        "upstream_unavailable",
        "the operator's SSH agent could not be reached; retry later or ask your user",
    ),
    (
        "upstream_failed",
        "the operator's SSH agent refused or answered unusably (the key may not be loaded, or the agent is locked); ask your user",
    ),
    (
        "capability_denied",
        "this sandbox's permission to use the SSH agent was revoked or has lapsed, and the connection is closed; ask your user",
    ),
    (
        "self_dial",
        "this sandbox's agent forwards to this same seat, which is refused; ask your user",
    ),
    (
        "peer_stream_limit",
        "the key-holding seat is at its limit of streams from this seat; retry later on a new connection",
    ),
    (
        "sign_capacity",
        "the key-holding seat is at its concurrent signing limit; retry shortly",
    ),
    (
        "unregistered_refusal_reason",
        "the key-holding seat refused for a reason this seat does not recognize; ask your user",
    ),
    (
        "peer_unreachable",
        "the key-holding seat could not be reached; retry later on a new connection",
    ),
    (
        "stream_lost",
        "the connection to the key-holding seat was lost; retry on a new connection",
    ),
    // gortyn/6.4a: the four approval outcomes — the PRD's drafted glosses
    // (§The normative surface; `approval_failed` as the 6.0 session reworded
    // it, true of every `factor_failure` value), three of them re-voiced by
    // the operator on 2026-10-05. Each ask raises a sheet, and against a finite
    // allowance spends a use, so none invites a blind retry loop.
    (
        "approval_timeout",
        "the operator did not approve within the timeout; ask your user before retrying",
    ),
    (
        "approval_declined",
        "the operator declined this request; do not retry it or use this key for the same destination again, in any command, without asking your user",
    ),
    (
        "approval_failed",
        "the approval factor did not approve this request; tell your user",
    ),
    (
        "approval_withdrawn",
        "withdrawn before an answer: the client disconnected or this seat is stopping; a retry asks again (and spends another use of a finite allowance)",
    ),
];

/// The longest gloss [`AGENT_REFUSAL_GLOSSES`] admits, in bytes. A sanity
/// bound on the drafts, not a normative number: the load-bearing property is
/// that the notice stays ONE line an agent reads whole; raise it if a
/// re-voiced gloss needs the room.
pub const AGENT_REFUSAL_GLOSS_MAX_BYTES: usize = 160;

/// The gloss for a registered agent refusal reason, or `None` for any other
/// string. `None` is unreachable for a reason the door emits — every one is
/// in [`AGENT_REQUEST_REASONS`] (scrape-proved), and the table is a
/// compile-time bijection with it.
pub fn agent_refusal_gloss(reason: &str) -> Option<&'static str> {
    AGENT_REFUSAL_GLOSSES
        .iter()
        .find(|(registered, _)| *registered == reason)
        .map(|(_, gloss)| *gloss)
}

/// `a == b`, usable in a `const` context.
const fn const_str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// P6-8's completeness rule, as a build failure: [`AGENT_REFUSAL_GLOSSES`]
/// is a bijection with [`AGENT_REQUEST_REASONS`] and every gloss obeys the
/// content rule.
const _: () = {
    assert!(
        AGENT_REFUSAL_GLOSSES.len() == AGENT_REQUEST_REASONS.len(),
        "AGENT_REFUSAL_GLOSSES must hold exactly one gloss per AGENT_REQUEST_REASONS entry"
    );
    let mut r = 0;
    while r < AGENT_REQUEST_REASONS.len() {
        let mut found = 0;
        let mut g = 0;
        while g < AGENT_REFUSAL_GLOSSES.len() {
            if const_str_eq(AGENT_REFUSAL_GLOSSES[g].0, AGENT_REQUEST_REASONS[r]) {
                found += 1;
            }
            g += 1;
        }
        assert!(
            found == 1,
            "every AGENT_REQUEST_REASONS entry needs exactly one AGENT_REFUSAL_GLOSSES entry"
        );
        r += 1;
    }
    let mut g = 0;
    while g < AGENT_REFUSAL_GLOSSES.len() {
        let gloss = AGENT_REFUSAL_GLOSSES[g].1.as_bytes();
        assert!(
            !gloss.is_empty() && gloss.len() <= AGENT_REFUSAL_GLOSS_MAX_BYTES,
            "an agent refusal gloss must be non-empty and at most AGENT_REFUSAL_GLOSS_MAX_BYTES"
        );
        let mut i = 0;
        while i < gloss.len() {
            let b = gloss[i];
            assert!(
                b >= 0x20 && b <= 0x7e && b != b'"' && b != b'\\',
                "an agent refusal gloss must be printable ASCII with no quote or backslash"
            );
            i += 1;
        }
        g += 1;
    }
};

/// The fixed gloss each [`NETWORK_DENIAL_REASONS`] member carries into a
/// sandbox's egress refusal notice (release-readiness refusal legibility,
/// `future/0214`): the `meaning="…"` field of `/run/proxenos/egress-refusal`,
/// beside the reason a refused CONNECT also names in its status line. Each
/// gloss says what happened and who can change it, and never invites a blind
/// retry where retrying cannot help ("deny text names the actor": the remedy is
/// your user's, never the agent's).
///
/// A BIJECTION with [`NETWORK_DENIAL_REASONS`], held at compile time under the
/// same content rule as [`AGENT_REFUSAL_GLOSSES`] (non-empty, at most
/// [`NETWORK_DENIAL_GLOSS_MAX_BYTES`] bytes of printable ASCII, no `"` or
/// `\`), so a reason append cannot land without its gloss. Four reasons are
/// registered but never emitted by the egress proxy today
/// (`protocol_not_allowed`, `mitm_with_brokered_credentials`,
/// `bandwidth_exceeded`, `destination_unreachable`); they carry a gloss for the
/// bijection.
///
/// The words are UI copy, changeable without a version bump (the notice is
/// versioned by its first token), and every one is the operator's, ruled
/// 2026-11-04 (the #812 wording brief's Part A) and pinned verbatim by
/// `the_network_glosses_are_the_operators_ruled_words`.
pub const NETWORK_DENIAL_GLOSSES: &[(&str, &str)] = &[
    (
        "destination_not_in_policy",
        "the network rules do not allow this destination; your user can add it, or its host group, in the recipe editor, then relaunch; retrying here will not help",
    ),
    (
        "protocol_not_allowed",
        "the network rules allow this host but not this protocol or port; your user can change that in the recipe editor, then relaunch; retrying here will not help",
    ),
    (
        "capability_revoked",
        "this sandbox's network permission, or its .mesh permission, was revoked; your user must relaunch it from a session that stays open; retrying here will not help",
    ),
    (
        "capability_expired",
        "this sandbox's network permission, or its permission to reach .mesh machines, expired; your user must relaunch this sandbox; retrying here will not help",
    ),
    (
        "policy_disagrees_with_capability",
        "this sandbox's network rules and its permissions disagree; nothing in the sandbox can fix it; tell your user, who can relaunch it; retrying here will not help",
    ),
    (
        "mitm_with_brokered_credentials",
        "Proxenos never intercepts or rewrites a connection that would carry credentials it supplies to this sandbox; tell your user; retrying will not help",
    ),
    (
        "bandwidth_exceeded",
        "this connection went over a bandwidth limit set for this sandbox; nothing in the sandbox can change that limit; tell your user before retrying",
    ),
    (
        "dns_resolution_failed",
        "this host could not look up this name (no answer, or it timed out); it may be temporary: retry once later, and if it fails again, tell your user",
    ),
    (
        "destination_unreachable",
        "the destination did not answer; it may be down: retry once later, and if it fails again, tell your user",
    ),
    (
        "internal",
        "a fault inside Proxenos, not caused by this request; nothing in the sandbox can fix it; retry once later, and if it fails again, tell your user",
    ),
    (
        "mesh_unavailable",
        "this host's link to your user's other machines (.mesh names) is off; your user must enable it, restart Proxenos, then relaunch; retrying here will not help",
    ),
    (
        "mesh_self_target",
        "this .mesh name is the machine this sandbox runs on, which is never reached this way; tell your user if the recipe names the wrong one; retrying will not help",
    ),
    (
        "mesh_seat_unpinned",
        "this host has not yet recorded that machine's SSH host key; your user must ssh to it once from this host, then relaunch; retrying here will not help",
    ),
    (
        "mesh_stream_limit",
        "this sandbox already has its maximum number of open .mesh connections; close one, then retry",
    ),
    (
        "destination_address_forbidden",
        "this name resolves to an address that is never allowed (loopback, link-local, multicast and similar); no setting changes this; retrying will not help",
    ),
    (
        "destination_address_private",
        "this name resolves to a private address; your user can allow it for this name in the recipe editor, then relaunch; retrying here will not help",
    ),
    (
        "mesh_target_stream_limit",
        "the sandboxes on this host together already have the maximum number of open .mesh connections to that machine; retry when one has closed",
    ),
];

/// The longest gloss [`NETWORK_DENIAL_GLOSSES`] admits, in bytes: the same
/// sanity bound as [`AGENT_REFUSAL_GLOSS_MAX_BYTES`], for the same reason (a
/// notice line an agent reads whole). It also sizes the egress notice file's
/// bound, so raising it grows the VM guest's run-dir budget with it.
pub const NETWORK_DENIAL_GLOSS_MAX_BYTES: usize = 160;

/// The gloss for a registered network denial reason, or `None` for any other
/// string. `None` is unreachable for a reason the egress proxy emits — each is
/// in [`NETWORK_DENIAL_REASONS`], and the table is a compile-time bijection
/// with it.
pub fn network_denial_gloss(reason: &str) -> Option<&'static str> {
    NETWORK_DENIAL_GLOSSES
        .iter()
        .find(|(registered, _)| *registered == reason)
        .map(|(_, gloss)| *gloss)
}

/// The egress notice's completeness rule, as a build failure:
/// [`NETWORK_DENIAL_GLOSSES`] is a bijection with [`NETWORK_DENIAL_REASONS`]
/// and every gloss obeys the content rule.
const _: () = {
    assert!(
        NETWORK_DENIAL_GLOSSES.len() == NETWORK_DENIAL_REASONS.len(),
        "NETWORK_DENIAL_GLOSSES must hold exactly one gloss per NETWORK_DENIAL_REASONS entry"
    );
    let mut r = 0;
    while r < NETWORK_DENIAL_REASONS.len() {
        let mut found = 0;
        let mut g = 0;
        while g < NETWORK_DENIAL_GLOSSES.len() {
            if const_str_eq(NETWORK_DENIAL_GLOSSES[g].0, NETWORK_DENIAL_REASONS[r]) {
                found += 1;
            }
            g += 1;
        }
        assert!(
            found == 1,
            "every NETWORK_DENIAL_REASONS entry needs exactly one NETWORK_DENIAL_GLOSSES entry"
        );
        r += 1;
    }
    let mut g = 0;
    while g < NETWORK_DENIAL_GLOSSES.len() {
        let gloss = NETWORK_DENIAL_GLOSSES[g].1.as_bytes();
        assert!(
            !gloss.is_empty() && gloss.len() <= NETWORK_DENIAL_GLOSS_MAX_BYTES,
            "a network denial gloss must be non-empty and at most NETWORK_DENIAL_GLOSS_MAX_BYTES"
        );
        let mut i = 0;
        while i < gloss.len() {
            let b = gloss[i];
            assert!(
                b >= 0x20 && b <= 0x7e && b != b'"' && b != b'\\',
                "a network denial gloss must be printable ASCII with no quote or backslash"
            );
            i += 1;
        }
        g += 1;
    }
};

/// Append-only reason-string set for
/// [`proxenos_proto::audit::PoolRemovedPayload`]. Mirrors the comment block in
/// `proto/audit_events.proto`. Adding a reason here is permitted; renaming or
/// removing one is forbidden by the audit-stability invariant.
pub const POOL_REMOVAL_REASONS: &[&str] = &["backend_removed", "probe_unserved"];

/// Append-only `consumer` discriminant set for
/// [`proxenos_proto::audit::CredentialResolvedPayload`] (v1.0/phase-5).
/// Mirrors the payload's comment block in `proto/audit_events.proto`.
/// Adding a consumer here is permitted; renaming or removing one is
/// forbidden by the audit-stability invariant.
pub const CREDENTIAL_RESOLVE_CONSUMERS: &[&str] = &[
    "backend_probe",
    "pool_calibrate",
    "endpoint_dispatch",
    "mesh_dispatch",
];

/// Build an [`AuditEvent`] from a typed payload. Encodes the payload via
/// `prost::Message::encode_to_vec` and stamps the event kind from
/// `P::KIND`, making it impossible to emit a mismatched
/// `(kind, payload)` pair.
pub fn build_event<P: AuditPayload>(
    payload: P,
    actor_user: Option<UserId>,
    actor_session: Option<SessionId>,
    actor_task: Option<TaskId>,
    actor_sandbox: Option<SandboxId>,
) -> AuditEvent {
    AuditEvent {
        kind: P::KIND.to_string(),
        actor_user,
        actor_session,
        actor_task,
        actor_sandbox,
        payload: payload.encode_to_vec(),
    }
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
             Either the hash format changed (update GENESIS_HASH *and* 0001_initial.sql's \
             genesis entry_hash hex literal, in lockstep) or GENESIS_HASH is wrong. \
             Computed: {:02x?}",
            computed
        );
    }

    #[test]
    fn network_denial_reason_strings_round_trip() {
        use prost::Message;
        // Smoke test: every reason string in NETWORK_DENIAL_REASONS
        // round-trips through the prost-encoded payload. Acts as a
        // tripwire against silent renames of the append-only
        // discriminants.
        for reason in NETWORK_DENIAL_REASONS {
            let payload = proxenos_proto::audit::NetworkConnectionDeniedPayload {
                event_id: "00000000-0000-0000-0000-000000000000".to_string(),
                denial_reason: (*reason).to_string(),
            };
            let bytes = payload.encode_to_vec();
            let decoded =
                proxenos_proto::audit::NetworkConnectionDeniedPayload::decode(bytes.as_slice())
                    .expect("decode network.connection_denied payload");
            assert_eq!(decoded.denial_reason, *reason);
        }
    }

    #[test]
    fn pool_removal_reason_strings_round_trip() {
        use prost::Message;
        // Tripwire against silent renames of the append-only POOL_REMOVAL_REASONS
        // discriminants (mirrors network_denial_reason_strings_round_trip).
        for reason in POOL_REMOVAL_REASONS {
            let payload = proxenos_proto::audit::PoolRemovedPayload {
                pool_id: "00000000-0000-0000-0000-000000000000".to_string(),
                reason: (*reason).to_string(),
            };
            let bytes = payload.encode_to_vec();
            let decoded = proxenos_proto::audit::PoolRemovedPayload::decode(bytes.as_slice())
                .expect("decode pool.removed payload");
            assert_eq!(decoded.reason, *reason);
        }
    }

    #[test]
    fn credential_resolve_consumer_strings_round_trip() {
        use prost::Message;
        // Tripwire against silent renames of the append-only
        // CREDENTIAL_RESOLVE_CONSUMERS discriminants (mirrors
        // pool_removal_reason_strings_round_trip).
        for consumer in CREDENTIAL_RESOLVE_CONSUMERS {
            let payload = proxenos_proto::audit::CredentialResolvedPayload {
                credential_id: "00000000-0000-0000-0000-000000000000".to_string(),
                consumer: (*consumer).to_string(),
                context: String::new(),
            };
            let bytes = payload.encode_to_vec();
            let decoded =
                proxenos_proto::audit::CredentialResolvedPayload::decode(bytes.as_slice())
                    .expect("decode credential.resolved payload");
            assert_eq!(decoded.consumer, *consumer);
        }
    }

    #[test]
    fn mount_records_round_trip_on_both_payloads() {
        use prost::Message;
        // byzantion/9.1: the shared mount sub-record round-trips on both
        // carrying payloads (backend truth on sandbox.created, launch
        // intent on recipe.launched).
        let mounts = vec![
            proxenos_proto::audit::MountRecordProto {
                guest_path: "/workspace".to_string(),
                host_path: "/home/op/project".to_string(),
                read_write: true,
                realization: "bind".to_string(),
                role: "workspace".to_string(),
            },
            proxenos_proto::audit::MountRecordProto {
                guest_path: "/harness".to_string(),
                host_path: String::new(),
                read_write: true,
                realization: "tmpfs".to_string(),
                role: String::new(),
            },
        ];

        let created = proxenos_proto::audit::SandboxCreatedPayload {
            sandbox_id: "00000000-0000-0000-0000-000000000000".to_string(),
            mounts: mounts.clone(),
            ..Default::default()
        };
        let decoded = proxenos_proto::audit::SandboxCreatedPayload::decode(
            created.encode_to_vec().as_slice(),
        )
        .expect("decode sandbox.created payload");
        assert_eq!(decoded.mounts, mounts);

        let launched = proxenos_proto::audit::RecipeLaunchedPayload {
            recipe_id: "00000000-0000-0000-0000-000000000000".to_string(),
            mounts: mounts.clone(),
            ..Default::default()
        };
        let decoded = proxenos_proto::audit::RecipeLaunchedPayload::decode(
            launched.encode_to_vec().as_slice(),
        )
        .expect("decode recipe.launched payload");
        assert_eq!(decoded.mounts, mounts);
    }

    #[test]
    fn legacy_blobs_without_mounts_decode_to_empty_mount_lists() {
        use prost::Message;
        // Pre-9.1 events carry no `mounts` field (tag 8 on sandbox.created,
        // tag 7 on recipe.launched). The mirror structs pin the exact
        // legacy field sets: a legacy blob decodes with the current types
        // to an empty mount list, never an error (the append-only
        // payload-field contract).
        #[derive(Clone, PartialEq, prost::Message)]
        struct LegacySandboxCreated {
            #[prost(string, tag = "1")]
            sandbox_id: String,
            #[prost(string, tag = "2")]
            kind: String,
            #[prost(string, tag = "3")]
            owner_user: String,
            #[prost(string, tag = "4")]
            owning_task: String,
            #[prost(string, tag = "5")]
            authorizing_capability: String,
            #[prost(uint32, tag = "6")]
            effective_cpu_millicores: u32,
            #[prost(string, tag = "7")]
            label: String,
        }

        #[derive(Clone, PartialEq, prost::Message)]
        struct LegacyRecipeLaunched {
            #[prost(string, tag = "1")]
            recipe_id: String,
            #[prost(string, tag = "2")]
            name: String,
            #[prost(string, tag = "3")]
            sandbox_id: String,
            #[prost(string, tag = "4")]
            lifecycle_capability_id: String,
            #[prost(string, tag = "5")]
            network_policy_capability_id: String,
            #[prost(string, tag = "6")]
            exec_capability_id: String,
        }

        let legacy_created = LegacySandboxCreated {
            sandbox_id: "sbx-legacy".to_string(),
            kind: "native_linux".to_string(),
            owner_user: "op".to_string(),
            owning_task: String::new(),
            authorizing_capability: "cap-1".to_string(),
            effective_cpu_millicores: 2000,
            label: "legacy".to_string(),
        };
        let decoded = proxenos_proto::audit::SandboxCreatedPayload::decode(
            legacy_created.encode_to_vec().as_slice(),
        )
        .expect("decode legacy sandbox.created blob");
        assert_eq!(decoded.sandbox_id, "sbx-legacy");
        assert_eq!(decoded.effective_cpu_millicores, 2000);
        assert!(decoded.mounts.is_empty());

        let legacy_launched = LegacyRecipeLaunched {
            recipe_id: "rcp-legacy".to_string(),
            name: "claude-code".to_string(),
            sandbox_id: "sbx-legacy".to_string(),
            lifecycle_capability_id: "cap-2".to_string(),
            network_policy_capability_id: "cap-3".to_string(),
            exec_capability_id: "cap-4".to_string(),
        };
        let decoded = proxenos_proto::audit::RecipeLaunchedPayload::decode(
            legacy_launched.encode_to_vec().as_slice(),
        )
        .expect("decode legacy recipe.launched blob");
        assert_eq!(decoded.recipe_id, "rcp-legacy");
        assert!(decoded.mounts.is_empty());
    }

    #[test]
    fn proto_audited_markers_match_registered_kinds() {
        let proto_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../proto/audit_events.proto"
        );
        let proto = std::fs::read_to_string(proto_path)
            .expect("read proto/audit_events.proto for drift check");

        let mut proto_kinds: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for line in proto.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("// AUDITED: kind = \"")
                && let Some(end) = rest.find('"')
            {
                proto_kinds.insert(rest[..end].to_string());
            }
        }

        let registered: std::collections::BTreeSet<String> = REGISTERED_AUDIT_KINDS
            .iter()
            .map(|s| (*s).to_string())
            .collect();

        assert_eq!(
            proto_kinds, registered,
            "// AUDITED markers in proto/audit_events.proto do not match \
             REGISTERED_AUDIT_KINDS. Every `// AUDITED: kind = \"X\"` in the proto \
             file must have a corresponding `impl AuditPayload for ... {{ const KIND = \"X\" }}` \
             in proxenos-audit, and vice versa."
        );
    }

    #[test]
    fn grant_denial_reason_strings_round_trip() {
        use prost::Message;
        // The NETWORK_DENIAL_REASONS idiom: every reason survives the
        // prost-encoded payload, so a silent rename of an append-only
        // discriminant fails here.
        for reason in GRANT_DENIAL_REASONS {
            let payload = proxenos_proto::audit::GrantDeniedPayload {
                reason: (*reason).to_string(),
                class: "inference-egress".to_string(),
                enforcement_point: "inference_egress".to_string(),
                ..Default::default()
            };
            let decoded = proxenos_proto::audit::GrantDeniedPayload::decode(
                payload.encode_to_vec().as_slice(),
            )
            .expect("decode GrantDeniedPayload");
            assert_eq!(&decoded.reason, reason);
        }
    }

    /// gortyn/phase-6 (P6-17): the runtime-approval appends keep their
    /// PRESENCE through the wire. The load-bearing row is `counted` absent: a
    /// `ledger_unavailable` on the approval path makes no claim about a spend
    /// (Q01), so it must read back ABSENT — never as `false`, which would claim
    /// "known unspent". `approved` likewise exists only where set (R2-Q05),
    /// and `factor_failure` only on an `approval_failed` row.
    #[test]
    fn grant_approval_fields_round_trip_with_their_presence() {
        use prost::Message;
        use proxenos_proto::audit::{GrantAllowedPayload, GrantDeniedPayload};

        let decode_denied =
            |p: &GrantDeniedPayload| GrantDeniedPayload::decode(p.encode_to_vec().as_slice());

        // A ledger fault at the spend: the grant named, `counted` ABSENT.
        let ledger = GrantDeniedPayload {
            reason: "ledger_unavailable".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            human_in_loop: Some(true),
            grant_id: "github-push-mac-dev".into(),
            counted: None,
            approval_timeout_secs: Some(30),
            approval_wait_ms: Some(0),
            ..Default::default()
        };
        let back = decode_denied(&ledger).expect("decode");
        assert_eq!(back.counted, None, "absent stays absent — never false");
        assert_eq!(back.grant_id, "github-push-mac-dev");
        assert_eq!(back.approval_wait_ms, Some(0), "a measured 0 ms survives");
        assert_eq!(back.approved, None);
        assert_eq!(back.factor_failure, None);
        assert_eq!(back, ledger);

        // A known unspent exit and a finite spend are the two PRESENT values.
        for counted in [false, true] {
            let row = GrantDeniedPayload {
                reason: "approval_timeout".into(),
                counted: Some(counted),
                approval_backoff_secs: Some(60),
                ..ledger.clone()
            };
            assert_eq!(decode_denied(&row).unwrap().counted, Some(counted));
        }

        // An approved-then-lapsed denial: the verifier's reason, the factor
        // engaged, `approved` present and true.
        let lapsed = GrantDeniedPayload {
            reason: "no_matching_grant".into(),
            counted: Some(true),
            factor_kind: "macos_secure_enclave".into(),
            factor_policy: "biometry_current_set".into(),
            factor_key_fp: format!("sha256:{}", "ab".repeat(32)),
            factor_registration: "seat_enrolled".into(),
            approved: Some(true),
            ..ledger.clone()
        };
        assert_eq!(decode_denied(&lapsed).unwrap(), lapsed);

        // An exhausted (or erring) spend AFTER readiness (R2-Q05): the factor
        // was engaged, so its fields are present, but nobody approved —
        // `approved` stays ABSENT, never `false`, and the known-unspent exit
        // keeps `counted` present and false.
        let exhausted = GrantDeniedPayload {
            reason: "budget_exhausted".into(),
            counted: Some(false),
            approved: None,
            ..lapsed.clone()
        };
        let back = decode_denied(&exhausted).unwrap();
        assert_eq!(back.approved, None, "engaged, never approved: absent");
        assert_eq!(back.counted, Some(false));
        assert_eq!(back.factor_kind, "macos_secure_enclave");
        assert_eq!(back.factor_registration, "seat_enrolled");
        assert_eq!(back, exhausted);

        // A failed factor names which way it failed.
        let failed = GrantDeniedPayload {
            reason: "approval_failed".into(),
            counted: Some(true),
            factor_failure: Some("not_matched".into()),
            ..lapsed.clone()
        };
        let back = decode_denied(&failed).unwrap();
        assert_eq!(back.factor_failure.as_deref(), Some("not_matched"));
        assert_eq!(back.approved, Some(true), "carried from the base row");

        let allowed = GrantAllowedPayload {
            grant_id: "github-push-mac-dev".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            counted: true,
            human_in_loop: Some(true),
            factor_kind: "macos_secure_enclave".into(),
            factor_policy: "biometry_current_set".into(),
            factor_key_fp: format!("sha256:{}", "cd".repeat(32)),
            factor_registration: "seat_enrolled".into(),
            approval_wait_ms: Some(877),
            approval_timeout_secs: Some(30),
            ..Default::default()
        };
        assert_eq!(
            GrantAllowedPayload::decode(allowed.encode_to_vec().as_slice()).unwrap(),
            allowed
        );
    }

    /// gortyn/phase-6 (P6-17), the INERT half: a `grant.*` row that sets no
    /// approval field — every row 6.4a writes — is BYTE-IDENTICAL to a
    /// pre-phase-6 row, and a pre-phase-6 row reads back with every approval
    /// field absent (a legacy denial's `counted` is `None`, not `false`). The
    /// expected bytes are spelled out field by field, so an approval field that
    /// started being emitted by default would change them.
    #[test]
    fn a_row_without_approval_fields_is_the_pre_phase_6_row() {
        use prost::Message;
        use proxenos_proto::audit::{GrantAllowedPayload, GrantDeniedPayload};

        fn field(tag: u8, value: &str) -> Vec<u8> {
            let mut out = vec![(tag << 3) | 2, u8::try_from(value.len()).unwrap()];
            out.extend_from_slice(value.as_bytes());
            out
        }

        let denied = GrantDeniedPayload {
            reason: "prompt_unavailable".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            advisory: true,
            ..Default::default()
        };
        let mut expected = field(1, "prompt_unavailable");
        expected.extend(field(2, "ssh-signing"));
        expected.extend(field(3, "ssh_signing"));
        expected.extend([4 << 3, 1]); // advisory = true, a varint
        assert_eq!(denied.encode_to_vec(), expected);
        let back = GrantDeniedPayload::decode(expected.as_slice()).unwrap();
        assert_eq!(
            (
                back.human_in_loop,
                back.counted,
                back.approved,
                back.factor_failure,
                back.approval_wait_ms,
                back.approval_timeout_secs,
                back.approval_backoff_secs,
            ),
            (None, None, None, None, None, None, None)
        );
        assert!(back.grant_id.is_empty() && back.factor_kind.is_empty());

        let allowed = GrantAllowedPayload {
            grant_id: "g-sign".into(),
            class: "ssh-signing".into(),
            enforcement_point: "ssh_signing".into(),
            counted: true,
            ..Default::default()
        };
        let mut expected = field(1, "g-sign");
        expected.extend(field(2, "ssh-signing"));
        expected.extend(field(3, "ssh_signing"));
        expected.extend([4 << 3, 1]); // counted = true
        assert_eq!(allowed.encode_to_vec(), expected);
        let back = GrantAllowedPayload::decode(expected.as_slice()).unwrap();
        assert_eq!(back.human_in_loop, None);
        assert_eq!(back.approval_timeout_secs, None);
    }

    /// The seven `AGENT_REQUEST_REASONS` entries the broker crate does NOT
    /// produce: the daemon door's own, plus this phase's six. Named here so
    /// the scrape below can subtract them and compare the rest EXACTLY —
    /// a subset assertion would pass against a broker reason that quietly
    /// vanished.
    const AGENT_REASONS_NOT_FROM_THE_BROKER: &[&str] = &[
        "capability_denied",
        "self_dial",
        "peer_stream_limit",
        "sign_capacity",
        "unregistered_refusal_reason",
        "peer_unreachable",
        "stream_lost",
    ];

    /// gortyn/6.2 P6-8: the runtime twin of the compile-time bijection
    /// beside [`AGENT_REFUSAL_GLOSSES`] — every registered reason resolves
    /// to its gloss and nothing else does; the content rule holds; and the
    /// PRD's drafted text is used verbatim. The `const` block is the guard
    /// (a reason appended without a gloss does not compile); this names it.
    #[test]
    fn agent_refusal_glosses_cover_every_registered_reason() {
        let reasons: std::collections::BTreeSet<&str> =
            AGENT_REQUEST_REASONS.iter().copied().collect();
        let glossed: std::collections::BTreeSet<&str> =
            AGENT_REFUSAL_GLOSSES.iter().map(|(r, _)| *r).collect();
        assert_eq!(
            glossed.len(),
            AGENT_REFUSAL_GLOSSES.len(),
            "a duplicate gloss"
        );
        assert_eq!(glossed, reasons);
        for reason in AGENT_REQUEST_REASONS {
            let gloss =
                agent_refusal_gloss(reason).unwrap_or_else(|| panic!("{reason} has no gloss"));
            assert!(
                !gloss.is_empty() && gloss.len() <= AGENT_REFUSAL_GLOSS_MAX_BYTES,
                "{reason}: {gloss}"
            );
            assert!(
                gloss
                    .bytes()
                    .all(|b| (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\'),
                "{reason}: {gloss}"
            );
        }
        for unregistered in ["", "not_a_reason", "KEY_NOT_COVERED", "key_not_covered "] {
            assert_eq!(agent_refusal_gloss(unregistered), None, "{unregistered:?}");
        }
        assert_eq!(
            agent_refusal_gloss("prompt_unavailable"),
            Some(
                "this sandbox may not ask for approval; the request is outside what was pre-approved"
            ),
            "the PRD's drafted gloss (§The normative surface), verbatim"
        );
    }

    /// The runtime twin of the compile-time bijection beside
    /// [`NETWORK_DENIAL_GLOSSES`] (`future/0214`): every registered network
    /// denial reason resolves to its gloss and nothing else does, and the
    /// content rule holds. The `const` block is the build guard; this is the
    /// pin a splice can red.
    #[test]
    fn network_denial_glosses_cover_every_registered_reason() {
        let reasons: std::collections::BTreeSet<&str> =
            NETWORK_DENIAL_REASONS.iter().copied().collect();
        let glossed: std::collections::BTreeSet<&str> =
            NETWORK_DENIAL_GLOSSES.iter().map(|(r, _)| *r).collect();
        assert_eq!(
            glossed.len(),
            NETWORK_DENIAL_GLOSSES.len(),
            "a duplicate gloss"
        );
        assert_eq!(glossed, reasons);
        for reason in NETWORK_DENIAL_REASONS {
            let gloss =
                network_denial_gloss(reason).unwrap_or_else(|| panic!("{reason} has no gloss"));
            assert!(
                !gloss.is_empty() && gloss.len() <= NETWORK_DENIAL_GLOSS_MAX_BYTES,
                "{reason}: {gloss}"
            );
            assert!(
                gloss
                    .bytes()
                    .all(|b| (0x20..=0x7e).contains(&b) && b != b'"' && b != b'\\'),
                "{reason}: {gloss}"
            );
        }
        for unregistered in ["", "not_a_reason", "DESTINATION_NOT_IN_POLICY", "internal "] {
            assert_eq!(network_denial_gloss(unregistered), None, "{unregistered:?}");
        }
    }

    /// The operator's ruled words for the egress notice's glosses (2026-11-04,
    /// the #812 wording brief's Part A: a technical writer's base, fact-checked
    /// against the code), verbatim, with `destination_address_private`'s as
    /// reworded on 2026-12-22, when the recipe editor got its control
    /// (`owed/release-readiness/t13/27`). A reword is the operator's, so it reds
    /// here first.
    #[test]
    fn the_network_glosses_are_the_operators_ruled_words() {
        for (reason, ruled) in [
            (
                "destination_not_in_policy",
                "the network rules do not allow this destination; your user can add it, or its host group, in the recipe editor, then relaunch; retrying here will not help",
            ),
            (
                "protocol_not_allowed",
                "the network rules allow this host but not this protocol or port; your user can change that in the recipe editor, then relaunch; retrying here will not help",
            ),
            (
                "capability_revoked",
                "this sandbox's network permission, or its .mesh permission, was revoked; your user must relaunch it from a session that stays open; retrying here will not help",
            ),
            (
                "capability_expired",
                "this sandbox's network permission, or its permission to reach .mesh machines, expired; your user must relaunch this sandbox; retrying here will not help",
            ),
            (
                "policy_disagrees_with_capability",
                "this sandbox's network rules and its permissions disagree; nothing in the sandbox can fix it; tell your user, who can relaunch it; retrying here will not help",
            ),
            (
                "mitm_with_brokered_credentials",
                "Proxenos never intercepts or rewrites a connection that would carry credentials it supplies to this sandbox; tell your user; retrying will not help",
            ),
            (
                "bandwidth_exceeded",
                "this connection went over a bandwidth limit set for this sandbox; nothing in the sandbox can change that limit; tell your user before retrying",
            ),
            (
                "dns_resolution_failed",
                "this host could not look up this name (no answer, or it timed out); it may be temporary: retry once later, and if it fails again, tell your user",
            ),
            (
                "destination_unreachable",
                "the destination did not answer; it may be down: retry once later, and if it fails again, tell your user",
            ),
            (
                "internal",
                "a fault inside Proxenos, not caused by this request; nothing in the sandbox can fix it; retry once later, and if it fails again, tell your user",
            ),
            (
                "mesh_unavailable",
                "this host's link to your user's other machines (.mesh names) is off; your user must enable it, restart Proxenos, then relaunch; retrying here will not help",
            ),
            (
                "mesh_self_target",
                "this .mesh name is the machine this sandbox runs on, which is never reached this way; tell your user if the recipe names the wrong one; retrying will not help",
            ),
            (
                "mesh_seat_unpinned",
                "this host has not yet recorded that machine's SSH host key; your user must ssh to it once from this host, then relaunch; retrying here will not help",
            ),
            (
                "mesh_stream_limit",
                "this sandbox already has its maximum number of open .mesh connections; close one, then retry",
            ),
            (
                "destination_address_forbidden",
                "this name resolves to an address that is never allowed (loopback, link-local, multicast and similar); no setting changes this; retrying will not help",
            ),
            (
                "destination_address_private",
                "this name resolves to a private address; your user can allow it for this name in the recipe editor, then relaunch; retrying here will not help",
            ),
            (
                "mesh_target_stream_limit",
                "the sandboxes on this host together already have the maximum number of open .mesh connections to that machine; retry when one has closed",
            ),
        ] {
            assert_eq!(
                network_denial_gloss(reason),
                Some(ruled),
                "{reason}: the operator's ruled words, verbatim"
            );
        }
        assert_eq!(
            NETWORK_DENIAL_GLOSSES.len(),
            17,
            "every reason's ruled words are pinned"
        );
    }

    /// The operator's ruling on the glosses (2026-10-05, applied by the
    /// gortyn/6.3 text sub-PR): nine re-voiced texts, verbatim, so a silent
    /// edit of the operator's words fails here; and X3's vocabulary over the
    /// WHOLE table: a grant is "reissued", never renewed (decision 11: the
    /// record is new, not extended). The other 36 kept their drafted words;
    /// `prompt_unavailable`'s is pinned above.
    #[test]
    fn the_glosses_are_the_operators_ruled_words() {
        for (reason, ruled) in [
            (
                "budget_exhausted",
                "the grant covering this request has no uses left; do not retry until it is reissued; ask your user",
            ),
            (
                "grant_expired",
                "the grant covering this request has expired; ask your user to have it reissued",
            ),
            (
                "class_window_exceeded",
                "the grant covering this request is valid for longer than its class allows and must be reissued; ask your user",
            ),
            (
                "approval_timeout",
                "the operator did not approve within the timeout; ask your user before retrying",
            ),
            // Ruled again on 2026-12-27 (`future/0214`).
            (
                "approval_declined",
                "the operator declined this request; do not retry it or use this key for the same destination again, in any command, without asking your user",
            ),
            (
                "approval_withdrawn",
                "withdrawn before an answer: the client disconnected or this seat is stopping; a retry asks again (and spends another use of a finite allowance)",
            ),
            (
                "unknown_type",
                "this agent does not know this request type; only listing keys and signing are available",
            ),
            (
                "unsupported_extension",
                "this agent does not support this protocol extension; only session-bind and query are available",
            ),
            (
                "peer_stream_limit",
                "the key-holding seat is at its limit of streams from this seat; retry later on a new connection",
            ),
            // Ruled later, on 2026-12-23.
            (
                "target_service_unverified",
                "this seat could not confirm that the SSH server (sshd) holds the port, so it did not connect you.",
            ),
            // And on 2026-12-25.
            (
                "no_capability_key",
                "a seat in this request has no capability key in the fleet membership, so no grant can apply; ask your user",
            ),
        ] {
            assert_eq!(
                agent_refusal_gloss(reason),
                Some(ruled),
                "{reason}: the operator's ruled words, verbatim"
            );
        }
        for (reason, gloss) in AGENT_REFUSAL_GLOSSES {
            for word in ["renew", "re-issue"] {
                assert!(
                    !gloss.to_ascii_lowercase().contains(word),
                    "{reason}: {gloss:?} says {word:?}; a grant is reissued (X3)"
                );
            }
        }
    }

    #[test]
    fn agent_request_reason_strings_round_trip() {
        use prost::Message;
        // The NETWORK_DENIAL_REASONS idiom: every reason survives the
        // prost-encoded payload, so a silent rename fails here even if the
        // scrape's anchor were to rot.
        for reason in AGENT_REQUEST_REASONS {
            let payload = proxenos_proto::audit::AgentRequestPayload {
                reason: (*reason).to_string(),
                outcome: "refused".to_string(),
                ..Default::default()
            };
            let decoded = proxenos_proto::audit::AgentRequestPayload::decode(
                payload.encode_to_vec().as_slice(),
            )
            .expect("decode AgentRequestPayload");
            assert_eq!(&decoded.reason, reason);
        }
    }

    #[test]
    fn agent_request_reasons_match_the_broker_vocabulary_source() {
        // The `grant_denial_reasons_match_the_deny_reason_source` mould, aimed
        // at the ssh-agent broker's refusal vocabulary — which until gortyn/4.2
        // was pinned only inside that crate's own test file although every
        // string rides the hash chain.
        //
        // The anchor is the broker's TEST file rather than its source, and that
        // is a deliberate second-best. The 40 strings are the union of four
        // `as_str` tables and a handful of literal `Record::refused` sites, so
        // the source has no single anchor; landing one there would be a change
        // to the protocol-core crate, whose diff over gortyn/phase-4 must stay
        // EMPTY (P4-31). `driver_table.rs`'s `REASONS` is the one place that
        // already enumerates them, and its own cardinality assertion keeps it
        // honest.
        let src_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../proxenos-ssh-agent-broker/tests/integration/driver_table.rs"
        );
        let src = std::fs::read_to_string(src_path)
            .expect("read the broker's driver_table.rs for the reason-vocabulary drift check");
        let body = src
            .split_once("const REASONS: &[&str] = &[")
            .expect("REASONS not found — the scrape anchor moved")
            .1;
        let body = body.split_once("\n];").expect("REASONS is unclosed").0;
        let scraped: std::collections::BTreeSet<String> = body
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                // `    "key_not_covered",` — comment lines carry no quote.
                let rest = line.strip_prefix('"')?;
                Some(rest.split_once('"')?.0.to_string())
            })
            .collect();
        assert!(
            scraped.len() > 20,
            "scraped {} strings from the broker's REASONS — the scrape is broken, \
             not the vocabulary",
            scraped.len()
        );
        let ours: std::collections::BTreeSet<String> = AGENT_REQUEST_REASONS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        assert_eq!(
            ours.len(),
            AGENT_REQUEST_REASONS.len(),
            "AGENT_REQUEST_REASONS contains a duplicate"
        );
        let not_brokers: std::collections::BTreeSet<String> = AGENT_REASONS_NOT_FROM_THE_BROKER
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let from_broker: std::collections::BTreeSet<String> =
            ours.difference(&not_brokers).cloned().collect();
        assert_eq!(
            from_broker, scraped,
            "AGENT_REQUEST_REASONS minus the daemon-and-mesh-produced strings must \
             equal the ssh-agent broker's own REASONS vocabulary. A new broker \
             refusal reason needs a line in AGENT_REQUEST_REASONS and in the \
             AgentRequestPayload comment block in proto/audit_events.proto; \
             renaming or removing one is forbidden by the audit-stability \
             invariant."
        );
        // Every grant-plane denial is relayable as a sign refusal, so the
        // registered signing vocabulary must cover the denial vocabulary too —
        // the property the dialing seat's relay gate leans on.
        for reason in GRANT_DENIAL_REASONS {
            assert!(
                ours.contains(*reason),
                "{reason} is a grant denial a sign refusal can carry, so it must be \
                 in AGENT_REQUEST_REASONS"
            );
        }
    }

    #[test]
    fn grant_denial_reasons_match_the_deny_reason_source() {
        // The half a const-only mirror cannot do: read `proxenos-grants`'s own
        // `DenyReason::as_str` match arms and assert set-equality with the
        // registered vocabulary. A new variant landing there without a line
        // here fails CI, instead of putting an unregistered string on the hash
        // chain the first time its failure mode fires in production.
        //
        // Source-reading rather than a dependency edge, and by the mechanics
        // `proto_audited_markers_match_registered_kinds` already proves out:
        // an audit -> grants edge would exist solely for this test, on a leaf
        // crate every other crate takes.
        let src_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../proxenos-grants/src/verify.rs"
        );
        let src = std::fs::read_to_string(src_path)
            .expect("read proxenos-grants/src/verify.rs for the DenyReason drift check");
        let body = src
            .split_once("    pub fn as_str(&self) -> &'static str {")
            .expect("DenyReason::as_str not found — the scrape anchor moved")
            .1;
        let body = body
            .split_once("\n    }")
            .expect("as_str body is unclosed")
            .0;
        let scraped: std::collections::BTreeSet<String> = body
            .lines()
            .filter_map(|line| {
                // `            Self::NoGrantSet => "no_grant_set",`
                let (_, rest) = line.trim().split_once("=> \"")?;
                Some(rest.split_once('"')?.0.to_string())
            })
            .collect();
        assert!(
            !scraped.is_empty(),
            "scraped zero arms from DenyReason::as_str — the scrape is broken, \
             not the vocabulary"
        );
        let registered: std::collections::BTreeSet<String> = GRANT_DENIAL_REASONS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        assert_eq!(
            scraped, registered,
            "GRANT_DENIAL_REASONS must equal proxenos_grants::DenyReason::as_str's \
             arms. A new DenyReason variant needs a line in GRANT_DENIAL_REASONS \
             and in the GrantDeniedPayload comment block in \
             proto/audit_events.proto; renaming or removing one is forbidden by \
             the audit-stability invariant."
        );
    }

    /// gortyn/phase-6 (P6-16): the local-only set is SCRAPE-PROVED, in two
    /// halves, against `proxenos-grants`'s own source — the
    /// `grant_denial_reasons_match_the_deny_reason_source` mould.
    ///
    /// 1. It equals exactly the `approval_*` arms of `DenyReason::as_str`: an
    ///    approval outcome is the one kind of reason only a local ask can
    ///    author, so a fifth one cannot land without being classified here —
    ///    and a reason that is NOT an approval outcome cannot be excluded from
    ///    a relay by accident.
    /// 2. The shared verify path constructs none of them: outside the
    ///    cosmetic `specificity` ranking, `verify.rs`'s production code never
    ///    names a `DenyReason::Approval*` variant. `verify` is what a PEER's
    ///    verdict runs (the tenant), so a peer's honest refusal can never
    ///    carry one — the reason a relay may refuse them.
    #[test]
    fn local_only_reasons_are_exactly_the_approval_outcomes() {
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../proxenos-grants/src/verify.rs"
        ))
        .expect("read proxenos-grants/src/verify.rs for the local-only scrape")
        .replace("\r\n", "\n");

        let as_str = src
            .split_once("    pub fn as_str(&self) -> &'static str {")
            .expect("DenyReason::as_str not found — the scrape anchor moved")
            .1
            .split_once("\n    }")
            .expect("as_str body is unclosed")
            .0;
        let approval_arms: std::collections::BTreeSet<&str> = as_str
            .lines()
            .filter_map(|line| line.trim().split_once("=> \""))
            .filter_map(|(_, rest)| rest.split_once('"').map(|(s, _)| s))
            .filter(|s| s.starts_with("approval_"))
            .collect();
        let local_only: std::collections::BTreeSet<&str> =
            LOCAL_ONLY_REASONS.iter().copied().collect();
        assert_eq!(
            local_only.len(),
            LOCAL_ONLY_REASONS.len(),
            "LOCAL_ONLY_REASONS contains a duplicate"
        );
        assert_eq!(
            approval_arms, local_only,
            "LOCAL_ONLY_REASONS must be exactly DenyReason::as_str's approval_* \
             arms: an approval outcome only a local ask can author must be \
             excluded from every peer-reason relay, and nothing else may be"
        );
        assert_eq!(
            local_only.len(),
            4,
            "the four approval outcomes (PRD decision 3, O1 RULED 2026-09-29)"
        );
        for reason in LOCAL_ONLY_REASONS {
            assert!(
                GRANT_DENIAL_REASONS.contains(reason),
                "{reason} must be a registered grant.denied reason"
            );
            assert!(
                AGENT_REQUEST_REASONS.contains(reason),
                "{reason} must be a registered agent.request reason"
            );
        }

        // Half 2: the production code, less the one function that only ranks.
        let production = src
            .split_once("\n#[cfg(test)]\nmod tests")
            .map_or(src.as_str(), |(before, _)| before);
        let (before, after) = production
            .split_once("fn specificity(")
            .expect("specificity not found — the scrape anchor moved");
        let after = after
            .split_once("\n}\n")
            .expect("specificity has a closing brace")
            .1;
        let unranked = format!("{before}{after}");
        assert!(
            !unranked.contains("DenyReason::Approval"),
            "the shared verify path must never construct an approval outcome: \
             it is what a peer's verdict runs, and an approval reason on a \
             peer's refusal is the forgery the relays refuse"
        );
    }

    // --- Documentation-currency guards (the "docs currency" invariant) ---
    // The few hard, code-derived numbers cited in the top-level docs — the
    // registered-audit-kind count and the workspace version — each have a single
    // source of truth in code. These tests fail if a doc copy drifts from it,
    // the same tripwire spirit as `proto_audited_markers_match_registered_kinds`.

    fn read_workspace_doc(rel: &str) -> String {
        let path = format!("{}/../../{}", env!("CARGO_MANIFEST_DIR"), rel);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {path} for docs-currency check: {e}"))
    }

    /// Collapse runs of whitespace to single spaces, so a citation that wraps
    /// across lines in the source still matches a contiguous needle.
    fn flatten_ws(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The `path_kind_str` / `backend_kind_str` invariant, mechanically: each
    /// is the ONE mapping for its enum, so neither enum may reach a log line
    /// through `Debug`. `{:?}` renders the variant name (`Direct`, `Mlx`)
    /// while every wire field and audit payload carries the lowercase
    /// discriminant, and a seat that prints both spellings of one value is the
    /// drift those functions exist to prevent (found in gortyn/2.3: the ssh
    /// close lines said `path_kind=Direct` beside their own audit row's
    /// `direct`). A source-shape guard, in the spirit of the docs-currency
    /// tests above — it cannot fail at runtime, only at authoring time.
    #[test]
    fn discriminant_enums_never_reach_a_log_line_through_debug() {
        // The tracing field patterns that render one of these enums with `?`.
        const FORBIDDEN: &[(&str, &str)] = &[
            ("path_kind = ?", "proxenos_mesh::path_kind_str(…)"),
            (
                "kind = ?backend.kind",
                "proxenos_pools::types::backend_kind_str(…)",
            ),
        ];
        let crates_dir = format!("{}/..", env!("CARGO_MANIFEST_DIR"));
        let mut stack = vec![std::path::PathBuf::from(&crates_dir)];
        let mut scanned = 0_usize;
        let mut offenders: Vec<String> = Vec::new();
        while let Some(dir) = stack.pop() {
            let entries =
                std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
            for entry in entries {
                let path = entry.expect("directory entry").path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if path.is_dir() {
                    // `target/` holds generated copies of workspace sources.
                    if name != "target" {
                        stack.push(path);
                    }
                    continue;
                }
                if !name.ends_with(".rs") || path.ends_with("proxenos-audit/src/lib.rs") {
                    continue; // this file spells the needles out as literals
                }
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
                scanned += 1;
                for (lineno, line) in text.lines().enumerate() {
                    for (needle, use_instead) in FORBIDDEN {
                        if line.contains(needle) {
                            offenders.push(format!(
                                "{}:{}: `{needle}` renders the enum with Debug; use {use_instead}",
                                path.display(),
                                lineno + 1,
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            scanned > 100,
            "the workspace scan found only {scanned} source files"
        );
        assert!(
            offenders.is_empty(),
            "`path_kind_str` / `backend_kind_str` are the ONE mapping for their \
             enum (docs/architecture/invariants.md, Capabilities): {offenders:#?}"
        );
    }

    /// The retired-kind rule's early warning (docs/architecture/invariants.md,
    /// Audit & identity). The rule's check is the write step's refusal
    /// (`AuditError::RetiredKind`, pinned by the `sqlite` tests
    /// `append_refuses_a_retired_kind_and_leaves_the_chain_unchanged` and its
    /// three siblings); it fires only when a path runs. This scan fails at
    /// authoring time instead, on every `nextest` run, and its checks are not
    /// extended: a gap found in it later is not patched, because the refusal
    /// covers it.
    /// What it checks: each kind in `RETIRED_KINDS` stays registered, so rows
    /// that carry it still decode; no line under `crates/`, tests included,
    /// NAMES a retired payload type unless the line decodes it
    /// (`<Type>::decode`); only this file names the types otherwise, for their
    /// `impl AuditPayload` and `RETIRED_KINDS`, so the type check skips it; and
    /// no line quotes a retired kind as a string literal (`"mesh.a2a_served"`),
    /// this file included, where only its `const KIND` lines and its test
    /// module may. Known gaps, left open: the type check skips this file, a
    /// kind computed at runtime (`format!`, a concatenation) is not caught, and
    /// only `.rs` files under `crates/` are read.
    #[test]
    fn retired_audit_kinds_are_never_constructed() {
        // (retired payload type, its kind from its own impl, the type that
        // replaced it), one row per `RETIRED_KINDS` entry, in its order.
        const RETIRED_TYPES: &[(&str, &str, &str)] = &[
            (
                "MeshA2aRequestedPayload",
                <proxenos_proto::audit::MeshA2aRequestedPayload as AuditPayload>::KIND,
                "MeshStoaRequestedPayload",
            ),
            (
                "MeshA2aServedPayload",
                <proxenos_proto::audit::MeshA2aServedPayload as AuditPayload>::KIND,
                "MeshStoaServedPayload",
            ),
        ];
        assert_eq!(
            RETIRED_TYPES.len(),
            RETIRED_KINDS.len(),
            "one (retired type, kind, replacement) row per RETIRED_KINDS entry"
        );
        // The rows pair with `RETIRED_KINDS` by position, so each pair is
        // checked: two swapped rows have the same length.
        let retired: Vec<(&str, &str, &str)> = RETIRED_TYPES
            .iter()
            .zip(RETIRED_KINDS)
            .map(|((retired, own_kind, replacement), kind)| {
                assert_eq!(
                    own_kind, kind,
                    "the row for {retired} pairs with RETIRED_KINDS entry {kind}"
                );
                (*retired, *kind, *replacement)
            })
            .collect();
        let retired = retired.as_slice();
        for (_, kind, _) in retired {
            assert!(
                REGISTERED_AUDIT_KINDS.contains(kind),
                "retired kind {kind} must stay registered, so rows that carry it decode"
            );
        }
        // Per entry: its construction (`<Type> {`), its decode, its kind as a
        // literal. Built once, not per scanned line.
        let needles: Vec<(String, String, String)> = retired
            .iter()
            .map(|(retired, kind, replacement)| {
                (
                    format!("{replacement} {{"),
                    format!("{retired}::decode"),
                    format!("\"{kind}\""),
                )
            })
            .collect();
        let crates_dir = format!("{}/..", env!("CARGO_MANIFEST_DIR"));
        let mut stack = vec![std::path::PathBuf::from(&crates_dir)];
        let mut scanned = 0_usize;
        let mut offenders: Vec<String> = Vec::new();
        // This file's `const KIND` lines for the retired kinds, seen by the
        // literal check: proof that the check reached this file.
        let mut own_kind_consts = 0_usize;
        // Each replacement must be found built (`<Type> {`) under crates/: the
        // scan then provably reaches the code that writes these rows, so a scan
        // that stopped reaching it fails rather than passing on nothing.
        let mut replacements_seen = vec![false; retired.len()];
        while let Some(dir) = stack.pop() {
            let entries =
                std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
            for entry in entries {
                let path = entry.expect("directory entry").path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if path.is_dir() {
                    // `target/` holds generated copies of workspace sources.
                    if name != "target" {
                        stack.push(path);
                    }
                    continue;
                }
                if !name.ends_with(".rs") {
                    continue;
                }
                // This file names the types for their impls, so the type check
                // skips it; the literal check does not.
                let own = path.ends_with("proxenos-audit/src/lib.rs");
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
                scanned += 1;
                let own_tests_from = if own {
                    let at = text.lines().position(|l| l == "mod tests {");
                    Some(at.expect("this file's `mod tests {` line"))
                } else {
                    None
                };
                for (lineno, line) in text.lines().enumerate() {
                    for (i, ((retired, kind, replacement), (built, decode, literal))) in
                        retired.iter().zip(&needles).enumerate()
                    {
                        if !own {
                            if line.contains(built.as_str()) {
                                replacements_seen[i] = true;
                            }
                            if line.contains(retired) && !line.contains(decode.as_str()) {
                                offenders.push(format!(
                                    "{}:{}: names {retired}, the RETIRED {kind}, outside a \
                                     decode; use {replacement}",
                                    path.display(),
                                    lineno + 1,
                                ));
                            }
                        }
                        if !line.contains(literal.as_str()) {
                            continue;
                        }
                        if let Some(tests_from) = own_tests_from {
                            if lineno >= tests_from {
                                continue; // this test's own table and doc
                            }
                            if line.trim_start().starts_with("const KIND: &'static str = ") {
                                own_kind_consts += 1;
                                continue;
                            }
                        }
                        offenders.push(format!(
                            "{}:{}: spells the RETIRED kind {kind} as a literal; build \
                             the row with build_event from {replacement}",
                            path.display(),
                            lineno + 1,
                        ));
                    }
                }
            }
        }
        assert!(
            scanned > 100,
            "the workspace scan found only {scanned} source files"
        );
        assert_eq!(
            own_kind_consts,
            retired.len(),
            "the literal check must reach proxenos-audit/src/lib.rs and see each retired \
             kind's `const KIND` line there"
        );
        for (seen, (_, _, replacement)) in replacements_seen.iter().zip(retired) {
            assert!(
                seen,
                "no `{replacement} {{` construction found under crates/: the scan no \
                 longer reaches the code that writes these rows"
            );
        }
        assert!(
            offenders.is_empty(),
            "no line under crates/ may build or quote a RETIRED audit kind \
             (docs/architecture/invariants.md, Audit & identity): {offenders:#?}"
        );
    }

    #[test]
    fn docs_cite_current_audit_kind_count() {
        let count = REGISTERED_AUDIT_KINDS.len();
        let claude = flatten_ws(&read_workspace_doc("CLAUDE.md"));
        let needle = format!("kinds total **{count}**");
        // EVERY occurrence, not merely one. CLAUDE.md cites this count twice —
        // the status snapshot and the Audit & identity invariant line — and a
        // `contains` check passes as soon as either is current, so a half-done
        // count bump used to ship a silently stale citation. Found by a splice
        // that reverted one line and stayed green (gortyn/1.1).
        let cited: Vec<&str> = claude
            .match_indices("kinds total **")
            .map(|(at, m)| {
                let rest = &claude[at + m.len()..];
                &rest[..rest.find("**").unwrap_or(rest.len())]
            })
            .collect();
        assert!(
            !cited.is_empty(),
            "CLAUDE.md must cite the registered-audit-kind count as `{needle}` \
             (REGISTERED_AUDIT_KINDS.len() = {count})."
        );
        assert!(
            cited.iter().all(|n| *n == count.to_string()),
            "every `kinds total **N**` citation in CLAUDE.md must read \
             **{count}** (REGISTERED_AUDIT_KINDS.len()); found {cited:?}. Update the \
             status snapshot AND the Audit & identity invariant line together."
        );
        let invariants = flatten_ws(&read_workspace_doc("docs/architecture/invariants.md"));
        let needle = format!("→ **{count}**");
        assert!(
            invariants.contains(&needle),
            "docs/architecture/invariants.md must cite the audit-kind progression \
             ending in `{needle}` (REGISTERED_AUDIT_KINDS.len() = {count})."
        );
    }

    #[test]
    fn docs_cite_current_workspace_version() {
        let version = env!("CARGO_PKG_VERSION");
        let claude = flatten_ws(&read_workspace_doc("CLAUDE.md"));
        let needle = format!("workspace version **{version}**");
        assert!(
            claude.contains(&needle),
            "CLAUDE.md's status snapshot must cite `{needle}` (CARGO_PKG_VERSION = \
             {version}). Bump it in lockstep with [workspace.package].version in Cargo.toml."
        );
    }

    #[test]
    fn version_history_rows_are_semver_ordered() {
        let versioning = read_workspace_doc("docs/versioning.md");
        let versions: Vec<(u32, u32, u32)> = versioning
            .lines()
            .filter_map(|line| {
                let version = line.strip_prefix("| `")?.split('`').next()?;
                let mut parts = version.split(['.', '–']);
                Some((
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                ))
            })
            .collect();
        assert!(versions.len() > 20, "found too few version-history rows");
        for pair in versions.windows(2) {
            assert!(
                pair[0] < pair[1],
                "docs/versioning.md rows are out of SemVer order: {:?} precedes {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    /// The `windows` and `windows-core` 0.MINOR mismatches a lock's stanzas
    /// bind. A dependency-list entry carries a version only while the graph
    /// holds several versions of that crate; a bare entry names its sole one,
    /// so a second version of just one of the two crates still gets compared.
    fn windows_family_mismatches(lock: &str) -> Vec<String> {
        let stanzas: Vec<&str> = lock.split("[[package]]").skip(1).collect();
        let field = |stanza: &str, key: &str| {
            stanza
                .lines()
                .find_map(|l| l.strip_prefix(key))
                .map(|v| v.trim_matches('"').to_string())
        };
        let sole_version = |dep: &str| {
            let mut versions = stanzas
                .iter()
                .filter(|s| field(s, "name = ").as_deref() == Some(dep))
                .filter_map(|s| field(s, "version = "));
            let first = versions.next()?;
            versions.next().is_none().then_some(first)
        };
        let dep_ver = |stanza: &str, dep: &str| {
            stanza.lines().find_map(|l| {
                let entry = l.trim().trim_end_matches(',').trim_matches('"');
                if entry == dep {
                    return sole_version(dep);
                }
                entry.strip_prefix(&format!("{dep} ")).map(str::to_string)
            })
        };
        let minor = |v: &str| v.split('.').nth(1).map(str::to_string);
        let mut bad = Vec::new();
        for stanza in &stanzas {
            let name = field(stanza, "name = ").unwrap_or_else(|| "?".to_string());
            if let (Some(w), Some(wc)) =
                (dep_ver(stanza, "windows"), dep_ver(stanza, "windows-core"))
                && minor(&w) != minor(&wc)
            {
                bad.push(format!("{name}: windows {w} vs windows-core {wc}"));
            }
        }
        bad
    }

    /// Cargo.lock is meta-stable whenever it holds two `windows`-crate
    /// generations: `wmi`'s over-wide `>=0.59, <0.63` reqs let ANY
    /// re-resolution — plain `cargo update` and Dependabot's resolver alike
    /// (both observed, 2026-08-08) — rebind its `windows-core` edge to a
    /// different family than its `windows` edge. That mismatch only fails to
    /// compile on the Windows lane, and only on a cold cache (the lockfile
    /// hash rotates the rust-cache key), so without this tripwire it surfaces
    /// as a baffling red on an unrelated PR. Assert every lock stanza naming
    /// both a `windows` and a `windows-core` dependency keeps them in one
    /// 0.MINOR family, so a re-rolled edge fails every lane immediately.
    /// Since #791 the graph holds one family (`tauri` 2.12 joined netwatch on
    /// 0.62), so this holds until a dependency brings a second version of
    /// either crate back. It compares only these two crates, and by 0.MINOR:
    /// `windows-result` and its siblings go unchecked, and a 1.x release of
    /// either crate needs this rewritten (`owed/release-readiness/t9/28`).
    /// To unstick a failure: hand-rebind the flipped edge in the stanza's
    /// dependency list (both versions remain in the graph; the req admits
    /// both).
    #[test]
    fn cargo_lock_windows_family_edges_are_consistent() {
        let bad = windows_family_mismatches(&read_workspace_doc("Cargo.lock"));
        assert!(
            bad.is_empty(),
            "Cargo.lock binds these packages' `windows` and `windows-core` edges to \
             different 0.MINOR families — a resolver re-roll of a wide-range dep \
             (see this test's doc comment for the mechanism and the unstick recipe): \
             {bad:?}"
        );
    }

    /// One `windows` version, two `windows-core` versions: wmi's `windows`
    /// entry is bare, and the mismatch must still show.
    #[test]
    fn windows_family_mismatch_sees_a_half_return() {
        let lock = |core_edge: &str| {
            format!(
                "[[package]]\nname = \"windows\"\nversion = \"0.62.2\"\n\n\
                 [[package]]\nname = \"windows-core\"\nversion = \"0.61.2\"\n\n\
                 [[package]]\nname = \"windows-core\"\nversion = \"0.62.2\"\n\n\
                 [[package]]\nname = \"wmi\"\nversion = \"0.18.4\"\n\
                 dependencies = [\n \"windows\",\n \"{core_edge}\",\n]\n"
            )
        };
        assert_eq!(
            windows_family_mismatches(&lock("windows-core 0.61.2")),
            ["wmi: windows 0.62.2 vs windows-core 0.61.2"]
        );
        assert!(windows_family_mismatches(&lock("windows-core 0.62.2")).is_empty());
    }
}
