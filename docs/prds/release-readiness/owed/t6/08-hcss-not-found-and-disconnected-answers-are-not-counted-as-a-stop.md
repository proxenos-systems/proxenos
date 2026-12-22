# owed/release-readiness/t6/08 — HCS's "not found" and "disconnected" answers are not counted as a stop
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** **Gate RELEASE**, the measurement only: before 1.0 (operator ruling rr-t6-08-gate-1).
> **Filed:** 2026-12-21 — the review of PR #989, finding 4; number assigned by the orchestrator

## The gap

Since PR #989 the Windows helper reports a VM it holds stopped only when a stop call succeeds or the
terminate answers `0x80370110`, already stopped (`crates/proxenos-hcs-helper/src/stop_policy.rs`). Every
other answer is an error, and the VM's handle is kept.

HCS also has answers for a VM it no longer knows and for a lost connection to its service, such as
`HCS_E_SYSTEM_NOT_FOUND` and `HCS_E_SERVICE_DISCONNECT`. What the two stop calls answer after a VM's
worker process crashes, or after the Host Compute Service restarts, is not measured. If it is one of
these, the VM is gone but every stop is an error: the row stays ACTIVE, the image stays locked until
proxd ends, and each proxd start is degraded (`owed/release-readiness/t6/07`), until the helper restarts.

Before PR #989 the helper answered `Ok` there, so that PR may turn a true stop into a lasting error.

## Bounds

- The cases that are measured are covered: a guest that reset itself or whose start failed answers
  `0x80370110`, and the terminate of a VM never started succeeds (t6/04's table).
- An unmeasured answer is refused on purpose: counted as a stop, it would release the image of a VM that
  may still run.
- Restarting the helper clears it.

## Candidate fix

Measure on a Windows box, with a test VM, what both calls answer after its worker process is ended and
after the Host Compute Service restarts. It needs admin rights, and the restart touches every VM on that
box, so the operator approves the exact commands first. Then count as a stop only an answer that was
seen for a VM shown to be gone, or ask HCS for the VM's state before answering with an error.
