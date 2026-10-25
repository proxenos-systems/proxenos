// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`CapabilityCheckPass`] — opaque proof that a capability check passed.
//!
//! The structural defense at the heart of the capability engine: every
//! syscall handler accepts a [`CapabilityCheckPass`] by value, and the
//! only way to obtain one is through `CapabilityEngine::check`. The
//! struct's fields are `pub(crate)`; **no public constructor exists**.
//!
//! Reviewer warning: do not add `pub fn new`, `From` impls, or
//! `#[derive(Default)]` to this type. The `trybuild` test
//! `tests/pass_cannot_be_constructed.rs` enforces this at compile time
//! by attempting to construct a `CapabilityCheckPass` from outside the
//! crate; the test is expected to fail with a "fields are private"
//! error.

use crate::grant::AgentApproval;
use proxenos_types::CapabilityId;
use time::OffsetDateTime;

/// Opaque proof that a capability check passed. Construction is private
/// to `proxenos-capabilities`; downstream syscall dispatchers accept
/// this token by value rather than re-checking, which makes "forgetting
/// to check" structurally impossible.
///
/// **Reviewer warning**: do not add a public constructor (`pub fn new`),
/// `From<...>` impl, or `#[derive(Default)]`. Doing so breaks the only
/// guarantee this type provides. The `compile_fail` doctest below
/// catches the most common regression.
///
/// ```compile_fail,E0451
/// // External struct-literal construction must fail because the
/// // fields are `pub(crate)`. If this doctest ever starts compiling,
/// // a regression has landed in `CapabilityCheckPass`.
/// use proxenos_capabilities::{AgentApproval, CapabilityCheckPass};
/// use proxenos_types::CapabilityId;
/// use time::OffsetDateTime;
/// use uuid::Uuid;
///
/// let _ = CapabilityCheckPass {
///     capability_id: CapabilityId(Uuid::nil()),
///     checked_at: OffsetDateTime::UNIX_EPOCH,
///     audit_sequence: 0,
///     agent_approval: Some(AgentApproval::Prompt),
///     expires_at: None,
/// };
/// ```
#[derive(Debug, Clone)]
pub struct CapabilityCheckPass {
    pub(crate) capability_id: CapabilityId,
    pub(crate) checked_at: OffsetDateTime,
    pub(crate) audit_sequence: u64,
    /// The approval rung of the HELD grant this check judged, when it is a
    /// tag-28 `AgentBrokering` grant (gortyn/phase-6, O2).
    pub(crate) agent_approval: Option<AgentApproval>,
    /// The judged row's expiry (owed/release-readiness/t13/04).
    pub(crate) expires_at: Option<OffsetDateTime>,
}

impl CapabilityCheckPass {
    /// The capability whose check produced this token.
    pub fn capability_id(&self) -> CapabilityId {
        self.capability_id
    }

    /// When the engine recorded the successful check.
    pub fn checked_at(&self) -> OffsetDateTime {
        self.checked_at
    }

    /// Sequence number of the `capability.checked` audit entry the
    /// engine emitted for this check.
    pub fn audit_sequence(&self) -> u64 {
        self.audit_sequence
    }

    /// The approval rung of the grant the capability HOLDS, read in the same
    /// judgment that produced this pass: `Some` iff the checked capability is
    /// a tag-28 `AgentBrokering` grant (gortyn/phase-6, O2 RULED 2026-09-29).
    ///
    /// It authorizes nothing beyond what was checked. The pass still proves
    /// only `required ≤ held`; this reports the held value that judgment read,
    /// so the agent door can learn whether its sandbox may ASK without a
    /// second check — a probe with `Prompt` would write a `capability.denied`
    /// row per request from every `Deny` sandbox and add a second
    /// `capability_denied` site the invariant forbids — and without a later
    /// `get()`, which could read a different row than the one judged.
    pub fn agent_approval(&self) -> Option<AgentApproval> {
        self.agent_approval
    }

    /// The expiry of the capability row this check judged, `None` for one
    /// that never expires (owed/release-readiness/t13/04). It authorizes
    /// nothing: a holder that outlives the check (a live egress tunnel) learns
    /// when its authority lapses from the same read that judged it, never
    /// from a later `get()`.
    pub fn expires_at(&self) -> Option<OffsetDateTime> {
        self.expires_at
    }

    /// Crate-internal constructor used by the engine after a successful
    /// check. Not exposed to consumers. (Allowed-dead-code in 2.1
    /// because the engine that calls it ships in milestone 2.4.)
    #[allow(dead_code)]
    pub(crate) fn new(
        capability_id: CapabilityId,
        checked_at: OffsetDateTime,
        audit_sequence: u64,
        agent_approval: Option<AgentApproval>,
        expires_at: Option<OffsetDateTime>,
    ) -> Self {
        Self {
            capability_id,
            checked_at,
            audit_sequence,
            agent_approval,
            expires_at,
        }
    }
}
