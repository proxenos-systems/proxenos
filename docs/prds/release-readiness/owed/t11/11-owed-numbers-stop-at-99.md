# owed/release-readiness/t11/11 — owed numbers stop at 99 per directory

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it):
> new items file by subject in the owning track's open directory meanwhile (arbiter ruling rr-owed-overflow-1). (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-15 — rr-docs-lane-e, on rr-owed-overflow-1, after release-readiness t13
> reached 99 items; number assigned by proxenos-cf

Anchors: origin/main `09a8ab52`.

## The gap

An owed item's number is two digits, so a directory holds at most 99:

- `tools/tracker/README.md:94-96`: `NN` is two digits, and a 100th item is refused (its filename
  fails the rule).
- `tools/tracker/README.md:136-138`: the index's slot grid is clamped at 99.
- `tools/tracker/tracker.mjs:183` (`OWED_ID_RE`, two digits in the id), `:209` (the filename
  note, at most 99 items) and `:216` (`maxId: 99`).

Release-readiness t13 is full at 99. Under rr-owed-overflow-1, a new release-readiness item files
by subject in the owning track's open directory instead, which the directory's Blocking horizon
must outlast.

## What is owed

A decision on three-digit owed numbers: either allow them (the filename rule, the id pattern, the
index grid and its placeholders, and the cited form, each with its tests), or record that a full
directory always files by subject and say so in the tracker's README. Either way, proved by a
tracker test.

## Related

- Arbiter ruling rr-owed-overflow-1 (the rulings ledger fragment).
