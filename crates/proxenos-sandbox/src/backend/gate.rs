// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Cross-platform supervisor/destroy coordination primitive.
//!
//! Both the native-Linux and the native-macOS supervisor tasks
//! coordinate with their backend's `destroy()` path through an
//! `ExitGate`: the wall-clock arm of the supervisor and the
//! explicit `destroy()` call can both decide to tear the sandbox
//! down, and exactly one of them must own the audit/row update.
//! The gate's ownership flag and mutex serialize the two arms.
//!
//! Lives here (not in `supervisor_task.rs`) so the macOS-only
//! `vm_supervisor_task.rs` can use the same shape without pulling
//! in the Linux-only libcontainer/pidfd types. The struct holds
//! only `std::sync::atomic` + `tokio::sync` types — fully
//! cross-platform.

use std::sync::atomic::AtomicBool;

/// Shared state between a sandbox's supervisor task and the
/// backend's `destroy()` path. Either arm can drive cleanup:
///
/// - **`destroy()`** sets [`ExitGate::destroy_owns_cleanup`] only
///   after it has observed the sandbox stopped, or proved it cannot
///   address it (future/0088). The supervisor reads the flag on
///   terminal-state observation and exits silently (no audit, no
///   termination-reason update — `destroy()` owns the row).
/// - **Both paths** acquire [`ExitGate::cleanup_in_progress`] before claiming
///   terminal row/audit ownership or removing the active-map entry. The loser
///   rechecks state under the same mutex and becomes a no-op. Backend lifecycle
///   work need not all occur inside one critical section: Firecracker reaps its
///   child and removes its cgroup outside the gate so an unbounded `wait()`
///   cannot block every concurrent `destroy()`.
#[derive(Debug, Default)]
pub struct ExitGate {
    /// `true` once `destroy()` has decided this sandbox is going
    /// down. The supervisor reads the flag on terminal-state
    /// observation and returns silently.
    pub destroy_owns_cleanup: AtomicBool,
    /// `true` once `destroy()` has ISSUED a kill (set under
    /// `cleanup_in_progress` after the kill call returned Ok). A reason
    /// hint only: a supervisor that later observes the exit records
    /// `Killed { signal: 9 }` instead of `Graceful`. It decides NOTHING
    /// about ownership — that is `destroy_owns_cleanup`, stored only
    /// after destroy has observed the init dead (or proved it
    /// unaddressable). An unconfirmed destroy leaves this true and
    /// `destroy_owns_cleanup` false (future/0088).
    pub destroy_signalled: AtomicBool,
    /// Mutual exclusion for terminal row/audit ownership. Both `destroy()` and
    /// every supervisor outcome acquire it before claiming that ownership;
    /// backend-specific stop/reap/host-state work may be split around it.
    pub cleanup_in_progress: tokio::sync::Mutex<()>,
}
