# future/0015 — Recipe base-image layering and operator-supplied userland

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking v1.0; v1.0/phase-4 ships option A (Node in the
> base image). Build-time harness layer (§1, v1.x) once a non-harness sandbox
> population emerges or the 200 MB base ceiling strains;
> recipe-time/operator-supplied userland composition (§2, v2+).
> **Note:** Refinements recorded; no code in v1.0. Not blocking — v1.0/phase-4
> ships option **A** (Node in the base image; see
> [`prds/v1.0/phase-4-design-notes.md`](../prds/v1.0/phase-4-design-notes.md)
> decision 4). Both sections below are post-v1.0 evolutions whose costs are
> recorded so the v1 choice stays a conscious one.
> **First flagged:** 2026-06-08, during v1.0/phase-4 (harness recipes) design.
> **Owner:** founder
> **Related:** [`prds/v1.0/phase-4-harness-recipes.md`](../prds/v1.0/phase-4-harness-recipes.md), [`prds/v1.0/phase-4-design-notes.md`](../prds/v1.0/phase-4-design-notes.md), `assets/firecracker-guest/Containerfile`, `assets/macos-guest/Containerfile`.

Phase-4 puts Node.js in the base image (option A) because all v1.0 first-class harnesses are Node, so harness-sandboxes dominate and per-recipe scoping would save little while adding composition machinery. Two refinements remain on the table for when that calculus changes; they share a root (Node — and harness binaries generally — are large, and baking them into every sandbox is wasteful once non-harness sandboxes matter or operator-supplied userland is wanted).

The decision rule for revisiting: **A holds while harness-sandboxes dominate.** When a meaningful population of non-harness sandboxes emerges (or the base image strains its 200 MB ceiling), B's scoping starts to pay. C is a larger, v2+ capability orthogonal to that.

**2026-12-28.** The Linux container's base image is gone, and every sandbox boots a guest image (ADR 0039). Node lies in the macOS, the Firecracker and the Windows guest. Where this note says "base image", read those three; there is no overlayfs rootfs on Linux any more, so option C means building a disk image on every platform.

---

## §1 — Build-time harness layer (option B, v1.x)

### The gap

Every sandbox carries Node even when its recipe doesn't need it. Wasteful once non-harness sandboxes are common.

### The shape

A second digest-pinned image — a lean base plus Node (and possibly the harness pre-baked) — that Node-recipes opt into via a `base_image` selector on the recipe; the lean base serves everything else. Patching stays on the project's existing base-image digest-bump cadence (one maintainer, one cadence — this is the property that distinguishes B from C). Two image sets cross-backend instead of one (overlayfs-mounted rootfs on Linux; a second guest disk/image on macOS AVF).

### Bonus payoff

If the harness binary itself is pre-baked into this layer, the per-launch `npm install -g` cold-start that v1's Claude Code recipe pays (its `setup_command`) disappears — provisioning becomes mount-and-run instead of install-on-every-launch.

### A second payoff: no install beside a live credential (2026-09-25)

The `claude-code-subscription` dev sandbox keeps a subscription token in its
harness folder, and the setup's `npm install -g` reruns on every launch beside
it. `--ignore-scripts` cannot remove the exposure: Claude Code's own postinstall
places its native binary (`harness-recipes.md` §`claude-code-subscription`). The
recipe follows the lagging `stable` npm tag instead. A pre-baked harness would install at build time,
away from any token.

### What "addressed" looks like

- A `base_image` selector on `HarnessRecipe` (additive; defaults to the lean base).
- A second pinned image (lean + Node [+ harness]) built by the same `build.sh`/digest discipline.
- `recipe_launch` mounts the selected base.
- No change to the recipe network policy contract (the registry permit for `setup_command` becomes unnecessary when the harness is pre-baked, but a recipe may still declare it).

---

## §2 — Recipe-time / operator-supplied userland composition (option C, v2+)

### The gap

B still ships *fixed* images. An operator who wants arbitrary userland in a harness sandbox (beyond apt-at-runtime) has no first-class way to compose it.

### Why it is deliberately NOT the near-term answer

It is tempting because it seems to reduce patching pain — but it **inverts** the ownership that makes patching tractable. In A/B the project owns Node's patch cadence via the base-image digest bump (update the daemon → patched Node). In C, the operator's machine builds a layer from whatever apt/npm serves *at recipe-create time*, so the operator owns each layer's freshness and layers go stale with no rebuild trigger. C therefore makes the patch story worse, not better. It also breaks the reproducibility-pinning the base image maintains (recipe-time package resolution isn't reproducible), and it does not map to macOS AVF, where the guest is a VM disk image, not an overlayfs target — "compose a layer at recipe-create" on the Mac side means building disk images in/for a VM, the hardest version of this.

### The shape (if ever built)

A daemon-side (or daemon-adjacent) build pipeline that composes a per-recipe image from the lean base + an operator-declared layer spec at recipe registration, with: a reproducibility story for recipe-time package resolution, an explicit patch/rebuild-trigger cadence the operator owns, and an AVF disk-composition path distinct from the Linux overlayfs path.

### What "addressed" looks like

- A recipe-level layer spec + a daemon build pipeline.
- Reproducible recipe-time composition (pinned package resolution).
- A rebuild/patch-cadence mechanism so composed layers don't silently rot.
- Cross-backend composition (Linux overlay + AVF disk image).

This is a v2+ capability that likely lands alongside the broader "daemon owns more of the substrate" era (cf. the managed-backend / orchestrator work in [`future/0014`](./0014-pool-observability-and-orchestrated-multiplexing.md) §2 and the component-host era in [`future/0017`](./0017-wasm-component-host.md)) — all three are the daemon taking on build/lifecycle responsibility it deliberately avoids in v1.
