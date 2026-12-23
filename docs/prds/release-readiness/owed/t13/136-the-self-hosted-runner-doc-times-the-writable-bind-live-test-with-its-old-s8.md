# owed/release-readiness/t13/136 — The self-hosted runner doc times the writable-bind live test with its old S8

> **Status:** Owed
> **Kind:** defect
> **Severity:** trivial
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from #912's /review medium triage (rr-912-review1-triage-1); number assigned by the orchestrator

## The gap

`docs/build/self-hosted-ci-runner.md` :248–253, in "The Firecracker tier", gives
`firecracker::live_fc_writable_bind_roundtrip` at 4.48 s, and :255 gives the tier's 11.3 s total.
Both were measured while S8 of that test still copied the whole `node` binary onto the 9p share:
the table came in 615cdedc3 (2026-07-26), and the node copy in e561044cb (2026-07-21).
Since the PR that files this item, S8 copies a small `cat` and `libattr.so.1` instead
(owed/release-readiness/t13/129). So the row is a stale baseline for that test: a reader sizing
the runner's time budget, or checking for a regression, compares against the old S8.

## Bounds

- The table is a dated measurement, true when it was taken; only its use as a current baseline
  is stale.
- Not re-measured where this item is filed: that lane may use runs on the runner host as diagnosis
  only, never cite them.

## Candidate fix

Re-measure the Firecracker tier on the runner host, then update the row and the total, dated.
Or mark the row as measured with the old S8.
