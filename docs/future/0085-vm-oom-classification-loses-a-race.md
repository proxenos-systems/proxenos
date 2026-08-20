# future/0085 — VM-OOM classification races systemd's scope GC, and the live test flakes on it

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing. The sandbox still terminates correctly and the row is
> still written; only the *recorded reason* is wrong when the race is lost. The
> practical cost today is a flaky CI job that can red an otherwise green tree.
> **First flagged:** repo-correctness hardening integration (2026-08-19), when
> the live tier failed twice on a tree whose diff could not reach it.
> **Owner:** founder

## What was observed

`firecracker::live_vm_oom_classified_memory_limit_exceeded`
(`crates/proxenos-sandbox/tests/integration/firecracker.rs`, the
`MemoryLimitExceeded` assertion) failed on the
`linux` job's *firecracker live tier, self-hosted only* step:

```
assertion `left == right` failed: the OOM-killed VM must classify MemoryLimitExceeded
  left: BackendError("firecracker exited: signal: 9 (SIGKILL)")
 right: MemoryLimitExceeded
```

Run 32290675141 failed **both** nextest tries. A re-run of the **identical
commit** then went `TRY 1 FAIL`, `TRY 2 PASS` — so three of four attempts on
one unchanged tree failed. The test is nondeterministic, not tree-dependent.

It matters that this surfaced during an integration merge: the tree it failed on
had just taken a PR that touches **no file in `proxenos-sandbox` at all**, so a
reader without this note would reasonably suspect the merge.

## The race, which the code already documents

`fc_supervisor_task.rs`:

> on exit, the task IMMEDIATELY reads the VMM scope's `memory.events` (before any
> other await — an emptied rootless transient scope is garbage-collected by
> systemd tens of milliseconds later; the youki-accepted race posture) and a
> nonzero `oom_kill` classifies the exit `MemoryLimitExceeded` […] No cgroup or
> no OOM evidence ⇒ the 8.1 arms stand (`Graceful`/`BackendError`).

`classify_exit(status, oom_kill)` returns `MemoryLimitExceeded` **iff**
`oom_kill > 0`. Lose the race to systemd's GC and the read yields 0, so the exit
falls through to `BackendError("firecracker exited: signal: 9 (SIGKILL)")` —
exactly the observed value. Nothing distinguishes "no OOM happened" from "the
evidence was collected before I could read it".

## Why this is more than a flaky test

The same race runs in production. A real host memory-ceiling kill can be recorded
as `BackendError(…signal: 9…)` instead of `MemoryLimitExceeded`, so an operator
investigating a dead sandbox sees a generic backend failure rather than the one
fact that explains it. The sandbox is still torn down and still audited; only the
reason is wrong, which is why this is low rather than higher. The nextest `ci`
profile's single retry usually hides the CI half.

## Fix directions, in rough order of preference

1. **Observe rather than sample.** cgroup v2 supports `poll(2)` on
   `memory.events`; a watcher established at VM start records `oom_kill`
   increments as they occur, so no read has to win a race against GC. This
   removes the failure mode instead of shrinking its window.
2. **Hold the evidence open.** Keep an fd on `memory.events` from create time.
   Needs verification that a cgroup v2 file stays readable after the directory is
   removed — if it does not, this collapses back into (1).
3. **Make the ambiguity legible.** If the cgroup is gone at exit, say so —
   `BackendError("firecracker exited: signal: 9; OOM evidence unavailable (scope
   already reaped)")` — so the two cases stop being indistinguishable. This is
   strictly a mitigation and should not substitute for (1).

Do **not** "fix" it by relaxing the test's assertion: the assertion is correct,
and it is the only thing that has ever surfaced this.

Related: [`0009`](0009-rootless-concurrent-scope-creation-wedge.md) — the same
rootless systemd-scope machinery on the same runner, a different symptom.
