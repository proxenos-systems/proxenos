# owed/release-readiness/t13/25 — a failed pre-issue mid-launch leaves the earlier pre-issues live until the session closes

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A launch that fails partway through its pre-issues (a missing
> credential, a store fault) leaves the grants already minted live in the session with no sandbox
> to use them. In the app's long-lived session they stay until the app disconnects. The owner's
> own authority; no escalation (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — #782's local review round (the fixer pass over the review-fix commit, its finding 3); filed owed per the coordinator's reading of the standing process (a deferral found during the round is an owed item); number reserved by proxenos-cf
> **Fixed:** PR #987 (2026-12-21) — shipped crates/proxenos-kernel/src/recipe_launch.rs::preissue; deviation a mint whose own capability.issued append fails returns no id, so only session close revokes it, a launch dropped by the daemon's shutdown returns no error and runs no clean-up, and handle rows already issued stay, disarmed because each use re-validates its revoked capability; pin crates/proxenos-kernel::a_refused_credential_handle_revokes_the_launchs_pre_issues; run 20261222-010936Z-20290-000000 MET 0/2; applies when always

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

## Shipped

The pre-issues are minted in one inner function, `preissue`, which lists each id as soon as it is
minted. Every error before the launch holds a sandbox now takes one clean-up, which revokes the
listed ids before the launch's own error is returned. `capability.revoked` rows for a failed
pre-issue carry a new reason, `recipe_launch: a pre-issue failed` (`rr-core-plan-2`, the operator's
ruling); the two existing reasons do not change.

The cited runs, at 1ad16175 on macOS, predictions frozen first. Two tests, each run:
`a_refused_credential_handle_revokes_the_launchs_pre_issues` and
`a_mint_that_fails_revokes_the_pre_issues_before_it`. Control `20261222-010929Z-17726-000000`
VIOLATED, 2 passed. Splices, each MET at the predicted assertion:

- a failed pre-issue returns past the clean-up: `20261222-010936Z-20290-000000`, 0 passed, 2 failed;
- the first two ids are listed only after every mint has worked: `20261222-010941Z-23352-000000`,
  0 passed, 2 failed.
