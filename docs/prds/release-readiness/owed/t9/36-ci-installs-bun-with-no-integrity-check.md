# owed/release-readiness/t9/36 — release and CI builds install bun with no integrity check

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it): it
> does not block Gate BETA.
> **Filed:** 2026-11-15 — rr-docs-lane-e, on the arbiter's ruling rr-ci-bun-integrity-1, from the
> release-readiness review session's read; number assigned by proxenos-cf
> **Fixed:** PR #1002 (2026-12-21) — merged 4aab038d; every bun install in the workflows, the disk-image script and the CI container is checked against `.bun-version.sha256` before it is unzipped; pinned by `scripts/test-install-bun.sh`, proved to discriminate at 52a81f01 (`20261222-060909Z-17765-000000` and `20261222-060910Z-18196-000000` MET, control `20261222-060907Z-17377-000000` VIOLATED). The text is under "Shipped" below.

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

## Shipped (#1002)

**What shipped.** `scripts/install-bun.sh` compares the zip with `.bun-version.sha256` and refuses before it unzips. All eleven installs in `release.yml`, `ci.yml` and `advisories.yml` use it; no workflow uses `setup-bun`. The local disk-image script installs a checked bun with it, and the CI container makes the same check.

**Deviation.** Two platforms have a sum, macOS on arm64 and Linux on x86_64. Every other machine is refused, an Intel Mac running the disk-image script included (accepted by the operator). The signature over bun's published sums was not checked; the sums equal that list and GitHub's digests.

**Limits.** The disk-image script still runs `bun --version` on the bun it finds before the checked one is installed. `scripts/ci-gate-table.py` allows that script's install line and does not require it. Local AppImage builds outside the container and `tools/selfhost`'s app build are t9/67.

**Pin.** `scripts/test-install-bun.sh`, 15 rows, proved to discriminate at 52a81f012ea087888bd19e3f74ddecae69a122f6 by `discriminate-install-bun`: control `20261222-060907Z-17377-000000` VIOLATED, 0 failed; the check dropped `20261222-060909Z-17765-000000` MET, 8 failed; the check moved after the unzip `20261222-060910Z-18196-000000` MET, the same 8 failed. These ran on macOS. CI runs the table on Linux in `agent-hooks`: 15 rows, 0 failed at that head (job 157385698218).

**Not pinned.** The workflow steps and the container's check. At that head `linux-app-build` ran on a GitHub-hosted runner and installed the checked bun; the container was not built, and its bun step rests on a hand run with docker. The `frontend` job of `advisories.yml` installed the checked bun in run 50972595785, at 8f017e42; its two autofix jobs were skipped, as they run only when the audit fails. No `release.yml` job has run.
