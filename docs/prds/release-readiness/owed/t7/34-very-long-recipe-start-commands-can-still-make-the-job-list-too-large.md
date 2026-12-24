# owed/release-readiness/t7/34 — very long recipe start commands can still make the job list too large

> **Status:** Owed
> **Kind:** limitation
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (the operator's pick of 2026-12-23).
> **Filed:** 2026-12-23 — the plan and the local round of the fix for t7/33; number assigned by the orchestrator

## The gap

`job_list` sends every job that a session keeps, 256 at most, with its result in one IPC frame of 16 MiB. A launch's
result holds the setup command's report, cut to 48 KiB, and also the recipe's own start command (`entrypoint`), which has
no limit: `validate_argv` in `crates/proxenos-recipes/src/types.rs` refuses only an empty one. 48 KiB for each report
leaves 16 KiB per job for all the rest. With longer start commands, a list of many finished launches does not fit its
frame, and the caller's connection ends.

## Bounds

- By reading, not run.
- With a start command of 64 KiB it takes about 150 launches in one session whose setup reports are at their limit, or
  256 with no setup output at all.
- The person who registers the recipe writes its start command. A program in a sandbox cannot bring it about.
- `job_status`, for one job, still answers. Older than the limit on the setup report, which made it rarer.

## Candidate fix

A limit on the size of a recipe's start command when it is registered or updated, or a job list that sends no results.
The second changes what the list means for every client.
