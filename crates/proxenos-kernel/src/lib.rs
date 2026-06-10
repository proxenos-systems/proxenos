// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Kernel wiring layer: holds the identity and audit subsystems, and
//! drives the per-connection IPC state machine.
//!
//! Phase 1.6 introduces this crate: the daemon binary owns the
//! `proxenos_store::Store` directly and constructs a [`Kernel`]
//! around the identity and audit handles. Each accepted IPC connection
//! is handed to [`handle_connection`], which runs the OpenSession →
//! request loop → CloseSession lifecycle and returns when the client
//! disconnects, the session is closed, or the supplied
//! [`tokio_util::sync::CancellationToken`] fires.
#![deny(unsafe_code)]
#![deny(missing_docs)]

mod dispatch;
mod error;
pub mod error_codes;
pub mod recipe_launch;
mod sandbox_create;

pub use dispatch::handle_connection;
pub use error::KernelError;
pub use recipe_launch::{LaunchOutcome, RecipeLaunchError, recipe_launch};
pub use sandbox_create::CreateRefusal;

use proxenos_audit::AuditLog;
use proxenos_capabilities::CapabilityEngine;
use proxenos_credentials::Broker;
use proxenos_identity::IdentityStore;
use proxenos_pools::PoolRegistry;
use proxenos_recipes::RecipeRegistry;
use proxenos_sandbox::SandboxRegistry;
use proxenos_types::NodeId;
use std::sync::Arc;

/// Shared state for every per-connection task.
///
/// `daemon_version` is `&'static str` because callers populate it from
/// `env!("CARGO_PKG_VERSION")` at the binary entry point.
pub struct Kernel {
    /// Identity store (users, sessions, role bindings).
    pub identity: Arc<dyn IdentityStore>,
    /// Hash-chained audit log.
    pub audit: Arc<dyn AuditLog>,
    /// Capability engine. Wraps the audit log internally for its
    /// own lifecycle audits; the dispatch layer uses it to
    /// instantiate session-bound capabilities at open and to revoke
    /// them at close.
    pub capabilities: Arc<dyn CapabilityEngine>,
    /// Credential broker (Phase 3 / workspace 0.0.2 onward). The
    /// dispatch layer's `cred_*` and `handle_*` arms delegate here.
    /// Wired through the kernel even where Phase 3 has no syscall
    /// consumer yet — the orchestration-layer addendum's
    /// "additive-not-refactor" forward-compat rule.
    pub broker: Arc<dyn Broker>,
    /// Sandbox registry (Phase 4 / 4.7 onward). The single supervisor
    /// surface for sandbox create/exec/signal/destroy/list and peer
    /// attribution. `None` on platforms without a native backend.
    /// Wired through the kernel ahead of its consumer — the
    /// sandbox-management IPC RPCs land at 4.8 — per the
    /// "additive-not-refactor" forward-compat rule the broker already
    /// follows.
    pub sandbox_registry: Option<Arc<dyn SandboxRegistry>>,
    /// Pool registry (v1.0/phase-1). The single management surface for
    /// backend/pool registration, enablement, and class overrides over IPC,
    /// gated on `PoolManage`. `None` only in kernel-level tests; the daemon
    /// constructs a `SqlitePoolRegistry` unconditionally (SQLite is always
    /// present) — the `Option` is parity with `sandbox_registry`.
    pub pool_registry: Option<Arc<dyn PoolRegistry>>,
    /// Recipe registry (v1.0/phase-4). Stores the harness-launch recipes
    /// `recipe_launch` resolves and the 4.5 management RPCs administer,
    /// gated on `RecipeManage`. `None` only in kernel-level tests; the
    /// daemon constructs a `SqliteRecipeRegistry` unconditionally — the
    /// `Option` is parity with `pool_registry`.
    pub recipe_registry: Option<Arc<dyn RecipeRegistry>>,
    /// This daemon's pinned node identity (v1.0: typically `local`). The
    /// pool-management dispatch stamps it into every registered
    /// `BackendConfig.node` — clients never assert node identity — so the
    /// registry's `(node, endpoint_url)` natural key is daemon-authoritative.
    pub node: NodeId,
    /// Daemon build version, returned in `PingResponse.daemon_version`.
    pub daemon_version: &'static str,
}

impl Kernel {
    /// Construct a new kernel.
    // A constructor aggregating the daemon's subsystem handles; a builder would
    // be premature abstraction for the two call sites (daemon + handshake test).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        identity: Arc<dyn IdentityStore>,
        audit: Arc<dyn AuditLog>,
        capabilities: Arc<dyn CapabilityEngine>,
        broker: Arc<dyn Broker>,
        sandbox_registry: Option<Arc<dyn SandboxRegistry>>,
        pool_registry: Option<Arc<dyn PoolRegistry>>,
        recipe_registry: Option<Arc<dyn RecipeRegistry>>,
        node: NodeId,
        daemon_version: &'static str,
    ) -> Self {
        Self {
            identity,
            audit,
            capabilities,
            broker,
            sandbox_registry,
            pool_registry,
            recipe_registry,
            node,
            daemon_version,
        }
    }
}
