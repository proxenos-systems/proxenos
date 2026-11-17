# owed/release-readiness/t13/32 — the mesh-shape rule still judges the whole policy at a recipe update

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a new user: a write that adds a malformed `.mesh` row is
> refused, so only a recipe stored before gortyn/5.1 can hold one, and the 2026-10-29 census found
> none. What stays open is the operator's align-or-record ruling on the write doors
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — #787's delta review (run 41011838001, finding 5), filed owed by the arbiter's ruling (rr-egress-hardening-20); number claimed from proxenos-cf

## The gap

future/0158 (#787) changed the recipe store's update door so the ADDRESS
rule judges only the destinations an update adds or changes
(`NetworkPolicy::check_write_addresses_beside`): a legacy row the update
leaves unchanged is kept, still lists, and is refused at dial. The
fleet-seat SHAPE rule at the same door (`check_mesh_shape`,
`crates/proxenos-recipes/src/store.rs` `update_recipe`) still judges the
whole policy. So a recipe stored before gortyn/5.1 with a malformed `.mesh`
row (`*.mesh`, a 32-hex seat label) refuses every in-place edit, including
`recipe allow-private` on another row and an app save of an unrelated field,
until the row is removed in the app.

## Bounds

- No authority bypass: a policy carrying a malformed `.mesh` row is already
  refused at use (row 5 fails every `.mesh` CONNECT of that policy closed,
  P5-2a), and a write that adds one is refused.
- What is wrong is only editability: the two write-door rules now treat a
  legacy row differently on update.
- The 2026-10-29 G6 census (thor, odin-dev) found no `.mesh` rows.

## What closing it needs

The operator's ruling on the P5-1a writer-door semantic: align the shape
rule's update door with the address rule's added-or-changed judgment (one
mechanism), or record why the two differ. Aligning it changes a gortyn/5.1
close-text door, so it is the operator's to pick.

## Update (2026-11-03, the #786 review's F10)

The same split now exists at `AttenuateCapability`, the third write door.
F10 (`release-readiness/main-findings-786`) moved that door's ADDRESS rule to
the added-or-changed judgment beside the parent
(`kernel/src/dispatch/capabilities.rs` `check_grant_write_rules`, the
recipe-update rule, the operator's route ruling rr-main-findings-1). The
SHAPE rule there still judges the whole child, so a child of a legacy
malformed `.mesh` parent that carries the row through unchanged is still
refused. Aligning the shape rule at both doors remains this item's operator
question; the attenuate door is one more place it applies.
