# future/0108 — panoptest has no `fuzz` parser: a missing toolchain reads VIOLATED, never `instrument_error`

> **Status:** Resolved
> **Kind:** limitation
> **Blocking:** Not blocking. gortyn/3.1's second session registers a
> cargo-fuzz lane (`scripts/fuzz.sh`, the `fuzz-preflight` /
> `fuzz-replay-<target>` suites and the `[gate.fuzz-replay]` gate in
> `panoptest.toml`). Those suites use panoptest's GENERIC parser, and in
> panoptest 0.4.2 the generic parser's verdict is decided by the exit code
> alone — 0 is Met, any nonzero is Violated — with `instrument_error`
> produced ONLY when the process cannot be spawned, hits the suite
> timeout, or is killed. So the three instrument faults the fuzz script
> detects itself — the pinned nightly not installed, `cargo-fuzz` not
> installed, the committed `fuzz/Cargo.lock` missing or stale — are
> reported by the script as one `INSTRUMENT: …` line and exit 3, and
> panoptest records them as VIOLATED, indistinguishable at the verdict
> level from a real crash. The gortyn/3.1 kickoff's original pin
> ("nightly uninstalled ⇒ `instrument_error`") is therefore RESTATED as:
> every `INSTRUMENT:` case reads VIOLATED with the failing member named in
> the gate record (the `fuzz-preflight` member fails first, before any
> target runs), never MET — the honest half is kept; the typed half waits
> on the instrument.
> **Trigger:** the first CI or dev box that runs the `fuzz-replay` gate
> without the pinned nightly and someone reads its VIOLATED as a
> crash; or panoptest growing either a `fuzz` parser or a generic
> "exit code N ⇒ `instrument_error`" mapping.
> **Resolved:** owed/release-readiness/t13/45 (2026-12-15) — PR #942: the fuzz suites use
> panoptest's `declared` parser (panoptest 2ee99d61): `scripts/fuzz.sh` writes its counts only for a
> run that measured, and an `INSTRUMENT:` exit writes none, so it reads `instrument_error`, not
> VIOLATED. The record is t13/45's close: an uninstalled nightly pin read `instrument_error` with no
> counts (`20261215-103016Z-24433-000000`), and fuzz-preflight and the three replays read MET with
> their counts.

## Shape of the fix

Upstream, in panoptest (a second repo, so not a gortyn/3.1 blocker):

- a `fuzz` parser that reads libFuzzer's own lines — `seed corpus:
  files: N`, `Done N runs`, `==ERROR: libFuzzer` / `SUMMARY: ...
  Sanitizer` — and the script's `INSTRUMENT:` prefix, yielding
  `instrument_error` for the latter and a crash's artifact path in the
  violation; or
- the smaller generic change: a per-suite `instrument_exit_codes = [3]`
  mapping, which would also serve every other script-shaped suite in the
  registry.

Either lets the `fuzz-replay` gate's record say "the instrument did not
measure" instead of "the property failed" — the same distinction the
`testing` skill already draws for `baseline_failed` on mutation sweeps
(`future/0101`).
