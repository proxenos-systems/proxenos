# owed/release-readiness/t13/95 — A relay can install a member list into a slot it has just pruned

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** The arbiter's line, not an operator ruling (the gate ruling rr-join-q2-gate-1 is
> the operator's; the fallback due date is the arbiter's, and the operator may relax it): nothing
> for this beta; fixed with the relay door's gate work (R2), which the operator has already ruled
> must close this window for both the door and a member's publish; if R2's code does not land,
> due before the public production release.
> **Filed:** 2026-11-14 — proxenos-cf, on rr-arbiter-session's direction, from the join-ceremony
> design's plan 2 (the join design branch at `3b9aaef0`); number assigned by proxenos-cf
> **Fixed:** 784e0147, 51792846 (2026-11-16) — the slot fence: "still registered" is decided under
> the slot's install mutex in the same step as the commit (`AgoraState::gate_fenced`), the root's
> floor is read there and raised inside `commit`, and `prune` takes the slot's decision lock under
> `live` without waiting (51792846, #857's review), so a prune either lands before the decision
> (the install is refused; neither the set nor the floor moves) or leaves the slot alone for a
> later pass. The defect this item names stays closed: a decision and a detach remain one
> serialized step. Prompt reclaim is not promised: a slot whose decision is in flight at the
> instant of every tick is not reclaimed until one is not, which owed/release-readiness/t9/47
> carries to the relay door's build. The change sits at the one shared entrance,
> `MeshSlot::install_by`, so it covers all three intakes (the boot seed, a re-evaluation and a
> member's publish), and a publish's condition stays "still registered", never "filled". The relay
> door's intake, built on the same branch as a test-only vehicle that serves nowhere, shares the
> fence. Deviation (the arbiter's rr-t13-95-close-1, provisional pending the review round): the
> interleaving pins drive a member's publish and the door, not the other two intakes. Neither can
> meet a prune mid-decision today: a boot-seeded slot is never pruned (`slots.rs` :819-821), and
> re-evaluation runs in the same tick task as prune, just before it (`lib.rs` :524, :529), so an
> interleaving pin for either has no reachable input. Both reach the same fenced entrance
> (`slots.rs` :289-304, :316-341), which A1 pins through publish. The residual: a second task for
> re-evaluation or prune, or a slot calling the unfenced single-mesh re-evaluate (`store.rs`
> :441-468), would need its own pin. Also unpinned: the floor half of the door's step 9
> comparison, an equivalent mutant (for a filled slot the floor never exceeds the installed epoch)
> kept as defence (the arbiter's rr-join-r2-floor-1, provisional). Pinned by
> `a_prune_mid_publish_refuses_the_publish`, `prune_skips_a_slot_mid_publish_decision`,
> `prune_does_not_block_admission_during_a_decision` and `the_floor_rises_inside_the_decision`,
> and for the door by `a_prune_mid_intake_refuses_the_door` and
> `prune_skips_a_slot_mid_door_decision`. Each was red at its named assertion under its splice in
> a panoptest `discriminate-package` run inside the mac-dev lock at 32ed6ef8, MET with 1 run and 1
> failed: the fenced check dropped, 20261116-202413Z-7122-000000; prune without the decision lock,
> 20261116-202418Z-7435-000000 (publish) and 20261116-202422Z-7734-000000 (door); prune waiting on
> the decision lock, 20261116-202425Z-7989-000000 (publish), 20261116-202459Z-9256-000000 (door)
> and 20261116-202533Z-10404-000000 (admission); the floor raised outside the decision,
> 20261116-202607Z-11517-000000; the door's decision without the registered check,
> 20261116-202646Z-14014-000000. The unspliced control, 20261116-202756Z-17229-000000, read
> VIOLATED with 20 of 20 passed. These replace the earlier proofs, run at 1fa1538b and at e4e81336
> before #857's later fixes.

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

## The gap

READ, not run (the join-ceremony design session's read of today's agora at origin/main
`09a8ab52`, in its plan 2; not re-read by cf beyond these lines):

- Every intake reaches a slot's install gate through ONE function: the boot seed, a same-epoch
  re-evaluation and a member's publish (`crates/proxenos-agora/src/slots.rs` :300-356). It checks
  that the slot is still registered (:327) and then calls the gate (:339).
- Pruning marks a slot as no longer registered under the registry's write lock and the slot's
  live-connection lock (`slots.rs` :792-831). The gate serializes on its own install mutex
  (`crates/proxenos-agora/src/store.rs` :402). Nothing is common to the check and the prune.
- So a prune can land between the check and the commit. The install then goes into a slot that
  is no longer registered, and it advances the root's shared epoch floor from a member set that
  nothing sweeps: the outcome the check's own comment says it exists to prevent (`slots.rs`
  :320-331).

What a hit costs is not run or measured: how wide the window is, how often a prune meets an
install, and what a floor advanced from an unswept set does to the mesh's next publish.

## What is owed

The intended fix is R2's gate work under rr-join-q2-gate-1: the final decision as ONE step with
pruning, so "still registered" is decided in the same step as the commit, for a member's publish
as for the door. A publish's condition stays "still registered", not "filled" (a publish is how an
empty slot fills in its warming window, `store.rs` :430-451). R2 reports whether its change sits at
the shared entrance (and so also covers the boot seed and the re-evaluation) or per intake; if per
intake, the other two remain owed here. Close with a pin proved to discriminate: a prune
interleaved between the check and the commit leaves the slot uninstalled and the floor unchanged,
for each intake the fix covers.

## Related

- The join-ceremony design, plan 2 (the relay door's gate; rr-join-q2-gate-1).
- R2's kickoff (the report line on where the gate change sits).
