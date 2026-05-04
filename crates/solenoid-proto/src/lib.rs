//! Generated protobuf types for Solenoid IPC frames and audit event payloads.
//!
//! This crate has no hand-written types in Phase 1. See `proto/ipc.proto`
//! and `proto/audit_events.proto` for the schemas. Each generated message
//! is documented by the comment above its definition in the corresponding
//! `.proto` file.

#![deny(missing_docs)]

/// Wire frames exchanged between client and daemon over the IPC socket.
/// Generated from `proto/ipc.proto`.
#[allow(missing_docs)]
pub mod ipc {
    include!(concat!(env!("OUT_DIR"), "/solenoid.ipc.v1.rs"));
}

/// Typed payloads embedded in `audit_entries.payload`. Each message
/// corresponds to one `// AUDITED: kind = "..."` marker in
/// `proto/audit_events.proto` and one `AuditPayload` impl in
/// `solenoid-audit`.
#[allow(missing_docs)]
pub mod audit {
    include!(concat!(env!("OUT_DIR"), "/solenoid.audit.v1.rs"));
}

/// Capability-engine on-disk types. `CapabilityGrantProto` is the
/// stable wire/storage encoding of a Rust
/// `solenoid_capabilities::CapabilityGrant`; see `proto/capabilities.proto`.
#[allow(missing_docs)]
pub mod capabilities {
    include!(concat!(env!("OUT_DIR"), "/solenoid.capabilities.v1.rs"));
}
