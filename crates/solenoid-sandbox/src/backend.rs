//! Backend marker traits.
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
