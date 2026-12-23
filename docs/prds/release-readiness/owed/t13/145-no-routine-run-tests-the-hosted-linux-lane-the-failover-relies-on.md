# owed/release-readiness/t13/145 — No routine run tests the hosted `linux` lane the failover relies on

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — the queue-on-guests change (ci/queue-linux-on-guests), from its PR review's finding 2, filed on the operator's pick (rr-919-triage-1); number assigned by the orchestrator

## The gap

Since 2026-12-09 the merge queue's `linux` job runs on the guest pool while `LINUX_RUNNER` is set,
as PR runs already did, and `preflight` skips the `main` push after a green queue run.
`linux-hosted-cache.yml` builds on hosted runners but runs no tests. So while the lever is set no
routine run tests the hosted `linux` lane, and the hotfix runbook's failover (unset
`LINUX_RUNNER`, so runs queued after the unset go hosted) rests on a lane last seen green before
the move. A hosted-only regression (the runner image's disk, AppArmor user
namespaces, `RLIMIT_NOFILE`, ssh tooling) would surface only during a pool outage, when every
re-enqueued entry fails `linux` on hosted, or on a rare `main` push that `preflight` runs (those
runs are hosted).

## Bounds

- A failover's red fails closed: an ejected entry lands nothing.
- Not measured: whether any hosted `linux` test run has happened since the move, and how it went.

## Candidate fix

A scheduled hosted canary: the `linux` job's tests on `main` on a hosted runner, weekly or after
a runner-image change, with a red told the way a nightly red is. It could restore the entry
`linux-hosted-cache.yml` saves (t13/146).
