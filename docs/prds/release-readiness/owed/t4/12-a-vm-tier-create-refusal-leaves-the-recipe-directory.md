# owed/release-readiness/t4/12 — A VM-tier create refusal leaves the recipe's directory behind
> **Status:** Fixed
> **Fixed:** PR #978 (2026-12-21) — shipped crates/proxenos-kernel/src/harness_folder.rs::remove_created_recipe_dir; deviation only the recipe's own directory is removed and never the collection, which every recipe shares, two launches the removal does not exclude are each refused once with no data lost (a folder-tier launch of the same recipe after an in-place kind change, and a second daemon on the same account that adopted the directory and has not made its image yet), and the exits before the create still leave the directory (owed t4/18); pin crates/proxenos-kernel::a_refused_vm_tier_create_leaves_no_recipe_dir_it_created; run 20261221-205541Z-2104369-000000 MET 0/1; applies when the harness role is the recipe's image, on Linux Firecracker and Windows HCS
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

## The proof (PR #978)

The second candidate fix shipped. Each fault below is a patch applied alone to a clean tree at
3c7891b9, except S6 and S7, at 63459d7a, and run through panoptest's `discriminate`, with the
predictions written first. S5, S8 and their control ran on a native-Linux devbox, the others on
macOS. The Linux and Windows tests use a fake registry: no VM started.

| Fault | What it weakens | Test | Run | Verdict |
|---|---|---|---|---|
| S1 | an adopted directory is removed too | `a_refused_launch_removes_only_the_recipe_dir_it_created` | 20261221-205215Z-91118-000000 | MET, 0 passed, 1 failed |
| S2 | the removal is recursive | the same | 20261221-205239Z-95983-000000 | MET, 0 passed, 1 failed |
| S3 | the two levels are reported as one | `prepare_image_dir_reports_each_level_it_created` | 20261221-205246Z-97932-000000 | MET, 0 passed, 1 failed |
| S4 | the collection is removed too | `a_refused_launch_removes_only_the_recipe_dir_it_created` | 20261221-205254Z-2639-000000 | MET, 0 passed, 1 failed |
| none | control for S1 to S4 | both of those | 20261221-205303Z-6841-000000 | VIOLATED, 2 passed, 0 failed |
| S5 | a refused create skips the removal | `a_refused_vm_tier_create_leaves_no_recipe_dir_it_created` | 20261221-205541Z-2104369-000000 | MET, 0 passed, 1 failed |
| S8 | a create that fails on the capability store skips the removal | `a_create_failing_on_the_capability_store_leaves_no_recipe_dir` | 20261221-205551Z-2107227-000000 | MET, 0 passed, 1 failed |
| none | control for S5 and S8 | those two and `a_refused_vm_tier_create_keeps_a_recipe_dir_that_existed` | 20261221-205540Z-2104194-000000 | VIOLATED, 3 passed, 0 failed |
| S6 | the prepare makes the image file | `prepare_image_dir_creates_the_directory_never_the_file` | 20261221-201658Z-14644-000000 | MET, 0 passed, 1 failed |
| S7 | an adopted level reads as created | the same | 20261221-201708Z-20366-000000 | MET, 0 passed, 1 failed |
| none | control for S6 and S7 | the same | 20261221-201719Z-25110-000000 | VIOLATED, 1 passed, 0 failed |

S6 and S7 re-prove a test the HarnessImage record names, which this fix reworded. Both patches
still apply at 3c7891b9 with no offset, and that test did not change in between.
