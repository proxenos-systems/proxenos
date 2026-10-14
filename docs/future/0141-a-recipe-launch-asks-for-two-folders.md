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
> (byzantion/9.5 and 9.10) covered only Linux/Windows `NativeVm` requests,
> which is why the container tier looked like a regression when the
> gortyn/4.6 Checkpoint driver hit the refusal (fixed in the tool, `e63e1df6`).
> This item is the input for PLANNING the single-folder launch; it chooses
> nothing.
> **Note:** Ruled 2026-10-12 (the UX PRD, docs/prds/release-readiness/ux.md,
> D6): option A+ (one remembered workspace, app-supplied harness home) lands
> in the T4 "panes" build. CX-Q01–05 were ruled on 2026-10-13: B's retained,
> name-keyed homes use the placement, lease and adoption contract below.
> B stays outside T4; its Linux/Windows `NativeVm` harness bind is deferred
> to measurement. C and D remain recorded alternatives.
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

Each role's realization is decided in ONE place, `launch_realization`
(`crates/proxenos-recipes/src/launch.rs`), which the kernel's launch and
the desktop app's launch plan both call (#642):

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
  persistence kept. The 2026-10-13 rulings below settle placement,
  retained-home deletion and exclusive ownership. It stays outside the
  default state/runtime directories and remains per OS account today.
- **C. Omitted means scratch, everywhere.** Extend the Linux/Windows
  `NativeVm` scratch shape to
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
`<homes_dir>/<recipe>/harness` where the requested kind/platform binds it:
`~/.proxenos/recipes` on Linux/macOS, `%LOCALAPPDATA%\proxenos-recipes` on
Windows (CX-Q01). Created on first launch, the Unix `recipes/` level avoids
the selfhost namespace; both roots are outside the default state/runtime
dirs, though custom paths can still overlap. The CLI's explicit mount path
is the override. B retains a deferred decision:
whether the harness role should also bind for Linux/Windows `NativeVm`
recipes (today those requests always use VM scratch, so the harness home
and subscription login do not persist). Windows `Native` already binds.
B is tentatively a parallel wave-3 item; the operator accepted the Hermes
race during the app-core stopgap (2026-10-13 morning). Matching directory
layout alone does not settle the client transition from explicit paths to
daemon management; the accepted adoption contract below covers both orders.

## Ruled contract for B (2026-10-13, CX-Q01–05)

These are design requirements for B, not claims about the current daemon.
T4 implements only the app-side path/guard, retained payload and warning
specified in UX D6. No lease, lifecycle operation or new RPC belongs to T4.

- **Placement and identity:** use the T4 roots above; `[recipes].homes_dir`
  denotes the collection itself, with `<name>/harness` below it. Require a
  local, non-replicated filesystem for the managed ownership guarantee.
  Use the portable name guard in D6, including retained-home case collision
  refusal. Exact-name reuse adopts the old payload. `recipe delete` keeps
  the home and its sheet says so; a changed recipe id does not orphan it.
  Never put managed homes inside the actual state/runtime directories.
- **Ownership:** reuse the store's `StateLock` primitive's platform
  semantics (Unix flock; Windows exclusive share mode), with no-follow
  control-file access. Hold a stable lock object and write one durable
  active lease before exposing the payload to a sandbox. The lease names
  the sandbox and enough daemon/backend identity to locate its holder
  across restart or another state directory; a recycled PID is not identity.
  Persist it before bind handoff. A second launch fails promptly naming
  the holder. Clear only on verified release/death or the explicit release
  command, which names the unresolved holder and requires the operator to
  acknowledge possible continued use. An orphaned row or released lock
  never proves death. Unknown recovery remains a conflict, with that
  recovery action, rather than silently sharing or waiting indefinitely.
- **Control namespace:** N12 remains warn-only. At B, a bind exposing the
  collection/recipe parents or their lock/lease files warns, including
  ancestor binds; ordinary payload-only binds do not. Such an explicit
  grant weakens ownership guarantees: a writable guest can replace control
  files, and a warning cannot protect them. No absolute guest-unreachability
  claim survives that grant. Keep the lock object stable through reset,
  purge and recreation; deleting it while another opener holds the old
  inode is not safe. Payload purge need not delete the tiny control shell.
  The N12 invariant line itself is NOT written yet (operator ruling,
  2026-10-13: the design round's draft line in `invariants.md` was
  reverted; normative text is the operator's): B writes it, in the
  operator's words, in the commit that ships the warn hook.
- **No-follow lifecycle:** pin the trusted collection root and use
  directory-relative, no-follow/reparse-safe create/open/adopt, ownership
  checks, lock/lease access, bind handoff, listing, size, reset, restore,
  purge and Reveal. Never parse, execute, recursively chmod or follow a
  sandbox-written link. Count link metadata without traversing its target.
  Reset retains a generation under a portable unique name; restore names
  that generation and never overwrites another payload. All lifecycle
  operations take the same lock/lease checks. Purge's confirmation states
  which generations and size it deletes; it leaves the stable lock shell.
- **Workspace:** B may realize an omitted workspace as scratch on every
  tier after the ADR 0026 d6 amendment. The app requires a chosen folder
  or **Use temporary workspace**. Empty state: **Choose a folder, or use a
  temporary workspace. Files in a temporary workspace are lost when this
  sandbox ends.** T4's binding-tier picker stays required.
- **Adoption:** B recognizes T4's conventional explicit harness path as a
  managed home, after safe ownership/type checks, rather than an unlocked
  override. Its paired app uses the daemon's reported realization/default;
  no new T4 RPC. Test B-before-T4 and T4-before-B, including Windows Native,
  an existing payload, an active holder and a configured collection. A root
  override must not silently strand/reassign an existing conventional home;
  refuse the ambiguous transition with both paths and require an explicit
  migration/adoption choice. Arbitrary external overrides keep their weaker
  warning policy; paths into the managed collection use managed coordination.

T4 must not write metadata, leases, markers or a schema B has to understand;
mutate an existing payload; reset/purge/rename/chmod a home; put host paths
in recipe rows/config; create a home for an undeclared or guest-tmpfs role;
or claim its name-keyed warn line prevents the accepted Hermes race.

### Deferred NativeVm measurement

Keep guest tmpfs for Linux/Windows `NativeVm` until a representative HOME
on 9p/vp9fs has been measured separately on both backends. ADR 0027 removed
the symlink obstacle; it did not measure harness-home performance. Include
cold/warm install and startup, CLI/node_modules and cache IO, config updates,
relative symlinks, atomic replacement/locks, login/session continuity across
sandbox restarts, disk growth and failure/recovery. Control tool versions,
network/cache state and resource limits; compare distributions against
same-guest tmpfs and host-native controls, not one warm npm sample. Verify
correctness and persistence before accepting latency.

0049 §2 supplies measured reference workloads and a VMM-recast trigger,
not an automatic HOME acceptance ceiling: after 9p tuning, build/install
over 120 s with tmpfs under 15 s, or metadata over 10 s AND over 20× native.
The B/VM session must present the actual user wait times and an acceptance
recommendation before changing this realization policy. No Firecracker
queue run is added by this design.

## Original planning questions (answered above where noted)

1. The default for an omitted harness folder: persistent (B) or per-launch
   (C).
2. If persistent, where Proxenos keeps it and when it is removed.
3. Whether the "all-or-nothing" rule in `harness-recipes.md` and ADR 0026
   decision 6 is revised (B and C both revise it; A and D do not).

**Operator direction, 2026-09-24** (raised during the Hermes demo, whose
recipe keeps its install and its memory in the harness folder): the harness
folder should be managed by proxd, not be an everyday user-facing choice, with
advanced CLI commands or an explicit override for those who need to manage it.
That leaned decision 1 to **B**, persistent and proxd-managed, with the
explicit folder kept as the override. The 2026-10-13 contract above now
settles placement/retention and the explicit-workspace decision; B's ADR
amendment and implementation remain later work.

**Concurrent launches sharing a harness folder race, seen live (Hermes demo,
2026-09-24).** Two `hermes` sandboxes on one harness folder — an operator's
app session and the demo's scripted beats — shared Hermes's
`$HERMES_HOME/config.yaml`. A burst of `hermes config set/unset` in one made
the other report "Your settings file … has a formatting error … No such file
or directory" and save a "corrupt" copy byte-identical to the good one: Hermes
writes its config non-atomically across processes. This answers B's open
question about two concurrent launches of one recipe sharing a `HOME`: they
must not, silently. The 2026-10-13 contract chooses a per-home platform lock
and durable lease with prompt refusal of a second launch; the earlier
queue/per-launch-copy alternatives are not the selected design.

**Every app launch, measured (hermes-daily S4, 2026-10-04).** Each of S4's
app launches asked for both folders again, both under a hidden
`~/.proxenos/hermes-fn/`. The operator: "it doesn't remember them and it's
super annoying" (`docs/prds/gortyn/results/hermes-daily.md` §S4, gaps).
Option A alone would have removed it.

## B-lite, as built (2026-10-13)

B shipped narrowed (the operator's ruling: "I am good with the narrowing for
CX-Q03's ownership rule, with the full implementation deferred."). proxd now
supplies the managed harness folder for an omitted harness path on every
binding tier and allows one sandbox per folder per daemon, in memory. The rest
of the ownership contract above (the platform lock, the durable lease, the
lifecycle commands, the cross-daemon and restart guarantees) is deferred to
`future/0250`. The daemon-reported realization (§Drift's "derive, don't
mirror") is deferred too, with its trigger: an app pass commits to reading it,
or a tier change moves the workspace rule. The per-item close text is in the
release-readiness README §Close texts; the folder's behaviour is
`docs/architecture/harness-recipes.md` §The managed harness folder. Option A+
(T4) still owns this item's Open status.
