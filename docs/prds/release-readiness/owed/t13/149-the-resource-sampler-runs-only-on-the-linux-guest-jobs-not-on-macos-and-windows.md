# owed/release-readiness/t13/149 — The resource sampler runs only on the Linux guest jobs, not on the macOS and Windows runners

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-09 — the shared-base-image lane (t13/144's proof), from its plan's sampler scope; number assigned by the orchestrator

## The gap

`scripts/ci-resource-sampler.sh` samples CPU, memory and I/O pressure, memory, swap, `/tmp` and
disk use every 5 s on the Linux CI jobs that run on the self-hosted guests (`linux`,
`linux-app-check`, `linux-app-build`). It writes one log artifact and a peak table in the step
summary, and it never fails a job. The macOS and Windows jobs on their self-hosted runners have
no such sampler, so a resource limit there (memory pressure, disk, a temp-directory quota) shows
up only as a failed test.

## Bounds

- Informational only. No job's result depends on it.
- The Linux sampler reads `/proc/pressure`, `/proc/meminfo`, `df` and the runner user's `/tmp`
  quota (`quotactl_fd`, through `python3`). Neither `/proc` file exists on macOS or Windows.
- Its overhead on the Linux guests is not measured yet. Nothing is measured on macOS or Windows.
- The quota reader starts `python3` on every sample, about 2,000 times in a 3 h job: an input to
  that overhead measurement.

## Candidate fix

- macOS: `vm_stat`, `memory_pressure` and `df` under `nice`, in the same start/stop/upload
  shape. Gated on a measured overhead from one run on the self-hosted macOS runner.
- Windows: `typeperf` counters (memory, disk, processor queue) at a 5 s interval, with the same
  bounds: a log cap, a self-deadline, every step `continue-on-error`.
- Or keep it Linux-only and record that as a limitation, if no macOS or Windows failure ever
  needs the numbers.
