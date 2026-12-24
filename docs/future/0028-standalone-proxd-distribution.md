# future/0028 — Standalone `proxd` distribution

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking v1.0/v1.x; the seam (installed-then-bundled
> resolution) shipped at v1.0/phase-10, the split (a standalone `proxd` release
> artifact / container image for headless + mesh nodes) is the follow-up.
> Trigger = an operator request to run `proxd` without the app, or the start of
> v2.0 mesh work.
> **Open question (2026-12-23):** who owns a seat whose proxd runs as Windows'
> `LocalSystem`. Until that is designed such a proxd gets no owner
> (rr-first-owner-1, `future/0301`).
> **Note:** A distribution + packaging direction, not a correctness or security
> defect. The *seam* shipped at v1.0/phase-10 and the **Linux half of the split
> shipped 2026-08-21**: CI publishes a standalone `proxd` bundle on demand from
> main (per merge until 2026-10-14) and per tag, and `tools/selfhost/selfhost --from` installs one on a seat
> with no toolchain and no checkout. What remains is the macOS and Windows
> lanes, credential-free on-seat verification, the container image, and the
> headless install story below.
> Recorded at v1.0/phase-10 (the Linux app + AppImage) so the resolution
> precedence already shipped isn't re-derived, and so the mesh-era shape of a
> headless `proxd` is written down while it's fresh.

## Observation

v1.0 ships `proxd` **bundled** inside the distribution artifacts as a
convenience: the macOS DMG carries it as a Tauri `externalBin` sidecar
(`Contents/MacOS/proxd`), and the Linux AppImage carries it at
`usr/bin/proxd`. The control-plane app installs and manages that bundled daemon
(a macOS LaunchAgent / a Linux systemd user service) so a single download "just
runs."

But the app is, and has always been, a **pure IPC client** of `proxd` (socket
discovery over the state-dir `socket-path` file; no in-process link; Principle
17). Bundling is therefore a convenience, never a dependency — which means
`proxd` can later be distributed and run entirely on its own, with no change to
the app, for two converging reasons the owner has flagged:

1. **Operator preference** — some deployments want to install/manage `proxd`
   themselves (a system package, their own container image, their own unit) and
   point the app (or just the `proxenos` CLI) at it.
2. **Headless / mesh nodes** — the v2.0 mesh era is fleets of `proxd` instances
   on hosts with no GUI at all. A headless `proxd` release artifact is the
   natural precursor: a mesh node is exactly "a standalone `proxd` with no app."

## The seam already in place (v1.0/phase-10)

The split is kept clean *by construction* so it's a follow-up, not a
rearchitecture:

- **Resolution precedence is installed-then-bundled** (decision 2/3, shipped):
  `systemd.rs::resolve_proxd()` resolves `PROXENOS_PROXD` → a `proxd` on `PATH`
  → a known location (`/usr/local/bin`, `/usr/bin`) → the bundled copy. A
  separately-distributed `proxd` that lands on `PATH` is picked up with **no app
  change**, and is marked non-bundled so the app defers to it. (macOS resolves
  the bundled sidecar only today; the same precedence generalizes there when a
  standalone macOS `proxd` exists.)
- **The app never depends on bundling.** An externally-provided `proxd` (any
  install method) works identically; `launch_agent_status().available` becomes
  true off the resolved binary, not only the bundled one.
- **Lifecycle is not exclusively app-owned.** If `proxd` is managed externally
  (its own unit/service), the app's install step is unnecessary and it just
  connects; the decision-4 version-refresh **no-ops for an externally-managed
  `proxd`** (the app never overrides an operator-provided binary).

## What the split adds

**SHIPPED (Linux, 2026-08-21).** A **standalone `proxd` bundle** — the release
binary with the base image already embedded via `include_bytes!`, plus
`proxenos-test-client`, a manifest, `SHA256SUMS`, an SBOM, and `selfhost`
itself so the seat can fetch the next one. `ci.yml`'s `proxd-artifact-linux`
publishes one on a `workflow_dispatch` on `main` (kept 3 days, its `source-*`
archives beside it; until 2026-10-14 it published one per merge);
`release.yml` attaches one to each tag. The consumer verifies a build-provenance attestation pinned to
the producing workflow and ref, the checksums, the attested commit against the
manifest, and the platform — then runs the existing isolated smoke before
swapping. Versioning stays lockstep with the workspace; `proxd` did not gain a
release cadence of its own. Detail: `tools/selfhost/README.md`.

**Still open:**

- The **macOS and Windows lanes**. The packaging script is already
  platform-parameterized; each needs its CI runner, and Windows additionally
  needs `proxenos-hcs-helper.exe` in the bundle. Signing is settled in
  principle — the SEAT signs, no CI runner holds an identity.
- **Credential-free on-seat verification.** `selfhost` verifies a bundle with
  `gh attestation verify`, which needs `gh` and a GitHub credential on the
  seat. That suits our dogfood seats and nothing else: a headless customer has
  neither, and neither does our own CI-only seat, fulla (no `gh` by posture).
  There the only install path today is `SELFHOST_ALLOW_UNATTESTED=1`, with the
  attestation checked on another machine and the hand-over trusted by SHA-256
  alone — as at fulla's `0.27.1` update (2026-09-25). The customer-shaped fix
  verifies ON the seat with no GitHub credential, so that
  `SELFHOST_ALLOW_UNATTESTED` goes back to meaning only "a bundle I built
  myself". Two candidates, undecided: (a) ship each tarball's Sigstore
  attestation bundle beside it and verify offline against the pinned
  signer-workflow and source-ref; (b) sign bundles with a Proxenos release key
  and verify the signature in `selfhost` — the app updater's trust model. The
  desktop app never meets this: its updater checks a signature against a key
  embedded in the app.
- A **container image** for headless deployment.
- A **headless install/run story** — a system unit template (vs. the app's
  per-user one), a documented `PROXENOS_STATE_DIR`/config posture for a server,
  and the degraded-host warn/ack + root-mode pass already tracked in
  `docs/release-engineering-followups.md`.
- The **mesh connection** — a headless `proxd` is the v2.0 mesh node shape; the
  cross-host capability envelope (`docs/future/0022`, `Requestor::FleetPeer`) is
  what lets such nodes trust each other. The standalone-`proxd` artifact is the
  packaging half of that story; `0022` is the authority half.

## Trigger

Build the split when either lands first: (a) a concrete operator request to run
`proxd` without the app, or (b) the start of v2.0 mesh work (headless nodes are
its substrate). Until then the precedence rule above is the entire cost already
paid.
