# T9d: the coordinator starvation run on odin, 2026-11-17 — INCONCLUSIVE

Recorded INCONCLUSIVE by the reading frozen before the run, which is not re-cut after the result.
Owed t9/43 stays open; a changed instrument is owed next.

## What ran

- `door_measure::t9_43_starvation_coordinator_in_its_own_process`, an `#[ignore]`d measurement in
  `proxenos-agora`'s `coord` tests (on the build's measurement tree, not in this commit). The
  coordinator runs in a child process with two runtime workers. A member on its own thread and
  runtime fetches from `::1` every 200 ms with a 5 s timeout. 128 strangers on 127.0.0.1 dial the
  coordinator directly for 20 s per arm.
- Four arms: no flood (the control), then the flood with the coordinator's cap off, at share 64
  and at share 16.
- odin (a fleet box, not a relay box): Linux 7.3.3-200.fc44.x86_64, rootless podman 5.8.9, a
  container with `--network none` and `--memory 6g`, 32 CPUs. Inside the container, `::1` was
  present (lo `disable_ipv6` 0; `::1` in `/proc/net/if_inet6`). Run 18:31:54 to 18:33:16 PST,
  exit 0.

## The reading (two files, both frozen before the run)

Validity first: every arm needed at least 80 member attempts. **It failed:** the cap-off arm made
24. So the run is INCONCLUSIVE, and nothing is read from the share arms.

By the same frozen thresholds, the cap-off arm's own figures (1 failed of 24, p95 0.93 s) did not
reach "reproduced" either (at least 10 % failed or p95 at least 1 s). So changing the floor alone
would still read inconclusive.

**The build's miss, stated:** the member loop waits for each fetch before the next, so a starved
arm makes fewer attempts. The attempt floor was tripped by the starvation it was meant to detect.

## Raw figures (facts, not a verdict)

| Arm | Member ok/failed | p50 | p95 | max | Flood connected/refused/timed out | Child CPU | Cap: retried / refused |
|---|---|---|---|---|---|---|---|
| control (no flood, cap off) | 100/0 | 0.83 ms | 1.01 ms | 1.22 ms | 0/0/0 | 0.1 s | — |
| 128 flooders, cap off | 23/1 | 382 ms | 926 ms | 1.66 s | 143,044/0/0 | 33.2 s | — |
| 128 flooders, share 64 | 83/0 | 30.0 ms | 36.9 ms | 1.03 s | 84,854/0/0 | 18.6 s | 84,937 / 0 |
| 128 flooders, share 16 | 87/0 | 28.6 ms | 31.2 ms | 34.5 ms | 34,383/52,834/0 | 9.0 s | 87,305 / 52,834 |

With the cap on, every new direct connection from an address not yet proved is first asked to
retry (one extra round trip), before any counting. At share 64 the cap refused nothing.

## Owed next

The instrument changes: the member dials on a FIXED cadence, so a slow arm does not make fewer
attempts, and each arm's validity is judged by its duration. Its reading is written first and
states that its thresholds were set knowing these figures.
