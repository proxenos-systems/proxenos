# owed/release-readiness/t13/45 — fuzz.sh's instrument faults still read VIOLATED, not `instrument_error`

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester: a fuzz instrument fault is counted as a
> violation in panoptest's metrics instead of `instrument_error`; CI fails the step either way
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-03 — #800's `/review` round 1, finding 3; ruling rr-discriminate-doc-8 (b); number assigned by proxenos-cf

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
