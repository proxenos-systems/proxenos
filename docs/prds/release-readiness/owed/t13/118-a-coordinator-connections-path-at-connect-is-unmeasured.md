# owed/release-readiness/t13/118 — A coordinator connection's path at connect is unmeasured, and the relay check runs on it

> **Status:** Owed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T13: the item names T13's lane as owner; its fate under REL-9): A seat
> checks a coordinator connection against its relay ceiling before the session's first request,
> right after connect, and what the connection's path reads at that instant was never measured. If
> a connection that would settle on a direct path first reads as transiting a relay outside the
> ceiling, every dial is closed relay-deauthorized and that coordinator never holds a session.
> **Filed:** 2026-11-29 — the mesh-revocation lane (K1), from PR #891's first review (its finding on the relay check before the first request; read, not run) and the operator's pick; number assigned by the orchestrator

## The gap

Everything below is READ at a40abc57 on the mesh-revocation branch; nothing was RUN.

Since `owed/release-readiness/t13/92`'s fix, a coordinator client checks its gate before every
request, the relay ceiling included: a session whose connection's path is Relay or Mixed through a
relay the ceiling does not permit closes relay-deauthorized (5) (`crates/proxenos-mesh/src/coordinator.rs`,
`Gate::refusal`). The session's first request goes out right after connect, because its poll
interval's first tick fires at once, so the first check reads the path as the connection reports it
then.

What is read: once a snapshot installs, the seat's endpoint relay map is the effective ceiling
(`crates/proxenos-mesh/src/endpoint.rs`, the supervisor passes it; out-of-ceiling entries are
dropped), so the seat's own home relay is always one the ceiling permits, and the signed LAN-only
posture leaves it none. The dial's relay hint is ceiling-filtered too. A path through an
out-of-ceiling relay therefore needs the endpoint to learn the coordinator's relay some other way.

What is NOT known: whether iroh does learn it some other way, and what the connection's path reads
in its first moments on a LAN, while direct paths are still being tried. If it can read as an
out-of-ceiling relay then, the check above closes a connection that would have moved to a direct
path, the backoff grows to its cap, and that coordinator never holds a session. Before t13/92's fix
there was no relay check on coordinator connections, so such a session survived. The registry
sweep applies the same predicate to presence connections, with no grace, at its next tick.

No test shows a session reaching a direct path under such a ceiling: the fix's relay pin drives a
stub's path report.

## What is owed

On a real mesh (two seats, or a seat and a coordinator, on one LAN), measure what a coordinator
connection's path reads from connect through its first requests, under a ceiling that excludes the
coordinator's relay, with the coordinator's relay reachable. If the path can read as an
out-of-ceiling relay before a direct path settles, fix the check so it does not end such a session
(the plan states how), with a pin; otherwise record the measurement and close this item with it.
The same measurement tells whether the registry sweep's first tick has the same exposure.

## Related

- `owed/release-readiness/t13/92` (the relay check this item measures).
- `future/0120` and `owed/release-readiness/t13/116` (the same coordinator client).
