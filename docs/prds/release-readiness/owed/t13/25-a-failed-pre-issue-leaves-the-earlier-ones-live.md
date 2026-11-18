# owed/release-readiness/t13/25 — a failed pre-issue mid-launch leaves the earlier pre-issues live until the session closes

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A launch that fails partway through its pre-issues (a missing
> credential, a store fault) leaves the grants already minted live in the session with no sandbox
> to use them. In the app's long-lived session they stay until the app disconnects. The owner's
> own authority; no escalation (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — #782's local review round (the fixer pass over the review-fix commit, its finding 3); filed owed per the coordinator's reading of the standing process (a deferral found during the round is an owed item); number reserved by proxenos-cf

## The gap

`recipe_launch_until` (`crates/proxenos-kernel/src/recipe_launch.rs`) mints
its pre-issues one by one: the lifecycle and network-policy grants, then
`SshDial`, the agent grants and each declared credential's `CredentialUse`
with its `issue_handle`. Each step exits through `?`. Only the create's
failure paths, and since owed/release-readiness/t13/22 a fired stop before
the create, call `revoke_after_failed_create` on the ones already minted. A
failure partway through the pre-issues leaves the earlier ones live and
session-bound until the session closes. Examples: a credential that is
missing or revoked, so `issue_handle` refuses, or a store or audit fault on a
later `issue`.

## Bounds

- The grants are the owner's own, scoped to what the recipe declares, and
  bound to the launching session; the session's close revokes them. No
  authority beyond what the owner already holds; no escalation.
- What is wrong is that a launch that failed before creating anything leaves
  grants live with no sandbox to use them, for the rest of a long-lived
  session (the app keeps one).
- It predates #782 (it is how the pre-issue path has always ended).

## Candidate fixes (unverified)

- Route every pre-issue failure through the same revoke: wrap the pre-issue
  section so any `Err` revokes `preissued` with its own reason (for example
  `recipe_launch: a pre-issue failed`) before returning the original error.
- The credential-handle loop's partial state (a `CredentialUse` minted, its
  handle refused) is the same case; the handle rows already issued stay,
  disarmed by `use_handle`'s re-validation, as owed t13/19 and t13/22 note.
