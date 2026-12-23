# owed/release-readiness/t9/161 — the two release jobs that build the desktop app also hold signing secrets

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** The first version tag, for the whole item, the split included (operator ruling rr-signing-split-2, 2026-12-22)
> **Filed:** 2026-12-22 — release-licences, from the arbiter's read of release.yml's job order for t13/72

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
- Two limits stay after the smaller step, because the build still runs on the machine that signs later. Code in it
  can change what the signing step runs. Code that becomes root there can also read the runner's memory: GitHub
  gives a job's secrets to the runner when the job starts, so its process holds them during the build. The attack
  on `tj-actions/changed-files` in March 2025 took secrets that way (public reports, not tried here). Only the
  split closes both.

## Candidate fix

**The split.** One job builds, and packs the sources, with no secret. A second, small job takes the finished
files, signs them and uploads them. Only the second holds the secrets. On macOS the inner programs are signed
before the app that holds them, so the second job signs and assembles there, and does not compile.

**A smaller step first, built 2026-12-22** (a155439848c4fd9d74b04cb2ef6ae7fb5100a3d0 for macOS,
c7d93e7fb0a6977c36eff7244187fdb6c1bc702f for Linux): the signing and the notarizing are steps of their own after the
build, and the keychain opens only then. No step that compiles has a signing secret in its environment; "The gap"
describes the time before. Only a tag runs these jobs, so the new order has not run on GitHub.

Open: with the split, unsigned finished files would be public artifacts of the run before they are signed, so
their sources must be up before them.
