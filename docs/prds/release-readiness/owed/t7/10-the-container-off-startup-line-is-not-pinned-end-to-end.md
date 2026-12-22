# owed/release-readiness/t7/10 — the container-off startup line is not pinned end to end
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Filed:** 2026-10-19 — release-readiness T7f non-author splice verifier (branch `release-readiness/t7f-container-opt-in`)
> **Fixed:** PR #1000 (2026-12-21) — shipped crates/proxenos-sandbox/src/backend/host_posture.rs::level, the pure function that gives the startup line its level, and a test that starts a real proxd without and with the opt-in and reads the line; deviation none; pin crates/proxenos-sandbox::the_startup_level_follows_the_line, run 20261222-054046Z-964883-000000 MET 0/1; pin crates/proxenos-daemon::the_startup_line_says_whether_the_container_tier_is_on, run 20261222-054121Z-978651-000000 MET 0/1 with the opt-in ignored at the call and run 20261222-054128Z-979462-000000 MET 0/1 with the line logged at INFO whatever its level; applies when proxd runs on Linux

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
