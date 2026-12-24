# owed/release-readiness/t13/201 — the process-limit test's fork loop sometimes does not end within its 15 s on the CI machines

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** Before 1.0, for the cause (operator, 2026-12-23). The gate of its fix is set when the cause is known.
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1015's `linux` job; counted from the job logs, not reproduced

## The gap

`live_guest_init_reaps_drops_caps_and_bounds_exec_pids` (`crates/proxenos-sandbox/tests/integration/firecracker.rs`)
starts 200 background processes in a live Firecracker guest whose limit is 32, and wants the shell to report a refused
fork. Twice that command ran into its own 15 s limit first: "a fork past pids.max must fail; exit None stderr """.

In the 60 newest `linux` jobs that ran the test (2026-12-22, 03:57 to 11:18 UTC), 2 have it: job 157589339556 (hlin-1,
the merge queue's run for #1008) and job 157598737539 (eir-1, #1015). Both passed on the second try, so no job went red.

A failed try shows neither that the limit broke nor that it worked. Earlier steps had read the right limit, but
no refused fork was reported, and the test stopped before it read the guest's own count of them.

2026-12-22, a third case, outside that count: job 158124358925 (hlin-1, #1019), 23.9 s, then a pass in 13.8 s. A second
count: 6 of the 108 finished `linux` jobs whose runs started from 2026-12-22 05:38 to 2026-12-23 10:12 UTC have it,
these three and 158264391916, 158361447597, 158494630179. All passed on the second try.

2026-12-23, the first red job: 158887481843 (gna-1, #1042). A new form: no answer came at all, "timed out after 25s
(guest not responding)", which is the command's 15 s and 10 s more. The second try missed the handshake (t13/199).

## Bounds

- The cause is not known. All but 6.1 s and 7.7 s of the two failed tries went to that one command; the whole test usually
  takes about 7.8 s (the median of the 60 passing tries). By reading, the shell should stop at its first refused fork. So
  either about 30 process starts did not finish in 15 s, or the shell's end was not reported.
- It got slower during the count: over 12 s in 1 of the 28 jobs started before 06:00 UTC and 15 of the 32 after it (both
  cuts chosen after the fact). Two versions of the sandbox crate, guest entrypoint and `assets/` ran on both sides:
  three before (6.6 to 6.7 s), two after (10.8 and 18.0 s); seven before (6.4 to 7.7 s), one after (18.4 s). That points
  at the machines more than the code, not proven: a PR's job tests its head merged into its base; only heads were read.
- On 2026-12-23 the same test ran 100 times on a Linux machine that is not nested. The loop took at most 0.02 s each
  time, against its limit of 15 s. That fits CI's nested machines as the cause and does not prove it.
- `live_fc_share_link_semantics_and_installers` is often slow in the same jobs: over 40 s in 12 of the 16 jobs where
  this test took over 12 s, and in 9 of the other 44. It took 99.5 s in the third case above.
- `retries = 1` in `.config/nextest.toml` hides it: two such tries in a row would fail the job.

## Candidate fix

Find the cause first: print the time each step takes, and on a failure the guest's `pids.current` and `pids.events`, then
set a slow run beside the machine's load. The slow guest boots of owed/release-readiness/t13/199 and the page-fault
stall of t13/129 are on the same machines; a link to either is possible, not shown. Until the cause is named, the 15 s,
the loop's count and the retry stay as they are.

`notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured` failed similarly in jobs 158494630179,
158602301858 and 158874471968: after many good samples an exec ended with no exit code, by reading at its own 30 s.

`live_vm_oom_classified_memory_limit_exceeded` failed twice at the step before it tightens a limit: a `node` command
that fills 64 MiB in the guest came back with no output ("guest RAM faulting failed; stdout= stderr="). Job
157528867661 (hlin-1, 2026-12-22): 18.1 s, then a pass in 3.6 s. Job 158573836039 (gna-1, 2026-12-23, #1040): 19.5 s,
then a pass in 4.0 s. No other of the 214 finished `linux` jobs whose runs were created from 2026-12-20 to 2026-12-23
12:22 UTC has it. Each failed try took about 15 s longer than the pass after it, and such a command has a limit of
15 s; the message does not print how the command ended, so that is likely, not shown.
