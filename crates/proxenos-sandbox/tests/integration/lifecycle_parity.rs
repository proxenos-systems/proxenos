// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The cross-backend lifecycle-parity assertion (repo-correctness hardening,
//! M6 acceptance).
//!
//! **This module holds ZERO `#[test]` functions, deliberately.**
//! `.config/nextest.toml` serializes the real-container and real-VM suites by
//! TEST-NAME PREFIX (`^native_linux::`, `^firecracker::`, `native_macos_vm`),
//! so a test named `lifecycle_parity::…` would match NEITHER the
//! `serial-sandboxes` group nor `avf-vms` — it would boot a real container
//! outside the serial group and reintroduce the 1-in-6 rootless-dbus wedge
//! (docs/future/0009). The four parity assertions therefore live in their
//! EXISTING per-backend modules and call in here. That also keeps the
//! integration binary count at one (docs/future/0024).
//!
//! What it asserts: after `destroy`, a backend holds NOTHING for the sandbox —
//! no runtime entry (which owns the accept-loop task handles), no live control
//! channel, no pending nonce, no pending credentials or SSH client files, and
//! no registered egress policy. Four separate drifts between the four
//! backends' teardown paths were found in this effort (R17, R19, R20, R22);
//! this is the assertion that keeps
//! a fifth from being invisible.
//!
//! **Skips are loud and defeatable.** A backend whose live arm cannot run on
//! this host prints `PARITY-SKIP <backend>: <reason>` and returns; setting
//! `PROXENOS_REQUIRE_LIFECYCLE_PARITY=1` turns every such skip into a panic, so
//! a lane that must not defer (CI, a release check) cannot silently pass with
//! zero backends covered. A cross-test ledger cannot substitute — nextest runs
//! each test in its own process.

#![allow(dead_code)] // each helper is used by a cfg-gated subset of the modules

use proxenos_sandbox::backend::{NativeSandboxBackend, TeardownSnapshot};
use proxenos_types::SandboxId;

/// Env gate that turns a `PARITY-SKIP` into a panic.
pub const REQUIRE_ENV: &str = "PROXENOS_REQUIRE_LIFECYCLE_PARITY";

/// Report that `backend`'s parity arm could not run here.
///
/// Prints a greppable `PARITY-SKIP` line, and panics instead when
/// [`REQUIRE_ENV`] is set — the difference between "this host cannot run this
/// test" (legitimate) and "this suite silently covers nothing" (the failure
/// mode a self-skip creates).
pub fn parity_skip(backend: &str, reason: &str) {
    if std::env::var(REQUIRE_ENV).is_ok_and(|v| !v.is_empty()) {
        panic!("PARITY-SKIP {backend}: {reason} (refused: {REQUIRE_ENV} is set)");
    }
    eprintln!("PARITY-SKIP {backend}: {reason}");
}

/// Assert that `backend` holds nothing for `sandbox_id`.
///
/// Generic over the backend rather than `dyn`: the trait carries an `async fn`
/// (so it is not dyn-compatible) and, more to the point, ADR 0023 and the
/// phase-8 ledger reject a `dyn` object trait for backend OPERATIONS. This
/// carries an observation only.
pub async fn assert_torn_down<B: NativeSandboxBackend>(backend: &B, sandbox_id: SandboxId) {
    let who = backend.name();
    let snapshot = backend.teardown_snapshot(sandbox_id).await;
    let expected = TeardownSnapshot {
        // `egress_policy` is `None` when the backend has no proxy wired, and
        // that is NOT the same claim as "unregistered" — carry the observed
        // shape through so a wired proxy is actually checked.
        egress_policy: snapshot.egress_policy.map(|_| false),
        ..TeardownSnapshot::default()
    };
    assert_eq!(
        snapshot, expected,
        "{who}: destroy must leave no per-sandbox state — got {snapshot:?}"
    );
}

/// Alive-task count at a point in time, for the leaked-accept-loop clause.
///
/// The three VM supervisors abort their accept tasks on an unobserved exit;
/// `destroy` does too. A task the teardown forgot keeps running with no entry
/// pointing at it, so no state assertion can see it — only the runtime's own
/// count can.
pub struct TaskBaseline(usize);

impl TaskBaseline {
    /// Capture the count BEFORE the sandbox is created.
    pub fn capture() -> Self {
        Self(
            tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks(),
        )
    }

    /// After `destroy`, wait (bounded) for the count to return to the baseline.
    ///
    /// A bounded wait, not a sleep: `JoinHandle::abort` is observed when the
    /// runtime next drops the future, which is a later scheduling point than
    /// the call. Unrelated runtime tasks (the sqlite pool's) are long-lived and
    /// already inside the baseline.
    pub async fn assert_returned(self, who: &str) {
        for _ in 0..200 {
            let now = tokio::runtime::Handle::current()
                .metrics()
                .num_alive_tasks();
            if now <= self.0 {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        let now = tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks();
        panic!(
            "{who}: {} task(s) outlived destroy (baseline {}, now {now}) — a teardown path \
             forgot to abort an accept loop",
            now - self.0,
            self.0
        );
    }
}
