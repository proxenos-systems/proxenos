# future/0072 — adopt `cargo-mutants` for the discriminate-proof, scoped per milestone

> **Status:** Open
> **Kind:** hardening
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
