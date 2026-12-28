// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The cross-backend lifecycle-parity assertion (repo-correctness hardening,
//! M6 acceptance).
//!
//! **This module holds ZERO backend `#[test]` functions, deliberately.**
//! `.config/nextest.toml` serializes the real-container and real-VM suites by
//! TEST-NAME PREFIX (`^native_linux::`, `^firecracker::`, `native_macos_vm`),
//! so a test named `lifecycle_parity::…` would match NEITHER the
//! `serial-sandboxes` group nor `avf-vms` — it would boot a real container
//! outside the serial group and reintroduce the 1-in-6 rootless-dbus wedge
//! (docs/future/0009). The four parity assertions therefore live in their
//! EXISTING per-backend modules and call in here. That also keeps the
//! integration binary count at one (docs/future/0024). The one `#[test]` here
//! pins the task-count instrument itself; it opens a sqlite pool and boots
//! nothing, so it needs no group.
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
///
/// The count is the WHOLE runtime's, so the test's own tasks are in it too.
/// Two kinds matter. A sqlx pool keeps one maintenance task alive for as long
/// as the pool lives, so a test that opens a pool between `capture` and
/// `assert_returned` adds one task that never leaves. And every connection a
/// pool hands back spawns a short-lived return task, so a count read right
/// after a database write usually includes one: measured on odin, an unsettled
/// capture read 2 on 6 of 11 runs and the floor of 1 on 5. A baseline that
/// includes such a task gives a real leak one task of room to hide in, which
/// is why `capture` waits for the count to settle.
pub struct TaskBaseline(usize);

/// Sampling period of the settle wait.
const SETTLE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);
/// Consecutive samples at the minimum that end the wait early: four samples
/// span 75 ms or more of quiet, against return tasks that finish in about a
/// millisecond or less.
const SETTLE_SAMPLES: u32 = 4;
/// Upper bound on the settle wait. The capture is the lowest count seen
/// either way; the bound only stops a count that never holds at its minimum
/// for [`SETTLE_SAMPLES`] samples in a row.
const SETTLE_BOUND: std::time::Duration = std::time::Duration::from_secs(2);

fn alive_tasks() -> usize {
    tokio::runtime::Handle::current()
        .metrics()
        .num_alive_tasks()
}

impl TaskBaseline {
    /// Capture the settled count BEFORE the sandbox is created.
    ///
    /// Samples every [`SETTLE_INTERVAL`] and returns the lowest count seen,
    /// once the count has held at that minimum for [`SETTLE_SAMPLES`]
    /// samples in a row, or at [`SETTLE_BOUND`]. It always returns the
    /// minimum.
    ///
    /// The rig must be fully built and quiescent before `capture`, with
    /// nothing but return tasks in flight, so that tasks only DRAIN during the
    /// window. The minimum is strict on purpose. A task that starts inside the
    /// window cannot lift the baseline above the count at the window's start,
    /// where a rule that kept a later, higher level would count it. So a
    /// long-lived one, a test bug, fails `assert_returned` loudly instead of
    /// joining the baseline, and a finite one cannot hand its slot to a
    /// leaked task once it ends. A task already in flight at capture is
    /// excluded only if it ends before the count holds still (75 ms or more);
    /// one that outlives that is counted, which the quiescence requirement
    /// rules out.
    ///
    /// Needs a real-time runtime (no `start_paused`): the window exists to
    /// give in-flight tasks wall-clock time to finish, and a paused clock
    /// auto-advances through the sleeps without giving them any.
    pub async fn capture() -> Self {
        let deadline = std::time::Instant::now() + SETTLE_BOUND;
        let mut lowest = alive_tasks();
        let mut held = 1;
        while held < SETTLE_SAMPLES && std::time::Instant::now() < deadline {
            tokio::time::sleep(SETTLE_INTERVAL).await;
            let now = alive_tasks();
            if now < lowest {
                lowest = now;
                held = 1;
            } else if now == lowest {
                held += 1;
            } else {
                held = 0;
            }
        }
        Self(lowest)
    }

    /// After `destroy`, wait (bounded) for the count to return to the baseline.
    ///
    /// A bounded wait, not a sleep: `JoinHandle::abort` is observed when the
    /// runtime next drops the future, which is a later scheduling point than
    /// the call. The rig's long-lived tasks (its sqlite pool's) are inside the
    /// baseline; a pool the test opens after `capture` is not, so read rows
    /// through the rig's pool.
    ///
    /// It returns on the first sample at or below the baseline. A leak could
    /// pass only if a task counted in the baseline ended after capture,
    /// freeing the slot the leaked task holds; a quiescent rig's baseline (see
    /// [`Self::capture`]) holds only long-lived tasks, none of which end.
    pub async fn assert_returned(self, who: &str) {
        for _ in 0..200 {
            if alive_tasks() <= self.0 {
                return;
            }
            tokio::time::sleep(SETTLE_INTERVAL).await;
        }
        let now = alive_tasks();
        if now <= self.0 {
            return;
        }
        panic!(
            "{who}: {} task(s) more than the settled pre-create baseline remain after destroy \
             (baseline {}, now {now}). The count is the whole runtime's and includes the \
             test's own tasks (a pool opened after capture keeps one alive); if the test \
             spawned none, a teardown path forgot to abort an accept loop",
            now - self.0,
            self.0
        );
    }
}

/// The settle keeps a pool's return task out of the baseline. Read right after
/// a database write, an unsettled count usually includes it, and the
/// native_linux arm failed on hosted CI when a capture missed it and a later
/// pool added one. Hermetic (a pool, no sandbox), so it runs in every lane,
/// unlike the four backend arms.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn capture_settles_past_a_pool_return_task() {
    let tmp = tempfile::TempDir::new().unwrap();
    // A new folder: on Windows the TempDir itself can be refused (owed t9/79).
    let store = proxenos_store::Store::open(tmp.path().join("state"))
        .await
        .unwrap();
    // Let the open-time return tasks drain across a 200 ms quiet window: what
    // stays is the pool's maintenance task. The reference is the minimum of
    // samples taken every 25 ms across that window, not one read.
    let mut floor = alive_tasks();
    for _ in 0..8 {
        tokio::time::sleep(SETTLE_INTERVAL).await;
        floor = floor.min(alive_tasks());
    }
    // Releasing the connection spawns a return task; capture right behind it.
    sqlx::query("SELECT 1").execute(store.pool()).await.unwrap();
    let baseline = TaskBaseline::capture().await;
    assert_eq!(
        baseline.0, floor,
        "capture must settle past the pool's return task to the long-lived floor"
    );
}

/// future/0155's fault, shared by the backends' create-rollback pins: an audit
/// log that refuses exactly the `sandbox.created` append and delegates
/// everything else — the capability checks before it and the queries after it
/// see the real log. A transient fault is the only shape that reaches the
/// rollback: a persistent one fails the create's capability check first.
pub struct RefusesCreated(pub std::sync::Arc<dyn proxenos_audit::AuditLog>);

#[async_trait::async_trait]
impl proxenos_audit::AuditLog for RefusesCreated {
    async fn append(
        &self,
        event: proxenos_audit::AuditEvent,
    ) -> Result<proxenos_audit::AuditEntry, proxenos_audit::AuditError> {
        if event.kind == "sandbox.created" {
            return Err(proxenos_audit::AuditError::ChainBroken(0));
        }
        self.0.append(event).await
    }

    async fn query(
        &self,
        filter: proxenos_audit::AuditQuery,
    ) -> Result<Vec<proxenos_audit::AuditEntry>, proxenos_audit::AuditError> {
        self.0.query(filter).await
    }

    async fn verify_chain(
        &self,
        fast: bool,
    ) -> Result<proxenos_audit::ChainVerification, proxenos_audit::AuditError> {
        self.0.verify_chain(fast).await
    }
}
