# owed/release-readiness/t13/211 — A session can be recorded closed with no audit row for its close

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — images, from reading the cause of a live test's failure during owed/release-readiness/t13/16; number assigned by the orchestrator

## The gap

`close_session` (`crates/proxenos-identity/src/sqlite.rs`) makes two writes, one after the other. It commits `closed_at` and the close reason to the `sessions` row, then appends `session.closed` to the audit log. If the second write does not happen, the session reads closed and the audit log never says so:

- **The append fails.** `close_session` returns the error. Its one caller outside tests, the end of a connection (`crates/proxenos-kernel/src/dispatch/mod.rs`), logs a WARN, "failed to record session.closed on disconnect", and goes on.
- **proxd dies between the two.** Nothing is logged.

No later close repairs it: `close_session` takes only a session whose `closed_at` is NULL.

`open_session`, in the same file, does handle its half: when its append fails, it deletes the row it has just written (test `open_session_deletes_its_row_when_the_audit_append_fails`).

By reading at 133603835; no run has shown it.

## Bounds

- It needs the database to fail, or proxd to die, between two writes that normally follow each other at once.
- What is lost is the audit row. The `sessions` row still has the time and the reason of the close.
- The session's capabilities are revoked before this, so nothing stays usable because of it. A revoke that fails is `owed/release-readiness/t13/193`.
- Near it, and different: `owed/release-readiness/t13/10` is a stop that skips both writes, so the session reads open.

## Candidate fix

Unverified: do as `open_session` does. When the append fails, set `closed_at` and the reason back to NULL. The session then reads open although its connection is gone, which is the state that the startup sweep proposed in `owed/release-readiness/t13/10` (not built) would find.

That does not cover a proxd that dies between the two writes. One transaction for both would, but the audit log appends through its own interface, so that is a larger change.
