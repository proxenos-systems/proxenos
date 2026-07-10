// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`WasmRuntime`] (full surface from PRD), the [`DaemonBridge`]
//! marker, and the support types referenced by the runtime trait
//! signature.
//!
//! The Wasmtime concrete implementation lands in milestone 4.6 —
//! support types that need to carry implementer-specific shape
//! ([`InstanceHandle`] in particular) are deliberately opaque
//! placeholders here. Reviewers in 4.6 should expect to widen them
//! (e.g., to wrap `Arc<wasmtime::Instance>`) at that time.

use crate::spec::{ResourceLimits, WasiFeatures};
use async_trait::async_trait;
use proxenos_types::WasmModuleId;
use std::sync::Arc;

/// Opaque handle the runtime returns from
/// [`WasmRuntime::instantiate`]. The Wasmtime impl in milestone 4.6
/// will widen this to wrap an `Arc<wasmtime::Instance>` plus a store
/// handle; for now it is a u64 newtype so the trait signature can
/// compile and round-trip across the registry boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InstanceHandle(pub u64);

/// Errors a [`WasmRuntime`] may surface. The crate-public error
/// type is [`SandboxError`](crate::SandboxError); `WasmError`
/// reaches it via the `Backend(String)` variant in 4.6 (or a
/// dedicated variant if dispatch wants to discriminate).
///
/// `#[non_exhaustive]`: trap kinds and limit-exceeded sub-kinds may
/// be split out in 4.6 once Wasmtime's error surface is encoded.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WasmError {
    /// No module matched the supplied [`WasmModuleId`].
    #[error("wasm module not found")]
    NotFound,
    /// The guest trapped; the string carries the runtime's
    /// description (e.g., `"unreachable"`, `"out of bounds memory
    /// access"`).
    #[error("wasm trap: {0}")]
    Trap(String),
    /// The instance hit a configured limit (memory, fuel, table
    /// size, etc.). The string narrows which one.
    #[error("wasm limit exceeded: {0}")]
    LimitExceeded(String),
    /// Catch-all for runtime-side errors that do not fit the
    /// other variants (Wasmtime configuration error, host-function
    /// dispatch error, etc.).
    #[error("wasm backend error: {0}")]
    Backend(String),
}

/// Static information about what a [`WasmRuntime`] implementation
/// supports. The registry inspects this at startup to gate features
/// before accepting create requests that would later fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeCapabilities {
    /// `wasi-preview2` available.
    pub supports_wasi_p2: bool,
    /// `wasi-threads` enabled at compile time.
    pub supports_threads: bool,
    /// Fuel metering enabled at compile time.
    pub supports_fuel: bool,
}

/// A single in-process WASM runtime (Wasmtime) backing zero or more
/// active [`InstanceHandle`]s. The trait shape is final as of
/// milestone 4.1; the only Wasmtime impl lands in milestone 4.6.
#[async_trait]
pub trait WasmRuntime: Send + Sync {
    /// Compile and cache a module's bytes under `module_id`. Idempotent:
    /// loading the same `module_id` twice replaces the prior compilation.
    async fn load_module(
        &self,
        bytes: &[u8],
        module_id: WasmModuleId,
        features: WasiFeatures,
    ) -> Result<(), WasmError>;

    /// Drop the cached compilation; subsequent `instantiate` calls
    /// against the same id return [`WasmError::NotFound`].
    async fn unload_module(&self, module_id: WasmModuleId) -> Result<(), WasmError>;

    /// Materialize a fresh instance of the loaded module.
    async fn instantiate(
        &self,
        module_id: WasmModuleId,
        limits: &ResourceLimits,
        features: &WasiFeatures,
        daemon_bridge: Arc<dyn DaemonBridge>,
    ) -> Result<InstanceHandle, WasmError>;

    /// Call a WASM export. `input` is opaque bytes; the host
    /// functions on the guest side define the encoding.
    async fn invoke(
        &self,
        instance: &InstanceHandle,
        function: &str,
        input: &[u8],
    ) -> Result<Vec<u8>, WasmError>;

    /// Drop an instance. Releases its memory, table, and any
    /// tracked fuel/epoch state.
    async fn destroy_instance(&self, instance: InstanceHandle) -> Result<(), WasmError>;

    /// Stable runtime identifier for logs and audit attribution.
    /// The Wasmtime impl returns `"wasmtime"`.
    fn name(&self) -> &'static str;

    /// What this runtime supports. Read by the registry at startup
    /// to early-reject create requests it cannot satisfy.
    fn capabilities(&self) -> RuntimeCapabilities;
}

/// The bridge a guest WASM module uses to call back into the
/// daemon. The concrete host-function shapes
/// (`proxenos_syscall`, `proxenos_get_handle`,
/// `proxenos_zero_and_free`, `proxenos_audit`) are an
/// implementation detail of the Wasmtime impl in milestone 4.6;
/// declaring the marker trait here lets [`WasmRuntime::instantiate`]
/// take an `Arc<dyn DaemonBridge>` today.
pub trait DaemonBridge: Send + Sync + std::fmt::Debug {}
