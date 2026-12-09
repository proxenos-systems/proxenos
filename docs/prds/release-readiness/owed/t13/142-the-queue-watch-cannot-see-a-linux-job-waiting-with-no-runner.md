# owed/release-readiness/t13/142 — The queue watch cannot see a `linux` job waiting with no runner

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-12-09 — the queue-on-guests change (ci/queue-linux-on-guests), from its local round 2's pre-check triage (rr-queue-guests-stall-1 names the watch it relies on); number assigned by the orchestrator

## The gap

Since 2026-12-09 the merge queue's `linux` job runs on the guest pool, and nothing fails the pool
over by itself (rr-queue-guests-stall-1). If the pool is down, a queue entry's `linux` job waits
for a runner until the queue's 120-min check timeout ejects the entry. The only repository tool
that watches the queue, `tools/fleet/enqueue.sh --watch`, reads only the PR's newest `merge_group` run's
overall status and conclusion (`gh run list --event merge_group`). It never reads the run's jobs, so a
run whose `linux` job sits unassigned looks the same as a healthy `in_progress` run.

Today a stall is caught by a watch that a session keeps during landings, not by repository
tooling.

## Bounds

- Report-only either way. Unsetting the lever and re-enqueueing stay the operator's acts.
- A stall costs a landing's time, never a silent pass: an ejected entry leaves the queue unmerged.
- Not measured: no pool outage has happened with queue runs on the guests.

## Candidate fix

In `--watch`, also read the newest `merge_group` run's jobs (`gh run view <id> --json jobs`) and
print a line naming the run and the wait when the `linux` job has been `queued` with no runner
for longer than a threshold (default a few minutes, overridable). The exit status is unchanged.
