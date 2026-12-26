# future/0142 — Recipe authoring is split between the CLI and the app, and each save discards what the other set

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2), in the track ux-desktop (T4) of
> the release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06). What is left is option 2 on the command line: `recipe register` cannot set
> setup, entrypoint, `extra_env`, limits or HTTPS hosts. Since `future/0268`'s build
> (2026-10-19) a save keeps the recipe's id, and a save that is stale or dropped a field it does
> not know is refused. Removing a recipe and registering it again on the command line still starts
> from the command line's fields only. As filed: building any
> non-seeded recipe takes both surfaces — the CLI for Ssh destinations,
> signing approval and tier controls; the app for setup, entrypoint,
> `extra_env`, limits and HTTPS hosts — and each surface saves by re-registering
> the whole descriptor from its own view. A CLI re-register drops the app's
> edits; an app older than a field drops that field on save (app 0.24.1 silently
> set `agent_brokering = false`). Every app save also mints a new recipe id.
> **Note:** Ruled 2026-10-12 (the UX PRD, docs/prds/release-readiness/ux.md,
> W-A, final 2026-10-13): the cheapest plus option C — the app's editor gains
> the CLI-only fields and says beside Save that a save re-registers under a
> new id; `recipe get` prints the full descriptor; and the app REFUSES to save
> while its version differs from the daemon's (exact equality, compared in
> the app core from Ping's `daemon_version`; absent or empty = refuse), since a
> mismatch in either direction silently drops fields. No IPC body. Options 1
> and 4 stayed this note's remaining fix, not a release gate, until
> `future/0268`'s build of 2026-10-19: it shipped 4, and it refuses the save that
> option 1 was meant to preserve. C guards the save moment only: a stored row that predates a
> daemon field is still read with the field's default (no migration — a
> repair path is permanent mechanism). Option 5 below is recorded, not
> chosen.
> **Trigger:** the next recipe-authoring work in the app or CLI, or the
> first operator-authored recipe that loses a field in the wild.
> **Related:** [future/0141](0141-a-recipe-launch-asks-for-two-folders.md),
> [future/0015](0015-recipe-base-image-layering.md),
> `docs/architecture/harness-recipes.md` §The IPC surface and the CLI.

## What the operator meets

Found building the Hermes probe and demo recipes (2026-09-24, S1–S3):

- **The CLI** (`recipe register`) takes `--name --harness --base-url --model
  --credential --interactive --tier --agent-brokering --agent-forward --ssh`.
  It has no flags for setup, entrypoint, `extra_env`, limits or HTTPS hosts,
  and it always builds from a built-in harness.
- **The app's editor** edits flavor, HTTPS hosts (443 only), `extra_env`,
  setup and entrypoint (split at spaces; a command with a space inside an
  argument is shown and kept, or cleared, not edited) and limits. It
  cannot add Ssh rows; it preserves rows the CLI added. Its limits are fixed
  lists: memory 1–64 GiB in powers of two, 1/2/4/8/16 cores, up to 24 h.
- **Saving is remove-then-register** from the saver's own view of the
  descriptor. So:
  - a CLI re-register discards every app edit (the recon's standing warning);
  - an app built before a field existed drops it on save — the installed
    0.24.1 app dropped `agent_brokering` (it predates `c5c6c917`) and would
    drop `agent_forward_target` (`707e3d7d`);
  - every save is a new recipe id, so an id recorded in a session is stale
    after the next save (S2's `hermes-probe` was `b00f1957`, not the recorded
    `35ce6a09`).
- `recipe register` and `recipe get` print JSON that omits `extra_env` and
  `limits`, so the operator cannot read back what the app set.

Seen again building the subscription dev sandbox (2026-09-25):

- **The app's Recipes pane does not reload on its own.** After a CLI remove and
  re-register under the same name, the editor still showed the removed recipe.
  Its save failed `not_found` at the remove step and registered nothing — safe,
  but only because the stale id was gone. The auto-refresh setting ticks the
  pane's clock only; the list reloads on connect, on the pane's own actions, or
  on **Refresh**.
- Each app save minted a new id again (three saves, three ids in one session).

The working order today is CLI first, app second, and never re-register
after an app edit (`harness-recipes.md` §`claude-code-subscription`).

## Anchor correction and guard coverage (2026-10-13)

The historical observations above describe the older app. At the PRD anchor
`e0aaeea6`, model, credentials, brokering and forwarding already have editor
controls (`RecipesPane.svelte:1060-1135,1298`). The remaining CLI-only
controls include SSH destinations, requested isolation and `agent_approval`;
new app recipes default to `native` and `deny` without controls for either.
The current model control also supersedes the historical model-only-through-CLI
observation below. T4 keeps existing controls and adds these missing ones.

The exact-version guard belongs on every app descriptor write, including
`recipe_set_enabled` (`recipes.rs:493-508`), which replaces the whole row.
An editor loaded before a reconnect/switch must be reloaded before saving;
equal versions on the new connection do not validate the old snapshot.
None, empty, older, newer and equal versions discriminate the guard, and
refusal must precede remove/register on both mutation doors. The guard does
not repair newer stored rows read by a downgraded daemon, fields lost earlier,
or same-version builds with different schemas. CLI writers remain outside
this app guard. Options 1 + 4 remain the preserving-update work; option 5 is
only recorded.

## Options and remaining work

1. **An update RPC that preserves unknown fields**: the app edits the stored
   descriptor, not its own form's projection of it. Removes the version-skew
   loss at the root; needs a new IPC body (append-only tag).
2. **One authoring surface**: give the CLI the app's fields (or the app the
   CLI's), so neither is required. Removes the order dependence, not the skew.
3. **A recipe file**: register from a declarative file the operator keeps in
   version control; both surfaces become viewers. Pairs with future/0103's
   devcontainer input.
4. **Stable ids across saves**: an in-place update rather than
   remove-then-register, so sessions and scripts keep a valid id.

5. **Stamp the daemon version on the row at save** (a new stored field,
   permanent): lets the app say "last saved by 0.28.0" and name the fields
   added since, so an operator reviews them instead of trusting defaults.
   Pairs with option C's guard; cheap, but a store and wire addition.

`recipe get` printing the full descriptor is a small fix that stands on its
own.

## Daily use: nine ids in five sessions (hermes-daily, 2026-09-29 to 10-04)

The `hermes-fn` recipe was registered once from the CLI and then changed
only in the app, because the CLI has no flag for any of what changed: CPU
and memory, the egress list (Rust hosts, then `mcp.exa.ai`), `extra_env`
(`TMPDIR=/run`, `LANG=C.UTF-8`) and `wall_time` (4 h, 12 h, 15 min). Each
save minted a new id, eight after the CLI's `e90e6954`: `d827b3bd` →
`9e129255` → `afc2365e` → `3db0edc0` → `c3417947` → `b814556b`, `6623dc6a`
and `19a14cfb`
(`docs/prds/gortyn/results/hermes-daily.md`, the Recipe line of each
session).
- **The recorded state was wrong once.** S2's handoff recorded `d827b3bd`
  at 32 GiB; a sandbox launched from it got `memory_bytes` 4294967296, and
  only the CPU had changed (§S1b). `recipe get` would have caught it if it
  printed `limits`.
- **The model is fixed at registration too.** The CLI's `--model` is the
  only way to set it, so moving the recipe to another model means a CLI
  re-register, which drops every app edit above. Not exercised; read from
  the surfaces.
