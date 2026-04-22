//! Generated protobuf types for Solenoid IPC frames and audit event payloads.
//!
//! This crate has no hand-written types in Phase 1. See `proto/ipc.proto`
//! and `proto/audit_events.proto` for the schemas.

pub mod ipc {
    include!(concat!(env!("OUT_DIR"), "/solenoid.ipc.v1.rs"));
}

pub mod audit {
    include!(concat!(env!("OUT_DIR"), "/solenoid.audit.v1.rs"));
}
