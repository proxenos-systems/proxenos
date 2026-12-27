// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Sandboxing substrate: native containers (Linux/WSL via `youki`,
//! macOS via Apple Virtualization Framework) and a WASM runtime
//! (Wasmtime) sharing one [`SandboxRegistry`] supervisor surface.
//!
//! Phase 4 / milestone 4.1 establishes the data shapes and the trait
//! interface that every later 4.x milestone bolts implementations
//! onto. Nothing in this crate yet talks to a kernel container,
//! launches a VM, or instantiates a WASM module — those land in 4.4
//! (Linux native), 4.5 (macOS VM), 4.6 (Wasmtime), and 4.7 (registry
//! composition). The shapes here are normative per
//! `docs/foundation/phase-4-sandboxing-substrate.md`.
//!
//! # Crate layout
//!
//! - [`error`] — [`SandboxError`], the single error type every
//!   trait surface returns.
//! - [`sandbox`] — [`Sandbox`] (the persisted record), [`SandboxKind`]
//!   (runtime-resolved discriminant), [`TerminationReason`].
//! - [`spec`] — request shapes consumed by [`SandboxRegistry::create`]:
//!   [`SandboxSpec`], [`SandboxKindRequest`], [`ResourceLimits`],
//!   [`Mount`], [`EnvEntry`], [`EnvValue`], [`NetworkingMode`],
//!   [`WasiFeatures`].
//! - [`exec`] — [`ExecCommand`] / [`ExecutionReport`] for one-shot
//!   `exec_in` calls plus the [`Signal`] enum for `signal`.
//! - [`registry`] — the [`SandboxRegistry`] supervisor trait. The
//!   shape is final; implementations land in 4.7 by composing the
//!   backends below.
//! - [`backend`] — traits [`NativeSandboxBackend`] and
//!   [`WasmSandboxBackend`]. Surfaces were deliberately empty in 4.1;
//!   the concrete implementers (Linux/youki in 4.4, macOS VM in 4.5,
//!   Wasmtime in 4.6) finalized them when they landed.
//!   `NativeSandboxBackend` since gained ONE method beyond `name()` —
//!   `teardown_snapshot`, an observation, not an operation
//!   (repo-correctness hardening, M6).
//! - [`wasm`] — the [`WasmRuntime`] trait (full surface from PRD),
//!   the [`DaemonBridge`] marker trait (host-function shapes are an
//!   implementation detail of the 4.6 Wasmtime impl), and stub
//!   support types ([`InstanceHandle`], [`WasmError`],
//!   [`RuntimeCapabilities`]) referenced by the trait signature.
//! - [`record`] — storage-layer record types
//!   ([`SandboxRecord`], [`WasmModuleRecord`]) that wrap the
//!   public [`Sandbox`] with the storage-only fields the schema
//!   tracks (encoded `spec_payload`, `backend_handle`,
//!   `effective_cpu_millicores`, etc.).
//! - [`codec`] — `prost` encode/decode for `SandboxSpec` /
//!   `ResourceLimits` / `WasiFeatures`, plus discriminant-string
//!   helpers for the `kind` and `termination_reason` TEXT columns.
//! - [`store`] — [`SandboxStore`], the SQLite CRUD layer for both
//!   the `sandboxes` and `wasm_modules` tables. Mirrors the
//!   shape of `proxenos_credentials::CredentialStore` and
//!   `proxenos_capabilities::CapabilityStore`.
//! - [`attribution`] — [`Attribution`], the in-memory PID and
//!   vsock-CID maps the registry composition (4.7) consults to
//!   tag peer connections with the originating sandbox.
//! - [`base_image`] — embedded base-image rootfs
//!   ([`BASE_IMAGE_TARBALL`]) plus [`unpack_if_needed`] which the
//!   Linux daemon calls at startup to materialize
//!   `${state_dir}/base-image/`. A caller must run it only after the
//!   native-Linux backend's `reconcile_at_startup`: a survivor from
//!   before the read-only rootfs mount can chmod the tree it wipes
//!   (`owed/release-readiness/t7/02`). macOS daemons use the AVF guest
//!   image (4.5) and short-circuit this path.
//! - [`macos_guest_image`] — embedded AVF guest image
//!   (`MACOS_GUEST_IMAGE_TARBALL`) plus
//!   `macos_guest_image::unpack_if_needed` which the macOS daemon
//!   calls at startup to materialize
//!   `${state_dir}/macos-guest/{vmlinuz,initrd.img,rootdisk.raw}`.
//!   Linux daemons short-circuit this path symmetrically.
//!
//! # Forward-compat
//!
//! Per the orchestration-amendment carry-overs, [`SandboxKind`],
//! [`SandboxKindRequest`], [`Mount`], [`EnvValue`],
//! [`NetworkingMode`], [`Signal`], [`TerminationReason`],
//! [`SandboxError`], and [`WasmError`] are `#[non_exhaustive]`. Code
//! outside this crate must not match on them exhaustively; later
//! milestones may add variants additively.

#![deny(missing_docs)]
#![deny(missing_debug_implementations)]

pub mod agent;
pub mod attach;
pub mod attribution;
pub mod backend;
pub mod base_image;
pub mod codec;
pub mod egress;
pub mod error;
pub mod exec;
pub mod firecracker_guest_image;
pub mod inference;
pub mod macos_guest_image;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod pieces;
pub mod record;
pub mod registry;
/// Concrete [`SandboxRegistry`](registry::SandboxRegistry)
/// implementation (milestone 4.7). Gated to platforms with a native
/// backend; ports without one get no registry.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub mod registry_impl;
pub mod sandbox;
pub mod spec;
/// The per-sandbox SSH client plumbing (gortyn/3.2, ADR 0037): the
/// `ssh_config` stanza + the `known_hosts` derived from the operator's
/// trust store. The container backend writes the files into the control
/// directory; the VM backends deliver the same bytes over the control
/// channel (gortyn/3.3) — one derivation, never forked. The derivation is
/// pure and compiles on every target (the shared `control_host` names its
/// types on Windows too); only the container tier's writer is Unix-only,
/// and the HCS tier has no consumer until it delivers the client files
/// (PRD decision 8) — hence the Windows-only dead-code allow.
#[cfg_attr(
    windows,
    allow(
        dead_code,
        reason = "no Windows consumer until the HCS tier delivers the client files"
    )
)]
pub(crate) mod ssh_plumbing;
pub mod store;
pub mod supervisor;
#[cfg(test)]
pub(crate) mod test_support;
mod unpack;
pub mod wasm;
pub mod windows_guest_image;

pub use attach::{AttachCommand, AttachEvent, AttachInput, AttachSession};
pub use attribution::Attribution;
pub use backend::{NativeSandboxBackend, WasmSandboxBackend};
pub use base_image::{BASE_IMAGE_TARBALL, embedded_hash, rootfs_path, unpack_if_needed};
pub use egress::{EgressError, EgressProxy};
pub use error::SandboxError;
pub use exec::{ExecCommand, ExecStop, ExecStopCause, ExecutionReport, Signal};
pub use record::{SandboxRecord, WasmModuleRecord};
pub use registry::{EgressCapabilities, SandboxRegistry};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub use registry_impl::{ContainerOptIn, SandboxRegistryImpl, container_gate};
pub use sandbox::{Sandbox, SandboxKind, TerminationReason};
pub use spec::{
    AVF_HARNESS_IMAGE, EnvEntry, EnvValue, HARNESS_IMAGE_BYTES, Mount, NetworkingMode,
    ResourceLimits, SandboxKindRequest, SandboxSpec, WasiFeatures,
};
pub use ssh_plumbing::SeatPinLookup;
// Re-exports for callers constructing `NetworkingMode::DnsAllowList`
// so they don't need a separate `use proxenos_capabilities::...`.
// Authoritative definitions live in `proxenos-capabilities`.
pub use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
pub use store::{NetworkConnectionRow, SandboxStore};
pub use supervisor::{SandboxControlHello, SandboxSupervisor};
pub use unpack::UnpackOutcome;
pub use wasm::{DaemonBridge, InstanceHandle, RuntimeCapabilities, WasmError, WasmRuntime};
