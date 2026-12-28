// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The in-memory CID → sandbox map.
//!
//! A backend that reaches its guests over vsock (AVF, Firecracker) registers
//! each VM's CID here before the guest can dial, and asks which sandbox a
//! control connection's CID belongs to when the guest says hello. The Windows
//! backend attributes by HvSocket `VmId` in a map of its own.
//!
//! The map is volatile and not persisted. The registry and the backend share
//! one [`Attribution`]. A Tokio `RwLock` lets many lookups proceed
//! concurrently while writes serialize.

use proxenos_types::SandboxId;
use std::collections::HashMap;
use tokio::sync::RwLock;

/// In-memory peer-to-sandbox attribution, by vsock CID.
#[derive(Debug, Default)]
pub struct Attribution {
    vsock_map: RwLock<HashMap<u32, SandboxId>>,
}

impl Attribution {
    /// Create an empty attribution table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that connections from `cid` should attribute to `sandbox`.
    /// Idempotent: re-registering the same CID replaces the prior mapping.
    pub async fn register_vsock(&self, cid: u32, sandbox: SandboxId) {
        self.vsock_map.write().await.insert(cid, sandbox);
    }

    /// Drop the mapping for `cid`. Idempotent on absent entries.
    pub async fn unregister_vsock(&self, cid: u32) {
        self.vsock_map.write().await.remove(&cid);
    }

    /// Look up the sandbox a peer CID attributes to. `None` for CIDs that do
    /// not belong to any tracked sandbox.
    pub async fn lookup_vsock(&self, cid: u32) -> Option<SandboxId> {
        self.vsock_map.read().await.get(&cid).copied()
    }
}
