| Id | Date | Decision |
|---|---|---|
| rr-late-destroy-plan-1 | 2026-12-22 | Operator: a destroy whose kill lands after it gave up is audited as `sandbox.destroyed`, with that destroy's capability and reason, by the supervisor that saw the exit. [§](#rr-late-destroy-plan-1--a-late-kill-is-audited-as-its-destroy) |

### rr-late-destroy-plan-1 — a late kill is audited as its destroy

- **Date:** 2026-12-22
- **Decided by:** operator (the invariant's wording and the change to the audit log); arbiter (the cases left as they are, and the two cases of decision 4, found in the local review)
- **Status:** in force
- **Question:** When a destroy's kill lands after its bound, the supervisor closes the row and audits an unexpected termination, so the destroy's capability and reason are lost (owed/release-readiness/t11/06). May the supervisor audit that exit as the destroy, and which exits stay as they are?
- **Decision:**
  1. The destroy leaves its capability id and reason beside the kill hint. When the hint alone decides the reason, the supervisor audits `sandbox.destroyed` with them. The first destroy whose kill was delivered is the one named. This holds on Firecracker, AVF and native Linux. invariants.md says so.
  2. Row ownership, the row's reason and the one-event rule do not change. A later destroy that sees the exit itself claims the row and audits its own record.
  3. An exit whose reason outranks the hint (OOM evidence, the wall clock, AVF's `Error` and `Paused`) stays `sandbox.unexpected_termination`, and so does a create rollback's late kill.
  4. Nobody is named for an exit no destroy can be shown to have caused. A create rollback's delivered kill keeps a later destroy from being named. An AVF stop that the framework answered with an error leaves the hint and no record, for a destroy and for a rollback, and a later destroy whose stop is delivered is still named.
  5. A destroy that finds the guest already stopped, with no earlier kill delivered, stays unrecorded: it stopped nothing (`future/0087`'s accepted trade-off).
- **Why:** The log exists to say who stopped a sandbox. An outranking reason is carried only by the unexpected-termination event, and `sandbox.destroyed` has no field for it.
- **Supersedes:** rr-avf-port-s2-9 (in part: decision 2's event kind when an earlier destroy's sent stop left the hint); rr-t11-01-11 (in part: the residual it states, that the late exit loses the destroy's capability and reason)
