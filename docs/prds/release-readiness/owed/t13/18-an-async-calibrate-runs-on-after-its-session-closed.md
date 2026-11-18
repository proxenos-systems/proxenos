# owed/release-readiness/t13/18 — an async calibrate keeps resolving and benchmarking after its session closed

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: An async calibrate whose client went away still resolves the backend's
> credential and runs its benchmark, with `credential.resolved` attributed to a session already
> recorded closed, and still writes throughput. No authority beyond its `PoolManage` gate
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-t13-11's local review round 2 (the fixer pass, F4); arbiter ruling rr-t13-11-12 (a): owed, no code in that PR; number confirmed by proxenos-cf

## The gap

`SubmitCalibratePool` (tag 93) runs `calibrate_pool_operation` in a detached
task (`crates/proxenos-kernel/src/dispatch/jobs.rs`,
`handle_submit_calibrate_pool`) and registers no stop. After its `PoolManage`
gate it resolves the backend's credential through `resolve_for_daemon`
(`crates/proxenos-kernel/src/dispatch/pools.rs`, `calibrate_pool_operation`)
and benchmarks the pool. A client that submits it and goes away leaves it
running: the `credential.resolved` row and the benchmark are attributed to a
session `session.closed` already recorded.

owed/release-readiness/t13/11 stopped the async LAUNCH at its session's close
(its job's `ExecStop`) and sealed the session against capability mints. A
calibrate mints no capability, so the sealed-session rule holds, but the two
async kinds now differ at close.

## Bounds

- Needs an owner-session client that submits tag 93 and disconnects. The job
  gains no authority beyond the `PoolManage` it was gated on; what is wrong is
  a closed session's job still using a hosted credential.
- `calibrate_pool` (tag 86) is throughput's only writer; a calibrate that
  finishes after its session closed still writes it.

## Candidate fixes (unverified)

- Abort the calibrate task at `JobRegistry::drop_session` (keep its
  `AbortHandle` in the job row). The body is probes and one throughput write,
  so an abort mid-way is cleanup-safe.
- Or a session-closed token the job checks before the credential resolve and
  before each benchmark step.
- Either changes tag 93's behaviour at close; invariants.md's async-jobs
  bullet would need a word about calibrate (normative, the operator's).
