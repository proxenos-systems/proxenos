# owed/release-readiness/t13/99 — the local DMG build does not check bun against the pin and can rewrite the lockfile

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it): a
> local build, worked around for the tester disk image by the arbiter's ruling rr-dmg-bun-1.
> **Filed:** 2026-11-15 — rr-docs-lane-e, from the tester disk-image build of 2026-11-15
> (rr-dmg-bun-1); number assigned by proxenos-cf
> **Fixed:** 21165f7b (2026-11-17) — `scripts/build-app-dmg-macos.sh` compares `bun --version` with `.bun-version` before any build and refuses a mismatch, naming both versions and the fix, then installs with `bun install --frozen-lockfile`, adding one line that names the fix when bun refuses (no dependency named); step 3's bare install is gone. Each refusal shown to fire once, in a scratch copy with no build (record T13s, `results/transcripts/T13s/t13-99/`): a stub bun printing 1.4.4 refused, exit 1; the pinned 1.4.2 with a dependency removed from the copy's `package.json` refused, exit 1, `bun.lock` byte-identical. The script has no test table, so no splice: the two transcripts are the evidence the item asked for. Not here: the bun binary's checksum (owed/release-readiness/t9/36). Deviation: none.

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
