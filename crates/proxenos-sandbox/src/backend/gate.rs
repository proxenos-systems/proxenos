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

use proxenos_capabilities::CapabilityCheckPass;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long `destroy()` waits, after issuing a kill, for the init to be
/// observed dead before it refuses to close the row (future/0088).
#[cfg(target_os = "linux")]
pub(super) const DESTROY_KILL_BOUND: Duration = Duration::from_secs(5);

/// Who asked for a destroy, and why: what its `sandbox.destroyed` carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestroyRecord {
    /// The capability id the destroy was authorized by.
    pub authorizing_capability: String,
    /// The caller's reason text.
    pub reason: String,
}

impl DestroyRecord {
    /// The record of the destroy that `pass` authorizes.
    pub fn new(pass: &CapabilityCheckPass, reason: String) -> Self {
        Self {
            authorizing_capability: pass.capability_id().to_string(),
            reason,
        }
    }
}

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
    /// `cleanup_in_progress` after the kill call returned Ok; on the AVF
    /// tier, by a sent-but-unconfirmed stop and by its late-returning
    /// dispatch, each under the mutex — `native_macos_vm::record_destroy_stop`,
    /// `late_upgrade` through `store_under_gate`), through
    /// [`Self::mark_destroy_signalled`] — except an AVF stop answered with an
    /// error, which sets only this hint and stores no record. A hint about WHAT
    /// to record only: a
    /// supervisor that later observes the exit records `Killed { signal: 9 }`
    /// instead of `Graceful`, and audits it from [`Self::destroy_record`]. It
    /// decides NOTHING
    /// about ownership — that is `destroy_owns_cleanup`, stored only
    /// after destroy has observed the init dead (or proved it
    /// unaddressable). An unconfirmed destroy leaves this true and
    /// `destroy_owns_cleanup` false (future/0088).
    pub destroy_signalled: AtomicBool,
    /// The record of the FIRST delivered kill
    /// (`owed/release-readiness/t11/06`): that kill is what ends the sandbox,
    /// so it is the one a supervisor names when the exit lands after the
    /// destroy gave up. A later destroy that observes the exit itself claims
    /// the row and audits its own record, never this one. `Some(None)` once a
    /// create rollback's kill, which nobody asked for, came first: a later
    /// destroy's kill did not cause that exit, so its record is not stored.
    destroy_record: OnceLock<Option<DestroyRecord>>,
    /// Mutual exclusion for terminal row/audit ownership. Both `destroy()` and
    /// every supervisor outcome acquire it before claiming that ownership;
    /// backend-specific stop/reap/host-state work may be split around it.
    pub cleanup_in_progress: tokio::sync::Mutex<()>,
}

impl ExitGate {
    /// A destroy's kill was delivered: leave the hint, and the destroy's
    /// record (`None` for a create rollback), for a supervisor that may turn
    /// out to be the observer. Call it under `cleanup_in_progress`.
    pub fn mark_destroy_signalled(&self, record: Option<DestroyRecord>) {
        // `Err` is an earlier kill's, which stands: a destroy's record, or a
        // create rollback's `None`.
        let _ = self.destroy_record.set(record);
        self.destroy_signalled.store(true, Ordering::Release);
    }

    /// The record a supervisor audits a late kill from, if the first delivered
    /// kill was a destroy's.
    pub fn destroy_record(&self) -> Option<&DestroyRecord> {
        self.destroy_record.get()?.as_ref()
    }
}

/// The first retry after an unconfirmed wall-clock stop, and the cap the
/// doubling stops at. Chosen, not measured: what bounds the cost is each
/// attempt's gate hold, and at the cap an attempt runs once in every 300 s.
const WALL_CLOCK_RETRY_FIRST: Duration = Duration::from_secs(10);
const WALL_CLOCK_RETRY_CAP: Duration = Duration::from_secs(300);

/// The wait before retry number `failed_attempts + 1` of a supervisor's
/// wall-clock stop (future/0118): 10 s, doubling, capped at 300 s; unlimited
/// attempts — the sandbox stays enforced until a stop is observed or
/// `destroy()` claims it. One schedule for the native-Linux, AVF and HCS
/// wall-clock arms; Firecracker's signals the VMM's group once and reaps it,
/// with no retry (`fc_supervisor_task.rs`).
pub(crate) fn wall_clock_retry_backoff(failed_attempts: u32) -> Duration {
    let doublings = failed_attempts.saturating_sub(1).min(31);
    WALL_CLOCK_RETRY_FIRST
        .saturating_mul(1u32 << doublings)
        .min(WALL_CLOCK_RETRY_CAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// owed/release-readiness/t11/06: the first destroy's record stands over a
    /// later one's; a rollback's kill leaves the hint and no record, and a
    /// destroy after it leaves none either, because the rollback's kill is what
    /// ends the sandbox.
    ///
    /// Discrimination: with the last record winning, the first assert reads
    /// "second"; with a rollback's `None` not kept, the last one reads "late".
    #[test]
    fn the_first_delivered_destroys_record_stands() {
        let record = |reason: &str| DestroyRecord {
            authorizing_capability: format!("cap-{reason}"),
            reason: reason.into(),
        };
        let gate = ExitGate::default();
        gate.mark_destroy_signalled(Some(record("first")));
        gate.mark_destroy_signalled(Some(record("second")));
        assert_eq!(gate.destroy_record(), Some(&record("first")));
        assert!(
            !gate.destroy_owns_cleanup.load(Ordering::Acquire),
            "the record decides nothing about ownership"
        );

        let rolled_back = ExitGate::default();
        rolled_back.mark_destroy_signalled(None);
        assert!(rolled_back.destroy_signalled.load(Ordering::Acquire));
        assert_eq!(rolled_back.destroy_record(), None);
        rolled_back.mark_destroy_signalled(Some(record("late")));
        assert_eq!(
            rolled_back.destroy_record(),
            None,
            "a destroy after a rollback's kill did not cause the exit"
        );
    }

    /// future/0118: the retry schedule — 10 s, doubling, capped at 300 s,
    /// never zero and never overflowing.
    #[test]
    fn wall_clock_retry_backoff_table() {
        for (failed, want) in [
            (0, 10),
            (1, 10),
            (2, 20),
            (3, 40),
            (4, 80),
            (5, 160),
            (6, 300),
            (40, 300),
            (u32::MAX, 300),
        ] {
            assert_eq!(
                wall_clock_retry_backoff(failed),
                Duration::from_secs(want),
                "after {failed} failed attempts"
            );
        }
    }
}
