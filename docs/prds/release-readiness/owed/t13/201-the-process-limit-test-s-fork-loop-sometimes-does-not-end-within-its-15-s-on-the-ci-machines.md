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
fork. Now and then that command runs into its own 15 s limit first: "a fork past pids.max must fail; exit None stderr """.

Three counts of finished `linux` jobs that ran the test: 2 of 60 (2026-12-22, 03:57 to 11:18 UTC), 6 of 108 (runs started
from 2026-12-22 05:38 to 2026-12-23 10:12 UTC), and 10 of 518 (created from 2026-12-21 to 2026-12-28 UTC): 156628316874,
157125426351, 157589339556, 157598737539, 158124358925, 158264391916, 158361447597, 158494630179, 158887481843 and
159309836511. The last of them began on 2026-12-24 at 08:36 UTC. None of the 235 jobs that began after it has one; in 44
of them the test took over 12 s.

A failed try shows neither that the limit broke nor that it worked. Earlier steps had read the right limit, but
no refused fork was reported, and the test stopped before it read the guest's own count of them.

2026-12-23, the first red job: 158887481843 (gna-1, #1042). A new form: no answer came at all, "timed out after 25s
(guest not responding)", which is the command's 15 s and 10 s more. The second try missed the handshake (t13/199).

## Bounds

- The cause is not known. By reading, the shell should stop at its first refused fork. The whole test usually takes about
  7.8 s (the median of the 60 passing tries of the first count).
- In job 159309836511, the one failed try whose log has the guest's console and the figures of the VM's threads, the guest
  kernel's line at a first refused fork is not there: the loop never reached the limit, so about 30 process starts did
  not finish in 15 s. The VM's CPU threads did not wait for a CPU in those 17 s.
- It got slower during the first count: over 12 s in 1 of the 28 jobs started before 06:00 UTC and in 15 of the 32 after
  it (cuts chosen after the fact). Two versions of the sandbox crate, guest entrypoint and `assets/` ran on both sides
  and were slower after it. That points at the machines more than the code, not proven.
- On 2026-12-23 it ran 100 times on a Linux machine that is not nested. The loop took at most 0.02 s each time.
- `live_fc_share_link_semantics_and_installers` is often slow in the same jobs: in the first count, over 40 s in 12 of
  the 16 jobs where this test took over 12 s, and in 9 of the other 44.
- `retries = 1` in `.config/nextest.toml` hides it: two such tries in a row would fail the job.

## Candidate fix

Find the cause first: print the time each step takes, and on a failure the guest's `pids.current` and `pids.events`, then
set a slow run beside the machine's load. The slow guest boots of owed/release-readiness/t13/199 and the page-fault
stall of t13/129 are on the same machines; a link to either is possible, not shown. Until the cause is named, the 15 s,
the loop's count and the retry stay as they are.

The notice test's exec that ends with no exit code after earlier samples had worked is
owed/release-readiness/t13/217, with its jobs. One cause for both is possible, not shown.

`live_vm_oom_classified_memory_limit_exceeded` failed twice at the step before it tightens a limit: a `node` command
that fills 64 MiB in the guest came back with no output ("guest RAM faulting failed; stdout= stderr="). Job
157528867661 (hlin-1, 2026-12-22): 18.1 s, then a pass in 3.6 s. Job 158573836039 (gna-1, 2026-12-23, #1040): 19.5 s,
then a pass in 4.0 s. No other of the 214 finished `linux` jobs whose runs were created from 2026-12-20 to 2026-12-23
12:22 UTC has it. Each failed try took about 15 s longer than the pass after it, and such a command has a limit of
15 s; the message does not print how the command ended, so that is likely, not shown.
