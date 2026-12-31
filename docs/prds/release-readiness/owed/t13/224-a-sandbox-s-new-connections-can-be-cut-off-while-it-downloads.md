# owed/release-readiness/t13/224 — A sandbox's new connections can be cut off while it downloads

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Before 1.0. It does not hold the first release.
> **Filed:** 2026-12-28 — a red `linux` job in the merge queue, read from the job logs, not reproduced

## The gap

In a Firecracker sandbox each connection to the outside begins with the guest's relay connecting to proxd over vsock.
In seven tries of `a_firecracker_clients_end_reaches_its_destination` some of these connects ended after the guest
kernel's 2 s: "connect vsock cid=2 port=52001: Operation timed out". The relay tries once and then drops its client,
which reads ECONNRESET. The test opens 24 connections at once, each with an endless download; 1 to 5 of them were hit.

Read in the source, not measured: Firecracker v1.19.0 (`vsock/unix/muxer.rs` and `csm/connection.rs`, both
`recv_pkt`; so since v1.16.2) has one queue to the guest for all connections. A download stays at its front while its
socket holds data and the guest takes it, so the answer to a new connect can wait behind it, with no limit in time.

Job 162163664205 is the first failure since the test prints its connect times. The failed try: 16 connects took 428 to
870 ms, and the next one was reset at 2677 ms. The passed try: 13 took 1553 to 1579 ms and 11 took 3551 to 3615 ms.
Job 162289523321 failed both tries. In the first, 16 connects took 465 to 497 ms, one 766 ms and one 22634 ms; in the
second, seven took 1448 to 1908 ms, one 10176 ms and four 19131 to 19179 ms. So a client can wait over 20 s for the
result; how long the connect on vsock took, these times do not say.

## Bounds

- Five `linux` jobs, 2026-12-27 to 2026-12-29 UTC: 160976715713, 161574719054 and 162163664205 (one try each, passed on
  the second), 161590329343 and 162289523321 (both tries, red). Up to the third of them, 161590329343, the test ran in
  232 jobs since 2026-12-24.
- Seen in CI only, on virtual machines that run the guests nested, and only while the downloads ran. proxd saw each of
  these connections, and saw it end without a byte.
- Two of the five jobs are of one pull request (#1135: 161574719054, 161590329343), three are not; 162289523321 is of one
  that changes only documents. `retries = 1` in `.config/nextest.toml` can hide the fault.
- A measurement on 2026-12-28 on a machine that runs the guests directly, not nested, showed no such wait: 450
  connects, also beside endless downloads, took 48 ms at most, and the downloads never held the front of the queue for
  long, because there the guest was slower than the VMM.
- Later jobs, counted here: three passed at the first try, 161598124285 and 161601216794 without #1135, 161602626221
  with it.

## Candidate fix

1. Done: the test prints how long each of its 24 connects took (`CLIENT-END CONNECTS`), on a failed run those known at
   the first error. Older, not cured: it prints no such line if the only fault is a client that waits for good (closed
   without an error, never answered, or reset between its tunnel's 200 and the first byte).
2. Find the cause: the source's reading above, or a VMM or guest CPU that did not run. The test prints the longest gap
   between two turns of its client's 100 ms timer (`LONGEST PAUSE`) and the processor times of guest and CI machine
   around the downloads (`GUEST`, `MACHINE`; in item 1's older cases only `MACHINE`), on a failed run up to the first
   error. Signs, not proof: a long pause says that the client stood still, not why; much "steal" in either points to the
   machine below, little rules nothing out. If the sum of `GUEST` grew (1/100 s) by far less than the time passed (the
   longest connect or more) times the guest's 2 processors, these did not run or were not counted. No long pause (100 ms
   is none): the path, or a VMM or another guest CPU that did not run. The guest kernel's "clocksource: Long readout
   interval" (in failed and passed tries): a 0.5 s check came after over 1 s (6.18.70, `clocksource.c`), cause unknown.
3. Then decide what the relay does when a connect takes long, and what its client is told.
