// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Daemon-side egress proxy (v1.0/3.3).
//!
//! A sandbox in [`NetworkingMode::DnsAllowList`] has no ambient network;
//! its only outbound path is this proxy, reached over a bind-mounted
//! Unix socket (Linux) — the macOS vsock path lands in v1.0/3.5. The proxy
//! mediates every connection: it identifies the originating sandbox by
//! peer credentials, parses the `CONNECT host:port` line, matches the
//! destination against the sandbox's [`NetworkPolicy`], re-checks the
//! authorizing capability, audits the decision, and (on allow) splices
//! an end-to-end-encrypted tunnel to the real destination.
//!
//! This milestone ships the proxy and a self-contained integration test.
//! Wiring the listener into daemon startup, the per-sandbox network
//! namespace, and the nftables redirect rules is milestone v1.0/3.4; the
//! macOS backend is v1.0/3.5; the DNS allow-list resolver is v1.0/3.6.
//!
//! [`NetworkingMode::DnsAllowList`]: crate::spec::NetworkingMode::DnsAllowList
//! [`NetworkPolicy`]: proxenos_capabilities::NetworkPolicy

pub mod connect_parser;
pub mod policy_registry;
mod proxy;

pub use connect_parser::{ConnectParseError, ConnectTarget, parse_connect};
pub use policy_registry::{PolicyRegistry, RegisteredPolicy};

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use proxenos_audit::AuditLog;
use proxenos_capabilities::{CapabilityEngine, NetworkPolicy};
use proxenos_types::{CapabilityId, SandboxId, SessionId};
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

use crate::attribution::Attribution;

/// Errors from binding or running the egress proxy.
#[derive(Debug, thiserror::Error)]
pub enum EgressError {
    /// The Unix listener could not be bound at the given path.
    #[error("failed to bind egress socket at {path}: {source}")]
    Bind {
        /// The socket path that failed to bind.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
    /// The socket was bound but its permissions could not be tightened.
    #[error("failed to set egress socket permissions: {0}")]
    Permissions(std::io::Error),
}

/// The daemon-side egress proxy.
///
/// Holds the shared capability engine and audit log (for per-connection
/// re-checks and audit emission), the [`Attribution`] map (peer pid →
/// [`SandboxId`]), and the per-sandbox [`PolicyRegistry`]. Construct
/// once at daemon startup and [`bind_uds`](Self::bind_uds) the Linux
/// listener; backends call [`register_sandbox_policy`](Self::register_sandbox_policy)
/// as sandboxes start and stop.
pub struct EgressProxy {
    capabilities: Arc<dyn CapabilityEngine>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    registry: PolicyRegistry,
}

impl std::fmt::Debug for EgressProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The trait-object fields are not `Debug`; expose the shape
        // without them.
        f.debug_struct("EgressProxy").finish_non_exhaustive()
    }
}

impl EgressProxy {
    /// Construct the proxy over the shared engine, audit log, and
    /// attribution map. The policy registry starts empty.
    pub fn new(
        capabilities: Arc<dyn CapabilityEngine>,
        audit: Arc<dyn AuditLog>,
        attribution: Arc<Attribution>,
    ) -> Self {
        Self {
            capabilities,
            audit,
            attribution,
            registry: PolicyRegistry::new(),
        }
    }

    /// Register a sandbox's egress policy.
    ///
    /// Called by the create-time path when a `DnsAllowList` sandbox
    /// starts. `session` is the session the `capability_id` is bound to;
    /// the proxy supplies it to the per-connection capability re-check
    /// so the binding check passes (and so the connection is denied once
    /// that session closes).
    pub async fn register_sandbox_policy(
        &self,
        sandbox_id: SandboxId,
        policy: NetworkPolicy,
        capability_id: CapabilityId,
        session: SessionId,
        recipe_id: Option<String>,
    ) {
        self.registry
            .register(
                sandbox_id,
                RegisteredPolicy {
                    policy,
                    capability_id,
                    session,
                    recipe_id,
                },
            )
            .await;
    }

    /// Drop a sandbox's egress policy at destroy time. Idempotent.
    pub async fn unregister_sandbox_policy(&self, sandbox_id: SandboxId) {
        self.registry.unregister(sandbox_id).await;
    }

    /// Whether `sandbox_id` currently has a registered egress policy.
    /// For diagnostics and tests (the create/destroy paths register
    /// and unregister; this lets a caller confirm the lifecycle).
    pub async fn is_registered(&self, sandbox_id: SandboxId) -> bool {
        self.registry.get(sandbox_id).await.is_some()
    }

    /// Bind the Linux UDS listener at `path` and spawn the accept loop.
    ///
    /// The socket is created `0600` (owner-only). Each accepted
    /// connection is handled on its own task; a handler error is logged
    /// and that connection dropped without disturbing the loop. The
    /// returned [`JoinHandle`] owns the accept loop — drop or `abort` it
    /// to stop accepting.
    pub async fn bind_uds(self: &Arc<Self>, path: &Path) -> Result<JoinHandle<()>, EgressError> {
        let listener = match UnixListener::bind(path) {
            Ok(listener) => listener,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // Clear a stale socket left by a previous run, then retry
                // once. Mirrors the IPC listener's stale-socket handling.
                let _ = std::fs::remove_file(path);
                UnixListener::bind(path).map_err(|source| EgressError::Bind {
                    path: path.display().to_string(),
                    source,
                })?
            }
            Err(source) => {
                return Err(EgressError::Bind {
                    path: path.display().to_string(),
                    source,
                });
            }
        };

        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(EgressError::Permissions)?;

        let me = Arc::clone(self);
        let handle = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _addr)) => {
                        let conn_proxy = Arc::clone(&me);
                        tokio::spawn(async move {
                            proxy::handle_connection(&conn_proxy, stream).await;
                        });
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "egress accept failed; continuing");
                    }
                }
            }
        });
        Ok(handle)
    }
}
