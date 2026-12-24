| Id | Date | Decision |
|---|---|---|
| rr-late-destroy-plan-1 | 2026-12-22 | Operator: a destroy whose kill lands after it gave up is audited as `sandbox.destroyed`, with that destroy's capability and reason, by the supervisor that saw the exit. [§](#rr-late-destroy-plan-1--a-late-kill-is-audited-as-its-destroy) |
| rr-posture-rows-5 | 2026-12-22 | Operator: the security posture statement names owed `t11/15` in place of `t11/06`, and `t11/15` does not hold the 1.0 release. [§](#rr-posture-rows-5--a-destroy-that-stopped-nothing-named-in-the-posture-statement) |

### rr-late-destroy-plan-1 — a late kill is audited as its destroy

- **Date:** 2026-12-22
- **Decided by:** operator (the invariant's wording and the change to the audit log); arbiter (the cases left as they are, the two cases of decision 4 and the two older cases of decision 5, found in the local reviews)
- **Status:** in force
- **Question:** When a destroy's kill lands after its bound, the supervisor closes the row and audits an unexpected termination, so the destroy's capability and reason are lost (owed/release-readiness/t11/06). May the supervisor audit that exit as the destroy, and which exits stay as they are?
- **Decision:**
  1. The destroy leaves its capability id and reason beside the kill hint. When the hint alone decides the reason, the supervisor audits `sandbox.destroyed` with them. The first destroy whose kill was delivered is the one named. This holds on Firecracker, AVF and native Linux. invariants.md says so.
  2. Row ownership, the row's reason and the one-event rule do not change. A later destroy that sees the exit itself claims the row and audits its own record.
  3. An exit whose reason outranks the hint (OOM evidence, the wall clock, AVF's `Error` and `Paused`) stays `sandbox.unexpected_termination`, and so does a create rollback's late kill. So does an exit whose reason is not the hint's for another cause: the Firecracker VMM's status was not signal 9 or could not be read, or no hint was there at the close.
  4. Two kinds of exit that a supervisor records name no destroy, because none can be shown to have caused them. After a create rollback's delivered kill, a later destroy is not named. An AVF stop whose wait ended in AVF's own error leaves the hint and no record, for a destroy and for a rollback; a later destroy whose stop is delivered is still named. A stop whose answer was lost, or whose wait ran out of time, counts as delivered.
  5. On Firecracker, and on AVF when the stop's guard reads `Stopped`, a destroy that finds the guest already stopped, with no earlier kill delivered, stays unrecorded: it stopped nothing (`future/0087`'s accepted trade-off). Two older cases do not change: native Linux, where a destroy that sees the init dead claims the row, and an AVF stop answered with an error on a VM that then reads `Stopped` (`owed/release-readiness/t11/15`).
- **Why:** The log exists to say who stopped a sandbox. An outranking reason is carried only by the unexpected-termination event, and `sandbox.destroyed` has no field for it.
- **Supersedes:** rr-avf-port-s2-9 (in part: decision 2's event kind when an earlier destroy's sent stop left the hint); rr-t11-01-11 (in part: the residual it states, that the late exit loses the destroy's capability and reason)

### rr-posture-rows-5 — a destroy that stopped nothing, named in the posture statement

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-10
- **Question:** The security posture statement names every known open item of its kind. This change closes owed release-readiness/t11/06, which has a row, and leaves owed release-readiness/t11/15, which has none: on macOS VMs and native Linux, a sandbox that ends by itself just as a destroy arrives can be recorded as killed by that destroy. Name it, in which words, and does it hold the 1.0 release?
- **Decision:** Name it, in the words put to the operator. t11/15 takes the place of t11/06, also in the sentence above the table, so the count stays. It does not hold the 1.0 release.
- **Why:** The operator took the recommended option and gave no reasons of their own. The reason put to them: the statement says that it names every known open item of its kind, and it missed this one.
- **Supersedes:** none
