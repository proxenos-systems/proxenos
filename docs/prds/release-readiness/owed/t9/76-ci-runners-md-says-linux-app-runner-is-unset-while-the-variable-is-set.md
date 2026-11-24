# owed/release-readiness/t9/76 — ci-runners.md says LINUX_APP_RUNNER is unset while the variable is set

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-11-19 — docs-lane-g, from proxenos-cf's kickoff for the 2026-11-19 docs lane (its item 3); number assigned by proxenos-cf
> **Fixed:** d3a48d0fcd4965737f95a51144b98d21845194d7 (2026-11-19) — corrected the two lines of `docs/build/ci-runners.md` (:17, the `linux-app-check`/`linux-app-build` row; :49, the hlin / syn row) from "unset"; f2fc6022c0387464357f1d9e8f5a1e000709dd5d (2026-11-20) rewords them to state no live value, and narrows :94 to the `linux` job. Deviation: the workflow comment below is not fixed here; owed t9/83. No pin: the change is prose, and a sentence has nothing executable to splice.

## The gap

At `e74c5c74`, `docs/build/ci-runners.md` said the repo variable `LINUX_APP_RUNNER` was unset
"since 2026-10-08": line 17 ("while the lever is unset (since 2026-10-08)") and line 49 ("unset
since 2026-10-08"). On 2026-11-19, `gh variable list` printed `linux-vm`
for `LINUX_APP_RUNNER`, with the update time `2026-10-15T01:58:20Z`. `ci.yml` lines 1251 and 1433 read
`runs-on: ${{ vars.LINUX_APP_RUNNER || 'ubuntu-22.04' }}`.

The fix-forward names no date and claims no live value for the variable; :17 states both arms, and each line cites the command.

## Other lines the review named

- `docs/build/ci-runners.md:94` ("so the guests serve only pull requests"): fixed. It is about the
  `linux` job, which is hosted on queue and main-push runs, and the guests serve the app jobs on
  every main push while the lever points at them; it now says the guests run `linux` for pull requests only.
- `docs/build/self-hosted-ci-runner.md:772-773`: rows of its "First milestones" table; :773 names `frigg-ci`. History; unchanged.
- `.github/workflows/ci.yml:1245-1246`: a workflow comment; this PR changes docs only, so it is unchanged here; owed t9/83.
- `.github/workflows/nightly-cache-refresh.yml:87-91` and `docs/build/self-hosted-ci-runner.md:922`, `:1004`, `:1053`: conditionals and a
  kill-criteria action (what happens when the variable is unset); `docs/build/self-hosted-ci-runner.md:620`: a list of lever names to
  delete at the visibility flip. None claims a live value; unchanged.
