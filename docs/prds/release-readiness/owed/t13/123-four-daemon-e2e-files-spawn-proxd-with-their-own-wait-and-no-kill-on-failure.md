# owed/release-readiness/t13/123 — Four daemon e2e files spawn proxd with their own wait and no kill on failure

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-08 — the rig-determinism lane, from its plan's read-back; number assigned by the orchestrator

## The gap

`e2e.rs`, `capabilities_e2e.rs`, `credentials_e2e.rs` and `sandbox_e2e.rs` (all under
`crates/proxenos-daemon/tests/integration/`) each spawn proxd themselves, without `kill_on_drop`,
and wait for its discovery file with their own copy of `wait_for_discovery_file` and a `?`. A
wait that times out, or a connect that fails, returns with proxd still running under the test's
deleted `TempDir`s, and a proxd that exits at once costs the whole 30 s: the gap
owed/release-readiness/t13/122 closes for the shared rig.

## Bounds

- Test code only; no product path. No failure of these four is known.
- The shared rig's `LiveDaemon` is not affected (t13/122).

## Candidate fix

Have the four call the shared rig's `attach_spawned` after their spawn, and drop their local
copies of `wait_for_discovery_file`.
