# owed/release-readiness/t9/01 — A CI check that builds the Firecracker guest twice and compares

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user or tester: a guest that stops being reproducible goes
> unseen until someone compares job-log shas by hand. REL-5's control is a hand run and does not
> need a CI lane. (The item's own trigger names "minutes free, or the first tagged release".)
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — release-readiness/T9 (kickoff Q4, reversible default)

## The gap

Nothing in CI notices when the guest stops being reproducible. The
`guest-image-firecracker` job checks only `vmlinux` against
`FCGUEST_VMLINUX_SHA256`; the rootdisk and the archive are built and printed,
never compared. T9 measured the archive stable across six hosted runs
(`d869c867…`, 2026-10-16) by reading job logs by hand.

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
