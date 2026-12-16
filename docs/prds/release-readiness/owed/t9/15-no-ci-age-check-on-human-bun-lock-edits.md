# owed/release-readiness/t9/15 — no CI age check on a bun.lock change a person makes
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** before public launch: A `bun.lock` change in a person's PR can add a release
> younger than 3 days (a resolve that skips the setting, or a hand edit) and only review would
> catch it; a lockfile line carries no date, and the frontend's packages ship inside the desktop
> app. Once the repository is public, such a PR can come from outside the team. Cargo's twin
> already runs on every PR. No gate criterion names it; the gate was approved as a judgment call
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), by the operator ruling of 2026-10-21
> **Fixed:** PR #950 (2026-12-16) — shipped: `scripts/check-bun-lock-age.sh`, run by CI's `app` job on
> every PR before the install (705c3ba6, 5d222b8b): `bun-lock-age.ts` over a person's `app/bun.lock`
> change against the base lock (new releases at least 3 days old; each changed entry's dependency lists
> and integrity equal to the registry's), exempting exactly the targets of `bun audit fix --dry-run
> --json` over the BASE lock, with the verify job's guards (a plan was given; the copy was not written
> and gained no `node_modules`); deviation: no exceptions file (the operator's pick, rr-bun-lock-age-1),
> so a fix bun does not pick itself still waits 3 days; pins, `autofix-table`'s pr-gate rows, one cited
> batch at a3c895aa, each run printing all 61 rows; panoptest grades these verdicts weak (exit code
> only), so each run's PASS and FAIL counts are the evidence: splice S8 (`d958a8fa89f7d6ea`), no
> targets: `20261216-082725Z-51787-000000` VIOLATED, 60 PASS, 1 FAIL (b_target); S9
> (`0f8f5fdd23fcae15`), the dry run over the PR's lock: `20261216-082729Z-53028-000000` VIOLATED,
> 59 PASS, 2 FAIL (b_over_base; b_plan_writes, because the splice puts the copy back and so undoes
> that row's write); S10 (`8b4faff28abd05f8`), no plan guard: `20261216-082732Z-54304-000000`
> VIOLATED, 60 PASS, 1 FAIL (b_no_plan); S11 (`3f1b12860557ab34`), no write guard:
> `20261216-082736Z-55569-000000` VIOLATED, 59 PASS, 2 FAIL (b_plan_writes, b_plan_installs); S1
> (`220479a2df415b4a`), no node_modules check: `20261216-082739Z-56975-000000` VIOLATED, 60 PASS,
> 1 FAIL (b_plan_installs); S2 (`0359cedbee930825`), a missing base file not refused:
> `20261216-082743Z-58271-000000` VIOLATED, 58 PASS, 3 FAIL (the three b_no_base_* rows); control
> `20261216-082747Z-59528-000000` MET, 61 PASS, 0 FAIL

## The gap

The package-age rule (3 days in every ecosystem, operator ruling 2026-10-21) is enforced for bun in
two places: `app/bunfig.toml`'s `minimumReleaseAge` steers every resolve, and the advisories lane's
verify job (`frontend-autofix-verify`, report-only, no token) runs `scripts/advisories/bun-lock-age.ts`
over the lane's own lockfile before it offers it. A `bun.lock` change in a person's PR (including one
committing the lane's offered lockfile by hand) gets only the first: a resolve that skips the setting
(another bun version, `--minimum-release-age=0`) or a hand edit can add a fresh release, and only
review would catch it. Cargo's twin of this check runs on every PR
(`scripts/check-cargo-lock-age.sh`).

## Candidate fix

A CI step on PRs that touch `app/bun.lock`: `bun-lock-age.ts` against the merge commit's first
parent, with an exceptions file in the Cargo check's shape (`name@version GHSA-…`) for an advisory's
fixed release, since a person's PR has no recomputed audit delta to exempt it.
