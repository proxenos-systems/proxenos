// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The connection-free sandbox-create core (v1.0/4.3).
//!
//! Extracted from `handle_sandbox_create` when `recipe_launch` became its
//! second caller: the capability checks, the network-policy gate, and the
//! `registry.create` call — everything between wire decode and wire
//! response — now live here, returning typed refusals instead of sending
//! error frames. The dispatch handler maps each refusal to the exact
//! frame it sent before the extraction (behavior-preserving); the
//! recipe-launch path maps them into [`RecipeLaunchError`].
//!
//! The check ORDER is load-bearing and preserved verbatim: the
//! `SandboxLifecycle` authorization runs BEFORE the network-policy gate,
//! and both run BEFORE the backend-availability guard — an unauthorized
//! caller gets `permission_denied` on every host and never learns whether
//! this host has a sandbox backend.
//!
//! [`RecipeLaunchError`]: crate::recipe_launch::RecipeLaunchError

use crate::Kernel;
use proxenos_capabilities::{
    CapabilityCheckPass, CapabilityError, CapabilityGrant, CheckContext, IsolationTier,
};
use proxenos_sandbox::{
    Mount, NetworkingMode, Sandbox, SandboxError, SandboxKindRequest, SandboxSpec,
};
use proxenos_types::{CapabilityId, SessionId, TaskId, UserId};
use thiserror::Error;
use uuid::Uuid;

/// Map a requested sandbox kind to the isolation tier a `SandboxLifecycle`
/// grant must authorize for CREATE (byzantion/phase-8). `NativeVm` is the
/// separate-kernel floor; `Native` maps to the container tier. `Wasm` maps
/// to the container tier too and is refused at the registry immediately
/// after the gate, so its tier is inert. Lives kernel-side because it
/// bridges the wire `SandboxKindRequest` (proxenos-sandbox) and the
/// capability-domain `IsolationTier` (proxenos-capabilities), which cannot
/// depend on each other.
pub(crate) fn tier_of(kind: SandboxKindRequest) -> IsolationTier {
    match kind {
        SandboxKindRequest::NativeVm => IsolationTier::SeparateKernel,
        SandboxKindRequest::Native | SandboxKindRequest::Wasm => IsolationTier::Container,
        // `SandboxKindRequest` is #[non_exhaustive]; a future kind maps
        // conservatively to the container tier until it is classified.
        _ => IsolationTier::Container,
    }
}

/// Why the create core refused (or failed) a create. The dispatch layer
/// maps each variant to its pre-extraction wire frame; `recipe_launch`
/// embeds the value in its own error.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CreateRefusal {
    /// A malformed or contradictory request — the carried message is the
    /// exact wire message the dispatch layer sends with `bad_request`
    /// (mitm refusal, missing/unexpected network-policy capability id, a
    /// capability id that is not a UUID).
    #[error("{0}")]
    BadRequest(&'static str),

    /// The named capability does not exist or belongs to another user
    /// (cross-user opacity: `not_found`, never `permission_denied`).
    #[error("capability not found")]
    CapabilityNotFound,

    /// The capability engine refused the check (denied, revoked,
    /// expired, …). The engine already emitted `capability.denied`.
    #[error("capability check failed: {0}")]
    Capability(CapabilityError),

    /// No sandbox backend on this host.
    #[error("sandbox backend not available on this host")]
    Unavailable,

    /// The registry accepted the request but creation failed.
    #[error("sandbox error: {0}")]
    Sandbox(SandboxError),
}

/// Refusals from [`check_supplied_capability_value`]. Folded into
/// [`CreateRefusal`] by the create core and into wire frames by the
/// dispatch layer's `check_supplied_capability`.
pub(crate) enum SuppliedCapRefusal {
    /// The supplied id string did not parse as a UUID.
    NotAUuid,
    /// No such capability, or it belongs to another user.
    NotFound,
    /// `engine.check` refused.
    Check(CapabilityError),
}

impl From<SuppliedCapRefusal> for CreateRefusal {
    fn from(r: SuppliedCapRefusal) -> Self {
        match r {
            SuppliedCapRefusal::NotAUuid => {
                CreateRefusal::BadRequest("capability_id is not a UUID")
            }
            SuppliedCapRefusal::NotFound => CreateRefusal::CapabilityNotFound,
            SuppliedCapRefusal::Check(e) => CreateRefusal::Capability(e),
        }
    }
}

/// The connection-free body of the dispatch layer's
/// `check_supplied_capability`: parse the id, confirm same-user
/// ownership (cross-user opacity wants `NotFound`, not a permission
/// error), then `engine.check` (which emits `capability.checked` /
/// `capability.denied` itself).
///
/// The outer `Err` is a storage-level failure from the ownership
/// lookup — the dispatch layer propagates it as a `KernelError`
/// exactly as it did before the extraction; refusals the caller maps
/// to frames come back in the inner `Err`.
pub(crate) async fn check_supplied_capability_value(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    cap_id_str: &str,
    required: &CapabilityGrant,
    operation_summary: &str,
) -> Result<Result<CapabilityCheckPass, SuppliedCapRefusal>, CapabilityError> {
    let cap_id = match Uuid::parse_str(cap_id_str) {
        Ok(u) => CapabilityId(u),
        Err(_) => return Ok(Err(SuppliedCapRefusal::NotAUuid)),
    };
    // Confirm ownership by user before delegating to engine.check.
    // Engine.check does its own binding validation but doesn't know
    // about cross-user opacity — we want NotFound, not
    // PermissionDenied, for caps owned by a different user.
    match kernel.capabilities.get(cap_id).await? {
        Some(c) if c.owner_user == user_id => {}
        Some(_) | None => return Ok(Err(SuppliedCapRefusal::NotFound)),
    }
    let ctx = CheckContext {
        calling_task: None,
        calling_session: session_id,
        calling_sandbox: None,
        operation_summary: operation_summary.to_string(),
    };
    match kernel.capabilities.check(cap_id, required, ctx).await {
        Ok(pass) => Ok(Ok(pass)),
        Err(e) => Ok(Err(SuppliedCapRefusal::Check(e))),
    }
}

/// Validate the authorizing capabilities and create the sandbox — the
/// shared core of `handle_sandbox_create` (wire) and `recipe_launch`
/// (in-process).
///
/// Flow (order preserved from the pre-extraction handler):
/// 1. `lifecycle_capability_id` must check against `SandboxLifecycle`.
/// 2. The network-policy gate: a `DnsAllowList` spec refuses
///    `mitm_enabled` (the v1.0/3.9 guardrail), requires a non-empty
///    `network_policy_capability_id`, and checks it against
///    `NetworkPolicy(requested)` (`requested ⊆ grant`); any other
///    networking mode refuses a supplied capability id.
/// 3. The backend-availability guard.
/// 4. `registry.create`.
pub(crate) async fn create_sandbox_in_process(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    spec: SandboxSpec,
    owning_task: Option<TaskId>,
    lifecycle_capability_id: &str,
    network_policy_capability_id: &str,
) -> Result<Result<Sandbox, CreateRefusal>, CapabilityError> {
    // Authorize BEFORE the backend-availability guard: an unauthorized
    // caller gets `permission_denied` on every host, never a leak of
    // whether this host has a sandbox backend.
    // byzantion/phase-8: the required grant names the isolation tier the
    // request would create, so a lifecycle cap attenuated to a narrower
    // tier set (the recipe-declared floor) is denied `permission_denied`
    // if it does not admit this tier. The tier is host-agnostic here; the
    // registry resolves availability (a KVM-less host → `unavailable`).
    // byzantion/9.11: the required grant also names whether the spec
    // carries a WRITABLE host bind (the sandbox→host write window), so a
    // cap attenuated to `allow_writable_binds: false` refuses such a
    // create with the same standing idiom. Only writable `Bind`s claim
    // the axis — tmpfs/ro-bind/socket mounts open no host write surface.
    let has_writable_bind = spec.mounts.iter().any(|m| {
        matches!(
            m,
            Mount::Bind {
                readonly: false,
                ..
            }
        )
    });
    let pass = match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        lifecycle_capability_id,
        &CapabilityGrant::SandboxLifecycle {
            allowed_tiers: vec![tier_of(spec.kind_requested)],
            allow_writable_binds: has_writable_bind,
        },
        "sandbox_create",
    )
    .await?
    {
        Ok(p) => p,
        Err(r) => return Ok(Err(r.into())),
    };
    // v1.0/3.7: network-policy gate. The spec's networking mode is the
    // source of truth for whether an egress policy is requested. A
    // `DnsAllowList` spec REQUIRES a `NetworkPolicy` capability whose
    // grant is at-least-as-permissive-as the requested policy: the
    // engine's lattice check enforces `requested ⊆ grant`, and the
    // egress proxy re-checks the same capability on every connection.
    // Kept before the backend-availability guard so an unauthorized
    // caller never learns whether this host has a sandbox backend.
    let network_policy_cap = match &spec.networking {
        NetworkingMode::DnsAllowList(requested_policy) => {
            // v1.0/3.9: MITM deep-audit (TLS termination) is deferred to
            // v1.x. The TLS-terminating engine, the CA-on-disk that would
            // mint per-host certs, and the guest trust-store wiring all
            // wait on a concrete deep-audit requirement (docs/future/0013).
            // The wire field is reserved (`NetworkPolicyProto.mitm_enabled =
            // 3`), but v1.0 ships CONNECT-passthrough only; refuse a mitm
            // request rather than silently downgrade it to plaintext
            // passthrough (which is what leaving the flag unhandled does).
            if requested_policy.mitm_enabled {
                return Ok(Err(CreateRefusal::BadRequest(
                    "mitm_enabled is reserved for a future release and not supported in v1.0",
                )));
            }
            if network_policy_capability_id.is_empty() {
                return Ok(Err(CreateRefusal::BadRequest(
                    "a DnsAllowList sandbox requires network_policy_capability_id",
                )));
            }
            let np_pass = match check_supplied_capability_value(
                kernel,
                user_id,
                session_id,
                network_policy_capability_id,
                &CapabilityGrant::NetworkPolicy(requested_policy.clone()),
                "sandbox_create_network_policy",
            )
            .await?
            {
                Ok(p) => p,
                Err(r) => return Ok(Err(r.into())),
            };
            Some(np_pass.capability_id())
        }
        // None / DaemonOnly / Host (and any future non-egress mode):
        // no egress policy is requested, so a supplied cap id is an
        // evidently-confused client — reject rather than silently
        // ignore it. `NetworkingMode` is `#[non_exhaustive]`, so the
        // wildcard is required.
        _ => {
            if !network_policy_capability_id.is_empty() {
                return Ok(Err(CreateRefusal::BadRequest(
                    "network_policy_capability_id is only valid for a DnsAllowList sandbox",
                )));
            }
            None
        }
    };
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        return Ok(Err(CreateRefusal::Unavailable));
    };
    match registry
        .create(
            pass,
            spec,
            user_id,
            owning_task,
            session_id,
            network_policy_cap,
        )
        .await
    {
        Ok(sandbox) => Ok(Ok(sandbox)),
        Err(e) => Ok(Err(CreateRefusal::Sandbox(e))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// byzantion/8.3: the wire→tier bridge. `NativeVm` is the one
    /// separate-kernel cell; everything else — `Native`, `Wasm`, and any
    /// future kind via the conservative wildcard — is the container tier.
    #[test]
    fn tier_of_maps_native_vm_to_separate_kernel() {
        assert_eq!(
            tier_of(SandboxKindRequest::NativeVm),
            IsolationTier::SeparateKernel
        );
        assert_eq!(
            tier_of(SandboxKindRequest::Native),
            IsolationTier::Container
        );
        assert_eq!(tier_of(SandboxKindRequest::Wasm), IsolationTier::Container);
    }
}
