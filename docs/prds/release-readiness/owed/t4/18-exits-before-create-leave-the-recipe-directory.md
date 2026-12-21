# owed/release-readiness/t4/18 — A launch that ends before create leaves the recipe's directory behind
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-21 — the t4/12 fix (fix/recipe-dir-cleanup), on the release-readiness arbiter's ruling rr-recipe-dir-cleanup-1, not the operator's (paraphrased: fix the create's failure arms only; the earlier exits are owed); number assigned by the orchestrator

## The gap

`recipe_launch` (`crates/proxenos-kernel/src/recipe_launch.rs`) prepares the harness image's
directory, `<collection>/<recipe id>/`, before its pre-issue mints. Since owed `t4/12`, a create
the registry refuses removes that directory when the launch made it and it is still empty
(`harness_folder::remove_created_recipe_dir`). The exits between the prepare and the create
do not: the two stops for a caller already gone (`RecipeLaunchError::Stopped`, t13/22) and the
eight `?` exits of the pre-issue mints (the lifecycle, the network policy, the fleet seats'
`SshDial`, the agent forward, and the credential handles' checks and issues). Each leaves the
empty 0700 directory, as a refused create did before t4/12.

## Bounds

- The directory is empty, private, in the user's own collection and keyed by the recipe id; the
  next launch of that recipe reuses it. A mint fails only on an engine or store fault; a stop
  needs the caller gone during the launch.

## Candidate fix

- Call the create arms' removal on the two `Stopped` returns too (explicit exits, same helper).
- For the `?` exits, one exit path for everything after the prepare (the pre-issues in an inner
  function whose error the outer one handles), rather than a guard that removes on drop, which
  would do blocking filesystem work from `Drop`.
