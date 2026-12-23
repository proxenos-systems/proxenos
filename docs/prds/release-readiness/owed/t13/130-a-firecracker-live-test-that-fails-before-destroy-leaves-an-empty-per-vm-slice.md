# owed/release-readiness/t13/130 — A Firecracker live test that fails before destroy leaves an empty per-VM slice

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from frigg-upgrade's diagnosis of 2026-12-08; number assigned by the orchestrator

## The gap

On the frigg guests, each run in which S8 of `live_fc_writable_bind_roundtrip` failed left an empty
`proxenos-vm-<id>.slice` behind, and a passing run left none (diagnosis of 2026-12-08,
hypothesis-grade). The failing step panicked before the test's `destroy`, and the test runtime then
dropped with the sandbox's supervisor still live, so nothing reached the slice's stop.

The backend knows this case: `fc_cgroup.rs`'s module doc and `sweep_empty_slices` name "a test
runtime dropped under a live supervisor", and the sweep stops such an empty slice. But the sweep runs
only in a backend's `reconcile_at_startup`, so on a CI runner the slice stays until a later daemon or
test backend of the same uid reconciles.

## Bounds

- This item's PR makes `live_fc_writable_bind_roundtrip` stop at its first failing step, destroy
  the sandbox, then assert. No pin shows that the slice is then gone, so the PR claims no fix.
- `destroy` returns once it sees the VMM dead, but the supervisor stops the slice after its reap
  (`fc_supervisor_task.rs`); the test ends, dropping the runtime, right after: a pin must wait.
- Unpinned: a failed `destroy` still panics at its `.expect`. Unconfirmed at `DESTROY_KILL_BOUND`
  (`backend/firecracker.rs` :1806-1835), its VMM, `kill_on_drop(false)` (:1060), outlives the test.
- frigg-upgrade's A/B of that test file on hlin (5 runs per arm; diagnosis): the unpatched arm,
  failing S8 at the 15 s wall in all 5 runs, left 5 empty slices; the patched arm, passing all 5,
  left none. No patched run failed a step, so the A/B does not separate the destroy-before-assert
  change from S8 passing.
- Not covered: the other `live_fc_*` tests whose asserts sit before their `destroy`, and the
  backend's handling of a VMM that is never destroyed.

## Candidate fix

- Give each live Firecracker test the same destroy-before-assert shape, or a fixture guard whose
  drop destroys the sandbox.
- A live pin that fails a step on purpose and checks that no per-VM slice of the sandbox is left.
