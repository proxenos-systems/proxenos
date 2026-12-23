# owed/release-readiness/t9/151 — The prover's build script does not run again when libz3 is installed after a failed build

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-21 — z3-optional, from #979's delta review (finding 1), on the arbiter's ruling; number assigned by the orchestrator

## The gap

`crates/proxenos-prover/build.rs` looks for `libz3.dylib` in four Homebrew
directories and prints a link-search path for the first that holds it. It
prints no `cargo::rerun-if-*` line, so Cargo runs it again only when a file in
the package changes. Installing z3 changes no such file.

How it is reached, on a Mac: build the prover with `--features smt` and no z3
installed, and the link fails with `ld: library 'z3' not found`; then
`brew install z3` and build again. The script's earlier output, with no search
path, is reused, so the same link error is expected. This comes from reading
the script and Cargo's reference ("Change Detection"); it was not reproduced.

## Bounds

macOS with the `smt` feature only: without the feature the script does nothing,
and off macOS it prints nothing. It fails loudly, at link time. No shipped
binary links the prover. The script printed no such line before #979 either.

Workaround, not measured: `cargo clean -p proxenos-prover`, then build again.

## Candidate fix

Not one `rerun-if-changed` line per candidate `libz3.dylib`: Cargo's FAQ ("Why
is Cargo rebuilding my code?") says that a line naming a file that does not
exist makes Cargo keep running the script, and on any one Mac some of the four
paths are normally absent. Either accept that cost, since the script is small
and its rerun is limited to `smt` builds on macOS, or have the prover's README
name the workaround once it is measured. A fix counts only if the sequence above,
run on a Mac without z3, links after the install.
