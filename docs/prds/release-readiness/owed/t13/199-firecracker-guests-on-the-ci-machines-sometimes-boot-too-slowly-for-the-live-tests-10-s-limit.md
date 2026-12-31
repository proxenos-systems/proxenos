# owed/release-readiness/t13/199 — Firecracker guests on the CI machines sometimes boot too slowly for the live tests' 10 s limit

> **Status:** Accepted
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** None. It was: before 1.0, for the cause (operator, 2026-12-23).
> **Filed:** 2026-12-22 — orchestrator, from a retry in #1014's `linux` job; counted from the job logs, not reproduced
> **Accepted:** "Candidate fix" below — cured on the CI machines, not in this repository, so this close names no file or
> run here (rr-t13-199-close-1, 2026-12-25)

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

- Written before the cause was known, and read from job logs. t13/129's failure is another one.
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

Done. The cause was found on 2026-12-24: it lies on the CI machines, outside this repository, and was cured there. Nothing
in Proxenos, its guest image or Firecracker changed for it. Both waits are back at 15 s and 10 s (rr-t13-199-close-1), so a
slow start can fail a test again. Counted by the notice test's first answer:

- Before the cure, 4 of 16 `linux` jobs of 2026-12-24 took over 15 s, at most 108.8 s. In the 14 jobs since, at least two
  on each CI machine, it took at most 4.9 s, and no guest test missed a first try because its guest was slow. One missed
  it on a failed disk write (job 159887273323).
- The two groups differ in hour, branch and load, so this count alone does not prove the cure. What shows the cause is kept
  outside this repository.
- `retries = 1` still turns one slow start into a pass on the second try; the logs still print the times.
- Not covered: the time of `live_fc_share_link_semantics_and_installers` still varies (12 to 59 s) and is not explained.
- Not covered either (t13/224): "Long readout interval" (Bounds) in `a_firecracker_clients_end_reaches_its_destination`:
  2026-12-28, first try failed in job 161574719054, passed in 162119442736; 2026-12-29 UTC, passed in 162182235075.
