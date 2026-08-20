# future/0092 — the fleet-merge refusal surface counts events and names nobody

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** Nothing. Every refusal IS surfaced and nothing recorded is
> wrong. What is weak is how much the surfaced form tells an operator, and a
> working recovery path exists today (below).
> **First flagged:** repo-correctness hardening, the second pre-merge review
> exchange (2026-08-20), while ratifying the counters' semantics.
> **Owner:** founder

## What shipped, and the two things it does not do

A `merge_fleet` refusal makes a peer's models unroutable, so the counts ride
back to the persistent `FleetView`, which WARNs on the first occurrence of each
kind and answers the tag-97 read (and the app's Fleet pane) with running
totals. That closes "silent", which was the defect. Two properties fell out of
the shape rather than being chosen:

**1. The totals are event counts, not a gauge.** `merge_fleet` runs once per
routing decision over a snapshot rebuilt per request, so a single persistent
collision contributes an occurrence on every decision, forever. After a busy
day the pane reads seven digits describing one cloned `state.db`. The magnitude
carries no information — only "non-zero" and "still growing" do, which is why
the pane's copy has to explain that these are event totals and not distinct
objects.

**2. The WARN names nobody.** `FleetView::record_merge_refusals` sees only
counts, so its WARN carries `count` and prose. The backend id, the claiming
peer's `device_uuid` and the holder are in `merge_fleet`'s `debug!` — below the
daemon's default level. An operator who sees the WARN learns that a collision
happened and what it usually means, but not WHICH peer or WHICH id.

## Why this is a refinement and not a defect

The recovery path works, and it works *because* of property 1: the collision is
persistent, so raising the log level and issuing one inference request
re-emits the `debug!` line with the full identity immediately. The operator is
one log-level away, not blind. That is why this is filed rather than fixed —
and it is also why the two properties are one item: they have the same cause
(the merge is memoryless and returns numbers) and the same fix.

## The shape that answers both

Have `merge_fleet` return the refused IDENTITIES rather than tallies — the
`(backend_instance_id, claiming device_uuid, holder)` triple per refusal — and
have `FleetView` hold a bounded set keyed by that identity instead of three
`AtomicU64`s. Then:

- the first-occurrence WARN names the peer and the id;
- the count becomes distinct-currently-colliding, which is the number an
  operator actually wants and which stops growing on its own;
- the pane can say "peer `<uuid>`'s backend `<id>` is shadowed by <local | peer
  `<uuid>`>" instead of a tally with a paragraph of explanation.

The set is bounded by the peer roster, so it needs no eviction policy beyond
dropping identities whose slice is gone.

## What it costs to change later

Four surfaces move together, which is the reason to record the boundary now
rather than discover it then:

- `FleetMergeRefusalsProto` (tag 97, field 2) — the three `uint64` counts would
  become identity rows, so the sub-message is replaced, not extended;
- `docs/architecture/invariants.md` and `routing.md`, where the per-decision
  occurrence semantics are now normative;
- the app's `FleetMergeRefusalsView` + Fleet pane copy;
- `proxenos-pools`' `FleetMergeRefusals` and its concurrent-accumulation test.

## Trigger

The first real collision anyone observes, or a decision to make the Fleet pane
actionable rather than merely honest. Until one of those, the counters plus the
`debug!` recovery path are adequate, and nothing in the current surface is
untrue.
