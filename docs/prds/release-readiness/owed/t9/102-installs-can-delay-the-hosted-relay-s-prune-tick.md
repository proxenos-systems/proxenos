# owed/release-readiness/t9/102 — Installs can delay the hosted relay's prune tick

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's ruling rr-867-round1-triage-1; number assigned by the orchestrator
> **Fixed:** PR #1001 (2026-12-21) — shipped crates/proxenos-agora/src/lib.rs::tick_or_install; deviation no test runs the hosted loop, so that it calls this function is not tested (owed t9/154 covers the loops' text-reading tests), and the single-mesh loop, which the item does not cover, still serves an install before its tick; pin crates/proxenos-agora/src/lib.rs::a_due_tick_is_served_before_a_waiting_install; run 20261222-045539Z-74930-000000 MET 0/1; applies when agora runs a hosted relay

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

The hosted relay's run loop (`run_hosted` in `crates/proxenos-agora/src/lib.rs`) is one `biased`
`select!`. Its install-wake arm, which sweeps after every install, comes before its tick arm, which runs
the ceiling heal and the prune. While a wake is ready each time the loop selects, the tick is not polled.
The other tenants' stranded empty slots then stay registered and ceiling-dropped certificates are not
healed until the wakes stop. Sweeps still disconnect.

This predates #867 (the hosted loop had this order before the door), and the door adds one more source of
installs.

## Options

Poll the tick before the wake, or run the prune and the heal from a separate task, or bound how many
wakes run between ticks.

This is the first of the item's options: a due tick goes before a waiting install. It is due at most once per interval, so installs still get their turn.
