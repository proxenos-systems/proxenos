# future/0226 — Attesting jobs also build what they attest

> **Status:** Open
> **Kind:** hardening
> **Blocking:** nothing; a T9 release-engineering item (ci.yml; release.yml's
> tranche is built, 2026-12-23)

Filed by release-readiness T9b (2026-10-12), on an operator ruling. T9b moved
`cargo install cargo-sbom` out of every job that holds `id-token: write` (the
`bundle-sbom` jobs; `scripts/ci-gate-table.py` refuses a cargo tool install in
an `id-token` job). This item covers what that ruling does not.

## The residual

**`release.yml` is done (2026-12-23, with owed release-readiness t9/161):**
`appimage-linux` builds with no `id-token`, and the job `attest` (`attest-proxd` until
2026-12-28) attests the bundle, the AppImage and the DMG, and runs nothing else. No tag
has run it yet. What follows holds for `ci.yml`;
where it names `appimage-linux` it describes the time before.

**2026-12-31, `release.yml`'s `sign-windows` (#1215):** it attests nothing, but it holds `id-token: write` to log
in to Microsoft's signing service, and Microsoft's signing client, closed code, runs beside it. The client's version
and sha256 are fixed, and the step takes the two variables that ask for a token away before it starts. That narrows
the risk; it does not end it.

Every job that runs `actions/attest-build-provenance` also builds what it
attests, so code runs there while an OIDC token can be minted:

- `.github/workflows/ci.yml` `proxd-artifact-{linux,macos,windows}` and
  `.github/workflows/release.yml` `appimage-linux` run `cargo build
  --release`. That compiles the workspace's own `Cargo.lock` graph and runs
  its build scripts. The graph is locked and cargo-deny'd, and it is the
  artifact being attested, so this was always so. A compromised build script
  could still request the token.
- All four install unpinned system packages with the token present: `apt-get
  install` (linux producer and `appimage-linux`), `brew install` (macOS),
  `choco install zstd` when absent (Windows). They also run `rustup toolchain
  install`. The two Linux jobs also run `assets/firecracker-vmm/fetch.sh`
  (sha256-pinned downloads).
- `appimage-linux` also runs `scripts/build-app-appimage-linux.sh`. That means
  a bare `bun install` (not `--frozen-lockfile`, unlike ci.yml's `app` job),
  the npm/vite tree, the prebuilt `@tauri-apps/cli`, and the linuxdeploy /
  appimagetool binaries `scripts/fetch-appimage-tooling.sh` downloads and
  checks by sha256.
  None of it is cargo-deny'd or in the SBOM.

`branch-bundles.yml` holds no `id-token` by its drift contract and is out of
scope.

## The fix

Split each attesting job in two:

- **A build job** with no `id-token` builds and packages, then uploads
  `proxd-<os>-<arch>` and its `.sha256`.
- **An attest-only job** (`contents: read`, `id-token: write`,
  `attestations: write`; release.yml's also needs `contents: write` for the
  attach) downloads the bundle and attests it. It runs nothing else.

An attest-only job is indistinguishable to `selfhost`. The provenance comes
from the workflow's OIDC token, which carries no job claim, and `selfhost`
verifies only `--signer-workflow` / `--source-ref` / `--source-digest`. The
recorded predicate has not been inspected here; check it at the first
tranche.

## Constraints

- `selfhost --from latest` (`tools/selfhost/selfhost`, the latest-resolution
  block) and `tools/release/verify-close.sh` read "`proxd-artifact-<os>`
  SUCCEEDED" as "attested", because today the attest step runs inside that job
  before the upload. In ci.yml the attest job must keep the
  `proxd-artifact-<os>` id. The build jobs join `ci-gate-table.py`'s
  PRODUCERS. branch-bundles.yml needs a new drift delta, and the workflow
  window must cover the new ids.
- Nothing here runs on a PR. release.yml goes first because nothing couples
  to its job names. Prove it by a deliberate dispatch once the release signing
  secrets exist, and record that a dispatch at a branch ref mints a
  release.yml attestation for that ref.

## Sub-items

- `--frozen-lockfile` for the AppImage script's `bun install`.
- Settled 2026-12-21: tauri's bundler verifies none of its linuxdeploy
  downloads (read in tauri-bundler at tag tauri-cli-v2.12.3). The AppImage
  build no longer uses them: it checks its own copies by sha256
  (owed/release-readiness/t13/121).

## Out of scope

Build integrity: provenance proves where bytes came from, not that a build
script did not alter them. That is the open byte-honesty item in
`docs/release-engineering-followups.md`.
