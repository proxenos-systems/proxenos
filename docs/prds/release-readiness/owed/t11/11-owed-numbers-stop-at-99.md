# owed/release-readiness/t11/11 — owed numbers stop at 99 per directory

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** No (the arbiter's default; not an operator ruling, and the operator may set it):
> new items file by subject in the owning track's open directory meanwhile (arbiter ruling rr-owed-overflow-1). (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-15 — rr-docs-lane-e, on rr-owed-overflow-1, after release-readiness t13
> reached 99 items; number assigned by proxenos-cf
> **Fixed:** 0a29584114c4bf95dd2429e016d83f72fbceebab (2026-11-20) — owed numbers run to three digits: an owed item's filename, H1 and cited id take two digits, then three from 100 to 999, never a zero-padded three-digit spelling (`OWED_NUM` in `tools/tracker/tracker.mjs`); the index ceiling clamps at 999; a dir's files sort by number, so `triage` lists 99 before 100; the tracker README states the number rule and filing by the track that owns the subject; the eight owed-number patterns (`\d{2}`) in the release-readiness evidence registry take the same number (485c6d5d3edbd9f6ee909b13438f1dcdec749ff4); deviation: commit 1 also registers the `owed-table` suite in `panoptest.toml` and adds the placeholders 100 to 110 to t13's generated index; pinned by `tools/tracker/owed.test.mjs`'s "names: 2- and 3-digit IDs, the H1 matches the filename and the dir", "the index ceiling clamps at 999", "a 3-digit item sorts after 99, in the index and in triage", "a future's Origin may name a 3-digit owed item" and "OWED_NUM accepts two digits, or three from 100", proved to discriminate by panoptest's `owed-table` suite at 0a295841, the failing tests and counts named from each run's node test output: splice S1 (`e4436cef82b9f338`) `20261120-203956Z-56541-000000` VIOLATED, 2 of 20 failed (the ceiling, the sort); S2 (`55b02c64b13d7f63`) `20261120-204000Z-57651-000000` VIOLATED, 4 failed (names, ceiling, sort, Origin); S3 (`0d0af705b929c7cc`) `20261120-204004Z-58719-000000` VIOLATED, 2 failed (names, OWED_NUM); S4 (`61550208c8f5e1fd`) `20261120-204009Z-59802-000000` VIOLATED, 2 failed (names, OWED_NUM); S5 (`9856968ae6892013`) `20261120-204013Z-61009-000000` VIOLATED, 1 failed (Origin); S6 (`72d9148e480ebc45`) `20261120-204017Z-62052-000000` VIOLATED, 4 failed (names, ceiling, sort, Origin); S7 (`ca47eb83d12a6bee`) `20261120-204021Z-63129-000000` VIOLATED, 1 failed (the sort); control `20261120-203952Z-55482-000000` MET, 20 of 20 passed; the evidence tool reads such an id whole (85cbb50e39c065d0d6f94d8ec5c838c1796f736a): its lost-item check matches each listed line to a scraped item by position, not by id, so a pattern that tries its two-digit arm first keeps a three-digit item; deviation: 85cbb50e changes `tools/evidence/evidence.mjs`, outside the tracker's own files under `tools/tracker/`; pinned by two `evidence-self-test` cases, (i) a two-digit-first pattern whose three-digit item builds and validates and (ii) a two-digit pattern whose lost three-digit line is refused beside a real item named by its prefix, proved to discriminate by panoptest's `evidence-self-test` suite at 85cbb50e: splice S-F1 (`9640dbca6be0fb64`) `20261121-000154Z-42018-000000` VIOLATED, its error naming both (i) and (ii); control `20261121-000137Z-34874-000000` MET, the self-test printing "103 mutations are refused"; the review's fixes 52a48613 and 4e56fc37 name both widths in the filename and H1 refusals, pinned in `tools/tracker/owed.test.mjs`'s "names" test by S-F4 (`aede6221e5ab4f9f`) and S-F5 (`fb3b95a4ac638d22`); 10d7bd51, a0631895 and c6e28db5 change the evidence self-test's closing line and its third-PRD cleanup; re-proved at c6e28db5, each splice applied unchanged or, where its context had moved, re-targeted with the same changed lines as S2r (`a3632e5cef68574a`), S3r (`cdbace52acc99638`), S4r (`891613a55b1a6ded`), S5r (`f990336cb014aaa0`) and S6r (`5fbe7ac9c8ba958a`): on `owed-table` S1 `20261121-074105Z-51075-000000`, S2r `20261121-074245Z-60929-000000`, S3r `20261121-074249Z-61977-000000`, S4r `20261121-074253Z-63120-000000`, S5r `20261121-074257Z-64184-000000`, S6r `20261121-074302Z-65234-000000`, S7 `20261121-074109Z-52157-000000`, S-F4 `20261121-074114Z-53213-000000` and S-F5 `20261121-074118Z-54269-000000`, and on `evidence-self-test` S-F1 `20261121-074122Z-55364-000000`, each VIOLATED, S1 to S7 and S-F1 with the same failures as their first runs above, S-F4 and S-F5 failing the "names" test; controls `20261121-074051Z-43073-000000` (`owed-table`) and `20261121-074055Z-44108-000000` (`evidence-self-test`) MET.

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
