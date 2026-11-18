# owed/release-readiness/t13/33 — a class alias whose only pool is on a down backend still answers 404

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** after 1.0: A client that asks through a class alias (`proxenos/small` and the
> like) and retries only 5xx gives up while the backend restarts; a carve-out the operator chose
> on 2026-10-30, stated in invariants.md and the changelog (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — rr-endpoint-503 (future/0194), the final local pre-check of #786; the operator ruled (a) (extend the fix to `Any` aliases, carve out class aliases) in the builder's tab; number reserved by proxenos-cf

## The gap

future/0194's fix answers 503 + `Retry-After` for a request whose servable pool is on a
known-but-down backend. It covers an exact model id, an alias to one, and an `Any` alias (every
seeded brokered recipe's `proxenos/default`). A **class** alias (`proxenos/small`, `mid`,
`large`, `frontier`, or an operator's `AliasTarget::Class`) is not covered. When every pool that
meets its floor is on a down backend, the engine reports `NoEligible` and the endpoint answers
404 "no eligible pool for this model". A client that retries only 5xx gives up through a
restart, as Hermes did in hermes-daily S4.

It is not covered because the floor needs each down model's class:
- Locally, the pool rows keep `model_facts`, and `get_class_override` is one read, so
  `derive_class` would work.
- The peer down set keeps only (model, backend, node, kind). It carries no facts, so a peer
  model's class is unknown unless a class override names it.

## Bounds

- A chosen carve-out, not an oversight. The operator ruled on 2026-10-30 to extend the fix to
  `Any` aliases and to keep the 404 for class aliases; the approved invariants.md bullet and the
  changelog say so.
- Only requests through a class alias are affected; exact ids and `Any` aliases get the 503.
- The answer is today's 404, not a wrong route.
- The pins' coverage boundary (`crates/proxenos-endpoint/tests/integration/backend_down.rs`):
  - `an_any_alias_whose_only_pool_is_down_answers_503`: an `Any` alias with a local backend
    down;
  - `an_any_alias_whose_only_pool_is_a_peers_down_backend_answers_503`: an `Any` alias with a
    present peer's backend down;
  - `an_any_alias_with_nothing_down_still_answers_404`: nothing known-down;
  - `a_class_alias_whose_only_pool_is_down_still_answers_404`: this carve-out, local.
  No pin covers a class alias over a peer's down backend; it takes the same `None` branch.

## Candidate fixes (unverified)

- Local only: derive each down local pool's class as the engine does and admit it when it meets
  the floor; leave peer entries to a class override. That would be a partial answer.
- Carry the pool's `model_facts` (or its derived class) into the down set at ingest, from the
  previous slice's pool, so the mesh half can apply the floor too.
