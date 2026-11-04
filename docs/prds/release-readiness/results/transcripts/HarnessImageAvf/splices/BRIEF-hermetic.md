# Hermetic splice batch (no VM, no lock): brief for the non-author verifier

Two worktrees. Run every row below with the panoptest `discriminate` suite. These pins need no
VM and no AVF lock, and take no fleet lock. You are not the author of the code under test: you
apply the patch, run, reverse, report.

## Worktrees

- **A**: `~/workspace/proxenos/.claude/worktrees/rr-avf-late-dispatch-pin-order`
  (branch `release-readiness/avf-late-dispatch-pin-order`, origin/main 761fb227 plus one
  commit, the reorder). In A, ALWAYS export
  `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE=<scratch>`.
  Without it, build.rs starts a ~15 min Docker guest build. A is pre-built that way.
- **B**: `<worktree>` (branch
  `release-readiness/avf-harness-image`). In B, NEVER set that variable: B's guest is already
  built and cached, and setting it rebuilds the sandbox crate and everything above it. Leave
  `PROXENOS_LIVE_AVF_TESTS` UNSET in both.

## Patches (T13i's own splices, reused; they live in B)

`P=<worktree>/docs/prds/release-readiness/results/transcripts/T13i/splices`

## Predictions (written by the author before any run)

| row | tree | patch | filter | predicted |
|---|---|---|---|---|
| A0 | A | none (control) | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks)` | VIOLATED (the pin passes on the clean tree) |
| A1 | A | `$P/late-sent-not-read.patch` | same | MET (the late row reads `Graceful`, not `WallClockExceeded`) |
| B0 | B | none (control) | `(package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks)) \| (package(proxenos-avf) & test(=pins::a_failed_build_leaves_no_console_descriptor))` | VIOLATED (both pins pass) |
| B1 | B | `$P/late-sent-not-read.patch` | `package(proxenos-sandbox) & test(=backend::native_macos_vm::tests::a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks)` | MET |
| B2 | B | `$P/console-host-reader-leaks.patch` | `package(proxenos-avf) & test(=pins::a_failed_build_leaves_no_console_descriptor)` | MET (a descriptor left by failed builds) |

## Per row

```
cd <tree>
git status --short | grep -v '^??'     # must print nothing
git apply <patch>                       # skip for a control
panoptest run discriminate --root "$PWD" --print-run-id --param filter='<filter>'
git apply -R <patch>                    # skip for a control
git status --short | grep -v '^??'     # must print nothing again
mkdir -p <worktree>/.claude/runs
cp -R "$PWD/.panoptest/runs/<run id>" <worktree>/.claude/runs/
```

- Run the rows one at a time, A0, A1, B0, B1, B2, never two at once in one tree.
- First run `panoptest list --root "$PWD"` in each tree, and check it names `discriminate`.
- If the run dir isn't under `$PWD/.panoptest/runs/`, find it with `panoptest show <id> --json`
  and copy what it names.
- For each MET, read `panoptest output <id>` and quote the failing test's panic line.
- A row whose `git apply` fails: STOP that row and report it. Never edit a patch or a source
  file.

## Report

Write `<worktree>/.claude/splices/RESULT-hermetic.md`.
For each row: the tree's `git rev-parse HEAD`, the run id, the verdict, the quoted line, and
whether it matched the prediction. Then reply with the same table. Do not commit anything.
