# future/0237 — Should the container tier be opt-in on Linux?

> **Status:** Open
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
