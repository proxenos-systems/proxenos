# owed/release-readiness/t9/161 — the two release jobs that build the desktop app also hold signing secrets

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** The first version tag, for the whole item, the split included (operator ruling rr-signing-split-2, 2026-12-22)
> **Filed:** 2026-12-22 — release-licences, from the arbiter's read of release.yml's job order for t13/72
> **Fixed:** PR #1039 (2026-12-23) — shipped .github/workflows/release.yml::sign-appimage; deviation the split protects the keys and not the content, so bad code in a build still ends up in an app that is then signed, and tauri-cli and the runner's own tools still run beside the secrets, and the signing jobs run the scripts of the tag's commit, and the pin reads the workflow's text, so whether the jobs run on GitHub as written shows only at the first tag; pin scripts/ci-gate-table.py::release-signing-jobs-found; run 20261223-201933Z-70766-000000 VIOLATED; applies when a version tag runs release.yml

## The gap

Two jobs in `.github/workflows/release.yml` compile `proxd`, the app and their dependencies, and hold signing
secrets while they do.

- **`appimage-linux`:** the updater key is in the environment of `scripts/build-app-appimage-linux.sh`, which
  runs `cargo build` and `tauri build`, and signs at its end. A later step of the same job, added for t13/72,
  downloads and packs the AppImage's sources, without the key in its environment.
- **`release` (macOS):** the Apple ID, its app password and the team ID are in the environment of
  `scripts/build-app-dmg-macos.sh`, which runs `cargo build` and `tauri build`. The signing certificate is in
  a keychain that an earlier step of the job created and opened. The updater key is only in the environment
  of a later step, which signs the finished app.

So every build script and build tool in those two steps runs beside those secrets.

## Bounds

- Both jobs run only for a tag, in the protected `desktop-release` environment, after an approval. No version tag
  has been pushed yet.
- The holder of the updater key can sign an update of any version that installed apps accept:
  `requireSignedVersion` only ties the signature to the version the signer names. The public half is built into
  the apps (`app/src-tauri/tauri.conf.json`), so a stolen key cannot be called back from an app that is
  already installed.
- The holder of the certificate and the Apple credentials can sign and notarize software in our name.
- With the signing in a later step of the same job, two limits stayed. Code in the build could change what the
  signing step runs. Code that became root there could also read the runner's memory: GitHub gives a job's secrets
  to the runner when the job starts. The attack on `tj-actions/changed-files` in March 2025 took secrets that way
  (public reports, not tried here).

## Candidate fix

**The smaller step, 2026-12-22** (#1034): the signing became steps of its own, after the build.
**The split, 2026-12-23** (operator ruling rr-signing-split-2): `build-app-macos` and `appimage-linux` build and hold no
secret and no id-token. `release` and `sign-appimage` hold the secrets and build nothing: they fetch the finished files,
sign them and upload them. `attest-proxd` (named `attest` since 2026-12-28) makes the attestation and does nothing else.
"The gap" describes the time before.

What the split does not give stands in the close line above; against a commit that changes the signing scripts stand the
approval and `tag-policy`. Only a tag runs these jobs, so none of this has run on GitHub.

Proof, one batch of suite `ci-gate-table` at 92e748e808d8eb8d1cebeb3ae7384a223d914fee, the rows read from each run's log:
the updater key in `build-app-macos`, `20261223-201933Z-70766-000000` VIOLATED (`release-signing-jobs-found`,
`release-environment-build-app-macos`); an id-token in `appimage-linux`, `20261223-201955Z-98868-000000` VIOLATED
(`release-appimage-permissions`); a draft that does not wait for `attest-proxd`, `20261223-202057Z-62819-000000` VIOLATED
(`release-one-draft-write`); controls `20261223-201912Z-48114-000000` and `20261223-202118Z-92778-000000` MET, no row failing.
