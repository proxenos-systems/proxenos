// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Cross-platform supervisor/destroy coordination primitive.
//!
//! Both the native-Linux and the native-macOS supervisor tasks
//! coordinate with their backend's `destroy()` path through an
//! `ExitGate`: the wall-clock arm of the supervisor and the
//! explicit `destroy()` call can both decide to tear the sandbox
//! down, and exactly one of them must own the audit/row update.
//! The gate's flags and mutex serialize the two arms.
//!
//! Lives here (not in `supervisor_task.rs`) so the macOS-only
//! `vm_supervisor_task.rs` can use the same shape without pulling
//! in the Linux-only libcontainer/pidfd types. The struct holds
//! only `std::sync::atomic` + `tokio::sync` types — fully
//! cross-platform.

use std::sync::atomic::AtomicBool;

/// Shared state between a sandbox's supervisor task and the
/// backend's `destroy()` path. Three arms can drive cleanup:
///
/// - **`destroy()`** sets [`ExitGate::destroy_owns_cleanup`]
///   before stopping the sandbox. The supervisor reads the flag
///   on terminal-state observation and exits silently (no audit,
///   no termination-reason update — `destroy()` owns the row).
/// - **Wall-clock supervisor** sets
///   [`ExitGate::wall_clock_kill_started`] before sending its
///   stop signal. `destroy()` reads it and bails early if the
///   supervisor is already mid-kill.
/// - **Both paths** acquire [`ExitGate::cleanup_in_progress`]
///   before their stop+cleanup sequence. Serializes the two
///   paths so the underlying backend (libcontainer's
///   `delete(force)` or AVF's `stop()`) doesn't race with
///   itself.
#[derive(Debug, Default)]
pub struct ExitGate {
    /// `true` once `destroy()` has decided this sandbox is going
    /// down. The supervisor reads the flag on terminal-state
    /// observation and returns silently.
    pub destroy_owns_cleanup: AtomicBool,
    /// `true` once the wall-clock arm of the supervisor has
    /// started its stop sequence. Lets `destroy()` bail rather
    /// than racing on the backend's stop call.
    pub wall_clock_kill_started: AtomicBool,
    /// Mutual exclusion for the stop+cleanup sequence. Both
    /// `destroy()` and the wall-clock supervisor acquire it
    /// before invoking the backend stop.
    pub cleanup_in_progress: tokio::sync::Mutex<()>,
}
