# owed/release-readiness/t13/09 — the app's cached lifecycle capability can be a launch's

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-9; T13): In the desktop app, once the cached lifecycle
> capability is a launch's and that capability is revoked (a failed create, or a revoke), every
> Destroy is refused `revoked` until the app reconnects: the person cannot stop a sandbox from the
> app. Read from the code, never measured (rr-owed-gates-1117-1).
> **Filed:** 2026-10-19 — release-readiness sandbox-lifecycle builder (#692's delta review, finding 3; the operator ruled it owed in the coordinator tab the same day)

## The gap

The app's `session_cap` (`app/src-tauri/src/daemon.rs` ~232-262) answers a
grant kind with the first non-revoked capability of that kind in the
session's `ListCapabilities{scope: "session"}` listing. It caches that
answer in `cap_cache` for the life of the connection: a later call returns
the cached id without listing again.

The app holds one long-lived session. A recipe launch in that session
pre-issues a session-bound, tier-scoped `SandboxLifecycle` labelled
`recipe_launch.<name>.sandbox_lifecycle`
(`crates/proxenos-kernel/src/recipe_launch.rs` ~367-380). That capability
sits in the same listing as the seeded `owner.sandbox_lifecycle.session.*`.
The listing has no defined order (`list_by_session`, no `ORDER BY`), so the
first lifecycle lookup after a launch can pick and cache the launch's
capability. If that capability is later revoked, every later app Destroy
(`app/src-tauri/src/recipes.rs::sandbox_destroy`, the app's only lifecycle
door) sends the cached, revoked id and is refused `revoked` until the app
reconnects. Two ways it can be revoked: the failed-create revocation of a
launch's pre-issues, or an operator's `RevokeCapability`.

The CLI has no such gap. A `sandbox destroy`/`signal` process is one-shot,
its session holds only the seeded owner capabilities, and nothing is cached
(#692, f6e8161b).

## Bounds

- Unverified by measurement. The sequence is read from the code; no app run
  has shown it. Whether destroying a launched sandbox also revokes its
  pre-issued lifecycle capability (which would make the cached id go bad on
  the FIRST destroy) has not been checked.
- No authority is gained or lost: the daemon's check refuses a revoked
  capability. The failure is a refused Destroy with a stale id, cleared by a
  reconnect.

## Candidate fixes (unverified)

- Select the seeded owner capability (its label prefix) when one is listed.
  The app's session always holds one.
- Or, on a `revoked` answer, drop the `cap_cache` entry and look up once
  more. This is the narrower change, and it also covers any other cached
  kind.
- Either one wants an app-level test that launches, revokes the launch's
  lifecycle capability, and then destroys.
