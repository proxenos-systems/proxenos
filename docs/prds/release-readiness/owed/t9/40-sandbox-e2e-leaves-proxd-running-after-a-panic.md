# owed/release-readiness/t9/40 — `sandbox_e2e` leaves its proxd running when the test panics

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it). (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-16 — rr-docs-lane-f, on the arbiter's ruling rr-test-orphan-1, from the seat
> join builder's report of 2026-11-15; number assigned by proxenos-cf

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

## Related

- Arbiter ruling rr-test-orphan-1 (the rulings ledger).
- `owed/release-readiness/t9/38`.
