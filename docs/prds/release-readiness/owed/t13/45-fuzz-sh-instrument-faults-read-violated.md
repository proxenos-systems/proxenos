# owed/release-readiness/t13/45 — fuzz.sh's instrument faults still read VIOLATED, not `instrument_error`

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester: a fuzz instrument fault is counted as a
> violation in panoptest's metrics instead of `instrument_error`; CI fails the step either way
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — #800's `/review` round 1, finding 3; ruling rr-discriminate-doc-8 (b); number assigned by proxenos-cf
> **Fixed:** PR #942 (2026-12-15) — shipped: `scripts/fuzz.sh` writes `{"run": N, "failed": M}`
> for panoptest's `declared` parser (preflight 2,0; replay seeds,0 or seeds,1; explore 1,0 or 1,1),
> its `instrument()` keeps exit 3 and writes none, so an instrument fault reads `instrument_error`, and
> a nonzero libFuzzer exit with no `Test unit written to` line is an instrument fault (d351d21f);
> deviation: neither candidate fix: no self-kill and no panoptest exit-code mapping, the declared
> parser instead, and CI's direct call still fails its step on exit 3; pins, one cited batch at
> b78287ca with its predictions frozen first: fuzz-preflight with the nightly pin set to an uninstalled
> date `20261215-103016Z-24433-000000` instrument_error (unparseable output, no counts, tool exit 3);
> fuzz-preflight `20261215-103036Z-26066-000000` MET 2 run, 0 failed; fuzz-replay-framing
> `20261215-102955Z-12731-000000` MET 34/0, fuzz-replay-tbs `20261215-102956Z-12905-000000` MET 11/0,
> fuzz-replay-session-bind `20261215-102957Z-13077-000000` MET 11/0; `fuzz-sh-table`
> `20261215-102842Z-52086-000000` MET

## The gap

`scripts/fuzz.sh`'s `instrument()` prints its `INSTRUMENT: …` line and exits 3. The
fuzz suites (`fuzz-preflight`, `fuzz-replay-<target>`) use panoptest's generic
parser, so a missing nightly, a stale fuzz lock or an empty corpus reads VIOLATED,
and the metrics count it as a real violation. Since #800, `scripts/discriminate-doc.sh`
ends the same class of fault by SIGKILL, which panoptest records as `instrument_error`
(reason `tool_error`). The two script suites now end one fault class two ways.

The prose that describes the fuzz ending stays true until this item lands: the
registry's fuzz-lane comment (`panoptest.toml`, "never instrument_error"), the
testing skill's fuzz section, and `future/0108`, whose premise already lists "is
killed" among the generic parser's `instrument_error` sources.

## Bounds

- CI calls `scripts/fuzz.sh` directly, not through panoptest, and there any nonzero
  exit fails the step, so a self-kill (exit 137 to the step) fails it just as exit 3 does.
- CI's fuzz lane also runs `scripts/fuzz-sh-table.sh` (ci.yml's "fuzz.sh's own table"
  step), whose instrument rows assert exit status 3 by number: the self-kill turns
  them red until the table reads the wait status the way
  `scripts/discriminate-doc-table.sh` does. The fix changes both in one commit.

## Candidate fixes

1. Give `fuzz.sh`'s `instrument()` the self-kill ending, update its table, and revise
   the fuzz-lane comment, the skill's fuzz section and `future/0108`.
2. A generic-parser instrument exit code in panoptest itself (the operator's to take
   or leave), after which both scripts would exit with it instead.
