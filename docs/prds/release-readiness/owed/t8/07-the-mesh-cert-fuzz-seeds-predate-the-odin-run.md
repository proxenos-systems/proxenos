# owed/release-readiness/t8/07 — The mesh-cert fuzz seeds predate the odin run's coverage
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-10-30 — T8.4 (B3), the odin fuzz run at 0aa6f0c5 (the operator, after the run)
> **Fixed:** PR #792 (2026-10-30) — shipped: the merged corpus as one reproducible `<target>_seed_corpus.zip` per target beside the named seeds, whose replay reproduces the run's final cov/ft on its own build (`results/transcripts/T8.4/t8-07-harvest/odin-harvest.txt`); deviation: `-merge=1` over `cargo fuzz cmin`, archives over loose files (the operator), the seed-pin test unchanged; pins: `fuzz-sh-table`'s archive lines, proved by 11 splices and the filter row by a twelfth at `e3ba32ed`, each VIOLATED, controls `20261031-012328Z-97794-000000` and `20261031-012332Z-99618-000000` MET (`table-splices.jsonl` there)

The committed seed corpora for the mesh-cert fuzz targets
(`crates/proxenos-mesh-cert/fuzz/corpus/<target>/`) are the vector-derived
seeds T8.4 shipped with: 4 for `voucher_decode`, 1 each for `verify_voucher`
and `verify_basic_voucher`. CI's `fuzz` job replays only those, so its replay
starts from far less coverage than the fuzzers have already reached.

T8.4's odin run (`results/transcripts/T8.4/fuzz-0aa6f0c5/`) ended with 903, 1148
and 868 corpus files, at 813, 1059 and 1080 `cov`, and no artifact. That
corpus, `verify_voucher`'s late edge included, is kept on odin in
`~/fleet/rr-t8-b3-fuzz-out/corpus-<target>/` as this item's input.

The fix as filed: `cargo fuzz cmin` each target's run corpus on odin against the
same ASan build (`nightly-2026-09-01`, cargo-fuzz 0.13.2) and commit the
minimized sets as seeds, with `fuzz_seeds_are_the_committed_vectors` widened to
admit them and the replay's seed count grown to match.

It was left out of #789 by the operator's choice, to land the formats first: the
harvest needs its own odin window and moves the head again. The follow-up PR
does it straight after #789 merges, from main, under its own fleet lock.

## As fixed

The fix departs from the filing in three ways:
- **`-merge=1`, not `cargo fuzz cmin`.** `cmin` wraps the same merge but works
  in place and hash-renames every file, which would overwrite the kept corpus
  and rename the pinned seeds. The merge ran into a fresh directory holding the
  named seeds.
- **One archive per target, not loose files** (the operator's ruling,
  2026-10-30): `fuzz/corpus/<target>_seed_corpus.zip`, built by
  `scripts/fuzz-seed-archive.py` and extracted by `scripts/fuzz.sh`.
- **The test is unchanged.** The filing was wrong that it needed widening:
  `fuzz_seeds_are_the_committed_vectors` reads the named seeds by name.

Measured on odin with the run's own build, at mesh-cert's code as of `0aa6f0c5`
(unchanged to `7db94a6c`):

| Target | Run corpus | Seeds on replay | cov/ft on replay | cov/ft at the run's end |
|---|---|---|---|---|
| `voucher_decode` | 903 | 452 | 813 / 2761 | 813 / 2761 |
| `verify_voucher` | 1148 | 432 | 1059 / 2554 | 1059 / 2554 |
| `verify_basic_voucher` | 868 | 418 | 1080 / 2524 | 1080 / 2524 |

The corpus was throwaway for T8.4's purposes, as T8.4's record says: nothing there
depended on keeping it. The operator asked to keep it after the run. It sat
untouched on odin until the harvest, and it still has: all 2,919 files' names
equal the SHA-1 of their contents, and the newest was written at 21:53:51Z, before
the run ended at 21:54:03Z (measured 2026-10-31T01:16:57Z). The harvest script's
own "run corpus unchanged" line compares file names only; this measurement covers
the contents.

The log lines and the procedure are in
`results/transcripts/T8.4/t8-07-harvest/`: `odin-harvest.txt` is assembled from
logs and says so, with the head, host and toolchain. The discrimination proof is
`table-splices.jsonl`, with its patches and `table-splices.py`. panoptest grades
those runs "weak" by construction (the tables use its exit-code parser), so each
row names the lines that failed.
