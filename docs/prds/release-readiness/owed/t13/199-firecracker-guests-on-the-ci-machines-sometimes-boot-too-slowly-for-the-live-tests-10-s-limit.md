# owed/release-readiness/t13/199 — Firecracker guests on the CI machines sometimes boot too slowly for the live tests' 10 s limit

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** Before 1.0, for the cause (operator, 2026-12-23). The gate of its fix is set when the cause is known.
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1014's `linux` job; counted from the job logs, not reproduced

## The gap

The live tests in `crates/proxenos-sandbox/tests/integration/firecracker.rs` waited 10 s for a guest's vsock handshake,
and 110 s since #1062 (rr-t13-199-limit-2); `notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured` 15 s,
and 120 s since 2026-12-23 (rr-t13-199-wait-2). On the four nested CI machines it sometimes takes longer.

Third count, 286 `linux` jobs of 2026-12-18 to 2026-12-24 02:49 UTC, without #1055's: 31 have a slow boot (39 tries); in
five the second try failed too and the job was red. By machine: eir-1 13 of 70, hlin-1 11 of 77, gna-1 5 of 70, syn-1 2
of 69.

New since then, all on 2026-12-24, on eir-1 with Firecracker 1.19.0, in green jobs. In 159698789645 the notice test's
guest answered after 108.8 s of the 120 s; one step took 104.5 s. The test took 134.0 s,
`a_firecracker_clients_end_reaches_its_destination` 157.5 s. In 159343617806 it answered after 50.4 s. There
`g1_firecracker_clone_push_refusal_and_revocation` missed its first try after 37.9 s, and in 159359190013 after 38.2 s:
the guests were up after 4.3 and 4.1 s, then gave no sign for 30 s. In 159359190013 the notice test missed its first try
too, after 47.0 s: its guest was up after 3.0 s, and one step then took 32.8 s.

## Bounds

- The cause is still open. All but the 20 tries below is read from job logs. t13/129's failure is another one.
- Not bound to Firecracker's version. The third count's slow boots ran on 1.16.2. In ten `linux` jobs counted on 1.19.0
  after 159359190013, the last of them 159698789645, the g1 test missed no first try. The guest kernel's line "clocksource:
  Long readout interval" stands in failed tries on both (1.16.2: jobs 159207569064, 159259582739, 159309836511).
- The notice test alone, whose guest has 4096 MiB, 239 jobs since 2026-12-22, counted with the third count: 11 first
  tries missed, all among the 125 jobs with no or one other `linux` job beside them. By guest kernel: 6.18.70 (since
  #1033) 8 of 64, 6.6.87 3 of 175. Both splits were seen after the fact.
- The kernel and the time of day cannot be told apart: no job with 6.6.87 ran in the worst hours (from 2026-12-23 18:00
  UTC). The two kernels' sources show no difference that explains the rise.
- Seen in CI only. On a Linux machine that is not nested, 1100 guests booted in 0.86 to 0.92 s each.
- Still 30 s: two daemon tests' wait for an attach (`attach_until_ready_with`) and a recipe's setup step
  (`SETUP_READY_WAIT`). `retries = 1` in `.config/nextest.toml` hides most slow boots.

## Candidate fix

Find the cause first; until then the waits, the retries and the guests stay. The item closes with both waits back, at
10 s and 15 s. A pass no longer shows a fast start; a test's run time does. What the logs show:

- 20 tries in a row on one such machine, alone, on 2026-12-24: 18 guests answered after 2.8 to 4.9 s, two after 44.7 and
  47.5 s. In four of the 20 the test itself then took 8 to 36 s longer than usual.
- 12 slow boots have a log, and no common place: four stop at "x86/fpu", four before the console is on, four later.
- It comes and goes within one boot. A 4096 MiB guest first writes 64 MiB of page structures, then a 64 MiB bounce
  buffer, normally 0.5 to 0.6 s each. Jobs 159094069883 and 159162785783 took 13.4 and 12.8 s for the first and 0.6 s
  for the second; the 44.7 s try 0.5, then 40.3 s; job 159698789645 at most 0.6, then 104.5 s.
- Not more work, but dearer: six slow boots took 1.7 to 3.8 ms of CPU time a page fault, 22 good ones 0.2 to 1.2.
- No wait for a CPU, almost no steal time; in the two slow tries also no throttling and no memory compaction.

Inferred, not shown: for a while nested virtualisation makes all the guest's work dearer, and a guest with more memory
has more of it before its first line. Next: what starts and ends such a spell.
