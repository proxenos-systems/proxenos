# future/0268 — Key per-sandbox names by a stable recipe id, not the recipe name

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Resolved:** release-readiness/T13 (2026-12-28) — #691 built option A: a recipe
> keeps its id, the harness folder follows the id, and `recipe.updated` records
> what an edit changed. The virtualized-only mark is not built, because a virtual
> machine is the only kind of sandbox that starts (ADR 0039); it is a condition for
> any second kind (§Scope added 2026-10-18). The wipe is no longer a condition
> (§The decision). Five runs, each with one part broken on purpose, show that the tests
> catch it: an edit keeps the id, and one made from an old copy is refused
> (`20261228-082016Z-61041-000000`); the audit entry says what changed
> (`20261228-082041Z-76134-000000`); the folder follows the id
> (`20261228-082056Z-86397-000000`, a macOS test); a launch shares no other recipe's
> folder (`20261228-082109Z-98112-000000`); an unknown kind is refused
> (`20261228-082119Z-9416-000000`).
> **Blocking:** Nothing since it was resolved. Before that: **Gate RELEASE** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted 2026-10-18
> by the operator; track T13, the recipe identity batch).
> **First flagged:** the operator, 2026-10-14, while ruling on gortyn/8.3's
> narrowed review (#648, finding N6); filed by the release-readiness
> coordinator.
> **Owner:** founder
> **Related:** `future/0141` (the ruled name-keyed harness folder, contract
> B), `future/0142` (its option 4, a stable recipe id, shipped with this item's
> build of 2026-10-19),
> `future/0250`, `future/0251`, `docs/prds/release-readiness/ux.md` D6,
> `docs/architecture/harness-recipes.md`.

## The decision (operator, 2026-10-14)

Everything that names an OS object per sandbox or per harness keys off the
recipe id bound to that sandbox, never the recipe name. The preferred shape is
option A below. It stays open to design changes and improvements from a
deeper review before the build.

The current design stays until then. **No backward support:** at the switch,
every recipe and sandbox on every seat, dev, test and prod, is wiped and
re-registered. No migration, no dual-read.

*Changed 2026-12-28 (operator): the wipe is no longer a condition. Nothing had been
released, so no user holds an old recipe, and proxd does not depend on it: an old
recipe that asks for a container is listed, does not launch, and can be removed.
There is still no migration and no dual-read.*

## What is keyed by name today (read at `origin/main` `ff4206e4`)

- **The managed harness folder, `<collection>/<recipe name>/harness`, is the
  only OS object derived from a recipe name.**
  - The daemon half is `crates/proxenos-recipes/src/harness_folder.rs`. Its
    `segment()` guard refuses any name outside `[A-Za-z0-9._-]`, `.`, `..`, a
    trailing dot, an over-long name, and Windows device stems. The kernel
    half, `crates/proxenos-kernel/src/harness_folder.rs`, adds a case-sibling
    check against every registered name and every folder on disk.
  - The app half, `app/src-tauri/src/harness_home.rs`, re-implements the same
    rule rather than calling the daemon's. Its case folding is wider than
    ASCII.
- **Every other per-sandbox OS name already comes from a generated id:**
  - Linux: bundle and state dirs, the control-socket dir and its sockets,
    and cgroups use the sandbox UUID.
  - Firecracker: its socket dirs and slices use the sandbox UUID.
  - Windows: the serial pipe is `proxenos-com0-{vm GUID}`.
  - The host pipes are fixed names.
  - The sandbox display name (`<recipe name>-<id prefix>`) and the app's
    remembered workspace are labels and app state, not OS names.

The folder is name-keyed on purpose. Every save is remove-then-register and
mints a new `RecipeId` (`future/0142`), so a folder keyed by id would be
orphaned by each save, losing the harness's sign-in and settings.
*Since the build of 2026-10-19 a save keeps the recipe's id.*

## Scope added 2026-10-18 (operator, via the release-readiness coordinator)

- **The audit trail says what changed.** Today `recipe.registered` carries
  only the id, name and version, and an edit is a `recipe.removed` plus a
  `recipe.registered` under a new id, so a loosening edit (say, the
  isolation tier lowered) reads like any other. With a stable id a save is
  one event: the coordinator's proposed shape is a new append-only
  `recipe.updated` kind with the prior and new `recipe_content_hash`, the
  changed field names, and old and new values for the security-relevant
  fields, plus `recipe_content_hash` on `recipe.registered` and
  `recipe.launched`. The exact shape is for the design review and the
  operator's words (a new kind moves the CI-checked registered-kind count).
- **A virtualized-only mark.** Launch is already pinned to a recipe's
  declared tier (the lifecycle grant is scoped to exactly that tier), so a
  downgrade can only come from editing the recipe. Once set, the mark
  refuses an update that lowers the tier unless a separate, audited step
  clears it, one the app cannot take silently. It guards against accidents
  and a careless or compromised composer, not against a same-user attacker.
  *Changed 2026-12-28 (operator): not built. The operator had chosen a list for it on
  2026-10-19: a recipe names the kinds of sandbox it allows, and an empty list means
  any. An edit that adds a kind to a list, or empties it, is a step of its own that
  changes nothing else. Since ADR 0039 a virtual machine is the only kind that
  starts, so such a list would guard nothing. Before a second kind of sandbox ships,
  a recipe must be able to name the kinds it allows.*

## Option A, the preferred shape: a stable recipe id, the content hash as the revision

- A recipe keeps one `RecipeId` for its life. A save updates it in place,
  which closes `future/0142`'s option 4. The id is still server-minted.
- The revision identity is `recipe_content_hash`, which every launch already
  records in `recipe.launched`.
- The harness folder, and anything later added per sandbox or per harness,
  derives from the `RecipeId`. A UUID's text needs no name guard and no case
  check, and a rename no longer moves anything.
- What it retires: the name `segment()` guard, the case-sibling checks, the
  app's second copy of the rule, and the rename-adopts-the-old-folder
  contract of `future/0141` B.

## Option B, rejected for now: the id changes per save

Every recipe edit would start a fresh harness folder and a fresh sign-in. It
is the simplest and fully immutable, but the cost lands on every edit.

## Open for the design review

- What a stable id means for the approval sheet's lookup by content hash and
  for `recipe.launched` attribution. The id and the hash are both recorded,
  and their roles should be stated.
- Whether a disabled recipe keeps its folder and its id.
- How `future/0250`'s cross-daemon lease keys change once the folder key is
  an id.
- The wipe procedure per seat: what is deleted, in what order, and how a
  seat proves it is clean.

*Answered 2026-10-19: the approval sheet looks a recipe up by its id and says when it
was edited since the launch; the id names the recipe, the content hash names its
revision. A disabled recipe keeps its folder and its id. The lease of `future/0250`
would lie in the recipe's folder, which the id names. The last point went with the
wipe (2026-12-28).*

*The tests of the five runs (2026-12-28), in the order of the head, each failing as predicted:
`an_update_keeps_the_id_and_records_the_diff` and `a_stale_load_is_refused_with_no_write` (0 of 2
passed); the first of them again (0 of 1); `an_omitted_harness_path_binds_the_managed_folder`
(0 of 1); `a_launch_refuses_any_role_inside_or_containing_the_collection` (0 of 1);
`a_stored_recipe_whose_kind_does_not_exist_hides_no_other` and
`a_recipe_whose_kind_does_not_exist_refuses_before_any_mint` (0 of 2).*
