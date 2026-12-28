# future/0237 — Should the container tier be opt-in on Linux?

> **Status:** Resolved
> **Kind:** design-input
> **Blocking:** Nothing yet — the operator's question from the UX PRD's design
> window (docs/prds/release-readiness/ux.md, D4, 2026-10-13): "Should
> container be restricted to CI or an opt in and remove the kind completely?
> Bigger decision but 'can't run a small VM' is a small user base." The UX
> half is settled there (the Kind column is removed everywhere; a Linux
> container sandbox carries a warn glyph). The daemon half — the Linux default
> tier, what a KVM-less host does, the seeded variants' pins — is T7
> linux-parity's or an ADR session's, and changes a CLAUDE.md checklist line
> (operator's words).
> **Trigger:** decide before T7 linux-parity batch (d) dispatches (operator
> ruling, 2026-10-13 morning), through its planning or ADR session revisiting
> ADR 0008 / the tier floor. Not a prerequisite for T4; the default itself
> remains unruled. A public-release user on a KVM-less host also reopens it.
> **Resolved:** release-readiness/T7f (2026-10-20) — option 2: the Linux container tier is
> opt-in via `[sandbox] allow_container` (default off), builders and the CLI default to the
> virtualized tier; [ADR 0038](../decisions/0038-linux-container-tier-is-opt-in.md). See the
> close at the end.
> **Related:** [ADR 0008](../decisions/0008-rootless-by-default.md)
> (rootless-first container backend),
> [`0141`](0141-a-recipe-launch-asks-for-two-folders.md) (the per-tier
> realization table), `docs/architecture/harness-recipes.md`.

## The facts the decision rests on

- The seeded brokered recipes request the virtualized floor; the two
  operator-registered variants (`recipe register`, `--interactive`) pin the
  container tier on purpose: byzantion/8.3 recorded `--tier container` as
  the remedy on VM-less hosts (`crates/proxenos-recipes/src/defaults.rs`,
  the `seed_tiers_are_vm_floor_and_variants_stay_container` test), and the
  CLAUDE.md checklist states that split.
- The container tier is the only tier on a Linux host without `/dev/kvm` or
  the Firecracker binary (README "Building from source"): CI runners, VPSes
  without nested virtualization, laptops with virtualization off. CI's
  `native_linux` suite exercises it.
- Making it opt-in means: a Linux default of virtualized when KVM is
  present; a typed refusal on a KVM-less host pointing at the opt-in (a
  config key — the one sanctioned daemon-behaviour addition is
  `config.toml`, so it would be a key there); the variants' pins revisited;
  docs and the checklist line rewritten.

## Options

1. Status quo: container stays available, the app marks it (the UX PRD's
   D4 glyph), the CLI's `--tier` chooses.
2. Opt-in: `[sandbox].allow_container = true` (name `assumed`) or a
   per-recipe explicit `--tier container`; the default on Linux is
   virtualized; a KVM-less host refuses with a typed error naming the key.
3. CI-only: the container tier compiles behind a cargo feature the release
   build omits; CI keeps it. Removes a backend from released bytes, which is
   a bigger promise than 2.

## release-readiness/T7f (2026-10-20): resolved

Resolved (T7f, 2026-10-20): the Linux container tier is opt-in via `[sandbox] allow_container`
(a bool in `<state_dir>/config.toml`, default off, parsed on every platform, inert off Linux).
Without it a `Native` (or UNSPECIFIED) create refuses `unavailable` at the shared registry door,
after the capability checks, naming the key, the file and `--tier virtualized`; only create is
gated; a container-tier recipe launch refuses the same way before it mints anything. Every
recipe builder and the CLI default to the virtualized tier (option (a): the `recipe register`
and `--interactive` variants re-pinned too). Deviations: none from the operator's rulings
(2026-10-19, 2026-10-20). As ruled, a read-only bind on Linux now needs the key or a read-write
bind (the micro-VM tier refuses read-only binds, `owed/release-readiness/t7/06`). Linux
`--interactive` logs in each launch until harness images land, and so does a new Windows
`--interactive` or app recipe on the default tier (ADR 0038's accepted cost). Pinned by
`a_native_create_refuses_typed_without_the_opt_in` and
`the_registry_gates_native_create_on_the_opt_in` (red with the gate call spliced out, odin) and
the daemon e2e `sandbox_management_through_ipc` (its keyless leg; red with the refusal moved
before the capability check, odin), and
`a_container_recipe_without_the_opt_in_refuses_before_any_mint` (red with the launch's gate
result discarded, odin). Record `results/T7f.jsonl`; the decision is
[ADR 0038](../decisions/0038-linux-container-tier-is-opt-in.md) (Proposed until ratified).

**2026-12-27:** the micro-VM tier serves a read-only bind now (`owed/release-readiness/t7/06`), so none
has to be made writable; the container tier and its key are gone
([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)).
