# owed/release-readiness/t9/40 — `sandbox_e2e` leaves its proxd running when the test panics

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it). (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-16 — rr-docs-lane-f, on the arbiter's ruling rr-test-orphan-1, from the seat
> join builder's report of 2026-11-15; number assigned by proxenos-cf
> **Fixed:** PR #994 (2026-12-21) — shipped crates/proxenos-daemon/tests/integration/isolated.rs::ReapOnDrop; deviation the pin drives the guard with a sleep child, and that each file uses the guard was shown by single uncited runs, not by a standing test; pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_panicking_body_leaves_no_live_child; run 20261222-025058Z-96028-000000 MET 0/1; applies when always

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `79b62f7e`.

## The gap

`sandbox_management_through_ipc` (`crates/proxenos-daemon/tests/integration/sandbox_e2e.rs:55`)
spawns proxd, runs its body in `run()` (:86), and kills the child only when `run()` returns `Err`
(:78-81). The body's checks are `assert!`s, so a failing check panics instead of returning `Err`,
the kill never runs, and the daemon outlives the test.

It happened twice on 2026-11-15, each time after a deliberately spliced run panicked: once on
mac-dev and once on odin. Each orphan ran with parent PID 1 and its temporary state folder already
deleted; nextest labelled the odin run a leak; each was killed by identity.

This item is not shown to cause the Windows runner's temp-folder growth
(`owed/release-readiness/t9/38`): these orphans' state folders were gone.

## What is owed

The child is killed on every exit path of the test, panic included (a guard that kills on drop, or
`kill_on_drop`), with a run that proves a panicking body leaves no proxd behind. The same question
for the repository's other spawn sites that kill a child only on `Err` is part of this item: each
is listed and given the same guard, or a reason it needs none.

## What shipped

The guard `ReapOnDrop` kills the child and waits for it, at most 10 s, when it drops, a panic included. The daemon tests' spawn sites, each with the guard or the reason it needs none:

- `capabilities_e2e`, `credentials_e2e`, `sandbox_e2e`, `e2e`, `host_door_e2e`, `serve_ssh_agent_e2e`, `host_door_pipe_e2e`, `windows_daemon_e2e` (proxd and its helper) and the shared rig's `LiveDaemon`: the guard.
- `join_e2e`'s daemon: none needed. It already had a guard of its own that kills and waits.
- `join_e2e`'s ceremony steps and the callers of `isolated_proxd` in `startup_lock_e2e` and `identity_e2e`: none needed. Each runs proxd to its exit and waits for it.

On a Mac, a panic put into seven Unix tests, one for each file or rig that starts proxd, left no proxd running. The same panic in `sandbox_e2e` before the change left one.

## Related

- Arbiter ruling rr-test-orphan-1 (the rulings ledger).
- `owed/release-readiness/t9/38`.
