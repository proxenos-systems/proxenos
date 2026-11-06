# owed/release-readiness/t13/59 — proxd bundles and the Linux AppImage ship licence texts for Firecracker only

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution** (operator ruling rr-licence-1, 2026-11-05): no
> beta artifact reaches anyone outside the PBC until the third-party licence texts ship with it,
> whether an external TestFlight build of LLM Root or a desktop or proxd beta bundle for outside
> testers. Internal testing is not gated.
> **Filed:** 2026-11-05 — #816's `/review high opus` round (finding `NOTICE:15`), found while fixing it; number assigned by proxenos-cf

## The gap

The artifacts a release distributes carry third-party licence texts for one component only:

- `scripts/package-proxd-bundle.sh` copies Firecracker's `LICENSE`, `NOTICE` and `THIRD-PARTY`
  into `licenses/firecracker/` (~:187-215), and nothing else.
- `scripts/build-app-appimage-linux.sh` installs the same three files under
  `usr/share/licenses/firecracker/` (~:175-184), and nothing else.
- No build or release step gathers licence texts for the Rust crates compiled into proxd and
  the app, or for the app's npm packages. A search of `scripts/`, `.github/workflows/`,
  `app/src-tauri/` and `tools/` for `cargo-about`, `cargo-bundle-licenses` or a third-party
  licences file finds none (2026-11-05).
- The bundle SBOM (`cargo-sbom`, SPDX 2.3) records each crate's licence id, not its text.
- The repository's `NOTICE` is not copied into either artifact.

MIT, BSD and Apache-2.0 each require their copyright and licence notice to accompany a binary
distribution.

How #816 found it: iroh 1.4.1's crate tarball ships one licence file, `LICENSE-BSD3`, for its
Tailscale-derived parts (chiefly `src/socket`), while its Cargo metadata says
`MIT OR Apache-2.0`. While iroh was vendored (0.27.2 to 2026-11-05), `NOTICE` named that BSD-3
attribution and `third_party/iroh/` carried the texts. #816 moved iroh to crates.io and
restored the `NOTICE` entry. That keeps the attribution in the source tree only, not in what
ships.

## Bounds

- It predates #816: no released bundle has carried crate licence texts.
- It affects every binary artifact: the per-OS proxd bundles, the AppImage, the desktop
  app's other platform builds (which the two scripts above do not cover and nothing else does),
  and the iOS app. The iOS app links `ios/mesh-cert-ffi`, a Rust staticlib with its own crate
  graph, and ships no licence acknowledgments (none under `ios/`, 2026-11-05).
- Source distribution is unaffected. Each crate ships its own texts in the registry, and
  `NOTICE` names the vendored crate and iroh's BSD-3 part.

## The gate (operator ruling rr-licence-1, 2026-11-05)

Gate BETA for outside distribution: no beta artifact reaches anyone outside the PBC until the
third-party licence texts ship with it. That covers external TestFlight builds of LLM Root and
desktop or proxd beta bundles for outside testers. Internal testing is not gated.

## The fix (not designed; the tool is the operator's call)

A licence-collection step generates the texts into every bundle and app artifact, covering the
Rust graphs (proxd, the app, `ios/mesh-cert-ffi`) and the app's npm graph, and the bundle check
asserts the file is present. Picking the tool is a new-dependency decision for the operator.
Candidates, none chosen: `cargo about` (template-driven; it can reuse `deny.toml`'s licence
allow-list), `cargo-bundle-licenses`, and for npm a `license-checker`-style collector or Tauri's
own bundling hooks. The fix is not in #816.
