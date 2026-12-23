---
name: testing
description: How to run Proxenos's tests correctly — cargo-nextest with the serial-sandboxes group, the separate doctest gate, full-crate (not --lib) runs, the macOS VM-concurrency knob, and the env-var/codesign gates for the live sandbox & AVF VM tests. Use whenever running, writing, or debugging tests in this repo.
---

# Running Proxenos tests

## The acceptance gate
Run `scripts/gate.sh` (or `/gate`): the lockfile check, fmt, clippy, the spike
check, `cargo nextest run --workspace`, `cargo test --doc --workspace`, and
`cargo doc -D warnings`. Never claim green without `GATE: PASSED`.
Its workspace steps pass `--features proxenos-prover/smt` (needs system
`libz3`): a plain `--workspace` run leaves the prover's SMT tests out and
still passes.

The full tier ALSO runs the app's **desktop** lane (see below). `scripts/gate.sh
fast` is the inner-loop tier — lockfiles, fmt, clippy, spike check, nextest
(skips the doctest, `cargo doc` and app gates): for quick iteration, and as one
of a review round's gates (the review-round skill's step 3); a round's gate
counts for the commit holding the tree it gated (`docs/build/review-process.md`,
lane step 3). The FULL gate (`scripts/gate.sh`,
no arg) runs before a PR's first push and before claiming ready, docs-only PRs
included: `proxenos-audit`'s docs-currency tests read `CLAUDE.md`,
`invariants.md` and `versioning.md`. The live/devbox/AVF tests are a separate manual tier (see "Live sandbox / VM tests"
below); they are env-gated and not part of either `gate.sh` tier.

## The app's desktop lane (`scripts/gate.sh app`; in the full tier too)
`proxenos-app`'s GUI modules sit behind the `desktop` feature, so
`cargo clippy --workspace` never compiles them and `--workspace` tests never run
them. **The defect class is not "somebody edited the app"** — it is a change to
any type the app consumes. gortyn/4.3 added one field to
`proxenos_recipes::HarnessRecipe` and broke the app's `view_to_recipe` struct
literal: red on the `macos` and `linux-app-build` CI jobs with every local tier
green, including `gate.sh win`. So the lane is in the FULL tier rather than
behind a path-scoped pre-push hook, which that change would not have triggered.

Eight checks: clippy / nextest / doc for `-p proxenos-app --features desktop`, the
ts-rs bindings drift check (`git diff --exit-code -- app/src/lib/bindings`,
which the test step's export tests feed), then `bun run check`, `bun run test`,
`bun run build`, and `node --test app/tests/*.test.mjs` (a `SKIP` line unless
Node is 22.18+ or 23.6+). ~6 s warm, and it does not thrash the workspace cache
(measured 2026-09-18, before the two test steps: 0 s / 3 s / 2 s / 1 s, and the
next `--workspace` clippy 1 s). The frontend half needs `bun` plus an installed `app/node_modules` — both
missing is a loud `SKIP` line, never a silent pass and never a failure, so a
host without bun still gets a usable gate. Run `cd app && bun install` once.
Proven to discriminate both ways (2026-09-18): dropping the field from
`view_to_recipe` reds `app (clippy desktop)` + `app (test desktop)`; dropping it
from `RecipesPane.svelte`'s new-recipe literal reds `app (frontend check)`.

## nextest + serialization (load-bearing)
- Runner is cargo-nextest (`cargo install cargo-nextest --locked`, or
  `taiki-e/install-action` in CI). Config: `.config/nextest.toml`. CI uses
  `--profile ci` (adds one retry + JUnit).
- The Linux real-container test binaries are pinned to the `serial-sandboxes`
  group (`max-threads = 1`) so they never create containers concurrently:
  concurrent rootless dbus scope creation wedges ~1-in-6 runs
  (`docs/future/0009`). nextest runs binaries in parallel by default, so this
  cross-binary serialization is required — the in-file mutexes only serialize
  within one binary. **If you add a new test binary that creates a real Linux
  sandbox, add its `binary(...)` to BOTH override filters in
  `.config/nextest.toml`.**
- macOS AVF VM tests are NOT in the serial-sandboxes group; they get their own
  `avf-vms` group (`max-threads = 4`) that bounds the TOTAL concurrent microVMs
  host-wide — they span two binaries (proxenos-sandbox + proxenos-daemon), so the
  in-process `PROXENOS_TEST_VM_CONCURRENCY` semaphore (default 4 on macOS, 1 on
  Linux) can't stop cross-binary oversubscription on its own (uncapped, a few
  concurrent VMs crawl to ~117s each). The tests are opt-in (see below), so the
  group is inert in the default gate.
- Plain `cargo test --workspace` is NOT a supported path: nextest is the workspace
  runner (one process per test), and a shared test binary may skip or fail a pin
  that observes a process-wide effect. A pin that would need such an effect tests
  the decision instead (a pure function, table-tested); the pins whose claim IS the
  effect are listed in `.config/nextest.toml`. Plain `cargo test` stays only where
  CI uses it: doctests, `proxenos-app --lib`, the C-interface shims, `ee/`.
- **macOS: the gate warms the test binaries first**
  (`scripts/warm-macos-test-binaries.sh`, invoked by `gate.sh` + the `macos` CI
  job; no-op elsewhere). Without it, nextest's concurrent `--list` of ~40 cold
  ~165 MB binaries thrashes `syspolicyd`'s one-time first-exec security
  assessment and the list phase wedges for **minutes** — this is NOT stuck
  processes, so `pkill -9 -f target/debug/deps` + retry does **not** help.
  Tunables: `PROXENOS_WARM_JOBS` (default 3), `PROXENOS_WARM_TIMEOUT` (20 s).
  Full root cause + the deferred binary-size fix: `docs/future/0024`.

## The Windows cross-check (`scripts/gate.sh win`)
A green macOS gate plus a green Linux gate is NOT a green Windows gate: both
hosts are `unix`, so an item behind `#[cfg(unix)]` (a module, a fn, an import)
referenced from a file every backend compiles — `control_host.rs`, `codec.rs`,
a `mod.rs` — compiles on both and fails ONLY on the Windows CI lane, which the
`pull_request` trigger alone runs. `scripts/gate.sh win` runs the lane's own
command (`cargo clippy --workspace --features proxenos-prover/smt --all-targets
-- -D warnings`) against the
gnu Windows target locally in ~30 s warm: `cfg(windows)` / `cfg(unix)` and the
lints resolve the same as on msvc, mingw-w64 builds the C `-sys` crates, and
nothing links. Then it runs CI's `RUSTDOCFLAGS="-D warnings" cargo doc
--no-deps --workspace --features proxenos-prover/smt` for the host and for that target, because an intra-doc
link to a cfg-gated item is broken on one target only. Once per host:
`rustup target add x86_64-pc-windows-gnu` and `brew install mingw-w64`
(`apt install mingw-w64` / `dnf install mingw64-gcc`).
The pre-push hook runs it on any push touching `crates/`, `proto/` or the
manifests; a host without the toolchain gets a loud SKIP, never a silent pass.
It is not the lane — msvc-only surfaces and the tests themselves still run in
the `windows` CI job — so a multi-session branch also opens its PR as a DRAFT at the FIRST
push (every lane runs on a draft; the Claude review runs only on a `/review`
comment). Proven to
discriminate on gortyn/3.3's two real defects (the `cfg(unix)` module gate,
the `unused_imports` it uncovered), each red under the splice.

## Always run the full crate, never just --lib
`--lib` skips `tests/*.rs` integration tests (counts, seeds, e2e) and has bitten
CI before. Run the full crate or `cargo nextest run --workspace --features
proxenos-prover/smt`; for the prover alone, `-p proxenos-prover --features smt`.

## Doctests are not run by nextest
The executable `compile_fail` structural-defense doctests
(`proxenos-credentials/src/secret.rs`, `proxenos-capabilities/src/pass.rs`) only
run under `cargo test --doc`. The gate runs it separately — keep it. Their
discrimination proof is panoptest's `discriminate-doc` suite (below).

## Integrity gates & mutation runs (panoptest)

`panoptest.toml` at the repo root registers the mutation suites and the named
gates. These are **author-side**, run at code-complete on the surface you
touched — deliberately NOT in `scripts/gate.sh` or CI (sweeps are
minutes-to-hours and copy the tree). Needs `panoptest` ≥ 0.2.1 plus
cargo-mutants on PATH.

```
panoptest list                                          # suites + gates
panoptest check verify                                  # warm-up + workspace tests
panoptest check integrity-file --param file=crates/x/src/y.rs   # a whole-file sweep, not a per-splice proof
panoptest check integrity-crate --param package=proxenos-grants
panoptest run mutants-binary --param package=proxenos-grants --param binary=integration
panoptest run discriminate --param filter='test(some_test)'   # expects a FAILING test
```

Exit codes: 0 met · 1 usage · 2 violated · 4 instrument error.

**The evidence rules — these are where a run gets misread:**

- **`instrument_error` is never a survivor class.** Treat
  `verdict.kind == "instrument_error"` (exit 4) as "the instrument did not
  measure", whatever the `reason` string says. Do not branch on a list of
  reasons; there are eleven and more can be added.
- **Read evidence from the CHILD run, never the gate parent.** A gate parent's
  `verdict.violations` is just the failing member's *suite name*, and member
  violations are stripped from the stored parent. Descend
  `target.members[].run_id`, then `panoptest show <child-id> --json`. Gate
  children are sibling top-level run dirs linked by `parent_run_id`, not
  nested under the parent.
- **Never cat `mutants.out` logs into context.** Use the JSON, or page MCP
  `get_violations` until `next_offset` is `null` (the key is always present —
  a loop waiting for it to be absent never terminates). `run_status` carries
  only a five-item/2 KiB preview; never infer completeness from it.
  Corroborating artifact read, no `./` prefix:
  `panoptest output <child-id> --stream artifact --path mutants.out/missed.txt`.
- A timed-out mutant is `InstrumentError(mutant_timeout)` — incomplete
  evidence is never green. An interrupted run is terminal; rerun the sweep,
  nothing resumes it. `panoptest show` on a still-running run exits 1, not 4.
- `discriminate` records no violations when it is Met — to name *which* test
  the splice killed, read `panoptest output`, not `verdict.violations`.

**Triaging survivors — most first-sweep "gaps" are not gaps:**

- **Wrong host.** Platform-cfg'd code (the Linux sandbox backends, HCS) shows
  FALSE survivors on macOS, where those tests cfg-out entirely. Sweep
  Linux-owned surfaces on a devbox (`tools/fleet/README.md`), or classify —
  never "fix" a survivor the host cannot kill.
- **Another crate kills it.** cargo-mutants tests the mutated package ONLY by
  default, so a cross-crate pin (a daemon integration test killing a kernel
  mutant) reads as a survivor. Probe with `mutants-file-workspace` before
  calling it a gap. That suite leaves out the prover's differential test, the
  second check on `proxenos-capabilities/src/grant.rs` and
  `proxenos-grants/src/binding.rs`: for a survivor there, run the mutant as a
  patch through `discriminate-package` (`package=proxenos-prover`,
  `features=smt`, `filter=binary(lattice_differential)`).
- **Proptest killed it, randomly.** Proptest suites are flaky mutant-killers
  (random seeds); the `*_table` twins are the reliable ones.
- **A doctest pins it.** nextest runs no doctests, so behaviour pinned only by
  a doctest surfaces as a survivor — a finding to triage, not noise.
- **Feature-gated code** (`proxenos-app`'s `desktop` modules, platform-gated
  backends) reports mutants *unviable* rather than caught unless the feature is
  passed through.

**Operational:** never `--in-place` — cargo-mutants builds in scratch copies,
which is the isolation the whole approach rests on. `df` before a sweep and
`cargo clean` after heavy sessions: each concurrent job carries its own ≥ 2 GB
tree, and `target/` has reached ~650 GB on this machine. Keep sweep
concurrency at 2–3 on the Mac. Concurrency is the HOST's knob, not the
suite's: cargo-mutants reads `CARGO_MUTANTS_JOBS`, and each devbox's
`FLEET_TOOLCHAIN_ENV` sets it to what the box can carry (odin: 8, with
`TMPDIR` on disk — `tools/fleet/README.md` → "Mutation sweeps on the box").

**Parallel sweeps need an attribution check.** With more than one job (the
Mac's 2–3, a devbox's 8, the `*-parallel` suites' `{jobs}`), load can fail a
test for reasons unrelated to the mutant — a timing-sensitive assertion, or
nextest's slow-timeout killing a test that merely ran slowly — and the mutant
reads caught. So a parallel sweep's all-caught counts only with:

```
python3 -I scripts/mutants-attribution.py <run-dir>/artifacts/mutants.out --aimed '<tests for your change>'
```

(by hand on a devbox: the `mutants.out/` the sweep wrote). Exit 0 means
nothing flagged; exit 2, nothing to attribute (no caught mutant: the wrong
directory, most likely) or unreadable input. For each flagged mutant it
prints a re-run: from a panoptest run, the suite's own command (from the
run's `meta.json`) without its jobs, diff, shard and `--re` filters, to run
as printed; from a sweep run by hand, a bare `cargo mutants --re`, to which
you add the sweep's scope options (`-p`, `--file`, `--features`,
`--test-workspace=true`, `-- -E …`). On a devbox, a re-run of either kind is
a sweep: run the script from the tree's root (so the command has no `cd`
prefix) and the re-run under `tools/fleet/fleet-lock.sh --name <tab> --eta
<min> --`, with `TMPDIR=$HOME/fleet/mutants-tmp`, since a re-run beside a
gate can be load-killed again. On mjolnir, sweep with one job
(`CARGO_MUTANTS_JOBS` unset or `1`, no `*-parallel` suite), so nothing there
needs attributing: the printed re-runs are POSIX-shell commands, and Windows
PowerShell 5.1 (`win-pwsh`) mangles them. A re-run must report exactly one
mutant tested, and caught, or the mutant gets an aimed test. `--re` is a
regex: a bare mutant name can match none ("Found 0 mutants", exit 0) or
many, so use the printed, escaped form. Quote the script's summary line and each
re-run's next to the sweep's.

**Metrics: is panoptest helping?** Every suite run from a tree whose
`panoptest.toml` has `[metrics] enabled = true` — or anywhere with
`PANOPTEST_METRICS=on` (a branch cut before that table records nothing,
silently, until it merges `main`) — is tallied in `.git/panoptest/metrics/`
(one history for all worktrees, kept when a worktree goes). On odin or
mjolnir, whose trees have no `.git`, it goes to that tree's
`.panoptest/metrics/` instead: outside this history, deleted by the next
`remote-gate` promote (`rsync --delete`) or when `remote-sh` exits, and with
no git there is no tree fingerprint, so no catch there counts as a closure
(`unverified`, or `caught_other_scope` from another scope) — quote only runs
and instrument errors from a box.
`panoptest metrics [--since DATE] [--json]` or MCP
`get_metrics` reports runs by verdict, instrument errors by reason (runs that
would have read green while measuring nothing), and mutation gaps:
`gaps.closed` = the same suite and args caught a missed mutant at the same
line:col after the content changed; `gaps.closed_any_scope` adds catches by
another suite or at another position, also only after the content changed
(`ClosureTally::add`, `src/metrics.rs` at 804cc6b; read, not measured).
Quote the two together — the strict one runs low by design — and remember
they measure tests getting stronger, not bugs prevented (that is the
`Introduced-in:` trailer, CLAUDE.md).
Strict `closed` matches the argv byte for byte, and a `mutants-diff` argv
holds the `{diff}` path as passed (panoptest's `same_scope`, `src/metrics.rs`
at 804cc6b; measured 2026-11-10): re-sweep from the SAME path string, in
the same tree (an absolute path differs between worktrees), or a fix counts
only in `closed_any_scope`. When the fix moves its hunks, regenerate the
file in place, in a path git ignores (e.g. `.claude/sweep-diffs/`, apart
from the cited-run store `.claude/runs/`; `.claude/skills/`, `rules/`,
`agents/`, `hooks/` and `settings.json` are not ignored) or outside the
tree: an unignored file, tracked or not, is in the tree fingerprint, so
regenerating it alone reads as a content change. A fix that moves the
mutated line itself counts only in `closed_any_scope` anyway: strict also
needs the same line:col. A relative path resolves from the config root
(CLI measured, MCP not), which, per the worktree footgun below, can be the
MAIN checkout. All this matters only in a tree with `.git` (a checkout or
worktree, e.g. on mac-dev): in a tree without one (odin's, mjolnir's) a
re-sweep counts in neither total, whatever the path (`unverified` from the
same one, `caught_other_scope` from another), and its ledger does not
survive, as above. Any sweep with more than one job,
by `CARGO_MUTANTS_JOBS` or `--jobs`, can overcount `closed`: a load-killed
test reads as a same-scope catch, and a re-run with the same jobs can be
load-killed again. A closure whose sweep the attribution check flags is no
fix until its re-run alone reports it caught. After upgrading panoptest,
check `skipped_lines` reads 0. `PANOPTEST_METRICS=off` records nothing for
one run. Every machine that reads this registry needs panoptest
`2ee99d61` or later — the Mac, odin and mjolnir run it
(`tools/fleet/README.md`); an older build refuses a `declared` suite and
0.5.0 the `[metrics]` table, and with either, every suite. A panoptest MCP
server started before an upgrade still runs the old binary: restart it
(`/mcp`) in every live session. CI never runs panoptest.

**Worktree footgun:** panoptest walks upward for `panoptest.toml` with no
`.git` boundary, and this repo keeps worktrees *inside* itself
(`.claude/worktrees/<name>`). Running `panoptest` from a worktree whose branch
predates `panoptest.toml` binds to the MAIN checkout's registry and runs cargo
there. Check `panoptest list` names the suites you expect before trusting a run.

## Discrimination proofs (what a close text cites)

A pin "proved to discriminate" is proved by a panoptest run, cited by its run
id. Prose ("S7 red on odin") is not a proof: a filter that selects nothing
fails like a real red, and only the run record tells them apart
(`docs/future/0072` (b)). panoptest reads zero selected as
`instrument_error (zero_selected)`, exit 4 (measured 2026-10-29 on the mac-dev
junit path, odin's junit path and an ssh wrapper's Summary-line path). The rule
applies to proofs made from 2026-10-29 on. Earlier close texts stand as
recorded, with their recorded deviations (W46, M8.x-pins); a later diff that
touches one of their pins needs a `Re-verified:` trailer (`evidence.mjs
touched`), and a splice re-verification cites a run id. It may run a newer
panoptest than the record names (0.5.0 cannot load this registry since its
`[metrics]` table) and names the build it ran by commit, since every
unreleased build reports `0.6.0-dev`. The fleet's, `2ee99d61`
(`tools/fleet/README.md`), reads every run as `804cc6b` did, and `804cc6b`
as 0.5.0 did except a missing cargo subcommand, now `tool_missing`;
`2ee99d61` adds the `declared` parser, `expect = "fail"` with it, and a
stderr warning when metrics fall back to `.panoptest/metrics/` beside a
`.git` (panoptest's CHANGELOG); check a later build the same way before it
re-verifies.

- **A pin tests the decision, not a process-wide effect** (rule (A) of
  rr-process-4). A pin that would need one (an rlimit, the process's
  descriptor table, a process-global cache such as tracing's callsite
  interest) lifts the decision into a pure function and table-tests it,
  modelling descriptor ownership through owned-handle moves; the one real
  dup/close/emit line goes unobserved by that pin, stated in its doc. The
  exception is a pin whose CLAIM is a process-wide effect (an Objective-C
  release seen through the fd table): nextest-only, listed in
  `.config/nextest.toml`.
- **A splice is a patch file**, `.claude/splices/<id>-<slug>.patch` in your
  worktree: make the edit, `git diff -- <path> > <patch>`, restore with
  `git apply -R <patch>`. Re-apply it with `git apply` IN THE WORKTREE (at
  the head under proof), then check it landed as made: `git diff -- <path> |
  cmp -s - <patch>`, and stop if it differs. `git apply` refuses a patch whose
  context no longer matches, but applies at an OFFSET when the context
  matches elsewhere, exit 0; the `cmp` fails on that (measured 2026-10-29:
  "Hunk #1 succeeded at 8 (offset 3 lines)", and the index line and hunk
  header differed) and on any patch not made against the current file. Note
  the spliced file's sha256 there, then `git apply -R` before syncing: on odin
  or mjolnir, whose trees have no `.git` (so `git diff` cannot run), the box
  applies the patch to the unspliced head, and the file's sha256 after `git
  apply` must equal the local one, compared case-insensitively (`Get-FileHash`
  prints uppercase hex: mjolnir's `C1FC6DA5…` was the local `c1fc6da5…`,
  2026-10-29), else stop. On the box too, reverse it (`git apply -R`) before
  the next splice or the control, and check the file's sha256 is the
  unspliced one again: one splice in the tree at a time. Never re-splice with
  `perl -0pi`, `sed` or `str.replace`: on a moved anchor they leave the file
  unchanged and exit 0 (`docs/future/0072` (a)). Reverse the patch on every
  exit path (a `trap`).
- **One `discriminate` run per splice:** `panoptest run discriminate --root
  "$PWD" --param filter='<filterset>'`, read MET with ≥ 1 selected and ≥ 1
  failed. Name the pin by an anchored regex (`test(/(^|::)<name>$/)`; a bare
  `<name>$` also selects a `…_<name>` sibling, whose failure would read MET) or
  by its full path (`test(=<module>::tests::<name>)`). A feature-gated
  crate's pin takes `discriminate-package`. An `#[ignore]`d pin takes
  `discriminate-ignored`, or `discriminate-ignored-package` in a feature-gated
  crate. A MET whose failure is an `INSTRUMENT:` panic is an instrument fault,
  not a catch. A pin in `ee/` (its own workspace) takes `discriminate-ee`. Name
  the failing test from `panoptest output`, not `verdict.violations`.
- **A doctest pin** (a `compile_fail` guard; nextest runs no doctests) takes
  `discriminate-doc --param package=<crate> --param filter=<token>`: ONE
  non-empty, whitespace-free token, a substring of the doctest name
  `<path> - <item> (line N)` (the printed ` - compile fail` is display only).
  The doctest runner splits a filter on whitespace and selects any word's
  match (`line 232` selects every doctest), and libtest takes a leading `-`
  for an option, so an empty, multi-word or `-` package or filter is refused
  as an instrument fault before cargo runs. `scripts/discriminate-doc.sh`
  sums every `test result:` line (edition 2024 runs merged and standalone
  doctests as two libtest passes) and hands the counts to panoptest's
  `declared` parser (`expect = "fail"`), so the verdict carries them: MET
  means at least one selected doctest FAILED; VIOLATED means `N run,
  0 failed`; zero selected reads `instrument_error (zero_selected)`. A
  broken build, unparsable counts, a selected doctest libtest ignored (it
  never ran) or a cargo exit status that disagrees with the counts prints
  `INSTRUMENT:` and exits 3 with no counts written, which panoptest reads as
  `instrument_error (unparseable_output)`: the `INSTRUMENT:` line names the
  fault. `discriminate-shim`, `discriminate-vitest` and `discriminate-ios`
  follow the same contract. Unix only (a shell script): run doctest proofs,
  and the table, on the Mac or a Linux box.
  `scripts/discriminate-doc-table.sh` (the `discriminate-doc-table` suite)
  pins every ending and the counts file. Cite the run id (its verdict
  carries `run` and `failed`) for every run, the control included,
  and for a MET the failing doctest's name from stdout. A splice
  that breaks the crate's build (a `missing_docs` field, say) proves nothing:
  it reads as that instrument line.
- **A pin in a self-judging table** (`probe-record-table`,
  `git-guard-self-test`, `evidence-self-test`) takes the table's
  `discriminate-<name>` twin (`discriminate-probe-record`,
  `discriminate-git-guard`, `discriminate-evidence`): the same command under
  the `declared` parser with `expect = "fail"`. MET means a test failed (the
  splice was caught), VIOLATED that every test ran and passed, and a run
  that never reached its tests (an import error; in the evidence self-test,
  a fixture git command or file write that failed, the holed repository's
  set-up, git resolving another repository than the fixture, the census
  `edit` missing its text, or the temp dir) reads `instrument_error`. An
  exception inside a case counts as that case's failure, so a twin's MET is
  a catch only when the failing case is a failed check or an exception from
  the code under test. When it is an environment error (an `OSError` or one
  of its subclasses, `PermissionError` say, or an errno code such as
  `EACCES`, `ENOENT`, `EPERM` or `ENOSPC`), it is an instrument fault, not
  a catch: the git guard prints it as `raised <type>:`, probe-record as a
  unittest `ERROR:` entry whose traceback's last line names the type, and
  the evidence self-test as an `ERROR:` line that begins with the code. A
  splice that makes the evidence code under test throw `InstrumentError`
  reads `instrument_error` under `discriminate-evidence`, never MET (the
  self-test exits 2 and writes no counts): such a pin needs another proof.
  Cite the twin's run id; its verdict carries the counts. The failing test's
  name is in stdout for the git guard and in stderr for `unittest`
  (probe-record) and the evidence self-test, which stops at its first miss,
  so its counts are the checks that passed plus that one.
- **One control per batch:** the union of the batch's filters on the unspliced
  head, read VIOLATED with every selected test passed.
- **`--root` is an absolute path.** Since 0.5.0, panoptest builds nextest's
  `--tool-config-file` from it and nextest refuses a relative one, so every
  nextest suite reads `instrument_error (unparseable_output)`.
- **Linux-only pins run on odin** (the privileged sandbox tests cfg out on macOS
  and false-pass there), with odin's panoptest (a user-area `cargo install`,
  kept at mac-dev's version) inside `tools/fleet/fleet-lock.sh`, in your own
  `~/fleet/proxenos-<tab>` tree. **Windows-only pins run on mjolnir** (its
  panoptest is a user-area install too), under the mjolnir token, in the
  session's one folder, each remote batch with its own deadline. On either box,
  stage the tree exactly as `tools/fleet/remote-gate` does (sync, touch every
  source file skipping `target/`, then apply), with the patch copied over
  separately; the step-by-step is owed (`owed/release-readiness/t9/25`).
  `remote-gate` itself cannot carry a filterset: it runs `gate.sh` tiers only.
  Record `panoptest --version` from both boxes in the PR body. Measured
  2026-10-29 on both boxes: control VIOLATED, splice MET, zero-selected
  `instrument_error`.
- **A generator's mutant** (one `cargo mutants --list` emits) runs as that one
  mutant through `mutants-one-workspace` (which leaves out the prover's
  differential test, as above), not as a file sweep: `integrity-file`
  sweeps every mutant in the file and can outrun its suite's timeout (134 in
  `host_door.rs` at gortyn/8).
- **The close text cites, per splice:** ``splice S<n> (`<patch sha256, 16
  hex>`) at <head sha8>: discriminate `<run id>` MET, <n> selected / <n>
  failed; control `<run id>` VIOLATED``. `tools/evidence`'s `--scrape-splices`
  collects the backticked run ids. A `Re-verified: <record> <pin> — splice …`
  line names the run id too (its grammar, `tools/evidence/README.md`,
  requires one). When panoptest applies splices itself, the patch stays the
  input and the run id the output; only the script goes.
- **Keep the cited runs.** A run id resolves only in the store where it ran, and
  `[retention] runs = 100` prunes the oldest at every new run. As each cited
  run finishes, copy its dir (minus `artifacts/`) into your worktree's
  `.claude/runs/` (a box run: at least its `meta.json`), and keep your odin
  tree until the PR merges, with the ids in the PR body (ruled 2026-10-29).
  The durable home is the record's `verdicts.jsonl`: `node
  tools/evidence/evidence.mjs verdicts --record <name> --root "$PWD" --from
  "$PWD/.claude/runs"` after `build`, before `validate` (`validate` refuses a
  new record without it; `tools/evidence/README.md` "Cited runs' verdicts",
  operator-approved wording, 2026-11-03). A `Re-verified:` trailer's run is not covered
  (`owed/release-readiness/t9/29`).

**The diff-scoped sweep** (run when a mutation gate is relevant to the work,
before the first `/review`; operator, standing, 2026-10-29):

1. At code-complete, `cargo mutants --in-diff <diff file> --list` (seconds, no
   build). In the PR body, map each listed mutant to the pin that kills it, or
   "no pin" (a gap to fix or file as owed).
2. When the sweep is relevant, `panoptest run mutants-diff --root <abs> --param
   diff=<diff file>` on odin (where a re-sweep moves neither closure total:
   the metrics note above), wrapped EXPLICITLY in `tools/fleet/fleet-lock.sh
   --name <tab> --eta <min> --` (neither cargo-mutants nor panoptest takes
   the lock; it then queues with the gates like any odin job), with
   `TMPDIR=$HOME/fleet/mutants-tmp`. Set `CARGO_MUTANTS_JOBS=1` EXPLICITLY
   (the box env exports 8) for a diff in any crate that `cargo tree -i
   proxenos-sandbox --workspace --target all` names, or one that owns a
   `serial-sandboxes` test (`.config/nextest.toml`), on every box (mac-dev
   too, over its 2–3: there the build script builds the macOS guest image):
   the sandbox build script runs a podman image build in every mutant tree (the
   2026-08-19 sweep beside two gates took odin to load 109, `sshd` unable to
   fork, ~35 min unreachable: `tools/fleet/README.md`), and
   `serial-sandboxes` serializes within one nextest process only, so parallel
   scratch trees would create containers concurrently (`docs/future/0009`).
   Parallel jobs only outside that set (capabilities, grants, types and the
   like).
   Check memory before choosing jobs: each job builds and links its own tree,
   and a resident model holds most of a box (2026-10-29: odin 60 GiB, 26 GiB
   available with the `vllm-qwen38fn` unit up; mjolnir 127 GB, 69 GB free;
   both 16 cores / 32 threads). If the headroom is short, lower the jobs or ask
   the operator to stop the model first; the builder stops no service.
   Stop a stuck sweep by TERMing its cargo-mutants pid first, then the
   wrapper (the pid fleet-lock's busy message prints); never a `pkill` that
   also matches other sessions' cargo-mutants. The box counts as free only once
   `pgrep -af mutants-tmp` lists nothing (a child left in its own process group
   outlives both) and, on Linux, `systemctl --user list-units 'proxenos-*'`
   shows no unit the sweep's tests added since it began: the sandbox backends
   leave a container or VM behind by design, and the dogfood seat runs its
   own. Defer the sweep when it would complicate or block other work, and
   state the reason in the PR body.
   mac-dev, odin and mjolnir may each sweep when available (fleet-lock, or
   mjolnir's token); frigg and its hlin/syn guests are CI runners and take
   none. Estimated 2026-10-29
   (per-package rebuild and test times timed on odin, times the `--list`
   count; no sweep was timed, and the per-tree podman build is unmeasured):
   #778's 9 capabilities mutants ≈ 2 min at any jobs, its 9 kernel mutants
   ≥ 6 min at jobs 1; #773's 12 sandbox mutants ≥ 31 min at jobs 1.

## Evidence records (`tools/evidence`, NOT panoptest)
A milestone's `results/M<phase>.<milestone>.jsonl` indexes its PRD's close texts
at a PINNED rev. Grammar, registry, and the collect procedure are normative in
`tools/evidence/README.md`; whether an item owes a record at all is
`docs/plan-template.md` §Evidence.

```
node tools/evidence/evidence.mjs validate            # also CI docs-tracker + the pre-push lane
node tools/evidence/evidence.mjs resolve M4.2 SR-1   # the close text a criterion points at
```

Never hand-edit `criteria[]`, and never re-serialize a record through
`jq`/`JSON.parse` — the author-sourced fields are history and keep their bytes.

## Fuzz lane (cargo-fuzz, author-side)

Two cargo-fuzz packages, both workspace-excluded (nightly + libFuzzer +
ASan): `crates/proxenos-ssh-agent-broker/fuzz/` (framing, tbs,
session_bind) and `crates/proxenos-mesh-cert/fuzz/` (voucher_decode,
verify_voucher, verify_basic_voucher). Everything goes through
`scripts/fuzz.sh` — the ONE home of the pinned nightly date, so this skill
does not repeat it — and its panoptest registrations:

```
scripts/fuzz.sh preflight                       # nightly, the PINNED cargo-fuzz, both committed fuzz/Cargo.lock files
scripts/fuzz.sh replay <target>                 # every committed seed once (-runs=0)
scripts/fuzz.sh explore <target> <seconds>      # libFuzzer from the corpus
scripts/fuzz-sh-table.sh                        # the script's own table, against a fake cargo
panoptest check fuzz-replay                     # table + preflight + the broker's three replays, one gate record
panoptest run fuzz-explore --param target=tbs --param time=600
```

Rules that keep the evidence honest:

- **An `INSTRUMENT:` line is not a red.** The script prints one
  `INSTRUMENT: <what> — <fix>` line and exits 3 with no counts when it cannot
  measure (the nightly not installed, `cargo-fuzz` missing or not the pinned
  version, the lock missing or stale, an empty corpus, libFuzzer not
  reporting `seed corpus: files: N` on a run that exited 0, or a nonzero run
  with no libFuzzer artifact, such as a build error). The fuzz suites'
  `declared` parser records that as `instrument_error`. A nonzero run with
  libFuzzer's `Test unit written to` line for a `crash-`, `timeout-`, `oom-`
  or `leak-` file is a finding (a `slow-unit-` file, a slow input, is not:
  killed after one, the run reads INSTRUMENT): the script passes its
  exit status through with counts `failed: 1`, and panoptest records
  VIOLATED, the `fuzz/artifacts/<target>/…` path in its output. Descend to
  the child run for the output, as with sweeps.
- **The seed corpus is committed** (`fuzz/corpus/<target>/`, extracted from
  `tests/vectors/`; `fuzz_seeds_table` pins it). Explore runs WRITE new
  inputs into it — run them after staging and drop what they wrote, or
  minimize a real finding into `corpus/` with a twin table case. Never add a
  `fuzz/.gitignore`: cargo-fuzz's template ignores `corpus`, which drops the
  seeds from `git add` silently.
- **Reproduce in a fresh process** before calling a finding real:
  `cargo +<nightly> fuzz run --fuzz-dir crates/proxenos-ssh-agent-broker/fuzz
  <target> fuzz/artifacts/<target>/<crash-…>`. Fixture keys are seeded
  (`TestKey::from_seed`), so an artifact replays byte-for-byte.
- **CI replays the seeds, never explores on a PR.** ci.yml's `fuzz` job runs
  the three replays (and rustfmt + nightly clippy on the fuzz package) only
  when the crate, `scripts/fuzz.sh`, `scripts/fuzz-sh-table.sh`,
  `panoptest.toml`, the shared `scripts/ci-change-filter.sh` or ci.yml itself
  changed (`scripts/ci-change-filter-table.py` pins the list);
  `fuzz-explore.yml` explores weekly and on `workflow_dispatch`
  (inputs: target, seconds), uploading `fuzz/artifacts/` on a finding.
- **Regenerate the fuzz lock on a dep-graph change or the phase-close version
  bump** (`cargo +<nightly> generate-lockfile --manifest-path
  crates/proxenos-ssh-agent-broker/fuzz/Cargo.toml`, or seed it from the
  workspace lock and let `cargo metadata` prune) and commit it; `preflight`
  refuses a stale one.

## iOS lane (Proxenos Root + its FFI)

`ios/mesh-cert-ffi` is its own cargo workspace and `ios/ProxenosRoot` needs
Xcode, so `scripts/gate.sh` builds neither; ci.yml's `ios` job does, when
`ios/`, the two path crates, the root manifest or the toolchain change.

```
cd ios/mesh-cert-ffi && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
ios/tools/simulator-tests.sh [work-dir]          # the app's unit tests, every env-gated test armed (work-dir must not exist yet)
ios/tools/simulator-tests.sh --check-prereqs     # only judge the box: SDK, the one runtime, device type
```

- **Judge by the counts, never the exit code.** The vector-conformance tests
  are `.enabled(if: env…)`: environment reaches an app-hosted simulator test
  only through the `.xctestrun`, and without it they SKIP while `xcodebuild`
  prints `TEST SUCCEEDED`. The script fails unless every `@Test` in the
  sources passed with zero skipped; a new env-gated test must be armed there.
- **`build-ios.sh` builds `--locked`**: after a version bump or a new dependency
  of the path crates, re-resolve `ios/mesh-cert-ffi/Cargo.lock` first
  (`ios/README.md`).
- On a Mac whose `xcode-select` points at the Command Line Tools, the script
  sets `DEVELOPER_DIR` to `/Applications/Xcode.app` itself.

## Live sandbox / VM tests (mostly self-skipping)
- Linux libcontainer tests self-skip without unprivileged user namespaces +
  cgroup v2. On Ubuntu CI:
  `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` first. A
  prebuilt rootfs can be supplied via `PROXENOS_PREBUILT_BASE_IMAGE`.
- **Landlock deferrals are greppable and can be forbidden.** The Firecracker
  9p share tests drive a fail-closed server, so on a host that cannot arm a
  Landlock ruleset the connection is (correctly) closed and the test cannot
  run. Those tests print `DEFERRED[landlock-unenforceable]: <test>` and
  return. Set **`PROXENOS_REQUIRE_LANDLOCK=1`** to turn every such deferral
  into a hard failure — CI's Linux job sets it, and so should any lane whose
  job is to prove the confinement. Grep the token to see what a run actually
  skipped. **`PROXENOS_REQUIRE_SECCOMP_PROBE=1`** is its twin for the
  seccomp-probe tests (`native_linux`, `sandbox_live_e2e`): a probe test that
  gives up without running the probe (its build, kernel checks, create, exec)
  prints `DEFERRED[seccomp-probe-not-run]: <why>`, or fails with it set. CI's
  Linux job sets both.
  **`p9_share_closed_when_confinement_cannot_be_armed` never defers** — it
  forces the failure through a nonexistent share root, so it asserts the
  fail-closed property on every Linux lane regardless of the host's LSM. If
  you are looking for the one test that proves the 9p boundary, that is it.
- macOS AVF tests are **opt-in** behind `PROXENOS_LIVE_AVF_TESTS` (they boot real
  microVMs — slow). The default `nextest`/`gate.sh` run skips them in milliseconds.
  Run them with `scripts/gate.sh avf` (focused AVF suite) or
  `PROXENOS_LIVE_AVF_TESTS=1 scripts/gate.sh` (full gate + AVF). A committed
  **pre-push hook** (`.githooks/pre-push`) runs the AVF suite automatically when a
  push touches the sandbox/AVF/recipe paths, and the Windows cross-check above on
  any Rust change — activate once per clone with
  `git config core.hooksPath .githooks`; the same activation turns on
  `.githooks/commit-msg`, which checks the trailer block's shape on every commit.
  `git push --no-verify` and `git commit --no-verify` skip these hooks: that is
  the operator's call, never a session's.
  They additionally need the embedded guest image non-empty AND the test binary
  codesigned with the `com.apple.security.virtualization` entitlement (else they
  self-skip even with the env var): build with a valid
  `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`, ad-hoc-sign via
  `scripts/codesign-proxd-macos.sh` (the daemon e2e harness signs proxd
  automatically; sign the standalone `native_macos_vm` binary yourself). CI points
  the env var at an empty file and doesn't set `PROXENOS_LIVE_AVF_TESTS`, so AVF
  tests self-skip there. **A self-hosted Apple-Silicon runner (planned) is the only
  way to give AVF a real CI lane** — see `docs/release-engineering-followups.md`.
