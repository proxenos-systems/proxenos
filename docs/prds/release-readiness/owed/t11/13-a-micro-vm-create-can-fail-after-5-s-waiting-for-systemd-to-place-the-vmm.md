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

That run still went through libcgroups. Since PR #1055 proxd asks systemd itself, and what follows describes that code. The wait and its length stayed.

**What happens.**

1. `place_vmm` (`crates/proxenos-sandbox/src/backend/fc_cgroup.rs`) sends `StartTransientUnit` to the user's systemd for a scope that holds the VMM's pid.
2. systemd answers with the path of a JOB: accepted, not done. proxd does not follow the job, so it never learns how the job ended.
3. It then looks every 20 ms whether the VMM is in the scope and the scope has its limits, for at most 5 s (`PLACED_TIMEOUT`).
4. A VMM that died ends the wait at once, with words of its own, and a scope without its limits has its own words too. But a scope that does not exist yet reads as "not yet". So these three look the same, and all end in "it is still in" the old cgroup: systemd is slow; the job failed; the job was cancelled.

**What a user sees.** `internal: internal error` (`crates/proxenos-kernel/src/dispatch/sandbox.rs`, the last arm). The cause is in proxd's log and in the audit row only. The container tier still waits in libcgroups, through libcontainer: 5 s too, a constant in the crate.

## Bounds

**What is left behind.**

- The VMM is killed and reaped, and its sandbox folder removed. No `sandboxes` row exists. A `sandbox.create_failed` audit row is written with reason `fc_spawn` and the full text.
- The scope and the per-VM slice are stopped, best effort. A unit that systemd does not know counts as stopped. If systemd does not answer the stop either, proxd warns, and an empty slice can stay until the next proxd start sweeps it. From reading, not seen.
- `place_vmm` holds the per-uid placement lock while systemd answers, at most 10 s, and during the 5 s after that. Every other micro-VM create of that user waits.

## Candidate fix

**What would tell the causes apart.** At the moment of the timeout, before the rollback, and written to the log once:

- what systemd says of the scope: unknown, or its `ActiveState`, `SubState`, `Result` and `Job`. Unknown means the request was not handled or the job already failed and the unit was dropped; a queued `Job` means a slow systemd;
- how many jobs the user manager has queued, and how long one simple request to it takes.

The journal of the user's systemd for that unit name says the same after the fact, if the runner keeps it.

**Not proposed.** A longer wait or a retry: neither names the cause. The first step is the log line above, then a second occurrence.
