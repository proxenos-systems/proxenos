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
  the Mac measured it); `:388:5`, `is_unique_violation` returns `true` (`false` is caught); `:521:9`,
  `Store::close` emptied.
- `proxenos-audit/src/sqlite.rs`, `verify_chain`'s fast mode: eight mutants at `:222` (`&&`→`||`,
  `>=`→`<`), `:223` (`max_seq - 999`), `:233` (`start_seq - 1`) and `:237` (the sequence in
  `ChainBroken`). No test verifies fast mode on a chain of 1000 or more entries.
- `sqlite.rs:297:55`, two mutants in `append_inner`, apart from fast mode: the sequence in
  `ChainBroken(sequence - 1)` when the previous row's hash is not 32 bytes.

## Bounds

- Not owed: 12 mutants in `proxenos-audit/src/lib.rs` 1085–1257, each a `<` in the `while` loops of the `const _` gloss guards. Each stops a loop, so that guard checks nothing at build time and the build stays green. The same properties are pinned at test time by `agent_refusal_glosses_cover_every_registered_reason` and `network_denial_glosses_cover_every_registered_reason`, which nextest runs: the bijection with the registered reasons, and each gloss non-empty, within its byte cap, printable ASCII with no `"` or `\`. So a malformed table still fails the tests; what stays untested is the build-time mechanism itself, that a malformed table does not compile.
- Closes this weakens (the close documents stand as recorded; this item is the correction): gortyn/phase-6 P6-8, pinned by "the const bijection itself" beside `agent_refusal_glosses_cover_every_registered_reason` (`phase-6-touch-approval.md:2546`); the release-readiness close, whose `NETWORK_DENIAL_GLOSSES` are "in a compile-time bijection" (`README.md:5073`). Both pins hold through the runtime twins; only the build-time copy is unproved.
- 28 more store misses are in `cfg(windows)` code (`lib.rs` 150–178 and `windows_custody` 530–696): never built on the Mac, so not measured. They need a sweep on Windows. `:295` `Preparation::log` emptied to `()` belongs with them: off Windows `adopted_empty_dir` is always `false` (`lib.rs:316-317`), so the mutant is equivalent there.
- `:327:5`'s Linux branch (`XDG_DATA_HOME`, then `HOME`) is compiled out on the Mac too; a Linux run of the store sweep measures it.
- The store transcript's 33 rows are the 4 measured misses above, the 28 compiled out and `:295`; it is cargo-mutants' own output, so it lists all 33 as MISSED. The audit transcript's 22 rows are the 10 in The gap and the 12 gloss-guard mutants.
- Evidence: pass 1 ran under panoptest: store `20261214-093423Z-24113-000000` (82 generated, 36 missed) and audit `20261214-093258Z-12237-000000` (95 generated, 23 missed). Pass 3 re-ran those misses with cargo-mutants directly over the whole workspace; its miss lists (not discrimination proofs) are committed as `ws-store-missed.txt` and `ws-audit-missed.txt` at `docs/prds/release-readiness/results/transcripts/sweep-20261214/`, beside t13/160's `pass4-ws-<crate>-missed.txt` for the other five crates.

## Candidate fix

A test per mutant in The gap, each proved to discriminate (a panoptest run cited by run id and
counts). For audit: a fast-mode `verify_chain` over a chain of at least 1000 entries that checks
the window's start and seed hash, a broken entry inside and outside the window, and the sequence
`ChainBroken` names on a short hash. For store: `default_state_dir` under a set `HOME` (and
`XDG_DATA_HOME` on Linux); `:258`, a state dir under a parent the test cannot search (mode 000,
Unix, not as root) returns the `PermissionDenied` error and is not created; `:388`, a NOT NULL or
CHECK violation reads `is_unique_violation == false`; `:521`, after `close().await` the database's
`-wal` file is gone. A mutant shown equivalent instead is named here, with why (`:521` may be: the
pool and the lock drop with `self` anyway).
