// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Storage-layer record types: the on-disk supersets of the
//! public-API [`Sandbox`] and an analogous [`WasmModuleRecord`].
//!
//! The PRD-normative public [`Sandbox`] (defined in 4.1) is the
//! lifecycle view callers see. The schema in migration 0002
//! tracks several additional fields the supervisor needs at
//! recreate-time but no caller cares to read directly:
//! `spec_payload` (encoded), `limits_payload` (encoded),
//! `wasm_module_id` (only set for `WasmInstance` kind),
//! `backend_handle` (PID for native, instance UUID for WASM),
//! `effective_cpu_millicores` (may differ from requested due to
//! macOS rounding to whole cores). Mirrors how
//! `proxenos_credentials::CredentialStore` keeps `backend_kind` /
//! `backend_ref` off the public `Credential`.

use crate::sandbox::Sandbox;
use proxenos_types::{SessionId, UserId, WasmModuleId};
use time::OffsetDateTime;

/// Storage-layer view of one row in `sandboxes`. Wraps the public
/// [`Sandbox`] with the storage-only fields the schema tracks.
#[derive(Debug, Clone)]
pub struct SandboxRecord {
    /// The public lifecycle view. Equal to what
    /// [`crate::SandboxRegistry::get`] returns to callers.
    pub sandbox: Sandbox,
    /// `prost`-encoded `SandboxSpec` (see
    /// [`crate::codec::encode_spec`]). Held verbatim so we can
    /// round-trip without re-encoding.
    pub spec_payload: Vec<u8>,
    /// `prost`-encoded `ResourceLimits`. Duplicates the spec's
    /// embedded copy; the schema separates them so query-by-limit
    /// callers don't pay the cost of decoding the full spec.
    pub limits_payload: Vec<u8>,
    /// Set when [`Sandbox::kind`](crate::Sandbox::kind) is
    /// [`crate::SandboxKind::WasmInstance`]; matches a row in
    /// `wasm_modules`. `None` for native sandboxes.
    pub wasm_module_id: Option<WasmModuleId>,
    /// Backend-specific identifier the supervisor needs at
    /// reconcile-time. PID for native, instance UUID for WASM,
    /// VM identifier for macOS. `None` until the backend binds it
    /// (`youki create` / `vz` allocation / `wasmtime::Instance`
    /// construction).
    pub backend_handle: Option<String>,
    /// CPU millicores the backend actually allocates. May differ
    /// from `sandbox.limits.cpu_millicores` due to platform
    /// rounding (notably macOS Apple Virtualization Framework
    /// rounds to whole cores).
    pub effective_cpu_millicores: u32,
    /// Human-readable label, copied from the spec's `label` field
    /// at create-time. Persisted in the schema's `sandboxes.label`
    /// column for audit and `proxenos-doctor` summaries without
    /// decoding the full spec payload.
    pub label: String,
}

/// Storage-layer view of one row in `wasm_modules`. There is no
/// public-API `WasmModule` type yet — the runtime trait
/// (`WasmRuntime` in [`crate::wasm`]) uses module IDs and bytes
/// directly. `WasmModuleRecord` is the persistence shape.
#[derive(Debug, Clone)]
pub struct WasmModuleRecord {
    /// Stable identifier; matches `sandboxes.wasm_module_id` for
    /// any sandbox running this module.
    pub id: WasmModuleId,
    /// User that loaded the module. Modules never cross users.
    pub owner_user: UserId,
    /// Human-readable name; unique per `(owner_user, name)` per
    /// the schema's `UNIQUE(owner_user, name)` constraint. Used
    /// by capability `WasmModuleExec { module_patterns }` glob
    /// matching.
    pub name: String,
    /// SHA-256 of the module's wasm bytes. The bytes themselves
    /// live on disk at `${state_dir}/wasm-modules/<id>.wasm`
    /// (per PRD line 395) and are not in this row.
    pub bytes_hash: [u8; 32],
    /// Size of the wasm bytes file, in bytes.
    pub bytes_size: u64,
    /// `prost`-encoded `WasiFeatures` recorded at load-time.
    pub features_payload: Vec<u8>,
    /// JSON array of import descriptions (function name + signature)
    /// the module declares. Populated by the runtime at
    /// `load_module`. Surfaced by `proxenos-doctor` for forensics.
    pub imports_summary: String,
    /// JSON array of export descriptions.
    pub exports_summary: String,
    /// Session that issued the load.
    pub loaded_by_session: SessionId,
    /// Wall-clock load time.
    pub loaded_at: OffsetDateTime,
    /// Wall-clock unload time. `None` while the module is still
    /// active in the runtime.
    pub unloaded_at: Option<OffsetDateTime>,
}
