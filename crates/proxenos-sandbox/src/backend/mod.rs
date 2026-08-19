// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Backend marker traits and the native-Linux concrete backend.
//!
//! Both [`NativeSandboxBackend`] and [`WasmSandboxBackend`] are
//! deliberately *empty* in milestone 4.1 — the surfaces that
//! implementers (Linux/youki in 4.4, macOS/AVF in 4.5, Wasmtime in
//! 4.6) actually need are not yet decided. Placing the names here
//! lets the [`SandboxRegistry`](crate::SandboxRegistry) composition
//! that lands in 4.7 reference them by trait object today, without
//! committing to method shapes the implementer hasn't yet
//! discovered.
//!
//! This is the only "trait before a second implementer" exception
//! in the crate, and it is justified by the PRD listing the trait
//! names as a 4.1 deliverable. Method bodies arrive with their
//! implementers; reviewers should reject any speculative method
//! added here ahead of a concrete need.
//!
//! Milestone 4.4 lands the concrete native-Linux backend in
//! `native_linux::NativeLinuxBackend` — a struct with inherent
//! async methods, *not* a trait expansion. Future-shape concerns
//! (registry composition, capability checks, audit emission) are
//! handled by 4.7's `SandboxRegistry` impl wrapping the concrete
//! backend. The `native_linux` module is `cfg(target_os = "linux")`,
//! so this reference is plain text rather than an intra-doc link
//! to keep `cargo doc` green on darwin hosts.

// 4.5b: control_channel becomes cross-platform. Both
// `NativeLinuxBackend` and `NativeMacOsVmBackend` install a
// `LiveControlChannel` per active sandbox after the
// SandboxControlHello handshake; the module's contents
// (`proxenos_proto::sandbox_control::*`, `proxenos_ipc::Connection`,
// tokio mpsc) are transport-agnostic.
pub mod control_channel;
// byzantion/7.1: the transport-agnostic control-channel host shared by
// the three platform backends (`docs/future/0047` remedy 1). Always
// compiled, like `control_channel`/`gate`.
pub mod control_host;
// byzantion/8.1: the Firecracker machine-API client (five JSON PUTs
// over the VMM's UDS) — used only by the sibling `firecracker` module.
#[cfg(target_os = "linux")]
mod fc_api;
// byzantion/8.4: per-VMM cgroup placement (PRD ledgers 9 + 14) — used
// only by the sibling `firecracker` module + its supervisor.
#[cfg(target_os = "linux")]
mod fc_cgroup;
// byzantion/9.3 (ADR 0026): the in-daemon 9P2000.L file-share server for
// writable host `Bind`s on the Firecracker tier — the `p9` crate + a
// per-thread landlock restriction. Used only by the sibling `firecracker`
// module.
#[cfg(target_os = "linux")]
mod fc_shares;
// byzantion/8.1: the per-Firecracker-VM supervisor (owns the VMM
// child; a real `wait()` exit signal racing the wall-clock).
#[cfg(target_os = "linux")]
pub mod fc_supervisor_task;
// byzantion/8.1 (ADR 0023): the Linux micro-VM backend — the fourth
// twin. Coexists with `native_linux` in one binary (the first runtime
// two-backend target); the registry dispatches by kind.
#[cfg(target_os = "linux")]
pub mod firecracker;
pub mod gate;
#[cfg(target_os = "linux")]
pub mod kernel_features;
#[cfg(target_os = "linux")]
pub mod landlock;
#[cfg(target_os = "linux")]
pub mod native_linux;
#[cfg(target_os = "macos")]
pub mod native_macos_vm;
#[cfg(target_os = "windows")]
pub mod native_windows_vm;
#[cfg(target_os = "linux")]
pub mod oci_spec;
#[cfg(target_os = "linux")]
pub mod seccomp;
#[cfg(target_os = "linux")]
pub mod supervisor_task;
#[cfg(target_os = "macos")]
pub mod vm_supervisor_task;
#[cfg(target_os = "windows")]
pub mod windows_uvm_supervisor_task;

// One shared `ReconcileReport` (byzantion/7.1) — the three per-file
// twins collapsed into `control_host`; the re-export path consumers
// use (`crate::backend::ReconcileReport`) is unchanged.
pub use control_host::ReconcileReport;
#[cfg(target_os = "linux")]
pub use fc_shares::raise_nofile_soft_limit;
#[cfg(target_os = "linux")]
pub use firecracker::FirecrackerBackend;
#[cfg(target_os = "linux")]
pub use native_linux::NativeLinuxBackend;
#[cfg(target_os = "macos")]
pub use native_macos_vm::NativeMacOsVmBackend;
#[cfg(target_os = "windows")]
pub use native_windows_vm::NativeWindowsVmBackend;

use crate::exec::Signal;
use proxenos_proto::audit::{
    SandboxDestroyedPayload, SandboxExecFailedPayload, SandboxExecStartedPayload,
};
use proxenos_types::SandboxId;

/// Marker trait for a native (kernel container or VM) sandbox
/// backend. Method surface finalized in milestone 4.4 (Linux native
/// via `youki`) and milestone 4.5 (macOS native via Apple
/// Virtualization Framework).
pub trait NativeSandboxBackend: Send + Sync + std::fmt::Debug {
    /// Stable identifier for the backend, surfaced in the audit
    /// trail's `backend_kind` column. Examples: `"native_linux"`,
    /// `"native_macos_vm"`.
    fn name(&self) -> &'static str;
}

/// Marker trait for a WASM sandbox backend that wraps a
/// [`WasmRuntime`](crate::WasmRuntime). Method surface finalized in
/// milestone 4.6 (Wasmtime).
pub trait WasmSandboxBackend: Send + Sync + std::fmt::Debug {
    /// Stable identifier for the backend. Example: `"wasmtime"`.
    fn name(&self) -> &'static str;
}

/// Resolve a live process's cgroup-v2 filesystem path from
/// `/proc/<pid>/cgroup` (the `0::<path>` unified-hierarchy line) as
/// `/sys/fs/cgroup<path>`. `None` when the pid is gone or the file has
/// no v2 line. Shared (byzantion/8.4) by the youki supervisor's OOM
/// read — which layers its own root-mode fallback on top — and the
/// Firecracker VMM cgroup placement.
#[cfg(target_os = "linux")]
pub(crate) fn cgroup_fs_path_for_pid(pid: i32) -> Option<std::path::PathBuf> {
    let contents = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    for line in contents.lines() {
        if let Some(rel) = line.strip_prefix("0::") {
            return Some(std::path::PathBuf::from(format!(
                "/sys/fs/cgroup{}",
                rel.trim()
            )));
        }
    }
    None
}

/// Map a [`Signal`] to its POSIX number. Shared by all three native backends —
/// the in-guest entrypoint interprets the integer the same way regardless of host.
/// Append-only: a new variant must be added here AND in [`signal_str`].
fn signal_to_int(s: Signal) -> i32 {
    match s {
        Signal::Term => 15,
        Signal::Kill => 9,
        Signal::Int => 2,
        Signal::Hup => 1,
        Signal::Usr1 => 10,
        Signal::Usr2 => 12,
    }
}

/// Discriminant string for the `sandbox.signal_sent` audit payload. Shared by
/// all native backends. Append-only; matches the documented set in
/// `proto/audit_events.proto:202`.
fn signal_str(s: Signal) -> &'static str {
    match s {
        Signal::Term => "term",
        Signal::Kill => "kill",
        Signal::Int => "int",
        Signal::Hup => "hup",
        Signal::Usr1 => "usr1",
        Signal::Usr2 => "usr2",
    }
}

/// Build the `sandbox.exec_started` audit payload. Shared by the two native
/// backends (`tty = false`) and the PTY-attach path in
/// [`control_channel`](crate::backend::control_channel) (`tty = true`), so the
/// payload shape cannot drift between them.
fn exec_started_payload(
    sandbox_id: SandboxId,
    argv_hash: &str,
    authorizing_capability: &str,
    wall_time_ms: u64,
    tty: bool,
) -> SandboxExecStartedPayload {
    SandboxExecStartedPayload {
        sandbox_id: sandbox_id.to_string(),
        argv_hash: argv_hash.to_string(),
        authorizing_capability: authorizing_capability.to_string(),
        wall_time_ms,
        tty,
    }
}

/// Build the `sandbox.exec_failed` audit payload. Shared by all native backends.
fn exec_failed_payload(
    sandbox_id: SandboxId,
    argv_hash: &str,
    reason: &str,
    detail: &str,
) -> SandboxExecFailedPayload {
    SandboxExecFailedPayload {
        sandbox_id: sandbox_id.to_string(),
        argv_hash: argv_hash.to_string(),
        reason: reason.to_string(),
        detail: detail.to_string(),
    }
}

/// Build the `sandbox.destroyed` audit payload. Shared by all native backends.
fn destroyed_payload(
    sandbox_id: SandboxId,
    reason: &str,
    authorizing_capability: &str,
) -> SandboxDestroyedPayload {
    SandboxDestroyedPayload {
        sandbox_id: sandbox_id.to_string(),
        reason: reason.to_string(),
        authorizing_capability: authorizing_capability.to_string(),
    }
}
