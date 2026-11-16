# owed/release-readiness/t9/36 — release and CI builds install bun with no integrity check

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it): it
> does not block Gate BETA.
> **Filed:** 2026-11-15 — rr-docs-lane-e, on the arbiter's ruling rr-ci-bun-integrity-1, from the
> release-readiness review session's read; number assigned by proxenos-cf

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `09a8ab52` (the workflow); the action's source at its pinned sha.

## The gap

The release workflow installs bun with `oven-sh/setup-bun` pinned at
`0c5077e51419868618aeaa5fe8019c62421857d6`, reading the version from `.bun-version`
(`.github/workflows/release.yml:282-284`, `:473-475`, `:544-546`). At that sha the action
downloads the release zip from GitHub over HTTPS, unzips it, and compares the version
`bun --revision` reports: a version check, not an integrity check. Its only hash is a sha1 of the
URL, used as a cache key. No checksum, checksum list or signature is verified (the
release-readiness review session's read of the action's `src/`: `action.ts` :177-193, :230, :94;
`download-url.ts` :80; `utils.ts` :12).

So every signed release artifact trusts the download host for its bundler.

## What is owed

A checksum for each platform, pinned in the repository beside `.bun-version`, verified in CI and
in the local disk-image script (the check owed t13/99 adds), proved to fire on a wrong hash.

## Related

- `owed/release-readiness/t13/99`: the local disk-image script does not check bun against the pin.
- Arbiter rulings rr-ci-bun-integrity-1 and rr-dmg-bun-1 (the rulings ledger fragment).
