# owed/release-readiness/t4/12 — A VM-tier create refusal leaves the recipe's directory behind
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None: Nothing a user notices: a refused virtualized-tier launch leaves one empty
> 0700 directory in the user's own collection, and the next launch of that recipe reuses it
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), the #701 delta review; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: file it; a pre-mint tier gate at the review cap is new mechanism)

## The gap

`recipe_launch` (`crates/proxenos-kernel/src/recipe_launch.rs`) prepares the harness image's
directory, `<collection>/<recipe id>/`, after every refusal made before create and before the
first mint (`prepare_harness_image_dir`). The VM tier's availability is checked only at create,
in the sandbox registry. So on a host without Firecracker, a launch of a VM-floor recipe is
refused `unavailable` with that directory already created: an empty 0700 directory stays in the
user's own collection. The kernel has no pre-mint VM-tier availability gate (T7f added one only
for the container opt-in), and the folder tier behaves the same on any create failure (the folder
stays, the reservation is released; `a_failed_create_releases_the_folder`).

## Bounds

- The directory is empty, private, in the user's own collection and keyed by the recipe id; the
  next launch of that recipe reuses it.

## Candidate fixes (unverified)

- A pre-mint VM-tier availability gate in `recipe_launch`, beside the container opt-in's.
- Or, on a create failure, remove the levels this launch created while they are still empty
  (`prepare_image_dir` already returns whether it created a level).
