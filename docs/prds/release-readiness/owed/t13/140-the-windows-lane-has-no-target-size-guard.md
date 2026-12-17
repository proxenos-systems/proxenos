# owed/release-readiness/t13/140 — The windows lane has no target/ size guard

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-12-09 — the runner-cache-tidy lane (ci/nightly-runner-cache-wipe); number assigned by the orchestrator
> **Fixed:** PR #922 (2026-12-09) — shipped scripts/ci-cache-report.sh::size_kib; deviation on Windows only target/ and free space are sized, and the warning has not fired on a runner: #922's windows job 148835778250 at f164143b printed "target/: 16 GiB (warn above 100 GiB)", under the mark, and no du there exited non-zero after printing its total; pin scripts/test-ci-cache-report.sh::target-first; run 20261210-024759Z-94127-000000 VIOLATED; applies when the windows lane or refresh-windows runs, the only steps that set CI_CACHE_REPORT_TARGET_ONLY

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

What shipped is a mix of the two, with `if: ${{ !cancelled() }}` rather than `always()`: the
report runs last in the windows lane and in `refresh-windows` (`continue-on-error`, a 10-min
timeout), and `CI_CACHE_REPORT_TARGET_ONLY`, set only there, limits it to `target/` and free
space. It sizes `target/` first and warns past the mark, compared in KiB; a `du` that exits
non-zero after its total is a lower bound and still warns; a read with no number never ends the
report (commits 36fc0108, 6f9d117f, f164143b, 20657504). Pins and splice runs: #922's body table.
