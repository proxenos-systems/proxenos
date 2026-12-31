# owed/release-readiness/t13/222 — SIGHUP does not empty a relay slot that was filled again with an old member list

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-31 — a read of the relay's code, 2026-12-27

## The gap
`docs/architecture/invariants.md` (H3, the second honest limit) and `docs/future/0058` describe a known, accepted
case: a mesh is revoking a device while its machines are offline, the hosted relay has pruned its slot, and the
revoked device fills the slot again with the older list. Machines added later are then refused until a machine that
both lists name comes back with the newer one, or somebody steps in. Both texts name SIGHUP as the way out.

By reading, SIGHUP does not end that case. It re-reads the relay's own boot list and clears the epoch floors; a slot
that is filled stays as it is, with the older list in it, and is not warming. So the later machines stay refused. A
restart empties every slot but the relay operator's own, which is filled from the boot file. So the race starts anew:
the first machine that comes back with a list naming it fills the slot, and that can be the revoked device again
(`owed/release-readiness/t13/48`). The test covers a slot that is empty again, not one that is filled. Nothing was
run.

## Bounds
Only the case that the two texts describe already. A machine that holds the newer list still refuses the revoked device. A machine
that both lists name and that holds the newer one ends it when it comes back, before or after the slot was filled
(`future/0058`), unless its certificate in the older list has lapsed by then (`owed/release-readiness/t8/20`). So it
needs a list that also adds a machine, and no such older machine online. A relay's snapshot door would take the list
from the added machine too, but it is off by default, and no relay runs it before its security review
(`owed/release-readiness/t8/20`).

## Candidate fix
First a test: a slot filled again with the older list, SIGHUP, then a machine that only the newer list names. Then:
the two texts say what SIGHUP and a restart do and do not do, or SIGHUP also drops a slot whose list came from a
member, so that a new one starts empty and warms. The second drops what other meshes hold in memory until their
machines send their lists again.

Three places in `crates/proxenos-agora/src/` make the same claim as the two texts and change with them: the comment on
`SlotRegistry::clear_epoch_floors` and the test `sighup_clears_the_epoch_floors_and_unstrands_the_slot`, by its name
and its comment, in `slots.rs`, and the comment in the SIGHUP arm of `lib.rs`.

Three more comments in `slots.rs` say that only a restart resets the floors: the head of the file, the one on installing
a list, and the one on the field `epoch_floors`. SIGHUP does it too, so they change as well.
