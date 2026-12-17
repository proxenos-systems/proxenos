# owed/release-readiness/t13/157 — the monthly evidence-log batches read cited runs from GitHub, which will keep them only 14 days

> **Status:** Accepted
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Fixed before the first monthly logs batch made after retention is cut to 14 days (rr-owed-monthly-sourcing-1).
> **Filed:** 2026-12-12 — orchestrator, from the operator's go-public SRC-7 option-1 pick (the
> release-readiness PRD's SRC-7); number assigned by the orchestrator
> **Accepted:** the evidence archive's README, "Refreshing" — fixed in the evidence archive, not in
> this repository, so this item's close names no file or run here: the archive's PR 2, merged
> ec6dc1f50f31e726a85f5707f4e5afc1814047ef (2026-12-16); what shipped: the monthly pass takes each
> cited run's logs from the all-runs backup (the staged zip, else the release tar), checked against
> the backup's recorded size and sha256, and asks GitHub only about a run the backup's index does
> not name; deviation: a run in neither place gets a row only when GitHub does not know the id; one
> whose logs are gone is listed as waiting for the weekly index, which writes its own expired row,
> and a month is not complete until that count and the unavailable count read 0; proof: 30 of 30
> tests pass there and each of 38 checks, taken out one at a time, turns at least one test red; one
> real read-only pass on 2026-12-16 at the PR's head took the 32 pending December runs, 32 of 32,
> from the backup, every row and every zip sha256 equal to the archive's manifest, with no per-run
> GitHub call

## The gap

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `9f122691`.

The private evidence archive keeps the CI run logs that proxenos evidence cites, in monthly
batches. A batch is staged by finding the cited run ids in this repository and downloading each
run's logs from GitHub. That works only while GitHub still holds the logs, which today is 90
days.

The operator's SRC-7 pick (the release-readiness PRD's SRC-7) cuts log and artifact retention to
14 days before the flip. After that, a monthly batch made late in a month would find most of its
cited runs' logs already gone from GitHub.

The cut itself loses nothing, because the archive's weekly all-runs backup holds every run's
logs. But the monthly path does not read from that backup yet.

## Candidate fix

- The monthly path takes each cited run's logs from the all-runs backup, checked against the
  backup's recorded sha256. It falls back to GitHub only for a run newer than the last backup.
- A cited run with no copy in either place is recorded as not captured, never silently dropped.
- The change and its test live in the evidence archive. The detail is in the archive's own
  README or owed note. This item holds the requirement and its close line.
