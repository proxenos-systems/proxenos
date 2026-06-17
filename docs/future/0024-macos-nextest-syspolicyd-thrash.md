# 0024 — macOS nextest `--list` wedge: syspolicyd first-exec assessment thrash

**Severity:** low (developer-experience + CI throughput; not a correctness or
security defect). A mitigation has shipped (the warm-up below); this note records
the root cause, the evidence, the tuning knobs, and the deferred root-cause
improvement so a future session does not re-derive any of it.

**Status:** mitigated, root-cause fix deferred. The warm-up
(`scripts/warm-macos-test-binaries.sh`, wired into `scripts/gate.sh` and the
`macos` CI job) makes the gate reliable; the deferred work is **Option B**
(shrinking the number of giant test binaries — see "Deferred").

## Symptom

On macOS, `cargo nextest run --workspace` (and `cargo nextest list --workspace`)
can hang for **many minutes** with no output, ~40 `<binary> --list --format terse`
processes stuck at 0% CPU. `cargo test --workspace` is unaffected. First seen
while running the full gate during the `future/0023` dispatch split (the
proxenos-kernel + proxenos-daemon subset, `-p proxenos-kernel -p proxenos-daemon`,
ran fine — too few binaries to trigger it).

The old "fix" in lore — `pkill -9 -f 'target/debug/deps'` then retry — does **not**
reliably help: a clean retry re-wedges, because the cause is not stuck processes.

## Root cause (definitive)

macOS runs a one-time security assessment via **`syspolicyd`** on the **first
`exec` of every newly-linked binary** (Gatekeeper / XProtect / provenance; even
for non-quarantined, locally-built, ad-hoc-signed binaries). The verdict is
**cached per code-hash**, so a re-exec of the same binary is fast — but a rebuild
produces a new code-hash, so freshly built binaries are always cold.

Our test binaries are pathological for this:

- **~87 test binaries**, and the ~18 daemon-linked e2e harnesses (`proxd` unit
  test, `e2e`, `jobs_e2e`, `routing_e2e`, `pools_e2e`, `recipes_e2e`,
  `sandbox_e2e`, `capabilities_e2e`, `credentials_e2e`, the `*_live_e2e_macos`
  set, …) are **~165 MB each** — they statically link the whole daemon
  (tokio, sqlx + bundled SQLite, rustls/ring, hyper/axum, libcontainer, prost,
  arcbox-vz, …) unoptimized. 24.5 GB of test executables total in
  `target/debug/deps`.
- A cold assessment of a 165 MB binary is **~1 s**; warm re-exec is **~20 ms**.
- **cargo-nextest enumerates tests by exec'ing every test binary at once**
  (`<binary> --list`). ~40 cold 165 MB binaries hit `syspolicyd` simultaneously
  → it pegs **300%+ CPU**, every exec stalls in `_dyld_start` (before `main`),
  and the list phase wedges. `cargo test` only escapes because it execs binaries
  **one at a time**.

The cost is **inherent to the per-binary assessment** and `syspolicyd` is
effectively serial, so no concurrency tuning makes it free — only paying it
without the thundering herd (the warm-up) or eliminating it (Gatekeeper exempt)
or shrinking/cutting the binaries (Option B) helps.

### Evidence (measurements, Apple Silicon, macOS 26.5)

| Observation | Number |
|---|---|
| cold exec, 165 MB binary (calm box) | ~1,100 ms |
| warm re-exec (cached) | ~20 ms |
| `syspolicyd` CPU during the wedge | **320%+** |
| `nextest list --workspace` wedge | **>18 min** (killed) |
| concurrent cold exec, K=16 | ~38 s wall (super-linear) |
| **after warm-up**, `nextest list --workspace` | **602 ms**, syspolicyd peak 24% |
| binary segments (`proxd`) | `__TEXT` 141 MB (85%) · `__LINKEDIT` 23 MB (14%) · no `__DWARF` (split into `.o`) |

Things that **do not** warm the exec cache (only a real `exec` does):
`spctl --assess --type execute` (363 ms, but the next exec is still cold),
`cat`-ing the file. This is why the warm-up must actually run each binary, and
also why it is unverified whether `spctl --master-disable` suppresses *this*
scan (it may be AMFI, not Gatekeeper — see "Open questions").

`z3` is **not** a factor: it is a dynamic system lib (`libz3.dylib`), only
referenced by the tiny `proxenos-prover` test binaries (1–2.5 MB), contributing
~0 bytes to the giant daemon binaries.

## The shipped mitigation

`scripts/warm-macos-test-binaries.sh` (no-op off macOS):

1. Enumerates the **exact** binaries nextest will run via
   `cargo nextest list --list-type binaries-only --message-format json` — this
   builds them but is **exec-free** (it does not run `--list` on each), so the
   enumeration itself never thrashes.
2. Warms them with `<binary> --list` at **bounded concurrency** (`xargs -P`,
   default `PROXENOS_WARM_JOBS=3`) so `syspolicyd` is kept busy without the
   collapse, each behind a **watchdog timeout** (`PROXENOS_WARM_TIMEOUT=20 s`) so
   a binary that stalls on `--list` cannot wedge the warm-up.

`gate.sh` calls it (profile `default`) before `nextest run`; the `macos` CI job
calls it (profile `ci`) — and additionally runs `sudo spctl --master-disable` on
the ephemeral runner as a free belt-and-suspenders (Option C). The warm-up's
build is reused by the subsequent `nextest run`, so it is not an extra compile.

**Cost:** the warm-up pays the assessment sum up front — **~40–90 s on a CLEAN
build** (precise figure was not pinned: the dev box was heavily churned during
investigation and reported 99–166 s; a fresh box / CI runner should be lower).
**Incremental builds stay fast** (only the few rebuilt binaries are cold).
Tunable: raise `PROXENOS_WARM_JOBS` for more parallelism (the catastrophic thrash
only appeared at ~40 concurrent; 3 was proven safe at ~45–83% syspolicyd — there
is headroom, but tune on the target box, not this one).

## Deferred: the root-cause improvement (Option B)

The warm-up is a reliable band-aid; it does not shrink the **18+ separate 165 MB
e2e binaries**, which bloat *three* things at once — link time, disk (~3 GB of
test binaries), and this assessment. The real lever is **fewer, smaller test
binaries.** The user has confirmed B is not exactly the desired shape; revisit
later. Sketch for whoever picks it up:

- **Consolidate the daemon e2e integration tests into one (or a few) binaries.**
  Cargo compiles each `tests/*.rs` into its own binary, but `tests/<dir>/main.rs`
  plus `tests/<dir>/*.rs` compiles as **one** binary. Moving
  `crates/proxenos-daemon/tests/{e2e,jobs_e2e,routing_e2e,…}.rs` under a single
  `tests/e2e/` with a `main.rs` that `mod`-declares them would cut ~18 giant
  binaries to ~1 → far faster linking, ~3 GB → ~165 MB of test binaries, and a
  cheap warm-up. (The matklad "one integration-test binary" pattern.)
- **The catch — it reworks the `serial-sandboxes` nextest group.** That group
  (`.config/nextest.toml`) currently serializes by **binary**
  (`binary(sandbox_live_e2e)` etc.) so the real-container / AVF tests never run
  concurrently. If those become *modules in one binary*, the binary-level filter
  no longer isolates them; the grouping would have to move to **test-name**
  filters (nextest supports `test(/pattern/)` in `filter`), and the per-binary
  process isolation the live tests rely on would need re-checking
  (`PROXENOS_TEST_VM_CONCURRENCY` semaphore, the `common/mod.rs` daemon-spawn
  helper). Non-trivial; do it as its own scoped session with the live-test suite
  green before and after.
- Smaller, orthogonal wins that also help: `strip = true` in a test profile
  (drops the 23 MB `__LINKEDIT`, ~14%); a slimmer test profile
  (`opt-level = 1`) would shrink `__TEXT` substantially but costs compile time
  and changes test timing — measure before adopting.

## Open questions

- **Does `sudo spctl --master-disable` actually suppress the exec-time scan on a
  CI runner?** Unverified — `spctl --assess` did not warm the exec cache, hinting
  the scan is AMFI rather than the Gatekeeper assessment `spctl` controls. The CI
  step is harmless either way (the warm-up is the guaranteed fix); if a future
  session confirms it works, the warm-up could be dropped on CI. It cannot be
  tested locally on macOS 26 (Sequoia+ buries the global-disable behind a
  System-Settings confirmation; macos-14 CI is Sonoma, where the CLI works).
- **Optimal `PROXENOS_WARM_JOBS`** was not pinned (box too churned). Defaulted
  conservatively to 3; the thrash threshold is well above it.
