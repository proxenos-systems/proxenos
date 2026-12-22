# owed/release-readiness/t13/28 — the backend-down WARN fires on every refused request

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: A backend that stays down logs one WARN per refused request for as long
> as clients retry (for a departed peer, until this seat restarts); log volume only, each line
> accurate (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — #786's `/review` (the backend-down WARN finding), filed owed per rule B, as future/0194's kickoff anticipated; number reserved by proxenos-cf
> **Fixed:** PR #993 (2026-12-21) — shipped crates/proxenos-endpoint/src/down_warned.rs::is_news; deviation only a request resets the set, so a backend that recovers and fails again with no request in between stays in one outage, and overlapping requests can log one outage's first refusal at debug or warn twice, and an outage is the backend's, so a peer that leaves or returns during one does not warn again, and no test observes the log line itself; pin crates/proxenos-endpoint::a_down_backend_warns_once_per_outage; run 20261222-031153Z-62795-000000 MET 2/1; applies when always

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

## Shipped

The first candidate fix. The endpoint keeps the (backend, model) pairs it has warned about. A refusal
that names a pair not in the set is a WARN; every repeat is the same line at `debug`. Each request
first drops the pairs whose backend no longer reads `Unreachable` in its snapshot (it answers again,
or it is gone), so the next outage warns. A pair comes only from a pool this seat has registered or
from the fleet view's down set, never from a name a client typed. No answer, status or header
changes, and `route.decided` still records every request.

The cited runs, at 16749544 on macOS, predictions frozen first. Three tests, each run:
`a_down_backend_warns_once_per_outage`, `a_removed_backend_leaves_the_set` and
`a_warned_outage_is_forgotten_once_the_backend_answers`. Control `20261222-031148Z-59523-000000`
VIOLATED, 3 passed. Splices, each MET at the predicted assertion:

- every refusal counts as news: `20261222-031153Z-62795-000000`, 2 passed, 1 failed;
- a recovery forgets nothing: `20261222-031156Z-64994-000000`, 1 passed, 2 failed;
- a backend that is gone stays in the set: `20261222-031159Z-67359-000000`, 2 passed, 1 failed;
- dispatch never resets the set: `20261222-031203Z-69510-000000`, 2 passed, 1 failed.

One more test, for the peers:
`a_peers_down_backend_is_recorded_once_whether_the_peer_is_present_or_absent`. Control
`20261222-031206Z-71832-000000` VIOLATED, 1 passed. Splices, each MET at the predicted assertion:

- a present peer's refusal does not feed the set: `20261222-031210Z-74372-000000`, 0 passed, 1 failed;
- an absent peer's refusal does not feed the set: `20261222-031213Z-76536-000000`, 0 passed, 1 failed.
