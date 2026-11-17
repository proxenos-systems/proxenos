# owed/release-readiness/t9/15 — no CI age check on a bun.lock change a person makes
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** before public launch: A `bun.lock` change in a person's PR can add a release
> younger than 3 days (a resolve that skips the setting, or a hand edit) and only review would
> catch it; a lockfile line carries no date, and the frontend's packages ship inside the desktop
> app. Once the repository is public, such a PR can come from outside the team. Cargo's twin
> already runs on every PR. A judgment call: no gate criterion names it; `after 1.0` is the
> alternative (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), by the operator ruling of 2026-10-21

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
