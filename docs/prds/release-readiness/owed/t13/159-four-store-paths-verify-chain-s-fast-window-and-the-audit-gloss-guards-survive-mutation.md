# owed/release-readiness/t13/159 — four store paths, verify_chain's fast window and the audit gloss guards survive mutation

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-14 — orchestrator, from the 2026-12-14 seven-crate mutation sweep at the operator's request

## The gap

At origin/main `17a31cd3`, on mac-dev (panoptest at a0fe395, cargo-mutants 27.1.0), these mutants
were MISSED even with the whole workspace's tests (`--test-workspace=true --jobs 1 --timeout 900`):
- `proxenos-store/src/lib.rs`: `:258:19`, `early_lock_path`'s `NotFound` guard set to `true`; `:327:5`,
  `default_state_dir`'s body replaced by `Ok(Default::default())` (the body holds the macOS branch, so
  the Mac measured it); `:388:5`, `is_unique_violation` returns `true`; `:521:9`, `Store::close` emptied.
- `proxenos-audit/src/sqlite.rs`, `verify_chain`'s fast mode: eight mutants at `:222` (`&&`→`||`,
  `>=`→`<`), `:223` (`max_seq - 999`), `:233` (`start_seq - 1`) and `:237` (the sequence in
  `ChainBroken`). No test verifies fast mode on a chain of 1000 or more entries.
- `sqlite.rs:297:55`, two mutants in `append_inner`, apart from fast mode: the sequence in
  `ChainBroken(sequence - 1)` when the previous row's hash is not 32 bytes.
- `proxenos-audit/src/lib.rs` 1085–1257: 12 mutants of a `<` in the `while` loops of the `const _`
  gloss guards. Each stops a loop from running, so its guard checks nothing and the build stays green.

## Bounds

- 28 more store misses are in `cfg(windows)` code (`lib.rs` 150–178 and `windows_custody` 530–696):
  never built on the Mac, so not measured. They need a sweep on Windows. `:295` `Preparation::log`
  emptied to `()` belongs with them: off Windows `adopted_empty_dir` is always `false`
  (`lib.rs:316-317`), so the mutant is equivalent there.
- The store transcript's 33 rows are the 4 measured misses above, the 28 compiled out and `:295`; it
  is cargo-mutants' own output, so it lists all 33 as MISSED. All 22 audit rows are in The gap.
- Evidence: pass 3's `missed.txt` for the store and audit probes, committed as `ws-store-missed.txt`
  and `ws-audit-missed.txt` at `docs/prds/release-readiness/results/transcripts/sweep-20261214/`.
  The other five crates' transcripts are filed with t13/160.

## Candidate fix

A test per listed mutant, each proved to discriminate (a panoptest run cited by run id and
counts). For audit: a fast-mode `verify_chain` over a chain of at least 1000 entries that checks
the window's start and seed hash, a broken entry inside and outside the window, and the sequence
`ChainBroken` names on a short hash. For store: `default_state_dir` under a set `HOME` (and
`XDG_DATA_HOME` on Linux). For the gloss guards: each check becomes a `const fn` that the crate's
`const _` calls, and `compile_fail` doctests feed it a missing, a duplicated and a malformed gloss.
A mutant shown equivalent instead is named here, with why.
