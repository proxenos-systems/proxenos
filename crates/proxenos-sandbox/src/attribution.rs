// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-memory peer-to-sandbox attribution maps.
//!
//! When the IPC listener accepts a connection from inside a sandbox
//! and verifies peer credentials, it asks the registry which
//! sandbox the connection originates from so the resulting
//! `Session` row can carry the right `sandbox_id`. The registry
//! consults this struct.
//!
//! Two maps because the two backends use different peer
//! identifiers:
//! - native containers (Linux/WSL via youki): `SO_PEERCRED` returns
//!   a host PID (`i32`).
//! - macOS Apple Virtualization Framework lightweight VMs: a vsock
//!   accept yields a CID (`u32`).
//!
//! The maps are volatile and not persisted. The 4.7 registry impl
//! owns one [`Attribution`] alongside the [`crate::SandboxStore`]
//! and `register_*` / `unregister_*` on every sandbox lifecycle
//! transition. Tokio `RwLock`s let many lookups proceed
//! concurrently while writes serialize.

use proxenos_types::SandboxId;
use std::collections::HashMap;
use tokio::sync::RwLock;

/// In-memory peer-to-sandbox attribution. Two parallel maps; the
/// 4.7 registry holds an `Arc<Attribution>` and consults the
/// PID map on Linux/WSL accept paths and the vsock map on macOS.
#[derive(Debug, Default)]
pub struct Attribution {
    pid_map: RwLock<HashMap<i32, SandboxId>>,
    vsock_map: RwLock<HashMap<u32, SandboxId>>,
}

impl Attribution {
    /// Create an empty attribution table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that connections from `pid` should attribute to
    /// `sandbox`. Idempotent: re-registering the same pid replaces
    /// the prior mapping (safe since pids are reused over time
    /// and `unregister_pid` may have been missed on a hard kill).
    pub async fn register_pid(&self, pid: i32, sandbox: SandboxId) {
        self.pid_map.write().await.insert(pid, sandbox);
    }

    /// Drop the mapping for `pid`. Idempotent on absent entries.
    pub async fn unregister_pid(&self, pid: i32) {
        self.pid_map.write().await.remove(&pid);
    }

    /// Look up the sandbox a peer pid attributes to. `None` for
    /// pids that do not belong to any tracked sandbox.
    pub async fn lookup_pid(&self, pid: i32) -> Option<SandboxId> {
        self.pid_map.read().await.get(&pid).copied()
    }

    /// Vsock counterpart of [`Self::register_pid`].
    pub async fn register_vsock(&self, cid: u32, sandbox: SandboxId) {
        self.vsock_map.write().await.insert(cid, sandbox);
    }

    /// Vsock counterpart of [`Self::unregister_pid`].
    pub async fn unregister_vsock(&self, cid: u32) {
        self.vsock_map.write().await.remove(&cid);
    }

    /// Vsock counterpart of [`Self::lookup_pid`].
    pub async fn lookup_vsock(&self, cid: u32) -> Option<SandboxId> {
        self.vsock_map.read().await.get(&cid).copied()
    }
}
