# owed/release-readiness/t9/144 — Daemon tests on a Mac sometimes time out waiting for proxd to start

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None: nothing a user meets. A local gate on a Mac can go red with no fault in the
> change, and a second run is the workaround.
> **Filed:** 2026-12-16 — three red local gates in two worktrees within ten minutes

## The gap

Three local gates on one Mac failed between 23:15 and 23:24 PST on 2026-12-15, in `proxenos-daemon::integration` tests that start a real proxd. Each failure read "discovery file did not appear in 30s": proxd had not finished starting within the tests' 30-second wait.

- Worktree 1, a change to three JSON files under `docs/`: 17 tests in each of two runs, the same 17. A third run on the same files passed at 23:27.
- Worktree 2, a change to the app's JavaScript dependencies: 6 tests in one run. That run failed later with "No space left on device", so the disk was nearly full at some point in it.

**The cause is still not known.** The measurement below did not reproduce the failure.

**What was measured (2026-12-21, one Mac, built from 38fd8cd1).** 547 starts of proxd in 27 runs, 1 to 51 at once, each on a fresh state directory. Every one became ready. None took more than 30 s; the slowest took 20.0 s, with 51 at once.

- **The guest image unpack was nearly all of a start.** With 17 at once and no re-signing, a start took 9.4 to 11.1 s with the unpack and 0.6 to 0.7 s with the image already in place.
- **Re-signing cost up to 4.3 s more.** The tests sign proxd again before each start, and that time falls inside the 30-second wait.
- **Neither CPU load nor the number of starts was enough.** With 15 busy processes beside 17 starts, the slowest took 12.7 s.

**What shipped.** PR #985. The tests share one unpack of the guest image per target dir, and each state directory gets its own copy before proxd starts. This removes the largest measured cost; it is not shown to remove the failure. With the image copied in, 51 of 51 starts were ready within 3.9 s, against 8.4 to 19.8 s before, on that Mac at a load of 32 to 39.

A wait that still times out now also says how long it took, the free disk space, and which images were in place.

## Bounds

- **A nearly full disk is a lead, not a finding.** The red runs are consistent with it: 17 unpacks write about 11 GB, about 8 GiB free was noted that night just after them (noted then, not measured in this work), and the run that passed came after a cleanup. All the measured starts had about 615 GiB free, so this was not tested.
- At least one failed start was slow, not stuck: its proxd had logged a line that comes after the unpack.
- In worktree 2's run, four other daemon tests passed at the moment six failed.
- Most of these tests run proxd at log level `warn`, so an empty proxd log does not show where the start stopped.
- `join_e2e::a_joined_machine_starts_on_what_the_join_installed` still runs proxd's own unpack.

## Candidate fix

Wait for the next failure and read what its error now says: little free space, or no image in place,
points at the disk. If the space is ample and the image is there, look at the re-signing next: proxd
could be signed once per build, which needs a rule for when it changed. A longer wait is the last
choice, because it would also hide a proxd that really does not start.
