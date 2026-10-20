# owed/release-readiness/t9/04 — cited test-run records have no durable home
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness coordinator, on the operator's ruling the same day (paraphrased: file it, no gate; keep the local archive meanwhile)

## The gap

Close texts and `Re-verified: … splice <run id> at <sha>` trailers cite panoptest run ids, but the
run records live only in each worktree's git-ignored `.panoptest/runs/`. Removing a worktree removes
them. On 2026-10-19, 772 of the 943 run ids cited on main, `gortyn/phase-7`, `gortyn/phase-8` and
`release-readiness/beta` no longer existed anywhere (734 from closed phases whose worktrees were
removed earlier, one instrument-error probe, one self-test fixture). `tools/evidence/evidence.mjs`
never reads run folders, and each close text quotes its red assertion, so the claims stay readable;
what is lost is the raw record a reviewer could re-check.

## Bounds

- Evidence integrity only; no runtime effect.
- Meanwhile the coordinator keeps a local archive (not in the repo), and the worktree-cleanup
  script copies ignored files, `.panoptest/` included, before each removal.

## Candidate fixes (unverified)

- A durable store keyed by run id (a release asset, or object storage), written when a close text or
  trailer cites a run, with the id in the record.
- Committing records to the repo is too heavy (about 21 MB for 208 runs, logs included).

## Trigger

A reviewer or an auditor needs to re-check a cited run.
