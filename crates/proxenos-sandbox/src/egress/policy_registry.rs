// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-memory map of sandbox → registered egress policy.
//!
//! The egress proxy holds the policy for each live sandbox in memory:
//! the create-time path (milestone v1.0/3.4 on Linux, v1.0/3.5 on macOS) calls
//! [`super::EgressProxy::register_sandbox_policy`] when a sandbox with
//! `NetworkingMode::DnsAllowList` starts, and
//! [`super::EgressProxy::unregister_sandbox_policy`] when it is
//! destroyed. The map is volatile — like [`crate::Attribution`], a
//! daemon restart rebuilds it from the create path / reconciliation.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use proxenos_capabilities::NetworkPolicy;
use proxenos_types::{CapabilityId, SandboxId, SessionId, UserId};
use tokio::sync::{RwLock, Semaphore};
use tokio_util::sync::CancellationToken;

/// A sandbox's registered egress policy plus everything the proxy needs
/// to re-check authority on every connection.
#[derive(Debug, Clone)]
pub struct RegisteredPolicy {
    /// The declarative policy the proxy matches connection targets
    /// against.
    pub policy: NetworkPolicy,
    /// The `NetworkPolicy` capability the proxy re-checks per
    /// connection (catches mid-lifetime revocation / expiry).
    pub capability_id: CapabilityId,
    /// The session the capability is bound to. Supplied to
    /// `CapabilityEngine::check` so its binding check passes; the
    /// connection is denied once this session closes (which cascades
    /// the capability to revoked).
    pub session: SessionId,
    /// Originating recipe, recorded for audit attribution. `None` for
    /// sandboxes not launched from a recipe.
    pub recipe_id: Option<String>,
    /// The sandbox's owner (gortyn/5.1). Every backend received it at
    /// create; registration used to drop it. The `.mesh` branch attributes
    /// its dialer flow row to (owner, `session`, sandbox) (gortyn/5.3 P5-4).
    pub owner: UserId,
    /// The `SshDial` capability pre-issued for the policy's declared fleet
    /// seats (gortyn/5.1 P5-1b; `crate::EgressCapabilities::ssh_dial`),
    /// minted for this sandbox's owner and bound to `session`. `None` when
    /// the policy declares no seat. The `.mesh` branch re-checks it per
    /// CONNECT (gortyn/5.3 P5-2b); none registered refuses.
    pub ssh_dial_capability_id: Option<CapabilityId>,
    /// This sandbox's concurrent `.mesh` stream slots
    /// ([`super::mesh::MESH_STREAM_LIMIT`]; gortyn/5.3 P5-7, row 6e). Shared,
    /// not per-value: [`PolicyRegistry::get`] hands out a CLONE per CONNECT
    /// (the design review's F8), and every clone must count against the one
    /// sandbox. A slot is an owned permit, held by the dial's work and then
    /// its stream, so dropping this entry at `unregister` strands none.
    pub(crate) mesh_streams: Arc<Semaphore>,
    /// Set once the revoked-authority WARN for `capability_id` (the
    /// `NetworkPolicy`, row 6) has been logged (gortyn/5.3 P5-14), shared by
    /// every clone. One flag per capability, not per sandbox (the gortyn/5.3
    /// security review's U1): an `SshDial`-only revoke must not spend the WARN
    /// a later session close owes. Dropped with the entry at `unregister`, so
    /// a re-registration warns afresh.
    pub(crate) policy_revoked_warned: Arc<AtomicBool>,
    /// The same for `ssh_dial_capability_id` (row 6a).
    pub(crate) ssh_dial_revoked_warned: Arc<AtomicBool>,
    /// The sandbox's egress refusal notice (`future/0214`). Every clone
    /// shares its ONE key map and lock (the `mesh_streams` reasoning: a clone
    /// per CONNECT, one sandbox), and dropping this entry at `unregister`
    /// drops the VM tiers' slot sender once no CONNECT still holds a clone,
    /// which retires the control channel's tag-21 arm.
    pub(crate) notice: super::EgressNotice,
    /// Cancelled when this entry leaves the registry: the sandbox has ended,
    /// its create failed, or another entry took this one's place. It is a
    /// child of the proxy's `shutdown`, so proxd's stop cancels it too. Every
    /// clone shares it, so a connection that took its clone before the entry
    /// left still hears of it.
    pub(crate) ended: CancellationToken,
}

/// Concurrent sandbox → [`RegisteredPolicy`] map. A tokio `RwLock` lets
/// the accept loop's per-connection reads proceed in parallel while the
/// rare create/destroy writes serialize.
#[derive(Debug, Default)]
pub struct PolicyRegistry {
    inner: RwLock<HashMap<SandboxId, RegisteredPolicy>>,
}

impl PolicyRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register (or replace) the policy for `sandbox`. The connections of a
    /// replaced entry end as after [`Self::unregister`].
    pub async fn register(&self, sandbox: SandboxId, entry: RegisteredPolicy) {
        let replaced = self.inner.write().await.insert(sandbox, entry);
        if let Some(replaced) = replaced {
            replaced.ended.cancel();
        }
    }

    /// Hold the map, so that a test can park a `create` at its registration.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) async fn hold(&self) -> impl Drop + '_ {
        self.inner.write().await
    }

    /// Drop the policy for `sandbox`, tell its connections that it has ended
    /// (`RegisteredPolicy::ended`), and return it. Idempotent on absent
    /// entries.
    pub async fn unregister(&self, sandbox: SandboxId) -> Option<RegisteredPolicy> {
        let removed = self.inner.write().await.remove(&sandbox)?;
        removed.ended.cancel();
        Some(removed)
    }

    /// Fetch a clone of the policy for `sandbox`, or `None` if the
    /// sandbox has no registered egress policy.
    pub async fn get(&self, sandbox: SandboxId) -> Option<RegisteredPolicy> {
        self.inner.read().await.get(&sandbox).cloned()
    }
}
