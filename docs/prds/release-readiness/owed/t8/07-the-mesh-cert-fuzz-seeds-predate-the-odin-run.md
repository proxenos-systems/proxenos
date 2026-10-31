# owed/release-readiness/t8/07 — The mesh-cert fuzz seeds predate the odin run's coverage
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-10-30 — T8.4 (B3), the odin fuzz run at 0aa6f0c5 (the operator, after the run)
> **Fixed:** PR #792 (2026-10-30) — the merged corpus ships as one reproducible `<target>_seed_corpus.zip` per target beside the named seeds, and a replay of them reproduces the run's final cov/ft on its own build (`results/transcripts/T8.4/t8-07-harvest/odin-harvest.txt`)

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

The log lines and the procedure are in
`results/transcripts/T8.4/t8-07-harvest/`.
