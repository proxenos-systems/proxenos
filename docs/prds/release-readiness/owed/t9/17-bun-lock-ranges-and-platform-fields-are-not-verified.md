# owed/release-readiness/t9/17 — the bun fix's in-range choice, placement and platform fields are not verified
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A fix job that did not run honestly could offer a lock holding an
> out-of-range version or forged `os`/`bin` fields and pass verify; the lane is report-only and a
> person reads the listed changes before committing (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), from the delta read of its fix, by the arbiter's disposition under the operator ruling of 2026-10-21

## The gap

The advisories lane's verify job (`frontend-autofix-verify`) checks a fix's bun.lock for scope (the
advisory closure, no `@tauri-apps/*`, no key naming another package), registry provenance (each
changed entry's `dependencies`, `optionalDependencies` and integrity equal the registry's) and age.
It does not check:
- **which version and placement** the lock chose. `bun install --frozen-lockfile` enforces no
  ranges (measured 2026-10-21: devalue@5.1.0 installed under svelte's `^5.9.2`, exit 0), so a
  tampered lock can hold a genuine, old, in-closure release outside a dependent's range, or nest an
  entry where it displaces the top-level copy, and every check passes;
- **`os`, `cpu`, `bin` and peer fields** against the registry. A forged `os` makes a package
  silently absent; a forged `bin` makes bun create no `.bin/` links.
`bun audit fix` itself picks the lowest safe in-range release; this gap is only about a fix job that
did not run it honestly. Since the lane is report-only, a person reads the listed changes before
committing.

## Candidate fix

In `bun-lock-guard.ts`: for each changed `name@version`, find each dependent the way bun resolves it
(the nearest `parent…/name` key, else the top-level entry, plus `workspaces[""]`) and require
`Bun.semver.satisfies(version, range)`. In `bun-lock-age.ts`: compare `os`/`cpu` with the
registry's and refuse a `bin` that differs. Each with table rows and a splice proof.
