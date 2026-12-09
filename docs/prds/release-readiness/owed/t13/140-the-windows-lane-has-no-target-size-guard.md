# owed/release-readiness/t13/140 — The windows lane has no target/ size guard

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-12-09 — the runner-cache-tidy lane (ci/nightly-runner-cache-wipe); number assigned by the orchestrator

## The gap

`scripts/ci-cache-report.sh` warns when the in-tree `target/` passes `CI_CACHE_WARN_TARGET_GIB`
(default 100), and the linux and macos lanes and the nightly refresh jobs other than
`refresh-windows` run it. The windows lane and `refresh-windows` do not: `docs/build/self-hosted-ci-runner-windows.md` lists "`ci-cache-report.sh` does not run
here" as a known limit, because its `df` parsing is untested on Git-Bash. The self-hosted Windows
runner's `target/` is the one that grew to 298.5 GB, and its lane would not warn if
`nightly-cache-refresh.yml`'s `refresh-windows` stopped reaching it.

## Bounds

- `refresh-windows` wipes `target/` each night without sizing it (a `du` over the tree before the
  delete could take much of the job's timeout), so nothing on Windows reports its size.
- The bootstrap disk floor (60 GB free) still fails the lane before the disk fills.

## Candidate fix

- Run `scripts/ci-cache-report.sh` in the windows lane (`shell: bash`, `if: always()`) once its
  `df -Pk` parsing is checked on Git-Bash.
- Or a windows-only step that sizes `target/` alone and emits the same warning.
