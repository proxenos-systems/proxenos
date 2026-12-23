# owed/release-readiness/t9/155 — Jobs that feed ci.yml's attested bundles restore caches

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator ruling rr-ci-bundle-caches-1).
> **Filed:** 2026-12-21 — packaging, from the t9/18 stale check on origin/main 38fd8cd129c3596b354e3ad8b6d57efcfd2e3d19 and group 2's local round 1

## The gap

`ci.yml` builds three bundles and attests them with `id-token: write`: `proxd-artifact-linux`, `proxd-artifact-macos` and `proxd-artifact-windows`. What goes into them passes through these caches:

- **The three producers** each run `Swatinem/rust-cache` and then build proxd. The Linux job's own comment says why it runs on a hosted machine: compiler artifacts poisoned by other code must not end up in an attested bundle. A restored cache is a second way in for the same thing.
- **`licence-texts`** restores the `cargo-about` binary and runs it to make the licence texts the bundles ship.
- **`guest-image-firecracker` and `guest-image-windows`** restore the guest kernel and check it against a committed sha256. The check covers that one file. `actions/cache` at our pin unpacks with `tar -xf ... -P`, so an entry could also write other files the job then uses, such as its build script (read in the action's source, not tried). Two comments in `ci.yml` say a poisoned entry is never shipped; that holds for the kernel file only.

t9/18 is the same gap in `release.yml`; its fix removes every cache there and does not touch these jobs.

## Bounds

- The producers and `guest-image-windows` run only on a `workflow_dispatch` on main. They restore only entries written on main; a pull request's cache cannot reach them. Planting one takes code that already ran in a job on main, such as a dependency's build script.
- Read 2026-12-21 (`gh api`): main held an entry for the Firecracker guest kernel and for `cargo-about`, and none keyed to the three producers' job ids. The producers set no `save-if`, so a dispatch saves an entry that the next one restores.
- `branch-bundles.yml` restores the same kinds of cache and attests nothing.

## Candidate fix

On the runs that attest, restore none of these. Costs: for the producers a cold build on every dispatch, not measured (their time limits are 60 minutes on Linux and macOS and 90 on Windows); for the Firecracker kernel about 16 minutes (its image step took 1203 s cold in run 49951761422 and 271 s cached in run 49943482055); for the Windows kernel about 10 minutes (10 min 20 s cold in run 51251856065, which built 6.6.87; this item has no figure for 6.18.70, which #1033 brought); for `cargo-about`, not measured. `guest-image-firecracker` also runs on every pull request, where the cache keeps `ci-gate`, which needs that job, from waiting for a cold kernel build, so the change belongs to the dispatch only. `branch-bundles.yml` follows its drift contract.

It closes when, on a dispatch on main, no job whose output reaches an attested bundle restores a cache, and one such dispatch has finished inside each job's time limit.
