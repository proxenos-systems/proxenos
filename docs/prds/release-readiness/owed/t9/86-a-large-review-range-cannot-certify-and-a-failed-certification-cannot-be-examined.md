# owed/release-readiness/t9/86 — a large review range cannot certify, and a failed certification cannot be examined

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from #856's delta review (run 45715353894), on the
> arbiter's rulings rr-856-delta-routing-1 and rr-review-instrument-1; number assigned by the
> orchestrator

## The gap

- **A delta whose base predates a merge of main was not read, so it could not certify.** #856's
  delta review, run 45715353894, wrote 479 per-file diff parts (3,528,005 bytes, 363 files) for the
  range 1ab6d57..c26da8e, and its Report step logged "0 Reads of .review-diffs seen (0 of 479
  parts)": the run read none of them. That a range this size is too large for one session to read
  is inferred from this one run, not measured.
- **Nothing warns of that size before the run.** The range is written out and the session starts
  whatever its size.
- **A "not certified" run cannot be examined afterwards.** The execution file is the only record
  certification reads (`load_messages` in `tools/review/report.py`; the workflow's Report step
  gets it as `EXEC_FILE`, the Claude step's `execution_file` output), and it is not kept as an
  artifact.
  The run log is a lossy view of that file.

Two control runs on the same action pin (`6fed3ca145920b639991cb756090506e1bcaf515`) and CLI
(2.1.293), both forked, certified: run 44429356578 (2026-11-18, 59 of 59 parts, 51 files) and run
45714423182 (5 of 5).

## Candidate fixes (not chosen)

1. Upload the execution file as a short-retention artifact (a new pinned action).
2. `report.py` prints what the file holds: counts by tool, the Reads of parts, the first and last
   timestamps.
3. Refuse or warn before the run when the range's diff passes a measured byte budget, pointing at a
   scoped range.

The workflow, `tools/review/` and every pin are unchanged by the PR that files this item.
