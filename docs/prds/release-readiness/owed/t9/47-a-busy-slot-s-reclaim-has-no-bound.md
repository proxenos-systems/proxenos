# owed/release-readiness/t9/47 — A busy slot's reclaim has no bound

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it). (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-16 — rr-join-r2, from #857's delta review (finding 4), on the arbiter's ruling; number assigned by proxenos-cf
> **Fixed:** PR #867, 312283db (2026-11-17) — candidate (b): a prune tick that finds a slot due for reclaim but its decision lock busy marks it prune-pending, every new intake on a marked slot (a member's publish and the door's) refuses as detached BEFORE it takes the decision lock, and the next tick takes the lock and reclaims it; a tick that finds the slot no longer due clears the mark; the intake reads the mark only while the slot is still due (da8d66c7), so a mark that a fill or a renewed horizon left behind refuses nothing; the bound is two ticks, provisional pending the review rounds; deviations: the mark is read outside the registry lock as a hint, and the detach is still decided under the lock; each intake's read of the mark has its own pin and splice, and the intake reads the mark as void while the slot has a live connection, as prune does (cf03ef99, #867's first review round); the two-tick bound holds when each decision in flight ends within a tick (the mark stops new intakes only). Proved to discriminate by the T9d batch at 65246aa3: the door's (slots.rs:417) by `a_slot_held_busy_at_every_tick_is_reclaimed_within_two_ticks` (S16, `door_offer` ignores the mark: `20261201-015913Z-60950-000000` MET at its predicted line), the publish path's (slots.rs:379) by `a_slot_held_busy_by_publishes_is_reclaimed_within_two_ticks` (S16p: `20261201-015921Z-61169-000000` MET at its predicted line), the still-due read by `a_mark_left_by_a_tick_during_a_fill_refuses_nothing_after_it` (S23: `20261201-020456Z-68806-000000` MET at its predicted line), and the live-connection read by `a_mark_on_a_slot_with_a_live_connection_refuses_nothing` (S26: `20261201-020507Z-69037-000000` MET at its predicted line); the agora control `20261201-015505Z-55858-000000` VIOLATED; release-readiness README, T9d's close text.

## The gap

Since #857 (51792846), a hosted relay's prune takes each slot's decision lock
without waiting: a slot whose install decision is in progress is left alone
and tried again on the next tick, so one tenant's decision never stalls every
other tenant's admission behind the registry lock. Nothing bounds how many
ticks in a row a slot can be skipped. A slot due for reclaim (empty past its
warming window, or its entitlement lapsed past the prune slack) stays
registered, with its RAM, for as long as a decision is in flight at the
instant of every tick. The defect owed t13/95 names stays closed: a decision
and a detach are still one serialized step. What is not bounded is prompt
reclaim.

What can hold a slot's decision lock when the slot has no live relay
connection (prune keeps any slot with one), from a reading of the code at
#857's head, not a run:

- The boot seed, and the boot file reloaded on SIGHUP: the operator's, and
  boot-seeded slots are never pruned.
- Re-evaluation: the run loop's own tick, in the same task as prune and just
  before it, so never in flight when prune runs.
- A hosted coordinator `Publish`: only a peer the slot admits, re-checked
  before every request (a member of its verified set, or anyone while it is
  warming), and the lock is taken only after the snapshot verifies against
  the pinned root. On a slot pruned for being empty past warming, nobody is
  admitted, so at most a request admitted just before the window closed is in
  flight. On a slot pruned for a lapse, admission ends at the horizon plus
  `sweep_slack_secs` (1 day by default) and the prune starts at the horizon
  plus 7 days, so no publish reaches it. But `sweep_slack_secs` is operator
  config: set above 7 days, a lapsed slot's members stay admitted while the
  slot is prunable and could keep its decision lock busy. Members only.
- The relay door (#857's vehicle, not served today): its step 5 takes the
  lock for every voucher-verified request, refusals included, before any
  snapshot is verified. So a holder of a valid paid voucher for the root, not
  necessarily a member, could keep an empty slot from being reclaimed. This
  is the case the bound is owed for, and it is due with the door's build.

## What is owed

A bound on reclaim, chosen at the door's build. Candidates, none picked:

- (a) a per-slot count of consecutive skipped ticks; after K, prune waits on
  that one slot's decision (a bounded, rare wait under the registry lock);
- (b) on a skip, mark the slot prune-pending, so new intakes on it refuse
  with the detached refusal and the next tick gets the lock;
- (c) release the registry lock, wait on the busy slots' decision locks
  outside it, then re-take it and re-check each slot.

Close with a pin proved to discriminate: a slot whose decision lock is held
at every prune is still reclaimed within N ticks.

## Related

- owed/release-readiness/t13/95 (its close states this residual).
- #857's delta review, finding 4.
