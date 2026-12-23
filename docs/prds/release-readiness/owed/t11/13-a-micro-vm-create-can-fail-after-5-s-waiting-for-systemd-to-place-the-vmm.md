# owed/release-readiness/t11/13 — a micro-VM create can fail after 5 s waiting for systemd to place the VMM, and nothing kept says why

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-21): Rare, and it fails closed: the create is
> refused, the VMM is killed, and a second try worked. The user reads only "internal error".
> **Filed:** 2026-12-21 — a flaky test on PR #986, on the arbiter's ruling rr-fc-cgroup-flake-1; by reading the code and one CI log, nothing measured

## The gap

**What was seen.** Once in CI's `linux` job (run 50945534734, attempt 1, job 157274248668, runner gna-1, head fa4690c8): `live_fc_pty_tty_hardening` failed its first try after 5.4 s and passed its second in 2.4 s. proxd logged, 5.1 s after it started: `firecracker cgroup placement failed: add vmm pid to cgroup: Timeout waiting for pid 365416 to be added to cgroup`. The arbiter's search of 22 recent CI runs found no other such line. The same test failed once in November; that cause was not kept.

**What happens.**

1. `place_vmm` (`crates/proxenos-sandbox/src/backend/fc_cgroup.rs`) calls libcgroups' `add_task`. That sends `StartTransientUnit` to the user's systemd for a scope that holds the VMM's pid.
2. systemd answers with the path of a JOB: accepted, not done. libcgroups 0.6.0 drops that path, and so does 0.7.0, which `owed/release-readiness/t7/03` pins (`systemd/dbus_native/dbus.rs`, `start_transient_unit`), so it never learns how the job ended.
3. It then reads the scope's `cgroup.procs` every 20 ms until the pid is there, for at most 5 s (`systemd/manager.rs`, `PROCESS_IN_CGROUP_TIMEOUT_DURATION`). The 5 s is a constant in the crate: libcgroups' public `create_cgroup_manager`, which we call, takes no other value.
4. A scope directory that does not exist yet reads as "not yet". So these four look the same, and all end in the same words: systemd is slow; the job failed; the job was cancelled; the VMM died before the move.

**What a user sees.** `internal: internal error` (`crates/proxenos-kernel/src/dispatch/sandbox.rs`, the last arm). The cause is in proxd's log and in the audit row only. The container tier uses the same libcgroups wait through libcontainer.

## Bounds

**What is left behind.**

- The VMM is killed and reaped, and its sandbox folder removed. No `sandboxes` row exists. A `sandbox.create_failed` audit row is written with reason `fc_spawn` and the full text.
- The scope and the per-VM slice are stopped, best effort: libcgroups asks systemd for the unit and skips the stop when systemd does not know it. If systemd is so late that the request is still unread, a slice could appear after that and stay until the next proxd start sweeps empty ones. From reading, not seen.
- During the 5 s, `place_vmm` holds the per-uid placement lock, so every other micro-VM create of that user waits.

## Candidate fix

**What would tell the causes apart.** At the moment of the timeout, before the rollback, and written to the log once:

- whether the VMM is alive, and its `/proc/<pid>/cgroup`: a move that landed late, or never;
- what systemd says of the scope: unknown, or its `ActiveState`, `SubState`, `Result` and `Job`. Unknown means the request was not handled or the job already failed and the unit was dropped; a queued `Job` means a slow systemd;
- how many jobs the user manager has queued, and how long one simple request to it takes.

The journal of the user's systemd for that unit name says the same after the fact, if the runner keeps it.

**Not proposed.** A longer wait or a retry: neither names the cause. The first step is the log line above, then a second occurrence.
