// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The hosted-egress authorization seam (gortyn/1.1, ADR 0029 decision 3).
//!
//! [`EgressAuthorizer`] is the endpoint-side contract for the `inference-egress`
//! grant class: before a HOSTED candidate is dispatched, the serve engine
//! describes the attempt in plain values and asks. The ONE implementation lives
//! daemon-side over the seat's `GrantPlane` and owns everything policy-shaped —
//! the host derivation, the verdict, the ledger spend, the audit row, and what
//! the enforcement posture does with the answer.
//!
//! **Deliberately grant-free**, the [`crate::MeshInferenceDialer`] mould
//! verbatim: no `proxenos-grants` edge, no `AuthorizedSet`, no epochs, no
//! `VerifiedGrantSet`. Those types ARE mesh policy regardless of the crate
//! name, and putting them in the HTTP crate's vocabulary would make the seam
//! the second place a grant means something. The seam carries data; the daemon
//! owns policy. (CI pins the absence of the edge — see the endpoint graph guard
//! in `.github/workflows/ci.yml`.)
//!
//! `EndpointState.egress_authorizer` is `None` unless the daemon resolved an
//! evaluating `[grants]` posture, so on every other seat the gate is
//! structurally dead and hosted handling is byte-identical to a daemon built
//! before the plane existed.

use proxenos_types::SandboxId;

/// One hosted-inference dispatch attempt, described in plain values.
///
/// Every field but [`EgressOp::requester`] is a string the daemon can match
/// against a signed `inference-egress` binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressOp {
    /// The sandbox whose per-sandbox channel carried the request, or `None`
    /// for a host-loopback request (the host listener performs no caller
    /// authentication BY DESIGN, `docs/future/0021`) and for a mesh serve.
    /// The channel is the identity, so this is structural, never read from
    /// the request.
    ///
    /// For the verdict's audit row ONLY (`actor_sandbox`, `docs/future/0150`):
    /// no binding names a sandbox, and a verdict that matched on it would make
    /// the attribution an authority.
    pub requester: Option<SandboxId>,
    /// The selected backend's kind discriminant
    /// (`proxenos_pools::types::backend_kind_str`).
    pub provider: String,
    /// The selected backend's `endpoint_url`, **verbatim**. The host is derived
    /// daemon-side, in the one place the derivation, the binding match and the
    /// audit all live — an endpoint-side derivation would be a second spelling
    /// of the string a phone-composed grant is matched on.
    pub endpoint_url: String,
    /// The resolved pool's `model_variant_id` — the value the ONE body rewrite
    /// would write, not whatever the client asked for.
    pub model: String,
    /// The pool's derived capability class, or `None` when the model is
    /// unclassified. Read live from the registry on this arm, because the
    /// request may name a concrete model that never passed through a class
    /// alias at all.
    pub request_class: Option<String>,
}

/// The authorizer's answer for one [`EgressOp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EgressVerdict {
    /// Dispatch may proceed.
    Allow,
    /// Refused. `reason` is the daemon's append-only denial vocabulary,
    /// carried verbatim into the 403 body when the whole chain is denied.
    Deny {
        /// Why (append-only vocabulary).
        reason: String,
    },
}

/// Authorize one hosted-inference dispatch attempt.
#[async_trait::async_trait]
pub trait EgressAuthorizer: Send + Sync {
    /// Decide whether `op` may be dispatched.
    ///
    /// Called ONCE PER ATTEMPT, before anything the attempt would consume:
    /// ahead of the ingress re-strip, the bind-time credential resolve, the
    /// residency load, the model rewrite and the in-flight counter. A failover
    /// chain therefore asks once per hosted candidate it walks, which is what
    /// makes a counted budget a budget on ATTEMPTS.
    ///
    /// Implementations must be cancellation-safe from the caller's side: the
    /// axum handler future is dropped when a client disconnects, so an
    /// implementation whose verdict spends a ledger use must run that spend
    /// where a dropped caller cannot abandon it half-done.
    async fn authorize_egress(&self, op: &EgressOp) -> EgressVerdict;
}
