# owed/release-readiness/t13/201 — the process-limit test's fork loop sometimes does not end within its 15 s on the CI machines

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1015's `linux` job; counted from the job logs, not reproduced

## The gap

`live_guest_init_reaps_drops_caps_and_bounds_exec_pids` (`crates/proxenos-sandbox/tests/integration/firecracker.rs`)
starts 200 background processes in a live Firecracker guest whose limit is 32, and wants the shell to report a refused
fork. Twice that command ran into its own 15 s limit first: "a fork past pids.max must fail; exit None stderr """.

In the 60 newest `linux` jobs that ran the test (2026-12-22, 03:57 to 11:18 UTC), 2 have it: job 157589339556 (hlin-1,
the merge queue's run for #1008) and job 157598737539 (eir-1, #1015). Both passed on the second try, so no job went red.

A failed try shows neither that the limit broke nor that it worked. Earlier steps had read the right limit, but
no refused fork was reported, and the test stopped before it read the guest's own count of them.

2026-12-22, a third case, outside the count above: job 158124358925 (hlin-1, #1019, run 51195230206). The same message;
the first try took 23.9 s, the second passed in 13.8 s.

2026-12-23, a second count: 6 of the 108 finished `linux` jobs whose runs started from 2026-12-22 05:38 to 2026-12-23
10:12 UTC have it, the three above among them. The other three: 158264391916, 158361447597, 158494630179. All passed
on the second try.

## Bounds

- The cause is not known. All but 6.1 s and 7.7 s of the two failed tries went to that one command; the whole test usually
  takes about 7.8 s (the median of the 60 passing tries). By reading, the shell should stop at its first refused fork. So
  either about 30 process starts did not finish in 15 s, or the shell's end was not reported.
- The test got slower during the count: over 12 s in 1 of the 28 jobs that started before 06:00 UTC, and in 15 of the 32
  after it (both cuts chosen after seeing the times). Two versions of the sandbox crate, guest entrypoint and `assets/`
  have jobs on both sides: three before (6.6 to 6.7 s) and two after (10.8 and 18.0 s); seven before (6.4 to 7.7 s) and
  one after (18.4 s). That points at the machines more than at the code, and does not prove it: versions were read at
  each job's head commit, while a PR's job tests that head merged into its base. The machines' load was not looked at.
- `live_fc_share_link_semantics_and_installers` is often slow in the same jobs: over 40 s in 12 of the 16 jobs where this
  test took over 12 s, and in 9 of the other 44. It took 99.5 s in the third case above. Logs from before
  about 2026-12-18 can no longer be read.
- `retries = 1` in `.config/nextest.toml` hides it: two such tries in a row would fail the job.

## Candidate fix

Find the cause first: print the time each step takes, and on a failure the guest's `pids.current` and `pids.events`, then
set a slow run beside the machine's load. The slow guest boots of owed/release-readiness/t13/199 and the page-fault
stall of t13/129 are on the same machines; a link to either is possible, not shown. Until the cause is named, the 15 s,
the loop's count and the retry stay as they are.

In job 158494630179 another test failed once in a similar way: an exec in
`notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured` ended with no exit code after earlier samples
had worked. By reading, its own 30 s limit ended it.
