# owed/release-readiness/t13/22 — a launch never consults its fired stop before the pre-issues or the create

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-10-29 — #778's `/review high fable` (a summary-listed finding, at `recipe_launch_until`'s create); the operator ruled it not changed in #778, file owed (rr-t13-11-16 R5); number confirmed by proxenos-cf
> **Fixed:** PR #782, abc17922, ef406db8, 1f9b3fd4 and e897f5ba (2026-10-29) — merged 00ed9285 (2026-10-30); the item's first candidate fix, as the Shipped section below states: `recipe_launch_until` checks its stop before the first pre-issue, and again before the create after revoking its pre-issues, returning `Stopped` (wire `unavailable`); a create already under way is never interrupted; tag 84's behaviour change was ruled; deviation: none. Pinned by `recipe_launch::a_launch_whose_caller_is_already_gone_mints_nothing` and `recipe_dispatch::a_sync_launch_whose_client_goes_during_its_pre_issues_never_creates` (`proxenos-kernel::integration`), proved to discriminate at main 024850cb (record T13s): splice 22-A (`894135e36cc0ac29`, no check before the pre-issues) discriminate `20261118-001833Z-54952-000000` MET at `recipe_launch.rs:3063` ("nothing minted"); splice 22-B (`fb290b0ce43034e0`, no check before the create) `20261118-001849Z-58129-000000` MET at `recipe_dispatch.rs:1209` ("no create after the client went"); each 1 selected / 1 failed; control `20261118-001529Z-16753-000000` VIOLATED, 5 selected / 5 passed. Residuals as the Shipped section states (the sync door test's 300 ms EOF wait; a stop after the last check still gets a create).

## Shipped

The commit after it on `release-readiness/t13-22-stop-before-create` (2026-10-29) — `recipe_launch_until` checks its `ExecStop` just before the first pre-issue (a fired stop mints nothing; any harness folder or image directory prepared before it stays, as a create refusal leaves it; the local review round had put a second check before the folder work, which #782's delta showed no test could pin apart from this one, so it was dropped for this single, splice-proven check) and again just before `create_sandbox_in_process` (a fired stop revokes the pre-issues through `revoke_after_failed_create`, which now takes the revocation's reason, with the free-text reason `recipe_launch: its caller is gone` so the chain does not read as a failed create, then stops), returning the new internal `RecipeLaunchError::Stopped`, mapped through `recipe_launch_error_wire_code` to the existing `unavailable`, and marking the stop as having ended the launch (as the ready wait does), so the sync door's shutdown arm answers a stopped launch; a create already under way is never interrupted; no new wire code, audit kind, registered reason or tag; deviation: none from the item's first candidate fix (the operator's rulings rr-t13-11-16 and rr-t13-11-21, 2026-10-29); behaviour change on tag 84: a sync launch whose client goes (or whose request is followed by another frame, or whose daemon begins shutting down) before its create no longer creates, where it used to create a sandbox no one held; pinned by `a_launch_whose_caller_is_already_gone_mints_nothing` (kernel: a pre-fired stop mints nothing, creates nothing, ends the launch), `a_sync_launch_whose_client_goes_during_its_pre_issues_never_creates` (tag 84: the client gone while the launch is parked at its first pre-issue; no create, the launch revokes its own pre-issues, the session closes `client_disconnect`) and `an_async_launch_minting_before_its_seal_never_creates` (tag 92: the teardown parked between firing the job's stop and its sealing revoke, a test seam; the job mints, then revokes its own pre-issues and never creates, before the close's revoke runs), and the `Stopped` row of `recipe_launch_error_wire_codes_are_the_pinned_table`, each red under a hand splice (no check before the pre-issues: the kernel test; no check before the create: both door tests; the check without its revoke: both door tests); residuals: the sync door test gives the socket's EOF 300 ms to reach the door's watcher before releasing the launch, since the door's stop is not observable from outside (a slow runner would fail it, never pass it falsely); a stop before the create leaves what a create refusal leaves: a prepared harness folder or image directory stays on disk, and the launch's credential handles stay as rows, disarmed because each use re-validates its revoked capability; the sync door's watcher fires its stop asynchronously, so a client that goes in the instant between the check before the create and the create itself still gets a create, which runs to its end (t13/11's accepted mid-create state).

*Note (2026-12-21): a stop before the create no longer leaves the image directory. `t4/18` removes
`<collection>/<recipe id>/` there if the launch made it and it is still empty, as a create refusal
has done since `t4/12`. A prepared harness folder still stays.*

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
