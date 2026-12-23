# owed/release-readiness/t13/31 — a probe failure records no cause, so a refused credential reads as a down backend

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** after 1.0: A keyed local backend whose credential is refused answers the "retry
> shortly" 503, so a client waits out a fault no retry clears; the item's own Bounds record this
> as accepted for the release (the operator, 2026-10-29) (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — rr-endpoint-503 (future/0194), the PR's local pre-check (a keyed local backend's credential failure answers the backend-down 503); filed owed per the operator's ruling of 2026-10-29 (option (c) of rr-endpoint-503-5); number reserved by proxenos-cf

## The gap

`reconcile_one_backend` (`crates/proxenos-backends/src/reconcile.rs`) records three different
failures through the same `record_backend_probe(_, false, …)`:
- the engine does not answer;
- its answer is malformed;
- its credential is missing, revoked, or still refused after the re-resolve.

The registry keeps only `Reachability::Unreachable`, and the cross-node view carries only that
reachability, so neither tells a refused credential from a down engine. future/0194's fix
answers 503 + `Retry-After` for a known-but-down backend. A keyed local backend whose
credential fails, and a peer's keyed backend in the same state, therefore answer "not answering
its probe right now (restarting, stopped, or refusing its credential); retry shortly" until the
operator fixes the credential. The message names the case and reconcile WARNs "marking
unreachable (credential)" every pass. But a retrying client waits out a condition no retry
clears, and the endpoint cannot answer differently.

## Bounds

- Accepted for the release as the cost-(c) class (the operator, 2026-10-29): the model is still
  served once the credential is fixed, so 503 is the right class; only the cause is missing.
- Hosted backends never reach this path: the endpoint's down check counts only `Local` backends.

## Candidate fixes (unverified)

- Record the failure cause beside `reachability` (for example `connect`, `fault`,
  `credential`). The endpoint's check would then answer a credential failure differently (a
  non-retryable status, or the 503 without `Retry-After`), and the cross-node view would carry
  the cause. The view is a mesh wire field, so this needs a plan, and an old requester must read
  an absent cause as today's behaviour.
- The same cause would let the endpoint avoid the stated cost of t13/29's fix (PR #1024), which
  takes an empty model list as a failed check: a user who deleted every model reads the "retry
  shortly" 503.
