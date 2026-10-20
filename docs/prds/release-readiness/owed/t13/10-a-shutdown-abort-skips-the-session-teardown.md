# owed/release-readiness/t13/10 — a shutdown abort skips the session teardown

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the adversarial plan read for t13/03, finding 3; the coordinator routed it here as its own item the same day)

## The gap

When proxd shuts down, it cancels the shutdown token, then gives connection
tasks 30 s to drain and aborts whatever is left
(`crates/proxenos-daemon/src/main.rs` ~1990-2001, `tasks.abort_all()`). A
connection task is `handle_connection` (spawned at ~2093). Aborting it drops
the future mid-request, so its teardown never runs: no
`revoke_session_capabilities` (`crates/proxenos-kernel/src/dispatch/mod.rs`
~376, its only caller) and no `close_session` (~390). The session's
`capability.revoked` rows and its `session.closed` are never written, and the
`sessions` row keeps `closed_at` NULL.

The dispatch loop sees the shutdown token only between frames
(`run_dispatch`, mod.rs ~480-492), so any request still in flight 30 s after
shutdown begins hits this. The likeliest is a sync `SandboxExec` or a sync
`LaunchRecipe` setup command (`owed/release-readiness/t13/03`'s doors), whose
walls run to 600 s; the in-flight exec is also left without a stop.

No startup path repairs it: nothing closes sessions left open by a previous
run, and nothing revokes their session-bound grants.

## Bounds

- No authority is reachable through the left-over grants after the restart:
  a session id is only ever held by its live connection, and the sandboxes
  that could present the grants do not survive the daemon (Linux reconcile
  orphans every survivor; Windows reconcile shuts helper-owned UVMs down; an
  AVF VM dies with proxd, `docs/future/0201`).
- What is wrong is the record: the audit log shows a session that never
  closed and grants that were never revoked, and the store agrees.
- Needs a request in flight past the 30 s drain.

## Candidate fixes (unverified)

- Watch the shutdown token while a long request runs, so the request ends and
  the normal teardown runs inside the drain. For the exec doors this is
  t13/03's watcher plus one arm (its plan's Q4); other long requests would
  need the same.
- Or, at startup, close every session the store still holds open and revoke
  its session-bound grants, with a close reason that names the abort (an
  appended reason string; the repair needs the plan template's Warrant).
