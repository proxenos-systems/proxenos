# owed/release-readiness/t9/76 — ci-runners.md says LINUX_APP_RUNNER is unset while the variable is set

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-11-19 — docs-lane-g, from proxenos-cf's kickoff for the 2026-11-19 docs lane (its item 3); number assigned by proxenos-cf
> **Fixed:** d3a48d0fcd4965737f95a51144b98d21845194d7 (2026-11-19) — the two lines of `docs/build/ci-runners.md` (:17, the `linux-app-check`/`linux-app-build` row; :49, the hlin / syn row) now say the lever is set and cite `gh variable list`, which prints `linux-vm`. No deviation. No pin: the change is prose, and a sentence has nothing executable to splice.

## The gap

At `e74c5c74`, `docs/build/ci-runners.md` said the repo variable `LINUX_APP_RUNNER` was unset
"since 2026-10-08": line 17 ("while the lever is unset (since 2026-10-08)") and line 49 ("unset
since 2026-10-08"). On 2026-11-19, `gh variable list` printed `linux-vm`
for `LINUX_APP_RUNNER`, with the update time `2026-10-15T01:58:20Z`. `ci.yml` lines 1251 and 1433 read
`runs-on: ${{ vars.LINUX_APP_RUNNER || 'ubuntu-22.04' }}`.

The fix cites the command and names no date for the variable.
