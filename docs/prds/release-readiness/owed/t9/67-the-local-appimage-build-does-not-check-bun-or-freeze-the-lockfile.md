# owed/release-readiness/t9/67 — the local AppImage build does not check bun against the pin or freeze the lockfile

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it):
> the release path pins bun in CI. A locally built AppImage handed to testers would take t9/36's gate.
> **Filed:** 2026-11-17 — rr-owed-verify, from #865's `/review medium opus` (review 5949833184,
> a summary finding at `scripts/build-app-appimage-linux.sh:137`), on the arbiter's terms; number
> assigned by proxenos-cf

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

`scripts/build-app-appimage-linux.sh` builds the app with a bare `bun install` followed by
`bun tauri build` (`:137-139` at 7dd34bf3). It never compares the bun on `PATH` with
`.bun-version`, and its install may rewrite `app/bun.lock`. owed/release-readiness/t13/99 fixed
the same shape in the macOS disk-image script (`scripts/build-app-dmg-macos.sh`, 21165f7b and
7dd34bf3), and pinned it with two `scripts/ci-gate-table.py` rows over that script only.

## Bounds

- In CI the script runs in the release path (`.github/workflows/release.yml`, the AppImage job),
  after `scripts/install-bun.sh`, which checks bun against `.bun-version.sha256` (t9/36). There the
  bun is the pin, so the gap is a local Linux build.
- A local build with an off-pin bun builds with a toolchain no CI lane uses. A `package.json` out
  of step with `bun.lock` lets the install rewrite the lockfile, unreviewed.
- The script is the release path's. A change to it cannot be exercised short of a release build,
  so it needs its own release-path review, which the macOS script, local-only, did not.
- `tools/selfhost/selfhost`'s `build_app` has the same gap: it builds with whatever bun is on `PATH`, and when `app/node_modules` is missing it runs a plain `bun install`, which may rewrite `app/bun.lock` (read 2026-12-21, in t9/36's review round).

## Candidate fix

- t13/99's step 0, in this script: refuse a `bun --version` other than `.bun-version`, naming both;
  install with `bun install --frozen-lockfile`, with t13/99's failure line.
- Widen the two `local-dmg-*` rows in `scripts/ci-gate-table.py` to this script, with a splice proof
  per row.
