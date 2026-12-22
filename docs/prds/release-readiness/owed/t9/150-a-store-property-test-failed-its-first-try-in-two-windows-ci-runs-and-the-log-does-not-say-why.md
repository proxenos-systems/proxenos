# owed/release-readiness/t9/150 — A store property test failed its first try in two Windows CI runs, and the log does not say why

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None on what is known: both runs passed on the retry. If the cause turns out to be in
> the checksum heal and not in the test, this line is judged again.
> **Filed:** 2026-12-21 — found while reading #979's Windows CI log; number assigned by the orchestrator

## The gap

`proxenos-store`'s `line_ending_checksum_proptest::any_mix_heals` reads `FLAKY 2/2` in two `ci.yml`
runs of 2026-12-21: 50892773223 (#979) and 50894413763 (#977). The first try failed and the CI
profile's one retry passed. Neither PR changes `proxenos-store`.

The test checks that `Store::open` heals a store whose migration checksums are any mix of LF and CRLF
stamps. One mix that always failed is unlikely to be the cause: there are 7 migrations, so 128 mixes,
and each try draws 64 at random. Such a mix would fail about 4 tries in 10, not 2 first tries in 24.
Also, proptest saves a failing input's seed (`tests/proptest-regressions/`) and runs the saved seeds
first on the next try. So unless that save did not happen, the retry passed on the same mix.

The first try's failure is not recorded: the job log holds no text from it, and the lane does not
upload nextest's JUnit report. The cause is not known.

## Bounds

- 24 finished Windows lanes since 2026-12-19 were read, all on one runner. The other 22 passed on
  the first try, in 13.2 to 14.2 seconds; the two flaky lanes' second tries took 13.2 and 13.6. How
  long the failed tries took is not known.
- No other platform's lanes were searched for it.

## Candidate fix

Get the failure first: have the Windows lane print a failed try's output, or upload the JUnit report,
so the next occurrence shows the assertion or error and proptest's failing input. Then fix what that
names. More retries, a longer timeout or fewer cases would hide it.

**Update, 2026-12-21: the lane now keeps a failed try's output; not reproduced by hand.**

- Since #981 the Windows lane uploads nextest's JUnit report for 14 days (rr-windows-test-temp-2). It holds the output of a try that failed and then passed on the retry, so the next occurrence can be read. The same PR's mask for t13/156 may also make the failure rarer.
- The test was run 40 times by hand on the same runner, 4 at a time, with Defender scanning: 40 passed. The build was for the windows-gnu target and the account was not CI's. With 2 failures in 24 lanes the true rate may be as low as about 1 in 100, and then 40 clean runs are likely, so this does not tell a different environment from a rarer failure. The cause is still not known.
- #1006 ended the mask, so it can no longer make this failure rarer. That shows only once Windows CI is back on a self-hosted runner.
