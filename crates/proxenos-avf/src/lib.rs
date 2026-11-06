// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The daemon's one FFI edge to Apple's Virtualization.framework (`future/0324`).
//!
//! A wrapper over the `objc2-virtualization` bindings, whose whole API is
//! `unsafe fn`. What it adds is the discipline the framework documents and the
//! daemon relies on; the README states it, and each item below says how it holds.
//!
//! The usual order: `Vm::new` with a `VmSpec` gives the VM and the host end of
//! its console (`ConsoleOutput`), `Vm::start` boots it, `Vm::listen` installs
//! a host-side vsock `Listener` per port, `Vm::state` observes it, and
//! `Vm::request_stop` then `StopHandle::settled` stop it. Dropping the `Vm` releases the framework objects on the
//! VM's queue and, once its `Listener`s and any `StopHandle` have gone too, closes the
//! console's guest-facing ends, so the host reader sees EOF.
//!
//! Compiles to an empty crate off macOS, which is why this page names its items in
//! plain code spans: an intra-doc link would be broken on every other target.

#[cfg(target_os = "macos")]
mod config;
#[cfg(target_os = "macos")]
mod error;
#[cfg(target_os = "macos")]
mod listener;
#[cfg(all(test, target_os = "macos"))]
mod pins;
#[cfg(target_os = "macos")]
mod vm;

#[cfg(target_os = "macos")]
pub use config::{CachingMode, ConsoleOutput, DirectoryShare, DiskImage, SyncMode, VmSpec};
#[cfg(target_os = "macos")]
pub use error::AvfError;
#[cfg(target_os = "macos")]
pub use listener::{Backlog, Listener};
#[cfg(target_os = "macos")]
pub use vm::{StopHandle, Vm, VmState};
