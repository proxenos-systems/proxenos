# owed/release-readiness/t13/159 — three store paths and verify_chain's fast window survive mutation

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-14 — orchestrator, from the 2026-12-14 seven-crate mutation sweep at the operator's request

## The gap

At origin/main `17a31cd3`, on mac-dev (panoptest at a0fe395, cargo-mutants 27.1.0), these mutants
were MISSED even with the whole workspace's tests (`--test-workspace=true --jobs 1 --timeout 900`):
- `proxenos-store/src/lib.rs`: `:258:19`, the `NotFound` guard in `early_lock_path` set to `true`;
  `:388:5`, `is_unique_violation` returns `true` (`false` is caught); `:521:9`, `Store::close`
  emptied to `()`.
- `proxenos-audit/src/sqlite.rs`, `verify_chain`'s fast mode: eight mutants at `:222` (`&&`→`||`,
  `>=`→`<`), `:223` (`max_seq - 999`), `:233` (`start_seq - 1`) and `:237` (the sequence in
  `ChainBroken`). No test verifies fast mode on a chain of 1000 or more entries.
- `sqlite.rs:297:55`, two mutants in `append_inner`, apart from fast mode: the sequence in
  `ChainBroken(sequence - 1)` when the previous row's hash is not 32 bytes.

## Bounds

- 29 more store misses are in `cfg(windows)` code (`lib.rs` 150–178 and `windows_custody`
  530–696) or `cfg(target_os = "linux")` code (`:327`): never built on the Mac, so not measured.
  They need a sweep on Linux and on Windows. `:295` `Preparation::log` emptied to `()` belongs
  with them: off Windows `adopted_empty_dir` is always `false` (`lib.rs:316-317`), so the mutant is
  equivalent there.
- 12 audit misses in `lib.rs` 1085–1257 are the `<` in the `while` loops of a `const _` gloss
  guard: they run at compile time, so no runtime test can catch them. Not owed.
- Evidence: each probe's pass-3 `missed.txt`, at `docs/prds/release-readiness/results/transcripts/sweep-20261214/`.

## Candidate fix

A test per listed mutant, each proved to discriminate (a panoptest run cited by run id and
counts). For audit: a fast-mode `verify_chain` over a chain of at least 1000 entries that checks
the window's start and seed hash, a broken entry inside and outside the window, and the sequence
`ChainBroken` names on a short hash. A mutant shown equivalent instead is named here, with why.
