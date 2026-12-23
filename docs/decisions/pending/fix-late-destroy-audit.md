| Id | Date | Decision |
|---|---|---|
| rr-late-destroy-plan-1 | 2026-12-22 | Operator: a destroy whose kill lands after it gave up is audited as `sandbox.destroyed`, with that destroy's capability and reason, by the supervisor that saw the exit. [§](#rr-late-destroy-plan-1--a-late-kill-is-audited-as-its-destroy) |

### rr-late-destroy-plan-1 — a late kill is audited as its destroy

- **Date:** 2026-12-22
- **Decided by:** operator (the invariant's wording and the change to the audit log); arbiter (the cases left as they are)
- **Status:** in force
- **Question:** When a destroy's kill lands after its bound, the supervisor closes the row and audits an unexpected termination, so the destroy's capability and reason are lost (owed/release-readiness/t11/06). May the supervisor audit that exit as the destroy, and which exits stay as they are?
- **Decision:**
  1. The destroy leaves its capability id and reason beside the kill hint. When the hint alone decides the reason, the supervisor audits `sandbox.destroyed` with them. The first destroy whose kill was delivered is the one named. This holds on Firecracker, AVF and native Linux. invariants.md says so.
  2. Row ownership, the row's reason and the one-event rule do not change. A later destroy that sees the exit itself claims the row and audits its own record.
  3. An exit whose reason outranks the hint (OOM evidence, the wall clock, AVF's `Error` and `Paused`) stays `sandbox.unexpected_termination`, and so does a create rollback's late kill.
  4. A destroy that finds the guest already stopped, with no earlier kill delivered, stays unrecorded: it stopped nothing (`future/0087`'s accepted trade-off).
- **Why:** The log exists to say who stopped a sandbox. An outranking reason is carried only by the unexpected-termination event, and `sandbox.destroyed` has no field for it.
- **Supersedes:** none
