# future/0087 — an operator `destroy()` that loses the exit-gate race leaves no audit trace

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** **Track linux-parity (T7, batch a)** of the release-readiness
> PRD (docs/prds/release-readiness/README.md, hoisted 2026-10-08). Was recorded
> as not blocking: the sandbox is torn down correctly and a terminal
> event IS recorded — by the other arm. What is missing is the fact that a
> human asked for it.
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
