# owed/release-readiness/t13/22 — a launch never consults its fired stop before the pre-issues or the create

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Filed:** 2026-10-29 — #778's `/review high fable` (a summary-listed finding, at `recipe_launch_until`'s create); the operator ruled it not changed in #778, file owed (rr-t13-11-16 R5); number confirmed by proxenos-cf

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
