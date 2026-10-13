# future/0141 — A recipe launch asks for two folders

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** **Track ux-desktop (T4)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Launching a
> seeded Claude Code recipe on the container tier or on macOS AVF takes TWO host
> folders every time — the `workspace` the harness works on and the `harness`
> folder that becomes its `HOME` — and the app's Recipes pane forgets both
> between launches (`launchPaths` resets per launch dialog). The two usually sit
> next to each other, so picking both is repetitive, and the operator has
> already tried to remove the second one once. The earlier single-folder change
> (byzantion/9.5 and 9.10) covered only the Linux Firecracker and Windows HCS
> tiers, which is why the container tier looked like a regression when the
> gortyn/4.6 Checkpoint driver hit the refusal (fixed in the tool, `e63e1df6`).
> This item is the input for PLANNING the single-folder launch; it chooses
> nothing.
> **Note:** Ruled 2026-10-12 (the UX PRD, docs/prds/release-readiness/ux.md,
> D6): option A+ (one remembered workspace, app-supplied harness home) lands
> in the T4 "panes" build; B is designed in the UX PRD §Alternatives with its
> FOUR decisions open (placement; delete semantics; per-sandbox exclusivity;
> the harness bind on the Firecracker/HCS tiers); C and D recorded.
> **Trigger:** the next app-side work on the Recipes pane or on
> `recipe launch`; or a plan whose operator flow launches recipes often (the
> dogfood loop, a new seeded harness).
> **Related:** [ADR 0026](../decisions/0026-writable-host-mounts-across-vm-tiers.md)
> (decision 6: the per-role realization seam),
> [future/0015](0015-recipe-base-image-layering.md) (a pre-baked harness layer
> removes the per-launch reinstall),
> [future/0049](0049-firecracker-host-shares.md),
> `docs/architecture/harness-recipes.md` §Mount realization.

## What the operator meets today

The kernel decides each role's realization in ONE place,
`launch_realization` (`crates/proxenos-kernel/src/recipe_launch.rs`):

| Tier | `workspace` | `harness` |
|---|---|---|
| Linux Firecracker (`NativeVm`) | optional — shared if given, VM scratch if not | always VM scratch; a supplied path is REFUSED |
| Windows HCS (`NativeVm`) | same as Firecracker (byzantion/9.10) | same as Firecracker |
| Linux container (`Native`) | required | required |
| Windows HCS (`Native`) | required | required |
| macOS AVF (`Native` or `NativeVm`) | required | required |

The requested kind matters: Windows `Native` and `NativeVm` dispatch to
the same HCS backend, but only `NativeVm` takes the scratch branch in
`launch_realization`. Backend names alone cannot drive this table.

A missing required path is refused as `bad_request` "no host path supplied
for a mount role the recipe uses" (`crates/proxenos-recipes/src/launch.rs`).
The rule is stated as deliberate policy in `harness-recipes.md`: off the VM
floor "the supply is all-or-nothing … which keeps 'I forgot the second
folder' from silently becoming a half-scratch sandbox."

The harness folder is not idle weight: the seeds set `HOME=/harness`, so npm's
cache, the installed CLI (`/harness/.npm-global`) and the harness's own
config land there and PERSIST between launches on the binding tiers. The
subscription mount pattern depends on that persistence — Claude Code's own
login state lives in its `HOME` (`harness-recipes.md`
§`claude-code-subscription`).

## Drift found while tracing (fix with whichever option lands)

The app and the CLI each restate the realization rule instead of asking for
it, and neither caught up with byzantion/9.10:

- The Recipes pane's `vmTier` (`app/src/lib/panes/RecipesPane.svelte`) is
  `hostPlatform === "linux" && kind_requested === "native_vm"`. On Windows it
  is false, so the pane requires a harness folder that the daemon then
  refuses for a VM-floor recipe ("host path supplied for a mount role
  realized as guest tmpfs scratch"). Read from the code, NOT reproduced on
  mjolnir.
- `recipe launch`'s help (`crates/proxenos-test-client/src/cli.rs`) names
  only the Linux exception.
- The app-core launch comment (`app/src-tauri/src/recipes.rs:574-580`)
  also restates an older rule (all Linux VM roles scratch; supplied paths
  refused). The mount API comment in `proxenos-recipes/src/launch.rs` and
  the kernel's symlink rationale predate ADR 0027. These are additional
  prose mirrors, not additional executable deciders. T4 makes no daemon
  behavior change; B owns alignment of the daemon realization comments.

A plan should make the surfaces derive the rule rather than mirror it (for
example, have the daemon report each role's realization for a given recipe
and tier before the launch), so a later tier change cannot leave them behind
again.

## Options to plan, smallest first

- **A. Remember the folders.** The pane pre-fills the last workspace and
  harness folders per recipe. It is app-local state only: the recipe row never
  stores host paths (the concept model's rule), and the daemon's `config.toml`
  write surface is key-scoped and enumerated, so this cannot live there. It
  removes the repetition but still shows two pickers on first use.
- **B. A managed harness home.** An omitted `harness` on a binding tier gets
  a Proxenos-created per-recipe folder that persists — one folder to pick and
  persistence kept. To settle: where it lives on each platform (NOT under the
  state or runtime directory, whose binds warn under N12); what `recipe
  delete` does with it; two concurrent launches of one recipe sharing a
  `HOME`; per-user placement.
- **C. Omitted means scratch, everywhere.** Extend the Firecracker/HCS shape to
  the container tier (an OCI tmpfs) and AVF (its guest-tmpfs tokens). One
  folder and one rule across tiers, but the harness state is per-launch:
  the few-second reinstall returns (future/0015 removes it), and a
  subscription login would need the folder supplied explicitly. It revises
  the all-or-nothing rule, so it amends ADR 0026 decision 6.
- **D. Derive it from the workspace.** Default the harness folder to a
  sibling of, or a directory inside, the workspace. A child directory puts
  `HOME` — caches, config, a login — inside the project tree, where git and
  the workspace mount both see it; a sibling needs naming rules and
  permission to create next to the project.

**Added 2026-10-13 (the UX PRD's design window, D6):** the app no longer
shows a harness picker at all — the app core supplies
`~/.proxenos/recipes/<recipe>/harness` where the tier binds it (created on first
launch; the `recipes/` level avoids the selfhost namespace; this is outside
the default state/runtime dirs, though custom paths can still overlap), and the
CLI's explicit mount path is the override. B gains a fourth open decision:
whether the harness role should also bind for Linux/Windows `NativeVm`
recipes (today those requests always use VM scratch, so the harness home
and subscription login do not persist). Windows `Native` already binds.
B is tentatively a parallel wave-3 item; the operator accepted the Hermes
race during the app-core stopgap (2026-10-13 morning). Matching directory
layout alone does not settle the client transition from explicit paths to
daemon management; B must specify both landing orders.

## Decisions the plan needs from the operator

1. The default for an omitted harness folder: persistent (B) or per-launch
   (C).
2. If persistent, where Proxenos keeps it and when it is removed.
3. Whether the "all-or-nothing" rule in `harness-recipes.md` and ADR 0026
   decision 6 is revised (B and C both revise it; A and D do not).

**Operator direction, 2026-09-24** (raised during the Hermes demo, whose
recipe keeps its install and its memory in the harness folder): the harness
folder should be managed by proxd, not be an everyday user-facing choice, with
advanced CLI commands or an explicit override for those who need to manage it.
That leans decision 1 to **B**, persistent and proxd-managed, with the explicit
folder kept as the override. Decisions 2 and 3 stay open, and the plan still
settles B's open questions above.

**Concurrent launches sharing a harness folder race, seen live (Hermes demo,
2026-09-24).** Two `hermes` sandboxes on one harness folder — an operator's
app session and the demo's scripted beats — shared Hermes's
`$HERMES_HOME/config.yaml`. A burst of `hermes config set/unset` in one made
the other report "Your settings file … has a formatting error … No such file
or directory" and save a "corrupt" copy byte-identical to the good one: Hermes
writes its config non-atomically across processes. This answers B's open
question about two concurrent launches of one recipe sharing a `HOME`: they
must not, silently. A managed harness folder should be per-sandbox-exclusive
(a lock at launch, refusing or queueing the second), or per-launch copies of a
shared install.

**Every app launch, measured (hermes-daily S4, 2026-10-04).** Each of S4's
app launches asked for both folders again, both under a hidden
`~/.proxenos/hermes-fn/`. The operator: "it doesn't remember them and it's
super annoying" (`docs/prds/gortyn/results/hermes-daily.md` §S4, gaps).
Option A alone would have removed it.
