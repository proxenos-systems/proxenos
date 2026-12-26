// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Generated protobuf types for Proxenos IPC frames and audit event payloads.
//!
//! This crate has no hand-written types in Phase 1. See `proto/ipc.proto`
//! and `proto/audit_events.proto` for the schemas. Each generated message
//! is documented by the comment above its definition in the corresponding
//! `.proto` file.

#![deny(missing_docs)]

/// Wire frames exchanged between client and daemon over the IPC socket.
/// Generated from `proto/ipc.proto`.
//
// `large_enum_variant`: the `ClientFrame`/`ServerFrame` `Body` oneofs union
// every request/response type, so the enum is necessarily as large as its
// biggest member (since v1.0/4.5, the `HarnessRecipeProto`-carrying recipe
// RPCs). These are transient wire frames decoded one-per-request — boxing a
// oneof member to shave a transient stack allocation isn't worth rippling
// `Box::new`/deref through every construction site; allow it on the generated
// union, the idiomatic call for a protobuf oneof.
#[allow(missing_docs, clippy::large_enum_variant)]
pub mod ipc {
    include!(concat!(env!("OUT_DIR"), "/proxenos.ipc.v1.rs"));
}

/// Typed payloads embedded in `audit_entries.payload`. Each message
/// corresponds to one `// AUDITED: kind = "..."` marker in
/// `proto/audit_events.proto` and one `AuditPayload` impl in
/// `proxenos-audit`.
#[allow(missing_docs)]
pub mod audit {
    include!(concat!(env!("OUT_DIR"), "/proxenos.audit.v1.rs"));
}

/// Capability-engine on-disk types. `CapabilityGrantProto` is the
/// stable wire/storage encoding of a Rust
/// `proxenos_capabilities::CapabilityGrant`; see `proto/capabilities.proto`.
#[allow(missing_docs)]
pub mod capabilities {
    include!(concat!(env!("OUT_DIR"), "/proxenos.capabilities.v1.rs"));
}

/// Sandbox-supervisor on-disk types. `SandboxSpecProto` and
/// `ResourceLimitsProto` are the stable storage encodings written
/// to `sandboxes.spec_payload` and `sandboxes.limits_payload`.
/// `WasiFeaturesProto` is written to `wasm_modules.features_payload`.
/// See `proto/sandbox.proto` for the schema.
#[allow(missing_docs)]
pub mod sandbox {
    include!(concat!(env!("OUT_DIR"), "/proxenos.sandbox.v1.rs"));
}

/// Sandbox control-channel post-handshake messages exchanged
/// between the daemon and `proxenos-agent-entrypoint`. The
/// pre-handshake `SandboxControlHello`/`Ready` types live in
/// [`crate::ipc`] (tag 50). See `proto/sandbox_control.proto`.
#[allow(missing_docs)]
pub mod sandbox_control {
    include!(concat!(env!("OUT_DIR"), "/proxenos.sandbox_control.v1.rs"));
}

/// Pool-registry descriptor types (v1.0/phase-1). `BackendInstanceProto`
/// and `PoolProto` are the stable storage/wire encodings of the Rust
/// `proxenos_pools` domain types; the `proxenos-pools` codec converts to
/// and from them. See `proto/pools.proto`.
#[allow(missing_docs)]
pub mod pools {
    include!(concat!(env!("OUT_DIR"), "/proxenos.pools.v1.rs"));
}

/// Harness-recipe descriptor types (v1.0/phase-4). `HarnessRecipeProto`
/// is the stable storage/wire encoding of the Rust
/// `proxenos_recipes::HarnessRecipe`; the `proxenos-recipes` codec
/// converts to and from it. Reuses [`crate::capabilities`] and
/// [`crate::sandbox`] sub-messages via `extern_path`. See
/// `proto/recipes.proto`.
#[allow(missing_docs)]
pub mod recipes {
    include!(concat!(env!("OUT_DIR"), "/proxenos.recipes.v1.rs"));
}

/// Routing-engine wire types (v1.0/phase-6). `RouteDryRunRequest` /
/// `RouteDecisionProto` / `RouteAliasProto` and the alias-CRUD messages; the
/// `proxenos-routing` codec converts to and from the domain types. Reuses
/// [`crate::pools`]'s `ModalityProto` via `extern_path`. See
/// `proto/routing.proto`.
#[allow(missing_docs)]
pub mod routing {
    include!(concat!(env!("OUT_DIR"), "/proxenos.routing.v1.rs"));
}

/// Privileged HCS-lifecycle helper protocol (v1.0/phase-12 M12.5b, Windows).
/// `HelperRequest` / `HelperResponse` carry the three VM-lifecycle ops
/// (`CreateUvm` / `StartUvm` / `ShutdownUvm`) the per-user daemon delegates to the
/// narrow privileged helper over a scoped named pipe; a start also names the folders
/// to share. A SEPARATE message family
/// (the `sandbox_control` pattern) — adds no [`crate::ipc`] oneof tag. See
/// `proto/hcs_helper.proto`.
#[allow(missing_docs)]
pub mod hcs_helper {
    include!(concat!(env!("OUT_DIR"), "/proxenos.hcs_helper.v1.rs"));
}
