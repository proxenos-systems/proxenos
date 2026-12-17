# owed/release-readiness/t9/44 — the script-judged discriminate suites record no counts in the verdict
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** none
> **Filed:** 2026-11-16 — rr-phone-compose-s2 (phone-side compose S2, PR 1), on the arbiter's filing call rr-panoptest-counts-1; number assigned by proxenos-cf
> **Fixed:** PR #942 (2026-12-15) — shipped: `scripts/discriminate-{doc,shim,vitest,ios}.sh` write
> `{"run": N, "failed": M}` to panoptest's `declared` parser (`expect = "fail"`), and
> `discriminate-doc.sh` and `discriminate-shim.sh` refuse a selected ignored test as an instrument
> fault (e4a33136); deviation: an instrument fault now exits 3 with no counts instead of killing
> itself, a direct call exits as a test runner does (0 no failure, 1 a failure), and the vitest and
> ios table suites keep their own self-kill when their interpreter is missing; pins, one cited batch
> at b78287ca with its predictions frozen first: discriminate-doc `20261215-103022Z-24849-000000` MET
> 1 run, 1 failed (a splice that makes `CapabilityCheckPass`'s fields public) and its control
> `20261215-103036Z-25793-000000` VIOLATED 1 run, 0 failed; discriminate-ios
> `20261215-103117Z-28820-000000` MET 1 run, 1 failed and its control `20261215-103152Z-31078-000000`
> VIOLATED 1 run, 0 failed, each verdict's counts equal to the script's `selected N, failed M` line;
> an ignored doctest `20261215-103036Z-26010-000000` instrument_error (unparseable output, no counts);
> the tables `discriminate-doc-table` `20261215-102822Z-45893-000000` and `discriminate-ios-table`
> `20261215-102825Z-47123-000000` MET

## The gap

Two discriminate suites judge their runs in a script of their own, and panoptest's verdict for
them carries no counts:

- `[suite.discriminate-ios]` (`panoptest.toml:281-287`) runs `scripts/discriminate-ios.sh`, which
  reads the selected and failed counts itself (`:137-158`), prints
  `discriminate-ios: selected N, failed M` and exits 0 (MET) or 1 (VIOLATED).
- `[suite.discriminate-doc]` (`panoptest.toml:258-264`) has the same shape:
  `scripts/discriminate-doc.sh` judges the counts (`:65-87`) and prints
  `discriminate-doc: selected N, failed M`.

Both suites use the generic parser with `expect = "pass"`, which sees only how the process
ended. So the run's verdict records MET or VIOLATED with an empty counts field, and a
citation's counts are read from the run's `stdout.log`, not from the verdict. Phone-side
compose S2's PR 1 cites 38 such runs this way.

## Bounds

- Each script stops with an instrument error before any verdict on zero selected, or on counts
  that disagree with the exit status, and `discriminate-ios.sh` also on a skip.
  `discriminate-doc.sh` does not read libtest's ignored count, so an ignored doctest is neither
  refused nor counted, and a discriminate-doc verdict does not show that it never ran.
- What is missing is the counts in the recorded verdict, so a reader (or a metric) can check a
  citation's counts without opening the log.

## Candidate fix

Once panoptest can take a script's own counts into its verdict, rewire both suites and their
table suites (`[suite.discriminate-ios-table]`, `[suite.discriminate-doc-table]`) to use it,
and check that the recorded counts equal the script's `selected N, failed M` line.
The fix also makes `discriminate-doc.sh` read libtest's ignored count and refuse a skip, as
`discriminate-ios.sh` does.
This item exists so that the rewiring is not forgotten when the tool gains the mechanism.

## Close

Closes when a discriminate-ios and a discriminate-doc run each record their counts in the
verdict, equal to the script's line, and both table suites pin that, and a discriminate-doc
run that selects an ignored doctest stops with an instrument error.
