# future/0072 — adopt `cargo-mutants` for the discriminate-proof, scoped per milestone

> **Status:** Resolved
> **Kind:** hardening
> **Resolved:** panoptest M4 (2026-08-16) — adopted panoptest v0.2.1 with named
> integrity gates over cargo-mutants (`panoptest.toml`, `.cargo/mutants.toml`);
> both colours proved on one grants file, and the first real sweeps found 18
> surviving mutants on the gortyn/1.1 grant surface (`future/0074`).
> **Blocking:** Not blocking anything shipped. It hardens the evidence the
> repo's own close-text rule rests on: CLAUDE.md requires a numbered normative
> item to close only with a test *proved to discriminate* — spliced onto the
> pre-fix code and observed failing. That splice is an instrument, it is
> hand-rolled per effort, and it has now failed silently twice, once in each of
> its two halves.
>
> **The two failures, both on gortyn/1.1.** (a) *Mutation half* (2026-08-09): a
> scripted `str.replace` whose anchor `cargo fmt` had since rewrapped is a
> no-op; three of four splices applied and the fourth left the test running
> against unmodified code, so a discriminating test read as non-discriminating.
> (b) *Observation half* (2026-08-14, the Grants pane): the harness selected
> tests with nextest's `test(=name)`, an EXACT match against the fully-qualified
> `grants::tests::name`, so every unqualified name selected ZERO tests — and
> nextest exits non-zero with `0 tests run`, byte-for-byte what a real failure
> looks like to a script checking only `returncode != 0`. The run reported
> **17/17 mutations caught** while exercising nothing, and that was offered as
> commit evidence twice before an outside review caught it.
>
> Shared shape: a red/green signal trusted before the instrument was shown able
> to produce both colours.
>
> ## The proposal: adopt the tool, do not build one
>
> `cargo-mutants` generates mutations from the AST and reports survivors, which
> **structurally eliminates both failure modes** — there is no text anchor to go
> stale, and no test selector to be blind. It also has first-class nextest
> support (`--test-tool=nextest`), which matters here specifically: nextest is
> the repo's canonical runner and `.config/nextest.toml` defines the
> `serial-sandboxes` group, so a mutation run that bypassed it would thrash the
> privileged sandbox tests.
>
> **Scoped per milestone, never workspace-wide.** A full sweep across 55 test
> binaries with serial groups would be hours. The unit of use is
> `-p <crate>` or `--file <paths the milestone touched>`, run once at
> code-complete, with survivors triaged into the close text.
>
> ## What stays hand-written
>
> Generators do not produce *semantically specific* mutations, and those are the
> interesting ones. On the Grants pane roughly 5 of 17 were of this kind — e.g.
> passing the **effective** staleness ceiling where the **configured** one
> belongs (a swap between two same-typed variables both in scope at the call
> site, which inverts the reported answer for every signer-tighter set), or
> sorting the record list, or filtering it to this seat. No generator emits
> those. They remain hand splices, and at ~5 per milestone that is ordinary
> Edit-tool work; the discipline lives in the close text, not in a tool.
>
> ## Why not code coverage
>
> Considered and rejected as the primary investment, on this repo's evidence.
> The recorded defect class is tests that are green, correctly named, and pin
> the wrong shape — and every recorded example **executes the line**:
> `stale_snapshot_replay_refused_by_epoch_floor` asserts a state and never
> crosses the prune→refill transition; `warming_admits_are_connection_bounded`
> uses K distinct endpoints so it never reaches the key collision;
> `foreign_slot_fetch_is_indistinguishable_from_unknown_authority` fills both
> slots so it cannot reach the warming arm. Coverage reports all three covered.
> Even `GATE_REASON_MAX = 512`, the one genuine no-test-at-all case, had its
> `truncate` call executed incidentally by other tests, so coverage would likely
> not have flagged it either — while a mutation that deletes the call and sees
> the workspace stay green reports it immediately. Coverage is cheaper and
> continuous and may still be worth having later for *untested code*; it is the
> wrong instrument for *untested behaviour*, which is what has actually bitten.
>
> ## Evaluation gate (answer before adopting)
>
> 1. **Isolation and runtime.** Does it build in a copied tree or mutate the
>    working one, and what does a scoped run actually cost on this workspace?
>    A tool that edits the live tree reintroduces the torn-state risk the
>    hand-rolled harness had — including the 2026-08-09 incident where a
>    `git checkout --` restore destroyed a commit's worth of unstaged work.
> 2. **Feature gating.** `proxenos-app`'s command modules are
>    `#[cfg(feature = "desktop")]` and the workspace gate runs default features,
>    so a mutation run must pass the feature through or it will report every
>    projection mutation as unviable rather than caught. Same question for the
>    platform-gated sandbox backends.
> 3. **Doctests.** nextest does not execute doctests, and this workspace's
>    executable `compile_fail` doctests are normative structural guards. Any
>    behaviour pinned ONLY by a doctest will show as a survivor under
>    `--test-tool=nextest`; decide whether that is triage noise or a finding.
>    Arguably the latter, and it rhymes with the gortyn threat review's **N7**
>    (six bare `compile_fail` doctests that pass if the snippet fails for ANY
>    reason) — both are cases of a guard whose firing nobody checks.
>
> ## Explicitly not proposed
>
> Adding it to `scripts/gate.sh` or CI. Mutation runs are minutes-to-hours and
> inherently tree-mutating; forcing them into the per-commit gate would either
> slow every commit or be routinely skipped. This is an author-side instrument
> for close-text evidence, run at code-complete on the touched surface — the
> same cadence the splice discipline already has, with a tool that cannot lie
> about whether it ran.

## As-built (M4, 2026-08-16)

Adopted, wrapped in **panoptest v0.2.1** rather than invoked bare. The wrapper
is what makes "the instrument did not measure anything" unrepresentable as a
colour: a filterset selecting nothing is `InstrumentError(zero_selected)`,
exit 4 — the founding incident (b) by name. `panoptest.toml` registers the
suites and the named gates (`check verify`, `check integrity-file|-diff|-crate`);
consumer-side triage rules are in the `testing` skill.

### The three evaluation-gate questions, answered

1. **Isolation and runtime.** cargo-mutants builds in a scratch copy, never the
   working tree, so the torn-state risk that motivated the question does not
   arise (`--in-place` is documented as never-use). It copies hidden files, so
   `.config/nextest.toml` reaches the scratch tree and `serial-sandboxes` still
   governs the tests spawned there. Measured cost on this Mac: a warm baseline
   builds in ~5 s, and a file sweep runs ~3.5 mutants/min — 88 mutants over
   `verify.rs` in ~25 min, well inside the suite's 45m cap.
2. **Feature gating.** Not exercised by the pilot and left as a documented
   caveat: `proxenos-app`'s `desktop` modules and the platform-gated backends
   report mutants *unviable* rather than caught unless the feature is passed
   through. Flag before sweeping those surfaces.
3. **Doctests.** Confirmed a finding, not noise, and recorded as such in the
   testing skill: nextest runs no doctests, so behaviour pinned only by a
   doctest surfaces as a survivor.

A fourth answer the question set did not anticipate: 0072's `serial-sandboxes`
worry is discharged for the cargo-mutants path (above) and **materialised on
panoptest's own direct-nextest path** — v0.2.0 re-fed this repo's
`.config/nextest.toml` to nextest as a *tool* config, which nextest refuses
for un-namespaced test groups, so every nextest suite died at config parse.
Fixed upstream in panoptest v0.2.1 before adoption; the repo's config was not
bent to suit the tool.

### Both colours, on one input, under control

Same file, same gate, same command — `panoptest check integrity-file --param
file=crates/proxenos-grants/src/ledger.rs`. The only difference is whether a
test that kills the one surviving mutant exists:

| | gate run | child run | mutants | exit |
|---|---|---|---|---|
| without the killing test | `20260817-064313Z-18265-000000` **Violated** | `…-18265-000003` | 8 generated, 7 caught, **1 missed** | 2 |
| with it | `20260817-064818Z-28227-000000` **Met** | `…-28227-000003` | 8 generated, **8 caught, 0 missed** | 0 |

The named survivor in the red run was
`crates/proxenos-grants/src/ledger.rs:96:9: replace <impl std::fmt::Debug for
MemoryLedger>::fmt -> std::fmt::Result with Ok(Default::default())`; the test
added and then removed asserted `MemoryLedger`'s `Debug` output. Nothing from
the pilot landed in the tree. In both runs the gate's `warm-macos` and
`workspace-tests` members were Met, which is what proves the red is a surviving
mutant and not a broken test — a distinction the gate makes structurally, since
fail-fast would have left `mutants-file` unrun if the workspace tests had gone
red.

### What the first real use found

Not the point of the pilot, but the point of the tool: three sweeps over the
gortyn/1.1 grant surface left **18 survivors** — including the four
`class_max_validity_secs` policy ceilings (multiplications no test asserts by
value), `mint_compare`'s ordering and short-circuit operators, and
`peer_is_member`'s device-UUID match guard. Recorded as `future/0074`; they are
test gaps, not defects.
