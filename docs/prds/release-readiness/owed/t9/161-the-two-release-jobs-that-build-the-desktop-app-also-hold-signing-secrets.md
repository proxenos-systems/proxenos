# owed/release-readiness/t9/161 — the two release jobs that build the desktop app also hold signing secrets

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** The first version tag, for the smaller step under "Candidate fix". The split: after 1.0 (operator ruling rr-signing-split-1, 2026-12-22)
> **Filed:** 2026-12-22 — release-licences, from the arbiter's read of release.yml's job order for t13/72

## The gap

Two jobs in `.github/workflows/release.yml` compile `proxd`, the app and their dependencies, and hold signing
secrets while they do.

- **`appimage-linux`:** the updater key is in the environment of `scripts/build-app-appimage-linux.sh`, which
  runs `cargo build` and `tauri build`, and signs at its end. With t13/72's change, not merged yet, a later step
  of the same job will also download and pack the AppImage's sources, without the key in its environment.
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

## Candidate fix

**The split.** One job builds, and packs the sources, with no secret. A second, small job takes the finished
files, signs them and uploads them. Only the second holds the secrets. On macOS the inner programs are signed
before the app that holds them, so the second job signs and assembles there, and does not compile.

**A smaller step first.** Take the signing and the notarizing out of the two build scripts into steps of
their own, and open the keychain only after the build. The build then runs without the secrets in its
environment.
Its limit: code that ran earlier in the same job can still change what the signing step runs. Only the split
closes that.

Open: with the split, unsigned finished files would be public artifacts of the run before they are signed, so
their sources must be up before them.
