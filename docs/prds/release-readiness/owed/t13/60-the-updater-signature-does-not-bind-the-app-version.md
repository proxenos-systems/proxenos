# owed/release-readiness/t13/60 — the updater signature does not bind the app version

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate: rr-release-env's PR** (operator ruling rr-w1-9, 2026-11-06): fixed
> before the first `v*` tag, while no release exists, in the same PR as the `desktop-release`
> environment keys.
> **Filed:** 2026-11-06 — rr-w1-apple-portal, during rr-w1-7's prep; confirmed by W1 at
> ~12:4x PST; number assigned by proxenos-cf

## The gap

Both hand-sign sites ran `tauri signer sign` without `--app-version`:
- `release.yml`'s macOS updater step;
- `scripts/build-app-appimage-linux.sh` §5.

So each signature's trusted comment was `timestamp:…\tfile:<name>`, with no `version:` field.
`app/src-tauri/tauri.conf.json` left `requireSignedVersion` unset (false). With no signed
version, tauri-plugin-updater 2.14.1 skips its signed-version check (`src/updater.rs`
~:1912-1967).

That leaves the bypass the plugin's own comment names: replaying an older, validly signed
release under a newer announced version. Whoever can write `latest.json` (the Release's assets)
could point a client at old, signed code, and the client would install it as the new version.

## Evidence

- **W1, 2026-11-06.** The operator signed both real updater tarballs with release.yml's signer,
  tauri-cli 2.12.3 at `78cfe913`: `Proxenos.app.tar.gz` (from the notarized .app) and
  `Proxenos_0.31.0_amd64.AppImage.tar.gz`. W1's verifier B, which mirrors the plugin, passed
  both against the pinned pubkey and failed a flipped copy of each. Both trusted comments lacked
  `version:`, and an announced 0.0.1 was accepted (exit 0). The evidence table is in W1's
  handoff (`.claude/rr-archive/rr-w1-apple-portal/close-20261106/`, outside the tree).
- **The fix's rehearsal, 2026-11-06 13:30 PST,** with a throwaway key (empty password),
  tauri-cli 2.12.3, and verifier B plus a `--require-signed-version` switch. One row per run, in
  the log's order; the log is quoted in the PR that fixed it:

  | Signature | Announced | Switch | Verdict |
  |---|---|---|---|
  | bound (`version:0.31.0`) | 0.31.0 | on | OK |
  | bound | 0.0.1 | on | FAIL `SignedVersionMismatch` (exit 1) |
  | bound | 0.0.1 | off | FAIL `SignedVersionMismatch` (exit 1) |
  | unbound (no `version:`) | 0.31.0 | on | FAIL `MissingSignedVersion` |
  | unbound | 0.0.1 | off | OK (the inert state) |
  | bound, tarball altered | 0.31.0 | on | FAIL (signature) |

## The fix (rr-release-env's PR)

- `--app-version "$VERSION"` at both sites. `VERSION` comes from the root `Cargo.toml`, the same
  source as `latest.json`'s version.
- `plugins.updater.requireSignedVersion: true`. `allowDowngrades` stays unset.
- `scripts/ci-gate-table.py`'s release rows pin both: every `signer sign` passes
  `--app-version`, and the config keeps the flag true.
- `docs/build/release.md` §2 runs verifier B, with the mismatch negative, on every draft's
  `.sig` files before publishing.

## Bounds

- No release has shipped: `gh release list` is empty and the endpoint has served nothing. So
  no installed client trusts an unbound signature, and turning `requireSignedVersion` on breaks
  no one.
- A client built before this fix doesn't exist outside testers' hand-installed builds, which
  update by hand while the repository is private.
- Freeze attacks (a stale but valid `latest.json` that withholds updates) are a separate gap:
  owed/release-readiness/t13/61.
