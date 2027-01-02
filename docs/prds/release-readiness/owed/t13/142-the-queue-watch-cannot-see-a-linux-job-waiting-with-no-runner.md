# owed/release-readiness/t13/142 — The queue watch cannot see a `linux` job waiting with no runner

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-12-09 — the queue-on-guests change (ci/queue-linux-on-guests), from its local round 2's pre-check triage (rr-queue-guests-stall-1 names the watch it relies on); number assigned by the orchestrator
> **Fixed:** PR #922 (2026-12-09) and PR #928 (2026-12-11) — shipped tools/fleet/enqueue.sh::self_hosted_stalls; deviation #928 (owed t13/150) reads every self-hosted job, not linux alone, names each once per run and job, and holds a job while a sibling of the run in progress on a runner asked for all its labels (four limits, in t13/150's close), the line never prints the labels (rr-cif-plan-1), hosted is decided by label prefix, which assumes no self-hosted label starts with one, the wait counts from the job's creation, which comes after its needs finish, and it has not run against a real pool outage; pin tools/fleet/test-enqueue.sh::watch-stall-fires; run 20261211-083423Z-40552-000000 VIOLATED; applies when enqueue.sh --watch runs (and under --resume, which sets the same watch, though no pin runs the stall path under --resume) and the PR's newest merge_group run has no conclusion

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

- Report-only either way. Unsetting the lever and re-enqueueing stay the operator's acts. *(2027-01-02: an entry taken out for a runner outage may be enqueued again without a person, rr-operator-3898. Unsetting the lever stays theirs.)*
- A stall costs a landing's time, never a silent pass: an ejected entry leaves the queue unmerged.
- Not measured: no pool outage has happened with queue runs on the guests.

## Candidate fix

In `--watch`, also read the newest `merge_group` run's jobs (`gh run view <id> --json jobs`) and
print a line naming the run and the wait when the `linux` job has been `queued` with no runner
for longer than a threshold (default a few minutes, overridable). The exit status is unchanged.

What shipped (commits 3f7f98d2, 6f9d117f, 6fc51691, f164143b): the threshold is
`ENQUEUE_STALL_SECS` (default 300), and the line prints once per run. It stays silent below the
threshold, when every label is a GitHub-hosted image name (`ubuntu-`, `windows-`, `macos-`), once
the job has a runner or has started, on a wait that is not a whole number, on a run with no
`linux` job and on a failed jobs read; a concluded run's jobs are never read. Pins and splice
runs: #922's body table.

Superseded by PR #928 (owed t13/150): `self_hosted_stalls` replaced `linux_stall`, the line is once per
run and job, and a run with no `linux` job is no longer silent. #922's run 20261210-024900Z-55085-000000
proved the pin on linux_stall; #928's body table holds its pins and splice runs.
