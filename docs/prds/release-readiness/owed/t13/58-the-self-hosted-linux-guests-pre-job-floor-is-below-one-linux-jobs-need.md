# owed/release-readiness/t13/58 — the self-hosted linux guests' pre-job floor is below one linux job's need

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester: a `linux` check on a warm guest can fail
> loudly with ENOSPC. A PR run is re-run; since 2026-12-09 merge-queue runs go to the guests too,
> where the same failure ejects the entry, which is enqueued again on fresh merge words: a
> landing's delay, never a silent pass. After the flip the
> guests stay in PR CI for same-repository branches (rr-rel3-split-1), so the re-runs go on: a
> nuisance, not a gate (`docs/release-engineering-followups.md:700-780`) (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-05 — #808's delta review (`/review 0bf088bc..` xhigh, run 42010871951, findings 1 and 4), filed owed by the arbiter's ruling grant-plane-ci-6; number assigned by proxenos-cf

## The gap

PR CI's `linux` job runs on the self-hosted guests (`vars.LINUX_RUNNER`). Each guest makes sure
a job starts with at least a pre-job floor of 25 GiB free. One `linux` job on a warm guest
needs more than that, so a job that starts near the floor runs out of disk partway through:

- hlin-1, #808's PR run 41947044007 attempt 1: 28G free of 95G at job start; ENOSPC in the
  last build step ("test (firecracker live tier, self-hosted only)"), with 514M free at the end.
  The job consumed ~27.5 GB: in-tree `target` 56290 MiB at the end, `ci-app-cache`
  24490 MiB, `.cargo` 1542 MiB.
- syn-1, #813's linux lane, run 41973268647: 27G free of 95G at job start; ENOSPC, with
  1.6G free at the end.

#808's "spike pins" step adds `spikes/iroh-mesh/target` (~5 GB on a cold build: 1569 MiB
after "spike check", 4991 MiB after "spike pins", hosted run 42000084266). That target
persists on the guests like the other in-tree targets (`git clean -ffd` keeps ignored files).

## Bounds

- The hosted runs (main pushes and the failover; the merge queue's until 2026-12-09, when its
  `linux` runs moved to the guests and share this gap) are fixed separately: #808's
  `d279415e` frees ~11 GB more on hosted only, and the hosted job ends with 10 GiB free
  (run 42005743048).
- The floor lives in the guests' host configuration, outside this repo. Raising it is an
  infra change made at the next guest rebuild, and out of #808's scope.
- A guest failure here costs a re-run on a cleared guest, or in the merge queue an ejection
  and a re-enqueue on fresh merge words. It is not a silent pass: the ENOSPC fails the
  required `linux` check.

## Candidate fixes

- Raise the pre-job floor to cover one job's measured need: ~28 GB on a warm guest per the
  hlin-1 run, plus margin.
- Clean `spikes/iroh-mesh/target` after "spike pins" on the guests only. That costs the
  guests' warm spike cache: every guest job then rebuilds the spike cold (~3 min).
