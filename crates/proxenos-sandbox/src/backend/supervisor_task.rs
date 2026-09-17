// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-sandbox supervisor task: tracks the init process via pidfd,
//! enforces wall-clock limits, infers termination reason from
//! cgroup memory events, and emits the corresponding audit.
//!
//! Each native sandbox spawns one supervisor task at create-time.
//! The task `select!`s between two arms:
//!
//! - **pidfd readability** — the init process exited (gracefully or
//!   killed). The task reads `${cgroup_path}/memory.events`'s
//!   `oom_kill` counter to distinguish `MemoryLimitExceeded` from
//!   `Graceful` — sampled BEFORE the `ExitGate` mutex is awaited
//!   (future/0085): a `destroy()` holding the gate parks this task for
//!   as long as its teardown takes, and the emptied cgroup does not
//!   wait. Evidence that is still unreadable is recorded legibly
//!   (`OomEvidence::Unavailable` ⇒ one WARN, then `Graceful` — plain
//!   text: the type is crate-private, so an intra-doc link would not
//!   resolve in public docs).
//! - **wall-clock sleep** — the sandbox lived past
//!   `SandboxSpec.limits.wall_time`. The task sends `SIGTERM` to the
//!   container, races a 5-second grace period against pidfd, sends
//!   `SIGKILL` if still alive, then `Container::delete(true)`.
//!   Termination reason is `WallClockExceeded`.
//!
//! In all paths, if `gate.destroy_owns_cleanup` is true the task
//! exits silently — `destroy()` owns the row and audit emission.
//! `gate.destroy_signalled` is a different thing (future/0088): a
//! `destroy()` that issued a kill but could not observe the init dead
//! within its bound returns `Err`, claims nothing, and leaves the
//! entry intact; this task is then the observer, and the flag makes it
//! record `Killed { signal: 9 }` rather than `Graceful`. OOM evidence
//! still wins. Otherwise the task runs the SAME host-side teardown `destroy()`
//! runs, via `native_linux::HostState::teardown` (plain text — that
//! item is crate-internal, so an intra-doc link would not resolve in
//! public docs) (R20): the two exit paths leave identical
//! post-conditions.
//!
//! 4.4b cannot recover the init's exit code or terminating signal:
//! libcontainer's `with_detach(true)` reparents the init to PID 1
//! via an intermediate-process double-fork, so `waitid(P_PIDFD)`
//! from the daemon returns `ECHILD`. The audit emits
//! `exit_code = -1` (the documented sentinel in
//! `proto/audit_events.proto`); 4.4c may recover real exit codes
//! via the entrypoint's control channel.

use crate::attribution::Attribution;
use crate::backend::gate::ExitGate;
use crate::sandbox::TerminationReason;
use crate::store::SandboxStore;
use libcontainer::container::Container;
use proxenos_audit::{AuditLog, AuditLogExt};
use proxenos_proto::audit::SandboxUnexpectedTerminationPayload;
use proxenos_types::SandboxId;
use std::io;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use time::OffsetDateTime;
use tokio::io::unix::AsyncFd;
use tokio::time::sleep;

/// Inputs the supervisor task needs to do its cleanup. Bundled
/// into a struct because [`spawn`]'s argument list would otherwise
/// trip clippy's `too_many_arguments` lint, and the bundling makes
/// the call site at the backend more readable too.
pub struct SupervisorContext {
    /// Sandbox ID the task is responsible for.
    pub sandbox_id: SandboxId,
    /// PID of the container's init process. Used for SIGTERM/SIGKILL
    /// targeting via libcontainer (`Container::kill(.., true)`
    /// signals all processes in the cgroup).
    pub init_pid: i32,
    /// Pidfd opened in the daemon at create-time. Awaited via
    /// `AsyncFd::readable()`; readability fires when the init
    /// process exits.
    pub pidfd: OwnedFd,
    /// `/sys/fs/cgroup/proxenos/<id>` — the supervisor reads
    /// `${cgroup_path}/memory.events` to detect OOM kills.
    pub cgroup_path: PathBuf,
    /// Maximum wall-clock lifetime of the sandbox. After this
    /// elapses, the supervisor sends SIGTERM, then SIGKILL, then
    /// `Container::delete(true)`.
    pub wall_time: Duration,
    /// `${state_dir}/sandbox-state/<id>` — `Container::load` reads
    /// the libcontainer state from here, both for sending signals
    /// and for `delete()`.
    pub container_root: PathBuf,
    /// `${state_dir}/sandboxes/<id>` — removed at exit.
    pub bundle_path: PathBuf,
    /// Coordination state between the supervisor and `destroy()`.
    pub gate: Arc<ExitGate>,
    /// Store for `mark_sandbox_terminated`.
    pub store: Arc<SandboxStore>,
    /// Audit log for `sandbox.unexpected_termination`.
    pub audit: Arc<dyn AuditLog>,
    /// PID-attribution map; the PID is unregistered on exit.
    pub attribution: Arc<Attribution>,
    /// Actor (typically the sandbox's owning user) recorded on
    /// the `sandbox.unexpected_termination` audit entry.
    pub actor_user: proxenos_types::UserId,
    /// Handles to the backend's host-side per-sandbox state — the
    /// `active` entry (listener + inference accept tasks, control
    /// socket dir), the three control-host maps, and the egress
    /// registration. The unobserved-exit path releases exactly what
    /// `destroy()` releases (R20); before this it released NONE of it,
    /// so a container that exited on its own left a live inference
    /// accept loop and a stale `live_control_channels` entry for the
    /// daemon's lifetime.
    pub(super) host: super::native_linux::HostState,
}

impl std::fmt::Debug for SupervisorContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SupervisorContext")
            .field("sandbox_id", &self.sandbox_id)
            .field("init_pid", &self.init_pid)
            .field("cgroup_path", &self.cgroup_path)
            .field("wall_time", &self.wall_time)
            .finish_non_exhaustive()
    }
}

/// Outcome of the supervisor's primary `select!`. Determines which
/// cleanup arm runs next.
enum WaitOutcome {
    /// pidfd became readable: init exited (graceful, OOM, signal,
    /// or destroy()-ordered).
    Exited,
    /// `tokio::time::sleep(wall_time)` elapsed first. The
    /// supervisor needs to kill the container and mark
    /// `WallClockExceeded`.
    WallClock,
}

/// Spawn the per-sandbox supervisor task. Returns immediately;
/// the task lives until the container's init process exits or
/// the wall-clock timer expires.
pub fn spawn(ctx: SupervisorContext) {
    tokio::spawn(async move {
        run(ctx).await;
    });
}

async fn run(ctx: SupervisorContext) {
    // Destructure to move `pidfd` separately into AsyncFd; the
    // remaining fields rebuild a borrow-friendly cleanup context
    // for the handlers.
    let SupervisorContext {
        sandbox_id,
        init_pid,
        pidfd,
        cgroup_path,
        wall_time,
        container_root,
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
    } = ctx;

    // Wrap the pidfd in an AsyncFd so tokio's reactor handles
    // edge-triggered readability for us.
    let async_fd = match AsyncFd::new(pidfd) {
        Ok(fd) => fd,
        Err(e) => {
            tracing::error!(
                sandbox_id = %sandbox_id,
                error = %e,
                "supervisor: AsyncFd::new on pidfd failed; cannot watch sandbox"
            );
            return;
        }
    };

    let outcome = tokio::select! {
        readable = async_fd.readable() => {
            match readable {
                Ok(_guard) => WaitOutcome::Exited,
                Err(e) => {
                    tracing::error!(
                        sandbox_id = %sandbox_id,
                        error = %e,
                        "supervisor: AsyncFd::readable error; treating as exited"
                    );
                    WaitOutcome::Exited
                }
            }
        }
        _ = sleep(wall_time) => WaitOutcome::WallClock,
    };

    // future/0085: sample the cgroup's `memory.events` NOW, before any
    // other await — in particular before `handle_exited` waits on the
    // `ExitGate`. The wall-clock arm does not use the sample (the
    // timer is the reason); reading it unconditionally keeps the one
    // sample point ahead of every await.
    let evidence = exit_evidence(Some(read_oom_kill_count(&cgroup_path)));

    let cleanup = CleanupCtx {
        sandbox_id,
        init_pid,
        cgroup_path,
        container_root,
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
    };

    let outcome_str = match outcome {
        WaitOutcome::Exited => "exited",
        WaitOutcome::WallClock => "wall_clock",
    };
    tracing::info!(sandbox_id = %sandbox_id, init_pid, outcome = outcome_str, "supervisor: wait outcome");
    match outcome {
        WaitOutcome::Exited => handle_exited(&cleanup, evidence).await,
        WaitOutcome::WallClock => handle_wall_clock(&cleanup).await,
    }
}

/// Subset of [`SupervisorContext`] used by the cleanup handlers
/// after the pidfd has been moved into [`AsyncFd`]. Carrying it
/// separately avoids partial-move issues across the `select!`.
struct CleanupCtx {
    sandbox_id: SandboxId,
    init_pid: i32,
    cgroup_path: PathBuf,
    container_root: PathBuf,
    bundle_path: PathBuf,
    gate: Arc<ExitGate>,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
}

/// Pidfd-readable arm: init exited on its own. Distinguish OOM
/// from graceful via the cgroup `memory.events` sample the caller
/// took BEFORE this arm waits on the gate (future/0085).
async fn handle_exited(ctx: &CleanupCtx, evidence: OomEvidence) {
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        // destroy() owns the cleanup + audit.
        return;
    }

    // OOM first; then the reason hint from an unconfirmed `destroy()`
    // (future/0088 — a kill was issued and this exit is what it did);
    // else `Graceful`: we cannot distinguish "exit 0" from "killed by
    // signal" without reaping the grandchild (4.4b Decision 3,
    // Decision 4). 4.4c may recover real exit codes via the
    // entrypoint's control channel.
    let reason = if matches!(evidence, OomEvidence::Observed(n) if n > 0) {
        TerminationReason::MemoryLimitExceeded
    } else if ctx.gate.destroy_signalled.load(Ordering::Acquire) {
        TerminationReason::Killed { signal: 9 }
    } else {
        TerminationReason::Graceful
    };
    if evidence == OomEvidence::Unavailable {
        // The cgroup was gone (or unreadable) at the sample: the reason
        // may be wrong, and the record must say so somewhere — this
        // WARN is that somewhere on the container tier (the VM tier
        // carries it in the reason string).
        tracing::warn!(
            sandbox_id = %ctx.sandbox_id,
            cgroup = %ctx.cgroup_path.display(),
            reason = %crate::codec::termination_reason_str(&reason),
            "supervisor: oom evidence unavailable (cgroup already reaped); recording without it"
        );
    }

    finalize_termination(ctx, reason).await;
}

/// Wall-clock arm: the timer expired. Send SIGTERM, race the
/// grace period against pidfd-readable, escalate to SIGKILL if
/// the container is still alive, force-delete via libcontainer.
async fn handle_wall_clock(ctx: &CleanupCtx) {
    let _cleanup_guard = ctx.gate.cleanup_in_progress.lock().await;
    if ctx.gate.destroy_owns_cleanup.load(Ordering::Acquire) {
        return;
    }

    // SIGTERM the whole cgroup. Container::load can fail if the
    // libcontainer state is partially gone; treat as best-effort. The
    // entrypoint installs a SIGTERM handler (it is the PID-namespace
    // init, which otherwise ignores un-handled signals) and exits.
    if let Ok(mut container) = Container::load(ctx.container_root.clone()) {
        let _ = container.kill(
            libcontainer::signal::Signal::try_from("SIGTERM")
                .expect("SIGTERM is a valid signal name"),
            true,
        );
    }

    // Grace race: 5s for the process to exit cleanly. (We can't re-use
    // the pidfd — it was moved into the AsyncFd select! above.)
    // Escalate to SIGKILL if init is still alive (not merely zombied).
    if !wait_for_death(ctx.init_pid, Duration::from_secs(5)).await {
        if let Ok(mut container) = Container::load(ctx.container_root.clone()) {
            let _ = container.kill(
                libcontainer::signal::Signal::try_from("SIGKILL")
                    .expect("SIGKILL is a valid signal name"),
                true,
            );
        }
        // Second wait, equally bounded.
        let _ = wait_for_death(ctx.init_pid, Duration::from_secs(5)).await;
    }

    // Tear down cgroups + libcontainer state.
    if let Ok(mut container) = Container::load(ctx.container_root.clone()) {
        let _ = container.delete(true);
    }
    let _ = std::fs::remove_dir_all(&ctx.container_root);

    finalize_termination(ctx, TerminationReason::WallClockExceeded).await;
}

/// Persist the termination reason, unregister the PID, emit the
/// `sandbox.unexpected_termination` audit entry, and remove the
/// bundle directory.
async fn finalize_termination(ctx: &CleanupCtx, reason: TerminationReason) {
    // R20: release the host-side state FIRST, so a sandbox stops being
    // reachable the moment it is known dead. This is the same
    // `HostState::teardown` `destroy()` runs — the accept tasks (the
    // inference loop owns the sandbox's `InferenceChannelHandle`), the
    // control-socket directory, `pending_nonces`,
    // `pending_credentials`, `live_control_channels`, and the egress
    // policy registration. Idempotent, so racing `destroy()` is safe.
    ctx.host.teardown(ctx.sandbox_id).await;

    let when = OffsetDateTime::now_utc();
    let _ = ctx
        .store
        .mark_sandbox_terminated(ctx.sandbox_id, when, reason.clone())
        .await;
    ctx.attribution.unregister_pid(ctx.init_pid).await;

    let payload = SandboxUnexpectedTerminationPayload {
        sandbox_id: ctx.sandbox_id.to_string(),
        termination_reason: crate::codec::termination_reason_str(&reason).to_string(),
        // -1 documented sentinel: daemon cannot reap a grandchild
        // (4.4b Decision 3). 4.4c may recover via control channel.
        exit_code: -1,
    };
    let event = proxenos_audit::build_event(payload, Some(ctx.actor_user), None, None, None);
    ctx.audit.append_or_log(event).await;

    // Best-effort bundle cleanup. On failure, 4.4d's reconcile
    // pass (deferred) will sweep stragglers.
    let _ = std::fs::remove_dir_all(&ctx.bundle_path);
}

/// Test-only door onto [`handle_exited`] — the REAL gated arm, entered
/// through `gate.cleanup_in_progress` and the `destroy_owns_cleanup`
/// recheck.
///
/// [`finalize_termination_for_test`] deliberately bypasses BOTH lock
/// acquisitions: it pins the post-condition of the inner function, which is
/// what R20 needed. It therefore cannot discriminate the gate itself — a
/// test built on it passes just as well with the gate deleted. This door
/// exists so the exclusion the [`ExitGate`] was added for has a test that
/// fails when the gate is removed.
///
/// `evidence` is what the real arm sampled before parking on the gate;
/// the R20 gate tests pass [`OomEvidence::NoCgroup`] and the arm
/// classifies `Graceful` — the ordinary unobserved-exit reason.
/// `cgroup_path` is left empty (this door reads nothing itself).
#[cfg(test)]
#[expect(clippy::too_many_arguments, reason = "a test door onto a private ctx")]
pub(super) async fn handle_exited_for_test(
    sandbox_id: SandboxId,
    bundle_path: PathBuf,
    gate: Arc<ExitGate>,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
    evidence: OomEvidence,
) {
    let ctx = CleanupCtx {
        sandbox_id,
        init_pid: 1,
        cgroup_path: PathBuf::new(),
        container_root: PathBuf::new(),
        bundle_path,
        gate,
        store,
        audit,
        attribution,
        actor_user,
        host,
    };
    handle_exited(&ctx, evidence).await;
}

/// Test-only door onto [`finalize_termination`], so the sibling
/// backend's teardown suite can assert the UNOBSERVED-EXIT
/// post-condition through the real function rather than through the
/// shared helper it calls (R20). Without this the wiring — the one
/// line that made an unobserved exit release anything at all — would
/// have no test that discriminates.
///
/// NOT a gate test: it enters below both lock acquisitions. Use
/// [`handle_exited_for_test`] to exercise the [`ExitGate`].
#[cfg(test)]
pub(super) async fn finalize_termination_for_test(
    sandbox_id: SandboxId,
    bundle_path: PathBuf,
    store: Arc<SandboxStore>,
    audit: Arc<dyn AuditLog>,
    attribution: Arc<Attribution>,
    actor_user: proxenos_types::UserId,
    host: super::native_linux::HostState,
) {
    let ctx = CleanupCtx {
        sandbox_id,
        init_pid: 1,
        cgroup_path: PathBuf::new(),
        container_root: PathBuf::new(),
        bundle_path,
        gate: Arc::new(ExitGate::default()),
        store,
        audit,
        attribution,
        actor_user,
        host,
    };
    finalize_termination(&ctx, TerminationReason::Graceful).await;
}

/// Read the cgroup-v2 `memory.events` file's `oom_kill` counter.
///
/// Format (one key/value per line, separated by a single space):
///
/// ```text
/// low 0
/// high 0
/// max 0
/// oom 0
/// oom_kill 0
/// oom_group_kill 0
/// ```
///
/// True only if `pid` names a process that is still running — NOT one
/// that has exited but lingers as a zombie. `/proc/<pid>` (and so a bare
/// `Path::exists`) persists for a zombie, so liveness polling must read
/// `/proc/<pid>/stat` and exclude state `Z`. This matters because
/// `with_detach(true)` reparents the sandbox init away from the daemon,
/// which therefore never reaps it; after the init exits it sits as a
/// zombie until its new reaper collects it.
///
/// The `stat` layout is `pid (comm) STATE ...`; `comm` may itself contain
/// spaces or `)`, so we split on the LAST `)` and take the next token.
/// A missing/unreadable file means the pid is gone → not alive.
pub(super) fn pid_alive(pid: i32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .map(|state| state != "Z")
            .unwrap_or(false),
        Err(_) => false,
    }
}

/// Poll [`pid_alive`] every 50 ms until it reads false or `bound`
/// elapses; returns whether the pid is dead (or a zombie) at the end.
/// The ONE liveness wait for every kill this backend issues — the
/// wall-clock arm's two grace waits and `destroy()`'s observation
/// (future/0088). A bare `/proc/<pid>` existence poll is NOT this: a
/// reparented zombie keeps its `/proc` entry, so such a poll burns the
/// whole bound on every SUCCESSFUL kill and still reports "alive".
pub(super) async fn wait_for_death(pid: i32, bound: Duration) -> bool {
    let deadline = std::time::Instant::now() + bound;
    while pid_alive(pid) && std::time::Instant::now() < deadline {
        sleep(Duration::from_millis(50)).await;
    }
    !pid_alive(pid)
}

/// What the supervisor knows about OOM at exit (future/0085). The
/// three arms are distinct on purpose: "no evidence" used to collapse
/// "nothing happened" and "the evidence was collected before I could
/// read it" into one `0`, and a real ceiling kill was then recorded as
/// a bare signal-9 backend error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OomEvidence {
    /// No cgroup was placed (placement degraded at create) — there was
    /// never anything to sample, and create already WARNed.
    NoCgroup,
    /// A cgroup was placed but its `memory.events` could not be read
    /// at exit — the cgroup was reaped first, or the read failed. The
    /// classification that follows may be wrong and must say so.
    Unavailable,
    /// The `oom_kill` counter, read successfully.
    Observed(u64),
}

/// Fold the exit-time sample into [`OomEvidence`]: `None` when no
/// cgroup was placed, else the read's outcome.
pub(crate) fn exit_evidence(read: Option<io::Result<u64>>) -> OomEvidence {
    match read {
        None => OomEvidence::NoCgroup,
        Some(Err(_)) => OomEvidence::Unavailable,
        Some(Ok(n)) => OomEvidence::Observed(n),
    }
}

/// The legible form of [`OomEvidence::Unavailable`] on the VM tier:
/// appended to the `BackendError` reason so a recorded signal-9 exit is
/// never mistaken for "no OOM happened" (future/0085).
pub(crate) const OOM_EVIDENCE_UNAVAILABLE_SUFFIX: &str =
    "; oom evidence unavailable (cgroup scope already reaped)";

/// Read the cgroup's `memory.events` and parse its `oom_kill` counter.
/// A missing or unreadable file is an `Err` — the caller folds it into
/// [`OomEvidence::Unavailable`], which is NOT the same as a counter of
/// zero (future/0085). A nonzero count at exit means the cgroup OOM
/// killer fired at least once during the sandbox's lifetime — treated
/// as `MemoryLimitExceeded` regardless of which process inside the
/// cgroup was killed (consistent with Docker/k8s semantics).
/// `pub(crate)` since byzantion/8.4: the Firecracker supervisor reads
/// its VMM's evidence through the same parser.
pub(crate) fn read_oom_kill_count(cgroup_path: &std::path::Path) -> io::Result<u64> {
    let contents = std::fs::read_to_string(cgroup_path.join("memory.events"))?;
    Ok(parse_oom_kill(&contents))
}

/// Defensive parser over the file's text: a missing `oom_kill` line or
/// an unparseable count is 0 (the file was readable; the counter is
/// simply not there).
pub(crate) fn parse_oom_kill(contents: &str) -> u64 {
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("oom_kill ") {
            return rest.trim().parse::<u64>().unwrap_or(0);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T8 (future/0085): the three evidence arms stay distinct.
    #[test]
    fn exit_evidence_table() {
        assert_eq!(exit_evidence(None), OomEvidence::NoCgroup);
        assert_eq!(
            exit_evidence(Some(Err(io::Error::from(io::ErrorKind::NotFound)))),
            OomEvidence::Unavailable,
            "an unreadable file is NOT a count of zero"
        );
        assert_eq!(exit_evidence(Some(Ok(0))), OomEvidence::Observed(0));
        assert_eq!(exit_evidence(Some(Ok(3))), OomEvidence::Observed(3));
    }

    /// T13 (future/0088): the liveness wait is zombie-aware and bounded.
    ///
    /// A killed-but-unreaped child is exactly what `destroy()` observes
    /// on the container tier (the init is reparented; nobody in this
    /// process reaps it promptly). Its `/proc/<pid>` entry persists, so
    /// the pre-fix `/proc/<pid>` existence poll never saw the death and
    /// burned its full bound on every successful kill.
    ///
    /// Discrimination: with `wait_for_death` swapped back to the
    /// existence poll, the second assertion is red (a zombie keeps its
    /// `/proc` entry) — the burn-the-bound sub-defect.
    #[tokio::test]
    async fn wait_for_death_is_zombie_aware() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let pid = i32::try_from(child.id()).unwrap();

        // Alive: the wait runs its bound out and says so.
        let started = std::time::Instant::now();
        assert!(
            !wait_for_death(pid, Duration::from_millis(200)).await,
            "a running process must read alive"
        );
        assert!(started.elapsed() >= Duration::from_millis(200));

        // Kill WITHOUT waiting: the child is now a zombie — `/proc/<pid>`
        // still exists (state `Z`).
        child.kill().expect("kill");
        assert!(
            wait_for_death(pid, Duration::from_secs(2)).await,
            "a zombie must read dead — its /proc entry is still there"
        );
        assert!(
            std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "positive control: the zombie's /proc entry persists until reaped"
        );
        let _ = child.wait();
    }
}
