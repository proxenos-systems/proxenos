# owed/release-readiness/t7/10 — the container-off startup line is not pinned end to end
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** None: Nothing goes wrong for a user or tester: the startup line is right today
> (`crates/proxenos-sandbox/src/backend/host_posture.rs:290-320`,
> `crates/proxenos-daemon/src/main.rs:1044`). The gap is a missing pin, so a later regression in
> the level mapping or the `log_posture` argument would pass the tests (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — release-readiness T7f non-author splice verifier (branch `release-readiness/t7f-container-opt-in`)

## The gap

T7f makes proxd's native-Linux posture line follow the container opt-in
(`host_posture::Posture::startup_line`, pinned by
`the_startup_line_follows_the_opt_in`). Two links past that pure decision are
unpinned:

- `Posture::log`'s mapping from a `StartupLine` to the tracing level (INFO for
  `Clean` and a non-root `Off`, WARN for `Degraded` and a root `Off`). A splice
  that logs every arm at INFO passes every test.
- The daemon's call `backend.log_posture(launch.allow_container)`
  (`crates/proxenos-daemon/src/main.rs`). A splice to `log_posture(true)` passes
  every test: an operator with the key off would read the container caveats as
  live again.

The gate itself is pinned end to end (the registry refusal, the hosted-lane
daemon e2e, and the B4 wiring splice); only the observability line is not.

## Bounds

Observability only. No create is admitted or refused differently. The root-mode
WARN the invariant requires is in the `StartupLine::Off { root_unsupported }`
decision, which IS pinned.

## Candidate fixes

1. Return the level from a pure function (`StartupLine::level()`) and table it,
   leaving `log` a two-line dispatch.
2. A Linux daemon e2e that spawns proxd keyless and with the key, captures its
   stderr at `info`, and asserts the line's `container_tier` field each way.
