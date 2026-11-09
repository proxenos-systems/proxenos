# owed/release-readiness/t9/32 — splice batches as one multi-patch file per batch

> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** cost
> **Blocking:** none: a design input, with the decision pending the operator.
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decision of 2026-11-05 (kept as a design input until the operator returns to it); number assigned by proxenos-cf

## The question

An evidence record's splice batch is committed today as one `.patch` file per splice, under the
record's `splices/` directory. For example, at `b74a47ae`:
- `docs/prds/release-readiness/results/transcripts/T13i/splices` holds 90 files;
- `T13l/splices` holds 34.

The proposal is one plain-text file per batch in `git am`'s mbox form, each splice a message in it.
It would apply to new records only. Existing records keep their per-patch files, since their cited
paths must keep resolving.

Zip archives stay refused under the operator's rule of 2026-10-31. The proposal keeps plain text,
which a reviewer can read and `git` can apply.

## Bounds

- No record changes until the operator decides.
- The evidence tooling and the splice workflow (a patch file, `git apply`, one `discriminate` run
  per splice) read one patch per file today. A batch file would need either a split step before
  each run or tooling that takes a message index.

## Candidate shapes

1. Keep one file per patch (today's form).
2. One mbox file per batch for new records, with `git am`-compatible headers, and the tooling
   splitting it per splice.
