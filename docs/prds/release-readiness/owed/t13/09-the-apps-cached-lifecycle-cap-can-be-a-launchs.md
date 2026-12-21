# owed/release-readiness/t13/09 — a revoked cached lifecycle capability blocks the app's Destroy until a reconnect

> **Status:** Accepted
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None. It was Gate RELEASE (REL-9; T13) on the premise corrected below.
> **Filed:** 2026-10-19 — release-readiness sandbox-lifecycle builder (#692's delta review, finding 3; the operator ruled it owed in the coordinator tab the same day)
> **Accepted:** this item (the gap and its bounds below) — the operator's decision, 2026-12-21
> (rr-app-cap-cache-5): the app never sends that revoke, only a deliberate one from the
> command-line client or another IPC client reaches the state, and a reconnect clears it

## The gap

The app's `session_cap` (`app/src-tauri/src/daemon.rs`) answers a grant kind
with the first unrevoked capability of that kind in the session's listing,
and caches it for the life of the connection. If the cached lifecycle
capability is revoked while the app is connected, every later Destroy
(`app/src-tauri/src/recipes.rs::sandbox_destroy`) sends the revoked id and is
refused `revoked` until the app reconnects.

By the code, one thing starts this: a `RevokeCapability` on the session's
seeded owner capability. The app never sends that request. A person can, with
`proxenos-test-client cap revoke`, and so can any other IPC client of the same
user.

## Correction (2026-12-21)

This item first said that a failed recipe launch was enough: the app would
cache the launch's capability, and the failed create would revoke it. By the
code it is not. The owner's capability is stored at session open, before any
launch's, and the listing's index (`idx_capabilities_session`) returns rows in
insertion order, so the app caches the owner's while it is live. A failed
create revokes only the launch's own.

## Bounds

- The order is read from the schema and measured on a stand-in SQLite
  (launch's first in 0 of 900 listings), not on proxd's bundled SQLite or a
  running app. The query has no `ORDER BY`, so SQL promises no order.
- No authority is gained or lost: the daemon refuses the capability before it
  stops anything. A reconnect clears it.
- No code was found that revokes a launch's lifecycle capability when its
  sandbox is destroyed.

## Candidate fix (written and tested against a stub, then dropped)

On a `revoked` answer, drop the cached id, list the session again and resend
once, only when the listing offers a different live id. It would not help when
no other lifecycle capability is live; a reconnect does.
