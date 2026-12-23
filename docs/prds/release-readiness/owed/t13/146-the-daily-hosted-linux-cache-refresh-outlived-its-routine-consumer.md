# owed/release-readiness/t13/146 — The daily hosted `linux` cache refresh outlived its routine consumer

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — the queue-on-guests change (ci/queue-linux-on-guests), from its PR review's finding 9, filed on the operator's pick (rr-919-triage-1); number assigned by the orchestrator

## The gap

`linux-hosted-cache.yml` refreshes `main`'s hosted `linux` cache entry daily (`cron:
"41 10 * * *"`) and on every change to a Cargo, lockfile or toolchain file on `main`. A run whose
restore is an exact hit only restores the entry (keeping it from ageing out) and builds nothing; a
miss builds and saves it. Its routine consumer was the hosted queue run, which moved to the guest
pool on 2026-12-09. The entry now serves only a rare `main` push that `preflight` runs and the
failover. Each rebuild spends hosted minutes (about 30 or more per run, a review estimate, not
measured), each run spends at least a restore, and the entry is several GB
in a repository near its 10 GB cache budget, where it can evict caches the live lanes restore.

## Bounds

- Cost only: no check reads the entry's age, and a cold failover run is slower, not wrong.
- Not measured: the refresh's minutes and the entry's size on this commit.

## Candidate fix

Refresh weekly or on dispatch only, or only while `LINUX_RUNNER` is unset. A weaker schedule
can let the entry age out, since the daily exact-hit restore is what keeps it, so the failover's
first run can build cold even with the key-input push trigger (Cargo.toml, Cargo.lock, the
toolchain files, .cargo/config.toml) kept. Decide with t13/145, whose canary would restore the
same entry.
