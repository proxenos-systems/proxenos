# owed/release-readiness/t13/150 — The queue watch does not report a job other than linux waiting on its self-hosted runner

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-12-09 — ci-followups local round 1 (ci/windows-size-guard-and-stall-line), pre-check P2, arbiter triage rr-cif-round1-1; number assigned by the orchestrator
> **Fixed:** PR #928 (2026-12-11) — shipped tools/fleet/enqueue.sh::self_hosted_stalls; deviation the line never prints the labels, hosted is decided by label prefix, which assumes no self-hosted label starts with one, a job is not named while a sibling of its run in progress on a runner asked for every label it asks for, and that hold has four limits read from the code and docs/build/ci-runners.md, not measured: on a pool of several runners, members that are down are not named while one of them serves a sibling of the run, only siblings in the same run count, so a job waiting behind another run's job on a one-runner pool is named, the wait counts from the job's creation, so a sweep between a sibling's end and the waiting job's runner names it once with its whole wait, and a runner that dies mid-job keeps its job in progress and the jobs behind it held until GitHub gives up on that runner, and it has not run against a real pool outage; pin tools/fleet/test-enqueue.sh::watch-stall-windows-job; run 20261211-083346Z-15710-000000 VIOLATED; applies when enqueue.sh --watch runs and the PR's newest merge_group run has no conclusion

## The gap

`tools/fleet/enqueue.sh --watch` prints a line when the PR's newest
`merge_group` run's `linux` job waits with no runner (owed t13/142). Only
`linux` is read: any other job waiting on a self-hosted runner is not reported
(windows, macos, ios through WINDOWS_RUNNER, MACOS_RUNNER, IOS_RUNNER;
linux-app-check and linux-app-build through LINUX_APP_RUNNER, which can name
the same guest pool). Each variable routes its jobs to the runners it names
when set, and none fails over by itself: unsetting the variable moves only
jobs queued after it. If such a runner is offline, the job waits with no
runner and the watch prints no stall line until the queue's 120-min check
timeout ejects the entry.

## Bounds

- Report-only either way; unsetting a lever and re-enqueueing stay a person's acts. *(2027-01-02: an entry taken out for a runner outage may be enqueued again without a person, rr-operator-3898. Unsetting the lever stays theirs.)*
- A stall costs a landing's time, never a silent pass: an ejected entry leaves the queue unmerged.

## Candidate fix

Select every job of the run that is queued with no runner on labels that are
not all GitHub-hosted image names, and name each such job (never its labels)
in the line, once per run and job.
