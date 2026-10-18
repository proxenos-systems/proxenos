# future/0268 — Key per-sandbox names by a stable recipe id, not the recipe name

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** not blocking; planned as a fast follow to the 2026-10-14
> release-readiness burst, or the first wave whose prerequisites are met.
> **First flagged:** the operator, 2026-10-14, while ruling on gortyn/8.3's
> narrowed review (#648, finding N6); filed by the release-readiness
> coordinator.
> **Owner:** founder
> **Related:** `future/0141` (the ruled name-keyed harness folder, contract
> B), `future/0142` (every save mints a new recipe id; its open option 4),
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
