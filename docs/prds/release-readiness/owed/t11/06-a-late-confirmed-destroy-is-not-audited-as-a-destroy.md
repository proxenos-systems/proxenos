# owed/release-readiness/t11/06 — a destroy whose kill lands after its bound is not audited as a destroy
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-10-26 — PR #762's delta review (run 40390160077, finding 1) and its pre-check; operator ruling rr-t11-01-10 (2026-10-26); number claimed by proxenos-cf

## The gap

A consequential event loses its payload. CLAUDE.md §Audit & identity's
requestor rule is NOT violated: `sandbox.destroyed` and
`sandbox.unexpected_termination` both take the sandbox owner as `actor_user`
(`firecracker.rs`, `destroy`; `fc_supervisor_task.rs`, the terminal write).
What is lost is the destroy's own record.

Firecracker `destroy` (`close_vm` in
`crates/proxenos-sandbox/src/backend/firecracker.rs`) sends SIGKILL through
the VMM's pidfd, sets `ExitGate.destroy_signalled` (the reason hint), and
waits up to `DESTROY_KILL_BOUND` for the pidfd to turn readable. If the VMM
outlives the bound, destroy returns the unconfirmed `Err` and claims nothing.
When that SIGKILL later kills the VMM, the supervisor reaps it ungated
within milliseconds, writes the row from `classify_exit`, which records
`Killed { 9 }` from the hint, and audits `sandbox.unexpected_termination`
(`fc_supervisor_task.rs`, the terminal write). That happens with or without
a retry: a retried destroy finds the VMM exited or reaped (the non-reaping
`waitid` peek's zombie or `ECHILD`, or no entry) and returns `Ok` without
claiming.

So the destroy that killed the VMM is never audited as `sandbox.destroyed`:
that event carries the destroy's authorizing capability id and its reason
string (`destroyed_payload`), and `sandbox.unexpected_termination` carries
neither. The row's reason is right; the record of the destroy that caused
it (its capability and reason) is lost.

## Bounds

- It needs a VMM that outlives `DESTROY_KILL_BOUND` (5 s) after SIGKILL,
  e.g. one in uninterruptible sleep behind a hung in-daemon 9p backend.
- The row is correct (`Killed { 9 }`), and no state leaks.
- Before #762 the reaped case was the same (the identity check's reaped arm
  returned `Ok` without claiming). #762's peek extends it to the
  milliseconds in which the VMM is an unreaped zombie. A guard that let the
  hint decide ownership in that window was built and dropped by the
  operator's ruling: it broke the "the hint changes only the REASON, never
  who records it" invariant, and it missed the common reaped retry.

## Candidate fixes

- Stash the destroy's record with the hint: when its signal is delivered,
  store its capability id and reason under the gate beside
  `destroy_signalled`; when the supervisor's exit is explained by the hint
  (`classify_exit` returns `Killed { 9 }` because of it), it emits
  `sandbox.destroyed` with that capability and reason in place of
  `sandbox.unexpected_termination`. That covers the zombie and the reaped
  retry alike and leaves row ownership unchanged.
- The same shape applies to native Linux's unconfirmed destroy
  (future/0088's hint); check whether it has the gap too.
