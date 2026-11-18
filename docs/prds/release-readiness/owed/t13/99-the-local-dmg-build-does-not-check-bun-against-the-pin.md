# owed/release-readiness/t13/99 — the local DMG build does not check bun against the pin and can rewrite the lockfile

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it): a
> local build, worked around for the tester disk image by the arbiter's ruling rr-dmg-bun-1.
> **Filed:** 2026-11-15 — rr-docs-lane-e, from the tester disk-image build of 2026-11-15
> (rr-dmg-bun-1); number assigned by proxenos-cf
> **Fixed:** 21165f7b and 7dd34bf3 (2026-11-17) — `scripts/build-app-dmg-macos.sh` compares `bun --version` with `.bun-version` before any build and refuses a mismatch, naming both versions and the fix, then installs with `bun install --frozen-lockfile`; step 3's bare install is gone. When that install fails, one line says so, that bun's own reason is printed above it, and names the fix by case: a lockfile that would change is updated in a reviewed change, anything else is fixed as bun names it (7dd34bf3, #865's review round: the first line called every failure a lockfile mismatch). Pinned by two `scripts/ci-gate-table.py` rows (7dd34bf3; CI runs the table in agent-hooks): `local-dmg-refuses-an-unpinned-bun-before-any-bun-step` and `local-dmg-installs-only-from-the-frozen-lockfile`, proved to discriminate at 7dd34bf3 (record T13s; suite `ci-gate-table`, generic parser, expect pass, so a splice reads VIOLATED; read from the raw log): splice S-a (`819d03363ac172c2`, the version gate removed) `20261118-022702Z-46916-000000` VIOLATED, only the first row failing; S-b (`146c9ad362a65356`, a bare `bun install`) `20261118-022725Z-55115-000000` VIOLATED, only the second; each exit 1; control `20261118-022643Z-39341-000000` MET, 0 failing rows. Each refusal also shown to fire, in a scratch copy with no build (`results/transcripts/T13s/t13-99/`): a stub bun printing 1.4.4 refused, exit 1 (21165f7b); the pinned 1.4.2 with a dependency removed from the copy's `package.json` refused, exit 1, `bun.lock` byte-identical (at 21165f7b and again at 7dd34bf3, with the new line); a stub that reports 1.4.2 and fails its install as a network fault does, exit 1, the new line printed and no lockfile mismatch claimed (7dd34bf3). Not here: the bun binary's checksum (owed/release-readiness/t9/36); the AppImage build's own install (owed/release-readiness/t9/67). Deviation: none.

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `09a8ab52`.

## The gap

`scripts/build-app-dmg-macos.sh` builds the app with `bun install` followed by `bun tauri build`
(`:128-129`). It never compares the bun on `PATH` with the repository's pin (`.bun-version`,
`1.4.2`), which only CI reads (the setup action's `bun-version-file`,
`.github/workflows/release.yml:282-284`, `:473-475`, `:544-546`). And `bun install` without
`--frozen-lockfile` may rewrite `app/bun.lock`. A local disk image can therefore be built with a
toolchain no CI lane used, and can leave the lockfile changed, with nothing said.

The 2026-11-15 tester disk image was built with the pinned bun installed beside a newer one, its
lockfile shown unchanged after the build (rr-dmg-bun-1). That was a procedure, not a check in the
script.

## What is owed

The script refuses when `bun --version` differs from `.bun-version`, and installs with
`bun install --frozen-lockfile`; each refusal shown to fire once.

## Related

- `owed/release-readiness/t9/36`: CI's bun install has no integrity check; the same pinned
  checksum is to be checked in this script.
- Arbiter ruling rr-dmg-bun-1 (the rulings ledger fragment).
