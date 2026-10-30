# owed/release-readiness/t13/22 — a launch never consults its fired stop before the pre-issues or the create

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-10-29 — #778's `/review high fable` (a summary-listed finding, at `recipe_launch_until`'s create); the operator ruled it not changed in #778, file owed (rr-t13-11-16 R5); number confirmed by proxenos-cf

## Shipped (the item stays Owed)

The commit after it on `release-readiness/t13-22-stop-before-create` (2026-10-29) — `recipe_launch_until` checks its `ExecStop` before the managed-harness reservation (a fired stop reserves no folder, prepares nothing on disk and mints nothing; moved there by the local review round), again after the folder work and just before the first pre-issue (a stop during that work mints nothing; the prepared folder stays, as a create refusal leaves it; added by #782's review) and again just before `create_sandbox_in_process` (a fired stop revokes the pre-issues through `revoke_after_failed_create`, which now takes the revocation's reason, with the free-text reason `recipe_launch: its caller is gone` so the chain does not read as a failed create, then stops), returning the new internal `RecipeLaunchError::Stopped`, mapped through `recipe_launch_error_wire_code` to the existing `unavailable`, and marking the stop as having ended the launch (as the ready wait does), so the sync door's shutdown arm answers a stopped launch; a create already under way is never interrupted; no new wire code, audit kind, registered reason or tag; deviation: none from the item's first candidate fix (the operator's rulings rr-t13-11-16 and rr-t13-11-21, 2026-10-29); behaviour change on tag 84: a sync launch whose client goes (or whose request is followed by another frame, or whose daemon begins shutting down) before its create no longer creates, where it used to create a sandbox no one held; pinned by `a_launch_whose_caller_is_already_gone_mints_nothing` (kernel: a pre-fired stop mints nothing, creates nothing, ends the launch; the two pre-mint checks back each other up, so it goes red only with both removed, and neither the folder work's skip nor the second check's own window has a test of its own), `a_sync_launch_whose_client_goes_during_its_pre_issues_never_creates` (tag 84: the client gone while the launch is parked at its first pre-issue; no create, the launch revokes its own pre-issues, the session closes `client_disconnect`) and `an_async_launch_minting_before_its_seal_never_creates` (tag 92: the teardown parked between firing the job's stop and its sealing revoke, a test seam; the job mints, then revokes its own pre-issues and never creates, before the close's revoke runs), and the `Stopped` row of `recipe_launch_error_wire_codes_are_the_pinned_table`, each red under a hand splice (both checks before the pre-issues removed: the kernel test; no check before the create: both door tests; the check without its revoke: both door tests); residuals: the sync door test gives the socket's EOF 300 ms to reach the door's watcher before releasing the launch, since the door's stop is not observable from outside (a slow runner would fail it, never pass it falsely); a stop before the create leaves what a create refusal leaves: a prepared harness folder or image directory stays on disk, and the launch's credential handles stay as rows, disarmed because each use re-validates its revoked capability; the sync door's watcher fires its stop asynchronously, so a client that goes in the instant between the check before the create and the create itself still gets a create, which runs to its end (t13/11's accepted mid-create state).

## The gap

`recipe_launch_until` (`crates/proxenos-kernel/src/recipe_launch.rs`) takes
the caller's `ExecStop`, but consults it only in the setup command's ready
wait (the `NotFound` arms of its poll loop and their `stop.stopped()`
select) and in the `exec_in_until` call that loop makes, never before the
pre-issues or before `create_sandbox_in_process`. An async
launch whose session closes while it is still in its filesystem steps
(`prepare_managed_harness`, the collection check) has its stop fired at
teardown step 8a; if it then mints in the gap before the seal lands
(owed/release-readiness/t13/11), and the create's capability check passes
before the cascade commits, the VM or container create begins and runs to
its end. The cascade revokes those grants, so the sandbox runs with no
authority until a later owner session destroys it: t13/11's stated mid-create
residual, reached slightly more often.

## Bounds

- No authority outlives the session: the late grants are revoked by the
  cascade; what is wrong is a create that no one will hold, after the client
  already went.
- The window is narrow: the job must mint between the stop firing and the
  seal, and the create's check must pass before the cascade commits.

## Candidate fixes (unverified)

- `if stop.is_stopped()` before the first pre-issue and again before
  `create_sandbox_in_process`, returning a refusal (a new internal
  `RecipeLaunchError` variant mapped through `recipe_launch_error_wire_code`
  to an existing code, `unavailable`, as the sync door's stopped launch
  answers). Not an abort of a running create.
- Consequence to rule on: the SYNC door (tag 84) passes its own stop, which
  `await_watching_client` fires when its client goes, so a sync launch whose
  client vanished before the create would no longer create. That changes
  tag 84's behaviour, which is why the operator kept it out of #778.
