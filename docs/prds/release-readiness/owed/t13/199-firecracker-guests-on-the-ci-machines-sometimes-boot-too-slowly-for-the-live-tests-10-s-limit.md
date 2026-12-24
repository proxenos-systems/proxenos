# owed/release-readiness/t13/199 — Firecracker guests on the CI machines sometimes boot too slowly for the live tests' 10 s limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** Before 1.0, for the cause (operator, 2026-12-23). The gate of its fix is set when the cause is known.
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1014's `linux` job; counted from the job logs, not reproduced

## The gap

The live tests in `crates/proxenos-sandbox/tests/integration/firecracker.rs` waited 10 s for a guest's vsock handshake,
and 110 s since #1062 (rr-t13-199-limit-2); `notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured`
(daemon) 15 s, and 120 s since 2026-12-23 (rr-t13-199-wait-2). On the four nested CI machines it sometimes takes longer:
"guest did not complete the vsock handshake within 10s", or "sandbox not found".

Third count, 286 `linux` jobs of 2026-12-18 to 2026-12-24 02:49 UTC, without #1055's: 31 have a slow boot (39 tries); in
five the second try failed too and the job was red. By machine: eir-1 13 of 70, hlin-1 11 of 77, gna-1 5 of 70, syn-1 2
of 69.

The notice test alone, whose guest has 4096 MiB (the live tests' guests looked at: 512), 239 jobs since 2026-12-22: 11
first tries missed, all among the 125 jobs with no or one other `linux` job beside them, none in the 114 with two or
three. By guest kernel: 6.18.70 (since #1033) 8 of 64, 6.6.87 3 of 175. Both splits were seen after the fact.

Slow, not stuck: on 2026-12-24 it ran 20 times in a row on one such machine, alone, ten times each on `main` and #1055,
waiting up to 120 s. 18 guests answered after 2.8 to 4.9 s, two in a row after 44.7 s (#1055) and 47.5 s (`main`).

## Bounds

- The cause is not known. All but the 20 tries is read from job logs. One slow boot in ten does not say if #1055
  matters.
- Counted by the length of the failed test (10.0 to 10.6 s; notice test 15.4 to 17.6 s), in jobs whose log can be read.
- The kernel and the time of day cannot be told apart: no job with 6.6.87 ran in the worst hours (from 2026-12-23 18:00
  UTC). The two kernels' sources show no difference that explains the rise.
- Seen in CI only. One of these tests booted 1100 guests on a Linux machine that is not nested, each in 0.86 to 0.92 s.
  That fits the nested machines as the cause and does not prove it.
- The limits are the tests' own; two daemon tests wait 30 s for an attach (`attach_until_ready_with`). A recipe's setup
  step waits up to 30 s (`SETUP_READY_WAIT`). `retries = 1` in `.config/nextest.toml` hides most of it.
- Not t13/129's failure, which comes after the handshake (nested page faults fixed by the outer host, cause open).
- The guest's clock stands still from "Calibrating delay loop" to "Performance Events": use the outside time stamps
  there.

## Candidate fix

Find the cause first; until then the waits, the retries and the guests stay. The item closes with both waits back, at
10 s and 15 s. A pass no longer shows a fast start; a test's run time does. What the logs show:

- 12 slow boots have a log, and no common place: four stop at "x86/fpu", four before the console is on, four later.
- It comes and goes within one boot. Before the console is on, a 4096 MiB guest writes 64 MiB of page structures, then a
  64 MiB bounce buffer, normally 0.5 to 0.6 s each. Jobs 159094069883 and 159162785783 took 13.4 and 12.8 s for the
  first and 0.6 s for the second; the 44.7 s try 0.5 s, then 40.3 s. The 47.5 s try lost its time after both.
- After a boot too: in four of the 20 tries the guest came in time and the test then took 8 to 36 s longer than usual.
- No more work than in a good boot, but dearer: six slow boots took 1.7 to 3.8 ms of CPU time for each page fault, 22
  good ones 0.2 to 1.2.
- No wait for a CPU, almost no steal time; in the two slow tries also no throttling and no memory compaction.

Inferred, not shown: for a while nested virtualisation makes all the guest's work dearer, and a guest with more memory
has more of it before its first line. Next: what starts and ends such a spell.
