# future/0087 — an operator `destroy()` that loses the exit-gate race leaves no audit trace

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** Nothing until a reopen trigger fires. The operator ruled on 2026-10-12
> (release-readiness T7a, #607): no audit change now, with the gap documented and reopen triggers
> recorded below. The triggers are the first multi-user seat, or any audit consumer outside the
> operator's own seats. Was hoisted into Track linux-parity (T7, batch a) on 2026-10-08. The sandbox
> is torn down correctly and a terminal event IS recorded, by the other arm. What is missing is
> the fact that a human asked for it.
> **First flagged:** repo-correctness hardening, the pre-merge review round
> (2026-08-20), while building the `ExitGate` exclusion test.
> **Owner:** founder

## The gap

`ExitGate` admits exactly one terminal writer, which is the property that
matters — two arms must not both write the row and both append an audit event.
The loser becomes an idempotent no-op.

But the two arms are not symmetric in what they record:

- Supervisor wins ⇒ `sandbox.unexpected_termination`, no requestor, no reason
  string.
- `destroy()` wins ⇒ `sandbox.destroyed`, carrying the authorizing capability
  id and the operator's reason text.

(2026-12-22, ruling rr-late-destroy-plan-1: there is one exception, on
Firecracker, AVF and native Linux. When the first delivered kill was an EARLIER
destroy's and its hint decides the row's reason, the supervisor appends that
destroy's `sandbox.destroyed`. The destroy that loses the race still leaves no
trace, so this item stands.)

When an operator issues `destroy` and the sandbox happens to exit on its own
microseconds earlier, `destroy` takes the gate second, sees the entry gone (or
`destroy_owns_cleanup` unset and the row already terminated) and returns
`Ok(())` having recorded nothing. The audit log then shows a spontaneous death
and no evidence anyone asked for one — indistinguishable from the sandbox
simply exiting, which is exactly the distinction an audit log exists to make.

The window is small but not theoretical: `destroy` on a short-lived one-shot
sandbox races its own exit routinely.

## Why it was not fixed here

Every candidate fix touches the append-only audit surface, which is a
governance decision rather than a correctness patch:

1. **Emit `sandbox.destroyed` from the losing arm too.** Cheapest, but it
   breaks the current reading that the kind means "this call tore the sandbox
   down" — two terminal events for one sandbox, which the new exclusion test
   asserts against by design.
2. **A payload field on `sandbox.destroyed`** (`raced = true`) plus emitting it
   from the loser. Keeps one kind, still two events.
3. **A new kind** (`sandbox.destroy_noop` / `sandbox.destroy_raced`). Cleanest
   semantically, and the most expensive: audit kinds are append-only and
   CI-counted, and the count is cited in `CLAUDE.md` and the docs.
4. **Record the request, not the outcome** — audit the destroy REQUEST at the
   door, before the gate, on every path. Symmetric with how other consequential
   operations are attributed, and it makes the loser's silence a non-issue,
   but it is the largest change and would double-count the ordinary path
   unless the terminal event stops carrying the requestor.

(4) is the shape most consistent with "every consequential audit event carries
a requestor"; (3) is the cheapest that keeps a one-event-per-outcome reading.
Both need a ruling before code.

## Operator ruling (2026-10-12, release-readiness T7a, PR #607)

The operator's words, relayed by the release-readiness coordinator: "Good with
the audit gaps plan to introduce the triggers." No audit change ships with
#607.

**Warrant:**
- **Does a released build produce this state?** Yes. Since `0.29.0`, a
  `destroy()` that loses the `ExitGate` race to the supervisor's
  observation leaves no record of the request. The losing call returns
  `Ok(())`, and the only terminal event is `sandbox.unexpected_termination`.
- **Who consumes it?** Whoever reads the audit log to learn who stopped a
  sandbox. Today that is only the operator, on their own seats.
- **The commitment a fix makes.** Options 2 to 4 above touch the
  append-only audit surface. The cleanest of them, a new kind, moves the
  registered-kind count from 60 to 61 and is permanent.
- **Cheapest alternative, taken.** The gap is documented here and in
  future/0155. Only some shapes reach proxd's log at all: a create rollback
  whose close fails (one WARN) and a terminal-row write that fails (one
  ERROR, future/0238). The losing `destroy()` (it returns `Ok(())` from the
  no-entry arm) and a rollback that does close the row log NOTHING today.
  Adding those lines would be a small additive change, not taken with
  #607.

**Reopen triggers.** This item is reopened, and an option is chosen, when the
first of these happens:
1. **The first multi-user seat**, so that "who stopped it" is no longer always
   the operator.
2. **Any audit consumer outside the operator's own seats** (an export, a
   relay-side reader, a compliance report).

The same triggers cover future/0155's rollback trace: a create rollback that
closes the row itself appends no terminal event.
