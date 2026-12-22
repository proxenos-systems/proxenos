# owed/release-readiness/t9/18 — a main-ref job that runs package code can poison main-scope Actions caches
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5): Package code that runs in a main-ref job (a test dependency,
> a vite plugin) can plant a cache entry, and the tag's signing jobs restore caches with no
> restriction (`.github/workflows/release.yml:281`, `:543`, rust-cache with no `with:`), so code
> that is not part of the shipped build could reach a signed DMG or AppImage. This reading goes
> past the item's text, which names `ci.yml`; the gate was approved on it (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), from #717's delta review, by the operator ruling of 2026-10-21
> **Fixed:** PR #1002 (2026-12-21) — merged 4aab038d; no job in `release.yml` restores a cache; `ci.yml`'s attested bundle jobs are owed t9/155; pin none a workflow setting, and the operator chose no automatic check for it (rr-release-wiring-no-check-1); run none. The text is under "Shipped" below.

## The gap

Code that runs inside a GitHub Actions job can obtain the runner's Actions runtime token and save
cache entries under that run's ref. Entries saved from a run on `main` are restorable by later runs
on `main` and by every PR. ci.yml's jobs restore such caches (`Swatinem/rust-cache`, setup-bun's
binary cache); at the pin every such step that can land on a self-hosted runner is guarded to
hosted runners (`ci.yml:321`, `:685`, `:1000`, `:1315`, `:1497`, `:1501`, `:3466`), so the exposure
is the hosted jobs (corrected 2026-11-17 by the owed triage: this said self-hosted lanes were
included). So any main-ref job that executes package code — a
dependency's build script or install script, svelte-check, a vite build, a test — can plant an
entry another job later restores and executes.

The advisories lane no longer runs package code (operator ruling 2026-10-21): every install passes
`--ignore-scripts` (measured on bun 1.4.4, 2026-11-17; also held on 1.4.2; pinned in
`scripts/advisories/autofix-table.sh`), there is no check or build there, and setup-bun's cache is
off in both of its jobs. This item is the same exposure in the jobs outside that lane: ci.yml's
`push: [main]` and merge-queue runs execute locked, reviewed dependencies' code, so the exposure
there is "a reviewed dependency turns out to be malicious", not "a fresh release".

## Bounds

A ci.yml hardening item on its own: the advisories lane neither runs package code nor restores a
cache, so re-enabling it does not wait on this.

## Candidate fixes

- Restore caches only from keys a trusted job wrote. For example: `save-if` only on a dedicated
  cache-producing job that runs no tests, and restore-only everywhere else.
- Key self-hosted lanes' caches so they never restore entries a hosted job saved.
- Verify a restored cache's content hash against one recorded by its producing job.
- At minimum, set `cache: false` / `no-cache: true` on the setup steps of jobs that restore into a
  self-hosted runner.
Each needs a measurement of the CI-time cost.

## Shipped (#1002)

**What shipped.** No job in `release.yml` restores a cache: the two rust-cache steps, the Firecracker kernel's restore, bun's cache and the emulator image's cache are gone. The kernel is built from source on every tag; one that differs from the committed sha256 is a warning, and `docs/build/release.md` section 1 says to read that job before approving the AppImage job. Bun is downloaded fresh and checked against a committed sha256 (t9/36).

**Deviation.** The item also names `ci.yml`'s jobs. Those whose output is attested are owed t9/155, After 1.0 (rr-ci-bundle-caches-1). The candidate fixes about who may write a cache were not taken: the release jobs simply read none.

**Measured.** On 2026-12-21 main held no cache entry keyed to the two signing jobs, so their rust-cache restores found nothing. The kernel is the cost: 1203 s cold (run 49951761422) against 271 s cached (run 49943482055), about 16 minutes more per tag.

**Pin.** None: a workflow setting, and no test guards it. A later edit could bring a cache back. No `release.yml` job has run with this change.
