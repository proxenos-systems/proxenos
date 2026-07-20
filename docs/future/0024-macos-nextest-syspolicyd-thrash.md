# future/0024 — macOS nextest `--list` wedge: syspolicyd first-exec assessment thrash

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking; dev-experience + CI throughput. Mitigated
> (warm-up in `scripts/warm-macos-test-binaries.sh` + `gate.sh` + the `macos`
> CI job); root-cause fix (shrink the giant test-binary count) deferred.
> **Note:** Mitigated + Option B done for the daemon suite. The warm-up
> (`scripts/warm-macos-test-binaries.sh`, wired into `scripts/gate.sh` and the
> `macos` CI job) makes the gate reliable; the **16 `proxenos-daemon`
> integration test files are now ONE `integration` binary** (89 → 74 test
> binaries — see "Option B — what shipped"). The warm-up watchdog default was
> raised **20 s → 90 s** after the 20 s default killed cold assessments
> mid-flight at the v1.0/phase-11 close, and `PROXENOS_WARM_JOBS` lowered
> **3 → 2**. Remaining lever: the other crates' test binaries are still
> per-file (smaller; see "Still open"). Developer-experience + CI throughput;
> not a correctness or security defect. The warm-up below shipped first;
> **Option B (consolidating the `proxenos-daemon` e2e suite into one binary)
> landed post-phase-11**, and the warm-up was hardened at the same time. This
> note records the root cause, the (corrected) evidence, the tuning knobs, and
> what Option B did vs. what is still open, so a future session does not
> re-derive any of it.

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

Our test binaries are numerous, and the assessment cost scales with binary size:

- **89 test binaries** (measured, before Option B). The single biggest is
  `proxenos-sandbox::native_macos_vm` at **172 MB** (it links `arcbox-vz`); the
  `proxenos-endpoint`/`proxenos-backends` suites are ~28–31 MB; the 16
  `proxenos-daemon` e2e harnesses were **12–19 MB each**. Total **0.98 GB** of
  test executables (debug; macOS-default *unpacked* split-debuginfo, so no
  embedded DWARF — the debug info lives in the `.o` files).
  **Correction to the original draft:** the daemon e2e harnesses are NOT ~165 MB
  and do NOT statically link the whole daemon — they *spawn* `proxd`
  (`CARGO_BIN_EXE_proxd`) as a subprocess. `proxd` *itself* is ~200 MB, but it is
  built once and is **not** one of the binaries nextest execs at `--list` time,
  so it never joins the herd. (The original "~165 MB each / 24.5 GB" conflated
  `proxd`'s size with the test binaries' and counted stale `target/debug/deps`
  accumulation across many builds.)
- A cold assessment scales with binary size — order ~1 s for the 172 MB AVF
  harness on a calm box, proportionally less for the tens-of-MB majority; a warm
  re-exec is **~20 ms** regardless. The thrash is driven by the *count* of cold
  binaries exec'd at once far more than by any one binary's size.
- **cargo-nextest enumerates tests by exec'ing every test binary at once**
  (`<binary> --list`). Dozens of cold binaries hit `syspolicyd` simultaneously
  → it pegs **300%+ CPU**, every exec stalls in `_dyld_start` (before `main`),
  and the list phase wedges. `cargo test` only escapes because it execs binaries
  **one at a time**.

The cost is **inherent to the per-binary assessment** and `syspolicyd` is
effectively serial, so no concurrency tuning makes it free — only paying it
without the thundering herd (the warm-up) or eliminating it (Gatekeeper exempt)
or shrinking/cutting the binaries (Option B) helps.

### Evidence (measurements, Apple Silicon, macOS 26.5)

> These per-binary figures are from the original investigation, when the "165 MB
> binary" was `proxd`-class. They still illustrate the mechanism (cold ≫ warm;
> `syspolicyd` serializes), but see the size correction above — the daemon
> **test** binaries are 12–19 MB and spawn `proxd` rather than linking it.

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
   default `PROXENOS_WARM_JOBS=2`) so `syspolicyd` is kept busy without the
   collapse, each behind a **watchdog timeout** (`PROXENOS_WARM_TIMEOUT=90 s`) so
   a binary whose cold assessment runs long under build load cannot wedge the
   warm-up. The watchdog is 90 s, NOT the ~1 s a calm-box assessment costs: under
   a from-scratch gate's build load an assessment can run tens of seconds, and a
   watchdog firing mid-assessment leaves the binary cold for the subsequent
   `nextest run` to re-thrash — the 20 s default did exactly that at the
   v1.0/phase-11 close (the trigger for hardening this).

`gate.sh` calls it (profile `default`) before `nextest run`; the `macos` CI job
calls it (profile `ci`) — and additionally runs `sudo spctl --master-disable` on
the ephemeral runner as a free belt-and-suspenders (Option C). The warm-up's
build is reused by the subsequent `nextest run`, so it is not an extra compile.

**Cost:** the warm-up pays the assessment sum up front — **~40–90 s on a CLEAN
build** (precise figure was not pinned: the dev box was heavily churned during
investigation and reported 99–166 s; a fresh box / CI runner should be lower).
**Incremental builds stay fast** (only the few rebuilt binaries are cold).
Tunable: raise `PROXENOS_WARM_JOBS` for more parallelism (the catastrophic thrash
only appeared at ~40 concurrent; the default is now **2**, and 3 was also proven
safe at ~45–83% syspolicyd — there is headroom, but tune on the target box, not
this one).

## Option B — what shipped (post-phase-11)

The 16 `proxenos-daemon` integration test files were consolidated into ONE
`integration` binary using the matklad "one integration-test binary" pattern:
`crates/proxenos-daemon/tests/integration/main.rs` `mod`-declares each suite, the
files moved under `tests/integration/`, and the shared `common` harness (3.5k
lines, previously compiled ~12× — once per consuming binary) moved to
`tests/integration/common/` and is now compiled **once**. Net: **89 → 74 test
binaries**, ~15× less e2e link work, and the daemon test binaries collapse from
sixteen 12–19 MB files to one. nextest still forks one process per test, so
per-test isolation is unchanged.

The `serial-sandboxes` nextest group was reworked exactly as the original sketch
anticipated — from a per-**binary** filter to a per-**test-name** one:
`(package(proxenos-daemon) & test(/^(sandbox_live_e2e|recipes_live_e2e|attach_live_e2e)::/))`.
This is **Linux-specific by construction**: the macOS live twins are separate
`*_macos`-suffixed modules, so `^sandbox_live_e2e::` cannot match
`sandbox_live_e2e_macos::…`, and the group matches nothing on macOS — exactly the
prior behavior (macOS live tests stay bounded by the in-process
`PROXENOS_TEST_VM_CONCURRENCY` semaphore in `tests/integration/common/mod.rs`).
The in-process `serial_guard` semaphore is now shared across all daemon tests in
the one process; on Linux that serializes the hermetic e2e too (the design comment
already blesses this — "harmless, they're fast"), a small run-phase slowdown, not
a correctness change.

**Linux serialization is verified by construction; confirm on the devbox** (the
consolidation + filter were authored on macOS, where the Linux live modules are
cfg'd out, so the `^name::` patterns can only be exercised live on Linux). Pair
it with the youki live-test green-before/after.

## Still open

- **Other crates' test binaries are still per-file.** They are smaller than the
  daemon ones (≤31 MB for endpoint/backends; the 172 MB `native_macos_vm` is the
  lone giant, and consolidating it would not shrink it, only its count), so the
  count win is marginal and each carries its own serial/cfg nuance. Revisit only
  if the warm-up + the daemon consolidation prove insufficient.
- Smaller, orthogonal levers, untried: `strip = true` in a test profile (drops
  `__LINKEDIT`); a slimmer test profile (`opt-level = 1`) shrinks `__TEXT` but
  costs compile time and changes test timing — measure before adopting.

## Open questions

- **Does `sudo spctl --master-disable` actually suppress the exec-time scan on a
  CI runner?** Unverified — `spctl --assess` did not warm the exec cache, hinting
  the scan is AMFI rather than the Gatekeeper assessment `spctl` controls. The CI
  step is harmless either way (the warm-up is the guaranteed fix); if a future
  session confirms it works, the warm-up could be dropped on CI. It cannot be
  tested locally on macOS 26 (Sequoia+ buries the global-disable behind a
  System-Settings confirmation; macos-14 CI is Sonoma, where the CLI works).
- **Optimal `PROXENOS_WARM_JOBS`** was not pinned (box too churned). Defaulted to
  2 (lowered from 3 when the watchdog was raised, to keep per-assessment
  contention down); the thrash threshold is well above either.
