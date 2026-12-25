# owed/release-readiness/t11/17 — A micro-VM create has no deadline on Firecracker's API, and no row before the VM starts

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** After 1.0 (operator, 2026-12-24).
> **Filed:** 2026-12-24 — a reading of the Firecracker backend, corrected by the arbiter
> **Fixed:** PR #1076 (2026-12-24) — shipped crates/proxenos-sandbox/src/backend/firecracker.rs::write_vmm_record; deviation only a proxd that dies before that record is written, or that cannot write it, can leave a VMM that no start finds; pin proxenos-sandbox::reconcile_ends_a_vmm_that_only_its_record_names; run 20261225-070214Z-4074285-000000 MET 0/1; applies when proxd runs on Linux

## The gap

Read from the code, not reproduced. Two parts, both in `FirecrackerBackend::create`
(`crates/proxenos-sandbox/src/backend/firecracker.rs`).

1. **No deadline.** Only `wait_ready` is bounded, at 5 s, and it ends as soon as the API socket takes a connection.
   The requests after it, `InstanceStart` included, wait for an answer without a limit (`fc_api.rs`, `put`), and
   neither the dispatch of a create nor that of a launch sets one around them. A VMM that takes a request and never
   answers hangs the create for good. It holds the VMM, the harness image's lock and the shared-folder permits, and
   no row names it.
2. **No row.** The `sandboxes` row is written after `InstanceStart`. A proxd that ends in the middle of any create,
   hung or not, can leave a VMM that no later start finds: the reconcile reads rows, and its sweep takes only empty
   slices.

## Bounds

- Part 1 needs a VMM that hangs after it opened its API socket. None has been seen.
- Part 2 is firm before `InstanceStart`: no guest runs yet, so nothing ends the VMM, and it keeps its memory and the
  harness image's lock. That recipe's next launch is refused until the VMM is ended by hand or the machine restarts.
- After `InstanceStart` the guest's init is built to exit when it cannot reach proxd, and that ends the VM. For this
  window that is only read; for an idle guest that was up it is measured (`owed/release-readiness/t11/16`).
- systemd ends a VMM that is still in proxd's own cgroup when it stops the service. One already placed in its own
  scope is outside it.

## Candidate fix

- Part 1: one deadline around the whole of `configure`. Its error arm already kills the VMM, removes the cgroup and
  writes `sandbox.create_failed`. The value needs a measurement: `InstanceStart` on a loaded host with a harness
  image. After the kill, `child.wait()` has no limit either, on every rollback arm.
- Part 2: a deadline does not close it. It needs the row, or another record of the VMM, before the start, as
  `future/0090` names for Windows.
- Pin for part 1: a fake VMM that accepts and never answers; the create fails within the limit, the process is gone,
  the image's lock is free, and there is one `create_failed` event.
- Built so, with 60 s for the whole of `configure`: `a_vmm_that_never_answers_fails_the_create_at_the_deadline`,
  run 20261225-070124Z-4066332-000000 MET 0/1. After a kill, a create waits at most 5 s for the VMM to end.

Related: `future/0090`, `owed/release-readiness/t6/06`, `owed/release-readiness/t7/32`,
`owed/release-readiness/t11/13`.
