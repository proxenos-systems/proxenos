# owed/release-readiness/t9/01 — A CI check that builds the Firecracker guest twice and compares

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user or tester: a guest that stops being reproducible goes
> unseen until someone compares job-log shas by hand. REL-5's control is a hand run and does not
> need a CI lane. (The item's own trigger names "minutes free, or the first tagged release".)
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — release-readiness/T9 (kickoff Q4, reversible default)
> **Fixed:** PR #1136 (2026-12-27) — shipped scripts/rebuild-guest-image.sh::expect; deviation the second build runs at each tag and each Monday and not on main's own builds, so a Firecracker guest that stops being reproducible on main shows at the next tag and not at the commit that caused it, a failure prints the two hashes and not the files that differ, and no tag has run it yet; pin scripts/test-guest-release.sh::another-hash; run 20261228-062310Z-89615-000000 MET 176/1; applies when a release is tagged, or the weekly run finds a published release

## The gap

Nothing in CI notices when the guest stops being reproducible. The
`guest-image-firecracker` job checks only `vmlinux` against
`FCGUEST_VMLINUX_SHA256`; the rootdisk and the archive are built and printed,
never compared. T9 measured the archive stable across six hosted runs
(`d869c867…`, 2026-10-16) by reading job logs by hand.

**Shipped so far, with t9/163's second change.** `scripts/rebuild-guest-image.sh` builds a guest, compares its hash and
fails on another one. Two workflows run it on a second machine:
- `release.yml`, at each tag, for the macOS and the Firecracker guest: no draft unless both come out equal.
- `guest-rebuild.yml`, each Monday, for the newest published release, and for the Windows guest of `main`.

Tried on 2026-12-27 in run 52206888840: all three guests came out equal on the second machine (t9/03).

**What it does not see.** An ordinary build on `main` is still not compared. If the Firecracker guest of `main` stops
being reproducible, the next tag shows it, not the commit that caused it. A failure prints the two hashes, not the files
that differ.

## Bounds

Actions minutes are tight through month end (#650), and a second guest build
is ~4 minutes of a hosted runner per run. Trigger: minutes free, or the
first tagged release.

## Candidate fixes

- A job (or a step in `guest-image-firecracker`, on a schedule only) that
  builds the rootdisk twice in fresh `OUT_DIR`s and fails on a differing sha,
  printing the per-file and `ea_list` diff.
- Cheaper: record each run's archive sha in the job summary and compare it
  with the previous main run whose image inputs were identical.
