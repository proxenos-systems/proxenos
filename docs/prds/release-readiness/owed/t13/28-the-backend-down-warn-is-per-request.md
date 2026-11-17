# owed/release-readiness/t13/28 — the backend-down WARN fires on every refused request

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: A backend that stays down logs one WARN per refused request for as long
> as clients retry (for a departed peer, until this seat restarts); log volume only, each line
> accurate (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — #786's `/review` (the backend-down WARN finding), filed owed per rule B, as future/0194's kickoff anticipated; number reserved by proxenos-cf

## The gap

future/0194's fix answers a request for a model on a known-but-down backend with 503 +
`Retry-After`, and logs one WARN per refused request in `backend_down_error`
(`crates/proxenos-endpoint/src/dispatch.rs`). The volume is unbounded: one line per request. The
cases that answer 503 the longest are the ones that keep logging the longest:
- a backend stopped for good but never removed;
- a keyed local backend whose credential fails;
- since a54e6fe3, a down entry on a peer that has left the mesh: its branch logs the same WARN,
  and a departed peer's slice is never deleted (t13/36), so no operator action on this seat stops
  it short of a proxd restart.
Add a client that retries every 60 s, or many sandboxes polling, and the log carries one WARN
per request until the operator acts, or, for a departed peer, until this seat restarts.
`FleetView::record_merge_refusals` logs only the first occurrence for the same reason; this path
has no such bound.

## Bounds

- Volume only: each line is accurate, the WARN carries no secret and no `endpoint_url`, and
  `route.decided` still records every request.
- A retrying client's rate bounds it (Hermes waits the full `Retry-After`).

## Candidate fixes (unverified)

- Log the first refusal per (model, backend or peer) at WARN and the rest at `debug!`, and reset
  when the backend reads reachable again, so a later outage WARNs once more.
- Or a per-model token bucket refilled on a coarse tick, as the mesh's refusal rows already do.
