// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Capability engine: the enforcement primitive that gates every
//! consequential operation in the daemon from Phase 2 onward.
//!
//! A capability is an unforgeable, attenuable grant of authority — the
//! right to perform a specific operation on a specific resource. The
//! engine persists capabilities in SQLite (Phase 1's `proxenos-store`
//! pool), audits every lifecycle event, and refuses checks against
//! revoked, expired, or misbound grants.
//!
//! # Crate layout
//!
//! - [`grant`] — [`CapabilityGrant`], [`Attenuable`], and the helper
//!   types ([`PathGlob`], [`HostPattern`], etc.) that variants use to
//!   express scope.
//! - [`policy`] — [`NetworkPolicy`] and its scope helpers
//!   (`DnsHostPattern`, `Protocol`, `AllowedDestination`). Lives
//!   alongside the grant module so the lattice impl can compose its
//!   subset helpers without crossing crate boundaries.
//! - [`egress_group`] — [`EgressGroup`], the closed vocabulary of curated
//!   egress destinations, and [`group_presence`], an allow-list read in
//!   group terms. Vocabulary only: admission never consults it.
//! - [`pass`] — [`CapabilityCheckPass`], the opaque proof token returned
//!   by `CapabilityEngine::check`. Its construction is private to this
//!   crate; reviewers must reject any PR adding a public constructor.
//! - [`error`] — [`CapabilityError`].
//! - Future milestones: `template`, `seed`, `store`, `engine`.
//!
//! [`PathGlob`]: grant::PathGlob
//! [`HostPattern`]: grant::HostPattern
//! [`NetworkPolicy`]: policy::NetworkPolicy

#![deny(missing_docs)]

pub mod address;
pub mod codec;
pub mod egress_group;
pub mod engine;
pub mod error;
pub mod grant;
pub mod pass;
pub mod policy;
pub mod seal;
pub mod seed;
pub mod store;

pub use engine::{CapabilityEngine, CapabilityEngineImpl};
pub use seed::default_templates;

pub use codec::{
    GRANT_KIND_STRINGS, agent_approval_to_proto, binding_kind_from_str, binding_kind_of,
    binding_kind_str, cred_op_to_proto, decode_grant, encode_grant, grant_kind_str,
    network_policy_to_proto, proto_to_agent_approval, proto_to_cred_op, proto_to_network_policy,
};
pub use egress_group::{EgressGroup, GroupPresence, WildcardNote, group_presence, wildcard_note};
pub use error::CapabilityError;
pub use grant::{
    AgentApproval, Attenuable, CapabilityGrant, CredentialOperation, HostPattern, HttpMethod,
    HttpMethodSet, IsolationTier, PathGlob, PathGlobError,
};
pub use pass::CapabilityCheckPass;
pub use policy::{
    AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol, is_mesh_host, mesh_seat_of_host,
};

use proxenos_types::{CapabilityId, CapabilityTemplateId, SandboxId, SessionId, TaskId, UserId};
use time::OffsetDateTime;

/// A persisted capability: the unforgeable grant the engine enforces
/// every check against.
#[derive(Debug, Clone)]
pub struct Capability {
    /// Stable UUID identifier; the only handle external code holds.
    pub id: CapabilityId,
    /// Parent capability this was attenuated from, if any. Revocation
    /// cascades along this edge.
    pub parent_id: Option<CapabilityId>,
    /// The granted authority itself.
    pub grant: CapabilityGrant,
    /// If set, the capability is valid only while this task is alive.
    /// Mutually exclusive with `bound_to_session`; the database
    /// `CHECK` constraint enforces this.
    pub bound_to_task: Option<TaskId>,
    /// If set, the capability is valid only while this session is open.
    pub bound_to_session: Option<SessionId>,
    /// User that owns the capability. Capabilities never cross users.
    pub owner_user: UserId,
    /// Session that issued the capability (template instantiation,
    /// direct issue, or attenuation).
    pub issued_by_session: SessionId,
    /// When the capability was issued.
    pub issued_at: OffsetDateTime,
    /// Optional expiry; the engine checks this on every use.
    pub expires_at: Option<OffsetDateTime>,
    /// Set when the capability has been revoked.
    pub revoked_at: Option<OffsetDateTime>,
    /// Reason recorded at revocation time.
    pub revoke_reason: Option<String>,
    /// Human-readable label, used in logs and inspection. Not load-bearing
    /// for the check itself.
    pub label: String,
}

/// The lifecycle binding of a capability: where its validity comes from.
///
/// One of `Task`, `Session`, or `User`. The database also represents the
/// "user-bound" case as `(bound_to_task = NULL, bound_to_session = NULL)`
/// with `owner_user` set; this enum is the typed form.
#[derive(Debug, Clone)]
pub enum CapabilityBinding {
    /// Bound to a task; valid while the task is alive. Phase 5 wires
    /// the FK; Phase 2 stores the ID without an FK constraint.
    Task(TaskId),
    /// Bound to a session; valid while the session is open. Cleaned up
    /// at session close via the revocation cascade.
    Session(SessionId),
    /// Bound only to the owning user; rare in v1 (used for persistent
    /// grants like ownership of a memory namespace).
    User(UserId),
}

/// Discriminator for [`CapabilityBinding`]; persisted as a TEXT column
/// in the templates and capabilities tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    /// Instantiated as a session-bound capability.
    SessionBound,
    /// Instantiated as a task-bound capability.
    TaskBound,
    /// Instantiated as a user-bound capability.
    UserBound,
}

/// Role-bound, parameter-free description of a capability that the engine
/// instantiates into a concrete [`Capability`] at session/task creation
/// time. Templates are seeded in code (Phase 2) or in migrations
/// (Phase 3+); they are append-only across daemon versions.
#[derive(Debug, Clone)]
pub struct CapabilityTemplate {
    /// Stable identifier.
    pub id: CapabilityTemplateId,
    /// Role this template attaches to. Matches a row in the `roles` table
    /// from Phase 1's migration 0001 (e.g. `"owner"`).
    pub role_id: String,
    /// The grant the template instantiates. Copied as-is into the new
    /// capability.
    pub grant: CapabilityGrant,
    /// How the instantiated capability is bound (session / task / user).
    pub binding_kind: BindingKind,
    /// Prefix used to label the instantiated capability; the engine
    /// appends a uniquifier (e.g. `"owner.system_metadata."` →
    /// `"owner.system_metadata.<session-id>"`).
    pub label_prefix: String,
    /// Workspace version that introduced this template, as a semver
    /// string (e.g. `"0.0.1"`). Persisted in
    /// `capability_templates.introduced_in_version` for forensic
    /// queries. Pre-0.0.2 templates (the Phase 1+2 set) carry
    /// `"0.0.1"` retroactively; templates added in workspace version
    /// 0.0.2 (e.g. Phase 3's `CredentialManage`) carry `"0.0.2"`.
    pub introduced_in_version: String,
}

/// Context the engine needs to evaluate a check: who is calling, from
/// where, and an operation summary that lands in the audit entry.
#[derive(Debug, Clone)]
pub struct CheckContext {
    /// The task on whose behalf the operation runs. `None` when the
    /// caller is acting directly through a session.
    pub calling_task: Option<TaskId>,
    /// The session driving the operation.
    ///
    /// `None` means the caller has already established ownership itself and
    /// there is no IPC session to name — the seat's own host-side agent door
    /// (gortyn/4.4), which is reached over a uid-checked socket rather than
    /// through a session-opening handshake. Every IPC-reached caller sets it,
    /// and a session-bound capability checked with `None` is a
    /// `binding_mismatch`: absence never satisfies a binding.
    pub calling_session: Option<SessionId>,
    /// The sandbox the operation is for, recorded in the check's audit row
    /// (`calling_sandbox`, and the envelope's `actor_sandbox`). Audit-only:
    /// the binding check reads the session or task, never this. Set by the
    /// egress proxy's per-CONNECT re-checks (the `NetworkPolicy` and, on the
    /// `.mesh` branch, the `SshDial` — gortyn/5.3) and by the agent door's
    /// `AgentBrokering` check; `None` everywhere a request does not come
    /// from a sandbox.
    pub calling_sandbox: Option<SandboxId>,
    /// Free-form description of the operation, for the audit entry.
    pub operation_summary: String,
}
