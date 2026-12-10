# owed/release-readiness/t13/150 — The queue watch does not report a job other than linux waiting on its self-hosted runner

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-12-09 — ci-followups local round 1 (ci/windows-size-guard-and-stall-line), pre-check P2, arbiter triage rr-cif-round1-1; number assigned by the orchestrator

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

- Report-only either way; unsetting a lever and re-enqueueing stay a person's acts.
- A stall costs a landing's time, never a silent pass: an ejected entry leaves the queue unmerged.

## Candidate fix

Select every job of the run that is queued with no runner on labels that are
not all GitHub-hosted image names, and name each such job (never its labels)
in the line, once per run and job.
