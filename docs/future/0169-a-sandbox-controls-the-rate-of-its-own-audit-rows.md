# future/0169 — A sandbox controls the rate of its own audit rows

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. Every door a sandbox faces writes permanent
> hash-chain rows at the rate the SANDBOX chooses, with no budget. The agent
> door writes `capability.checked` and `agent.request` per request (plus
> `grant.denied` when the verdict refuses). The egress proxy writes a
> `network.connection_*` row per CONNECT (`MAX_INFLIGHT_EGRESS` bounds
> concurrent connections, not their rate). The inference endpoint writes
> `route.decided` per dispatch. The refusal budget
> (`daemon/src/grants/refusal_budget.rs`) covers only the mesh tenant, on
> the premise that "every other refusal on the grant plane is written by
> something local": a sandboxed agent is local, and it chooses its rate. A
> hostile payload can grow the append-only chain as fast as it can send,
> and compete with the one audit writer. Raised at the gortyn/phase-6
> design review (2026-09-29, H3) under a lens the operator raised: Proxenos
> may be used to run hostile payloads or to test more capable models.
> **Trigger:** the first recipe for a hostile payload or a model under
> evaluation, or audit growth on a seat that someone notices.
> **Related:** `docs/prds/gortyn/phase-6-touch-approval.md` (§Deferred, the
> H3 ruling), `future/0168` (the same lens, the shared allowances),
> `daemon/src/grants/refusal_budget.rs` (the tenant's budget and its stated
> concession).

## What gortyn/phase-6 adds, and why it stopped there

The phase bounds the SHEETS a sandbox can raise and the uses it can spend:
one place per sandbox in the daemon-wide line (H1), and a backoff that waits
rather than refuses (H2), counting every ask that held the sheet permit and
ended without an approval (the Codex round's Q10), except that a request
reclassified to a standing allow neither advances nor resets the streak
(R2-Q04). It does NOT bound the ROWS. *Corrected 2026-09-29 (the Codex
round's Q10):* this entry first said
H1 and H2 held approval rows to about one per connection per timeout. But an
ask that ends while still queued writes its row at once: a sandbox that
enqueues and disconnects in a loop writes an `approval_withdrawn` row per
connection, at the rate it reconnects, spending nothing — the same class as
today's `key_not_covered` loop, and this entry's gap. Its other
change is the door's refusal of a listed key the sandbox cannot ask with,
which turns today's single `key_not_covered` row into a `prompt_unavailable`
pair — the same rate, twice the rows. Neither makes the general gap worse
at the rate it matters, and fixing the gap touches every sandbox-facing
door, so the review kept it out of the phase.

*2026-12-27 (`future/0214`):* each SSH refusal now also rewrites the sandbox's whole refusal
notice, at most 270,062 bytes where it was one line, so the same request rate writes more.

## The shape it wants

- **Backpressure, not refusal.** A per-sandbox rate at each sandbox-facing
  door (agent, egress, inference) that slows READING the sandbox's socket
  once exceeded. A refused request writes a row; a delayed one writes
  nothing until it is served, so the chain grows at the rate the door
  allows rather than the rate the sandbox sends.
- **A refusal budget alone is not enough.** The tenant's budget never
  suppresses a served row (an identities request is served), so a flood of
  served requests passes through it untouched.
- **The rates need measurements.** A monorepo fetch with many submodules
  signs once per connection, and a build can open many CONNECTs; the limits
  come from measured legitimate peaks, not from a guess.
- **The chain states the throttling.** A door that delayed a sandbox says
  so on a row it would have written anyway (a count or a flag), never by
  absence.
