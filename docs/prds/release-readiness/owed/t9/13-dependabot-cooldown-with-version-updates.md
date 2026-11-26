# owed/release-readiness/t9/13 — add Dependabot `cooldown` if version updates are ever turned on
> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** None: Nothing: version updates are off, so a cooldown would do nothing today. It
> is a note for the change that ever turns them on (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), by the operator ruling of 2026-10-21

## The gap

Dependabot's `cooldown` option delays version-update PRs until a release is N days old. Its docs:
"The `cooldown` option is only available for *version* updates, not *security* updates." Every
entry in `.github/dependabot.yml` sets `open-pull-requests-limit: 0`, so version updates are off and
a cooldown would do nothing today. Security-update PRs bypass it, which is the right exception for
an advisory fix.

## Candidate fix

In the same change that raises any entry's `open-pull-requests-limit` above 0, add `cooldown:
default-days: 3` to that entry (the package-age rule, operator ruling 2026-10-21), and teach
`scripts/check-lockfiles.sh`'s dependabot.yml whitelist the two lines: it refuses any key it does
not know.
