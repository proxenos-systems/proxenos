// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`SandboxRegistryImpl`] — milestone 4.7 composition of the host-OS
//! native backend behind the [`SandboxRegistry`] trait.
//!
//! The two native backends are `cfg`-mutually-exclusive
//! (`NativeLinuxBackend` on Linux, `NativeMacOsVmBackend` on macOS —
//! plain text since each type exists only on its own target), so the
//! registry holds the single host-OS backend behind a per-target type
//! alias rather than a
//! `dyn` operations trait — the backends never coexist in one binary,
//! so trait-object dispatch would buy nothing and would force the
//! macOS backend off its `self: &Arc<Self>` `create` receiver. Per
//! CLAUDE.md "no premature abstraction".
//!
//! This module is gated to `any(target_os = "linux", target_os =
//! "macos")`; a hypothetical port without a native backend gets no
//! registry (the daemon holds `None` for it on such ports).
//! The WASM component host (`docs/future/0017`) is deferred: `invoke_wasm`
//! and a `Wasm` create request both return [`SandboxError::FeatureUnsupported`].

use crate::attach::{AttachCommand, AttachSession};
use crate::attribution::Attribution;
use crate::error::SandboxError;
use crate::exec::{ExecCommand, ExecutionReport, Signal};
use crate::registry::SandboxRegistry;
use crate::sandbox::{Sandbox, SandboxKind};
use crate::spec::{SandboxKindRequest, SandboxSpec};
use crate::store::{NetworkConnectionRow, SandboxStore};
use async_trait::async_trait;
use proxenos_capabilities::CapabilityCheckPass;
use proxenos_types::{CapabilityId, SandboxId, SessionId, TaskId, UserId};
use std::sync::Arc;

#[cfg(target_os = "linux")]
use crate::backend::NativeLinuxBackend as NativeBackend;
#[cfg(target_os = "macos")]
use crate::backend::NativeMacOsVmBackend as NativeBackend;
#[cfg(target_os = "windows")]
use crate::backend::NativeWindowsVmBackend as NativeBackend;

/// The concrete [`SandboxKind`] this daemon resolves
/// [`SandboxKindRequest::Native`] to, used for the
/// [`SandboxError::KindMismatch`] `expected` field.
#[cfg(target_os = "linux")]
const HOST_NATIVE_KIND: SandboxKind = SandboxKind::NativeLinux;
#[cfg(target_os = "macos")]
const HOST_NATIVE_KIND: SandboxKind = SandboxKind::NativeMacOsVm;
#[cfg(target_os = "windows")]
const HOST_NATIVE_KIND: SandboxKind = SandboxKind::NativeWindowsVm;

/// The single [`SandboxRegistry`] implementation: kind-based dispatch
/// over the host-OS native backend, `get`/`list` over the shared
/// [`SandboxStore`], and peer attribution over the shared
/// [`Attribution`] (the same instance the backend registers PIDs
/// into).
///
/// Startup reconciliation is **not** on this surface — the daemon
/// calls the backend's `reconcile_at_startup` directly before the
/// registry is consulted (the orphan-all logic lives in the backend).
#[derive(Debug)]
pub struct SandboxRegistryImpl {
    native: Arc<NativeBackend>,
    store: SandboxStore,
    attribution: Arc<Attribution>,
}

impl SandboxRegistryImpl {
    /// Compose a registry over the host-OS `native` backend, a
    /// `store` cloned from the same pool the backend uses, and the
    /// **same** `attribution` the backend registers sandbox PIDs into.
    pub fn new(
        native: Arc<NativeBackend>,
        store: SandboxStore,
        attribution: Arc<Attribution>,
    ) -> Self {
        Self {
            native,
            store,
            attribution,
        }
    }

    /// Honor the trait's documented `KindMismatch` contract before
    /// delegating to a native backend that only knows native
    /// sandboxes: look the row up, return [`SandboxError::NotFound`]
    /// for unknown ids and [`SandboxError::KindMismatch`] for WASM
    /// sandboxes. (Unreachable until 4.6 can create WASM rows; wired
    /// now so the registry is the layer that discriminates kind.)
    async fn ensure_native(
        &self,
        sandbox_id: SandboxId,
        operation: &'static str,
    ) -> Result<(), SandboxError> {
        match self.store.get_sandbox(sandbox_id).await? {
            None => Err(SandboxError::NotFound),
            Some(record) => match record.sandbox.kind {
                SandboxKind::NativeLinux
                | SandboxKind::NativeLinuxVm
                | SandboxKind::NativeMacOsVm
                | SandboxKind::NativeWindowsVm => Ok(()),
                SandboxKind::WasmInstance => Err(SandboxError::KindMismatch {
                    operation,
                    expected: HOST_NATIVE_KIND,
                    actual: SandboxKind::WasmInstance,
                }),
            },
        }
    }
}

#[async_trait]
impl SandboxRegistry for SandboxRegistryImpl {
    async fn create(
        &self,
        pass: CapabilityCheckPass,
        spec: SandboxSpec,
        owner: UserId,
        owning_task: Option<TaskId>,
        by_session: SessionId,
        network_policy_cap: Option<CapabilityId>,
    ) -> Result<Sandbox, SandboxError> {
        match spec.kind_requested {
            SandboxKindRequest::Native => {
                self.native
                    .create(
                        pass,
                        spec,
                        owner,
                        owning_task,
                        by_session,
                        network_policy_cap,
                    )
                    .await
            }
            // The separate-kernel floor (byzantion/8.1, ADR 0023). On
            // macOS/Windows the native backend IS a per-sandbox VM, so
            // the floor is met and the request resolves exactly like
            // `Native`. On Linux the floor requires the Firecracker
            // backend; until it is wired the tier is absent and the
            // refusal is typed — never a silent container downgrade.
            SandboxKindRequest::NativeVm => {
                #[cfg(not(target_os = "linux"))]
                {
                    self.native
                        .create(
                            pass,
                            spec,
                            owner,
                            owning_task,
                            by_session,
                            network_policy_cap,
                        )
                        .await
                }
                #[cfg(target_os = "linux")]
                {
                    Err(SandboxError::TierUnavailable(
                        "the separate-kernel (micro-VM) tier is not offered by this \
                         daemon; request the container tier, or see \
                         `proxenos-doctor virtualization` for the prerequisites"
                            .into(),
                    ))
                }
            }
            // future/0017: component host, not a process-trait backend.
            SandboxKindRequest::Wasm => Err(SandboxError::FeatureUnsupported(
                "wasm sandbox backend is deferred to milestone 4.6".into(),
            )),
        }
    }

    async fn exec_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: ExecCommand,
    ) -> Result<ExecutionReport, SandboxError> {
        self.ensure_native(sandbox_id, "exec_in").await?;
        self.native.exec_in(pass, sandbox_id, command).await
    }

    async fn attach_in(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        command: AttachCommand,
    ) -> Result<AttachSession, SandboxError> {
        self.ensure_native(sandbox_id, "attach_in").await?;
        self.native.attach_in(pass, sandbox_id, command).await
    }

    async fn invoke_wasm(
        &self,
        _pass: CapabilityCheckPass,
        _sandbox_id: SandboxId,
        _function: &str,
        _input: &[u8],
    ) -> Result<Vec<u8>, SandboxError> {
        // future/0017: invoke surface for the component host.
        Err(SandboxError::FeatureUnsupported(
            "wasm sandbox backend is deferred to milestone 4.6".into(),
        ))
    }

    async fn signal(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        signal: Signal,
    ) -> Result<(), SandboxError> {
        self.ensure_native(sandbox_id, "signal").await?;
        self.native.signal(pass, sandbox_id, signal).await
    }

    async fn destroy(
        &self,
        pass: CapabilityCheckPass,
        sandbox_id: SandboxId,
        reason: String,
    ) -> Result<(), SandboxError> {
        // Kind-agnostic + idempotent per the trait contract; delegate
        // directly (the backend no-ops on an already-gone sandbox).
        self.native.destroy(pass, sandbox_id, reason).await
    }

    async fn get(&self, id: SandboxId) -> Result<Option<Sandbox>, SandboxError> {
        Ok(self.store.get_sandbox(id).await?.map(|r| r.sandbox))
    }

    async fn list(
        &self,
        owner: UserId,
        include_terminated: bool,
    ) -> Result<Vec<Sandbox>, SandboxError> {
        Ok(self
            .store
            .list_sandboxes(owner, include_terminated)
            .await?
            .into_iter()
            .map(|r| r.sandbox)
            .collect())
    }

    async fn attribute_connection(&self, pid: i32) -> Option<SandboxId> {
        self.attribution.lookup_pid(pid).await
    }

    async fn attribute_connection_vsock(&self, cid: u32) -> Option<SandboxId> {
        // On Linux the vsock map is never populated (the Linux backend
        // attributes by PID), so this returns `None` there naturally.
        self.attribution.lookup_vsock(cid).await
    }

    async fn list_recent_network_events(
        &self,
        owner: UserId,
        sandbox_filter: Option<SandboxId>,
        after_event_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<NetworkConnectionRow>, SandboxError> {
        self.store
            .list_recent_network_events(owner, sandbox_filter, after_event_id, limit)
            .await
    }
}
