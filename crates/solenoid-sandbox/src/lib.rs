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
//! `docs/phase-4-sandboxing-substrate.md`.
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
//! - [`backend`] — marker traits [`NativeSandboxBackend`] and
//!   [`WasmSandboxBackend`]. Method surfaces are deliberately empty
//!   in 4.1 — the concrete implementers (Linux/youki in 4.4, macOS
//!   VM in 4.5, Wasmtime in 4.6) finalize them when they land.
//! - [`wasm`] — the [`WasmRuntime`] trait (full surface from PRD),
//!   the [`DaemonBridge`] marker trait (host-function shapes are an
//!   implementation detail of the 4.6 Wasmtime impl), and stub
//!   support types ([`InstanceHandle`], [`WasmError`],
//!   [`RuntimeCapabilities`]) referenced by the trait signature.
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

pub mod backend;
pub mod error;
pub mod exec;
pub mod registry;
pub mod sandbox;
pub mod spec;
pub mod wasm;

pub use backend::{NativeSandboxBackend, WasmSandboxBackend};
pub use error::SandboxError;
pub use exec::{ExecCommand, ExecutionReport, Signal};
pub use registry::SandboxRegistry;
pub use sandbox::{Sandbox, SandboxKind, TerminationReason};
pub use spec::{
    EnvEntry, EnvValue, Mount, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec,
    WasiFeatures,
};
pub use wasm::{DaemonBridge, InstanceHandle, RuntimeCapabilities, WasmError, WasmRuntime};
