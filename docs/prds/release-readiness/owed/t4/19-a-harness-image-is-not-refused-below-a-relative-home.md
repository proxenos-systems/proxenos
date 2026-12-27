# owed/release-readiness/t4/19 — A recipe's harness image is not refused below a home that is no absolute path
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-12-27 — the tests of the change that makes every Linux sandbox a micro-VM; older than that change

## The gap

proxd takes the place of its recipe folders from its own environment, `HOME`, or `LOCALAPPDATA`
on Windows (`proxenos_recipes::harness_folder::collection_dir`), and does not ask whether that is
an absolute path. Where a recipe's harness role binds a folder (macOS), the launch refuses the
relative path before it makes anything. Where the role is an image (Linux and Windows), nothing
refuses it: `recipe_launch` makes `<collection>/<recipe id>/` below proxd's working folder and
goes on to the create with a relative image path.

`a_collection_below_a_relative_home_is_refused` pins the refusal, on macOS only.

## Bounds

- It needs a proxd that is started with a relative `HOME` or `LOCALAPPDATA`. A login session sets
  absolute ones.
- That the launch goes on was seen on Linux, in a kernel test with a stand-in for the sandbox
  registry; the folder below the working folder, and Windows, are read in the code. What
  Firecracker or HCS does with the relative path is not measured.

## Candidate fix

Refuse the path for the image too, in `managed_image` before the reservation, in the folder's
words. The test then runs on every system.
