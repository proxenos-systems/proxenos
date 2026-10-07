# future/0119 — amount budgets, integer money, one price representation, and the spent-count read — done together

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. The grant plane's only budget today is a count
> of uses (`GrantRecordPayload.use_count`, spent one at a time by
> `GrantLedger::try_spend`); no dollar or other amount limit exists anywhere.
> Recorded 2026-09-17 at the gortyn/phase-4 planning session, where the
> operator asked whether "spend" covers dollar limits on API-routed inference
> (it does not) and ruled two things: money is never tracked in floating
> point, and the four pieces below are ONE follow-up so the frozen ledger seam
> is widened once. This note also re-homes the tag-99 spent-count read, whose
> phase-1 trigger fires again at gortyn/phase-4's first counted `ssh-signing`
> record and was re-deferred there.
> **Related:** [gortyn/phase-1 PRD](../prds/gortyn/phase-1-capability-grant-model.md)
> (the spent-count open decision), [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (locked decision 11), [ADR 0029](../decisions/0029-factor-signed-grant-records.md)
> (the record format and the fail-open rule),
> [ADR 0034](../decisions/0034-runtime-human-approval.md) (its allowances
> decrement a budget), [`future/0111`](0111-counted-audit-flag-follows-a-newer-grant-set.md),
> [`future/0114`](0114-grant-plane-audit-row-lost-to-a-cancelled-caller.md).

## The operator's rule

**No currency or dollar amount is tracked, accumulated or compared as a
floating-point value.** Use a representation with no rounding error. The same
representation must serve non-currency units — local inference may be
budgeted by power cost.

## The four pieces, and why they travel together

1. **Amount budgets.** A budget that is an AMOUNT in a named unit rather than
   a count of uses — the common case is a dollar limit on a hosted provider.
2. **Integer money.** Amounts are integers in a fixed minor unit.
3. **One price representation.** The pool registry's `CostVector` holds
   `input_usd_per_mtok` / `output_usd_per_mtok` as `f64`
   (`crates/proxenos-pools/src/types.rs`), produced by multiplying a
   provider's decimal pricing STRING by 1e6. Those floats feed the routing
   scorer's ranking and nothing accumulates them, so no money is tracked in
   floats today — but an amount budget must not read them, and two price
   representations in one tree is the defect to avoid.
4. **The spent-count read** ("3 of 10 uses left"). It widens the
   Chunk-B-frozen `GrantLedger` seam with an advisory read; an amount budget
   widens the same seam (spend an amount, not one). Doing either alone widens
   it twice.

## The shape on record — a hypothesis until built

- **Unit.** Proposal: **pico-USD** (10⁻¹² USD) in an `i64` — SQLite's integer,
  about $9.2M per ledger row. Every per-million-token price quoted to six
  decimal places is then an exact integer per token ($0.25/Mtok = 250,000
  pUSD per token).
- **Arithmetic.** Cost = tokens × price as a CHECKED integer multiply (the
  broker's checked-expiry precedent). No division on the accounting path, so
  nothing rounds; divide only to display. Where a division is ever
  unavoidable, round against the spender and say so.
- **Parsing.** Provider prices arrive as decimal strings: parse straight to
  the integer unit, refuse a price with more precision than the unit, never
  route through `f64`.
- **Generality.** A budget is `(integer amount, registered unit)`, the unit
  set append-only like the other discriminant sets (`uses` is today's).
  Energy fits: integer joules × an integer price per kilowatt-hour.

## Traps a design must honor

1. **A monetary cap is a CONSTRAINT, so it cannot be an appended record
   field.** `GrantRecordPayload`'s own doc says why: a v1 verifier drops an
   unknown tag, so an appended cap fails OPEN — old seats would allow
   unlimited spend. It is a new `(class, format_version)` profile with its own
   domain label, refusing by name on every verifier that predates it, with new
   vectors and a new line on the phone's approval screen.
2. **Cost is known only after the response.** Output tokens decide it. The
   ledger needs reserve-then-settle, or charge-after with a STATED overshoot
   of one request. `verify` spends inside `try_spend` precisely so that
   exactly-once rides one atomic step — an amount spend must keep that.
3. **No static price tables** (invariant): hosted cost vectors are
   probe-derived where the API offers them and zeros where it does not
   (Anthropic today). A dollar cap is unenforceable for a provider with no
   price source; an operator price surface is its own decision.
4. **Budgets are seat-enforced.** Like `use_count`, an amount budget is
   enforced by the seat's own ledger; a compromised seat ignores it. It bounds
   an honest seat's spend, never a hostile one's.
5. **The spent-count read is advisory and must say so.** `verify` must never
   call it — read-then-spend is the race `try_spend` exists to prevent.
6. **`future/0111` and `future/0114` sit on the same path** (the `counted`
   flag can follow a newer set; an audit row can be lost to a cancelled caller
   after a durable spend). Fix them first or with this.

## Triggers

An operator wanting a dollar or energy limit on a live seat; ADR 0034 moving
to Accepted (its runtime allowances decrement a budget); or a second counted
class being armed on the fleet, at which point "uses left" stops being
readable from audit rows by hand.

## ADR 0034 Accepted (the gortyn/phase-6 close, 2026-10-07)

This entry's trigger "ADR 0034 moving to Accepted" fires at this close. gortyn/phase-6 shipped
finite allowances on the existing `use_count` and an unchanged `try_spend`. It reads RECORDED
spends from the chain (the `counted = true` rows per grant id): a lower bound, never a balance
(the PRD's decision 3, Q01, R2-Q08). The flagship's 4-use allowance recorded four counted rows
(`allowed`, `approval_timeout`, `approval_declined`, `allowed`), then `budget_exhausted` with
`counted = false`, and `tools/gortyn-m65` counted them from the audit span with its own code:
this entry's last trigger, "uses left" read by hand. The spent-count read stays here, as the
phase-6 PRD's §Deferred names it: nothing in the phase needed "uses left" at runtime, and the
sheet says "uses one use of" an allowance, not how many remain.
