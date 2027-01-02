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
- For a tag or an approval, tag-policy, the `desktop-release` reviewer and the tag rulesets still stand behind each one. For a write to a Release, or to the repository's own Actions secrets and variables, nothing does.
- The separate agent identity (`docs/release-engineering-followups.md`) is the real fix for tags and approvals only. For the other two the hook stays the only guard, so these gaps stay open when it lands.
- Today no GHES is in use, and the repo has fewer than 30 releases.

## Candidate fix

One URL-path classifier, shared by `gh api` and the HTTP clients (h7): it would close h5 and h6, and keep future path changes in one place. Plus the small edits for h3, h4 and h10. (h9 was fixed in #819 by operator ruling.)
