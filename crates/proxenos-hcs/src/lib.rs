// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Windows Host Compute Service (HCS) + HvSocket binding for the native-Windows
//! sandbox backend — the `arcbox-vz` analog (v1.0/phase-12 M12.2).
//!
//! This crate is the **only** place HCS / WinSock `AF_HYPERV` `unsafe` FFI lives
//! (the 4th allowed-`unsafe` crate, ratified in ADR 0013). It wraps the Hyper-V
//! compute-system lifecycle and the HvSocket host-accept path behind a safe Rust
//! surface that the Windows sandbox backend (M12.3) wraps — exactly as the macOS
//! AVF backend wraps `arcbox-vz`, with HvSocket replacing vsock.
//!
//! # What lives here
//!
//! - `ComputeSystem` (Windows only) — the HCS lifecycle: `create` / `start` /
//!   `shutdown` / `close`, porting the spike harness's async-operation handling
//!   (`HcsCreateOperation` / `HcsWaitForOperationResult`). The `id` GUID passed to
//!   `create` **is** the HvSocket `VmId` (empirically confirmed by the spike).
//! - `HvSocketListener` / `OwnedHvSocket` (Windows only) — host accept over
//!   `socket(AF_HYPERV, SOCK_STREAM, HV_PROTOCOL_RAW)` bound to `SOCKADDR_HV`.
//!   `accept()` yields an `OwnedHvSocket` convertible to a
//!   `std::os::windows::io::OwnedSocket` that hands cleanly to
//!   `proxenos_ipc::Connection::from_owned_hvsocket(sock, vm_id)` (M12.1). The
//!   connecting UVM's hypervisor-stamped `VmId` is read via `getpeername`.
//! - [`ComputeSystemDocument`] — a typed SchemaVersion-2.1 compute-system-document
//!   builder so the HCS field names can't drift; [`scoped_dacl`] builds the
//!   **scoped** (never World) HvSocket service security descriptors.
//! - [`service_guid_for_port`] — the Hyper-V VSOCK service-GUID template
//!   (`52000 -> 0000cb20-facb-11e6-bd58-64006a7986d3`).
//! - [`HcsError`] — the crate error type (HRESULT + result document).
//!
//! # Cross-platform shape
//!
//! The pure modules (`document`, `service`, `error`) compile on **every** platform
//! so their unit tests run in the normal macOS/Linux gate; the FFI (`ComputeSystem`,
//! `HvSocketListener`) is `cfg(target_os = "windows")` and compiles to nothing off
//! Windows. The crate does NOT depend on `proxenos-ipc` (no cycle);
//! `std::os::windows::io::OwnedSocket` is the shared currency.

mod document;
mod error;
mod service;

pub use document::{
    ComputeSystemDocument, PLAN9_PORT, SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES, scoped_dacl,
};
pub use error::HcsError;
pub use service::service_guid_for_port;

#[cfg(target_os = "windows")]
mod compute_system;
#[cfg(target_os = "windows")]
mod hvsocket;
#[cfg(target_os = "windows")]
mod identity;

#[cfg(target_os = "windows")]
pub use compute_system::ComputeSystem;
#[cfg(target_os = "windows")]
pub use hvsocket::{AcceptFault, HvSocketListener, OwnedHvSocket, classify_accept_error};
#[cfg(target_os = "windows")]
pub use identity::current_user_sid;
