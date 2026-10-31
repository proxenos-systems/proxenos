# owed/release-readiness/t8/07 — The mesh-cert fuzz seeds predate the odin run's coverage
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-10-30 — T8.4 (B3), the odin fuzz run at 0aa6f0c5 (the operator, after the run)
> **Fixed:** release-readiness/t8-07-fuzz-seeds (2026-10-30) — the merged corpus ships as one reproducible `<target>_seed_corpus.zip` per target beside the named seeds, and a replay of them reproduces the run's final cov/ft on its own build

The committed seed corpora for the mesh-cert fuzz targets
(`crates/proxenos-mesh-cert/fuzz/corpus/<target>/`) are the vector-derived
seeds T8.4 shipped with: 4 for `voucher_decode`, 1 each for `verify_voucher`
and `verify_basic_voucher`. CI's `fuzz` job replays only those, so its replay
starts from far less coverage than the fuzzers have already reached.

T8.4's odin run (`results/transcripts/T8.4/fuzz-0aa6f0c5/`) ended with 903, 1148
and 868 corpus files, at 813, 1059 and 1080 `cov`, and no artifact. That
corpus, `verify_voucher`'s late edge included, is kept on odin in
`~/fleet/rr-t8-b3-fuzz-out/corpus-<target>/` as this item's input.

The fix: `cargo fuzz cmin` each target's run corpus on odin against the same
ASan build (`nightly-2026-09-01`, cargo-fuzz 0.13.2) and commit the minimized
sets as seeds. Two parts of that commit have to hold together:
- `fuzz_seeds_are_the_committed_vectors` pins the committed seeds to
  `tests/vectors/`, so it has to admit harvested seeds beside them;
- the replay's seed count, which `scripts/fuzz.sh` checks, grows to match.

It was left out of #789 by the operator's choice, to land the formats first: the
harvest needs its own odin window and moves the head again. The follow-up PR
does it straight after #789 merges, from main, under its own fleet lock.
