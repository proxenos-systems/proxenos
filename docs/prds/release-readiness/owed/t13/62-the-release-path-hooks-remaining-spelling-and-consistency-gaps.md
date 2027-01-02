# owed/release-readiness/t13/62 — the release-path hook's remaining spelling and consistency gaps

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** **Gate: before 1.0 / general availability** (arbiter, rr-release-env-25; severity on #819 delegated to the arbiter), as for t13/61.
> **Filed:** 2026-11-06 — #819's scoped `/review 90acce96.. high opus` (run 42320317883); minors filed, not fixed, by operator ruling (the review's bound); number assigned by proxenos-cf

## The gaps

`.claude/hooks/git-destructive-guard.py`'s release-path rules (#819) stop mistakes, not attacks. These spellings and inconsistencies remain:

- **h3:** the curl GraphQL refusal says "branch refs pass" under `gh api graphql`, but gh refuses every updateRef/updateRefs/deleteRef. The hint invites a retry the escape text forbids.
- **h4:** `release-signed-and-announced-version-is-VERSION` reads two hard-coded files. A third `signer sign` site is checked for `--app-version`'s presence, but not for its value.
- **h5:** `gh api` strips only `api/v3/`, so a GHES `api/uploads/` URL is unguarded. The panoptest description puts the GHES-graphql miss under the wrong client.
- **h6:** only the API host is case-insensitive. Path casing, the `/graphql` probe and the approval markers are case-sensitive, and a trailing-dot FQDN (`api.github.com.`) passes.
- **h7:** the HTTP-client path rule is a third hand-kept copy of the gh api path families, and the copies drift (e.g. a REST branch-ref write is refused over curl but passes over gh api).
- **h10:** the version row's `announced` scan counts comment lines; `app_versions` skips them.

## Bounds

- Every one is a spelling gap or a consistency gap in an agent-side guard that stops mistakes.
- Today GitHub's side adds something for tags only: tag-policy, the `desktop-release` environment's rule that no tag older than v0.32 signs, and the tag ruleset that lets nobody move or delete a `v*` tag. Nothing stands behind the other steps. *(2027-01-02: the agents now have an account of their own, so GitHub also refuses them the deployment approval and a change of the rulesets or of that environment, rr-operator-3486.)*
- The separate agent identity adds more, but not for every step. `docs/release-engineering-followups.md` lists for which steps GitHub then refuses an agent, and for which the hook stays the only guard (`owed/release-readiness/t9/193`); for those these gaps stay open.
- Today no GHES is in use, and the repo has fewer than 30 releases.

## Candidate fix

One URL-path classifier, shared by `gh api` and the HTTP clients (h7): it would close h5 and h6, and keep future path changes in one place. Plus the small edits for h3, h4 and h10. (h9 was fixed in #819 by operator ruling.)
