# owed/release-readiness/t13/192 — removing a host group drops a row's private-address opt-in

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-22 — #1024's first review (the recipe editor's private-address box, t13/27); number reserved for the lane

## The gap

In the recipe editor, a click on a full host group removes the group's own rows, one with the Private address box on
included (`with_group_removed`, `app/src-tauri/src/recipes.rs`). A second click adds the group again, and that row comes
back with the box off. Nothing tells the user that the setting is gone. The next launch then refuses the host as
`destination_address_private`.

## Bounds

- It errs toward refusing: no sandbox gains access by it.
- It needs the box on for a host of the catalog, which is a public name. That is a rare case, such as a mirror of it on
  the user's own network.
- The refusal names the recipe editor, so the user can turn the box on again.

## Candidate fix

Unverified, either one:

- Say it when the click removes such a row.
- Or keep such a row when the group is removed. The group then still reads as partly allowed, and
  `a_group_row_with_the_private_opt_in_reads_as_the_same_row` pins the removal, so this one is a change of behaviour.
