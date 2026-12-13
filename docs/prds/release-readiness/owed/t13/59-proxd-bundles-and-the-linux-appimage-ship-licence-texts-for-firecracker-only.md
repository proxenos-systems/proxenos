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

The artifacts a release distributes carried third-party licence texts for one component only, as
found 2026-11-05 (the bullets below marked corrected are 2026-11-17 owed-triage fixes; what is still
open is LLM Root's):

- Firecracker's `LICENSE`, `NOTICE` and `THIRD-PARTY` still ship as before, in
  `scripts/package-proxd-bundle.sh` and `scripts/build-app-appimage-linux.sh`.
- Three of the four artifacts now gather the generated texts of the Rust crates and the app's npm
  packages, beside the repository's `NOTICE`, and refuse to build without them unless an internal
  build opts out: `scripts/package-proxd-bundle.sh` (:270-301), `scripts/build-app-appimage-linux.sh`
  (:198-225) and `scripts/build-app-dmg-macos.sh` (:161-186) (`684067dc`, `a00e693f`).
- LLM Root is the open part: `ios/mesh-cert-ffi/build-ios.sh` (:19-33) generates the crate texts, but
  LLM Root's acknowledgments page does not exist on `main`, and neither does its archive check:
  neither a Settings bundle nor a licence file is under `ios/` (2026-12-12, after the beta branch
  merged with #759). That script's comment (:21, :31-33) still places the Settings page and the
  archive check on the beta branch; it is stale and is fixed with this item's own fix.
- The bundle SBOM (`cargo-sbom`, SPDX 2.3) records each crate's licence id, not its text.
- The repository's `NOTICE` was not copied into either artifact; it now ships in the proxd bundle, the
  AppImage and the DMG (corrected 2026-11-17 by the owed triage).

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
