# owed/release-readiness/t13/60 — the updater signature does not bind the app version

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **Gate: rr-release-env's PR** (operator ruling rr-w1-9, 2026-11-06): fixed
> before the first `v*` tag, while no release exists, in the same PR as the `desktop-release`
> environment keys.
> **Filed:** 2026-11-06 — rr-w1-apple-portal, during rr-w1-7's prep; confirmed by W1 at
> ~12:4x PST; number assigned by proxenos-cf
> **Fixed:** PR #819, 0d331825 and a4bba6d3 (2026-11-06) — merged d0a2417e (2026-11-07); the item's four bullets: `--app-version "$VERSION"` at both sign sites (`release.yml`'s macOS updater step, `build-app-appimage-linux.sh` §5); `requireSignedVersion: true` with `allowDowngrades` unset; `ci-gate-table.py`'s release rows pinning both; `docs/build/release.md` §2's verifier B with the mismatch negative. Pinned by `scripts/ci-gate-table.py`'s release rows, proved to discriminate at main 024850cb (record T13s; suite `ci-gate-table`, generic parser, expect pass, so a splice reads VIOLATED; read from the raw log): splice S1 (`38fd7df7ab57cd39`, the macOS site unbound) `20261118-001305Z-69094-000000` and S2 (`08ec0b80701445d1`, the AppImage site unbound) `20261118-001331Z-76879-000000` each VIOLATED, with `release-signer-sign-binds-version <that file>` and `release-signed-and-announced-version-is-VERSION` failing; S3 (`f5e7bf3fd757748a`, `requireSignedVersion: false`) `20261118-001353Z-84200-000000` VIOLATED, with `release-app-requires-signed-version` failing; each exit 1; control `20261118-001231Z-61028-000000` MET, 0 failing rows. Scope: the pins are structural (the commands and the config); no CI step checks a signature's trusted comment end to end, and release.md §2's verifier B run is an operator step before each publish; the scan covers `.github/workflows/*.yml` and `scripts/**/*.sh`. Deviation: none.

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
  *(2026-12-25: the repository is public. They update by hand because no release is published.)*
- Freeze attacks (a stale but valid `latest.json` that withholds updates) are a separate gap:
  owed/release-readiness/t13/61.

## Since the close (2026-12-23, PR #1034)

- The Linux site is now a job of its own in `release.yml`, `sign-appimage` (owed t9/161);
  `build-app-appimage-linux.sh` no longer signs. Both sites still pass `--app-version "$VERSION"`,
  and the same `ci-gate-table.py` rows check them.
- As closed, neither site could have signed at a tag: both passed the key with `-f` while
  `TAURI_SIGNING_PRIVATE_KEY` was set, and tauri-cli 2.12.3 refuses the two together. The rehearsal
  above did not show it, and no tag had run. Fixed in 5fce0f71316a5e975fe64b41789c39573cf7b5bd.
- Splices S1 and S2 of record T13s no longer apply to the new lines. Cut again for PR #1039 and run at
  92e748e808d8eb8d1cebeb3ae7384a223d914fee (2026-12-23), suite `ci-gate-table`: S1, the macOS signature without
  `--app-version`, `20261223-202016Z-32418-000000`, and S2, the AppImage's, `20261223-202036Z-43291-000000`, each
  VIOLATED, with `release-signer-sign-binds-version .github/workflows/release.yml` and
  `release-signed-and-announced-version-is-VERSION` failing. Controls `20261223-201912Z-48114-000000` and
  `20261223-202118Z-92778-000000` MET. Both sites are now in `release.yml`, so S1 and S2 fail rows of the same names.
