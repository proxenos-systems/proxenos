# future/0154 — The host-resume detector is likely blind on Windows

> **Status:** Open
> **Kind:** limitation
> **Blocking:** **Track windows-parity (T6, gortyn/phase-8)** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06). Was recorded as not blocking; it costs only log attribution, on a
> Windows seat that sleeps. proxd's `host_resumed` line
> (`crates/proxenos-daemon/src/host_clock.rs`) detects a suspend as wall-clock
> time the monotonic clock did not see. std's `Instant` is `CLOCK_UPTIME_RAW` on
> Apple and `CLOCK_MONOTONIC` on Linux, and neither counts sleep. On Windows it
> is `QueryPerformanceCounter`, which is reported to count sleep and hibernate.
> If so, the gap stays near zero and a Windows seat never logs the line, so the
> relay and peer resets after its wake stay unattributed.
> **Trigger:** a Windows laptop seat, or a Windows seat whose resets need
> attributing.
> **Related:** `tools/selfhost/README.md` §A laptop seat and sleep,
> `docs/architecture/endpoint.md` (the unreachable-peer `503`).

## What is known

std documents that whether `Instant` counts a suspend "varies across
platforms", and it has not been measured on this fleet's Windows seats. The
2026-09-26 investigation that motivated the line was a macOS laptop in
lid-closed sleep. The detector's arithmetic is unit-tested on every platform;
whether the clocks diverge across a suspend is platform behaviour, and on
Windows it has not been observed.

## Two ways to close it

1. Measure first: on a Windows seat, sleep the host for a few minutes and
   check whether `host_resumed` appears. If it does, this note is Declined.
2. If it does not, read a sleep-excluding counter on Windows
   (`QueryUnbiasedInterruptTime`). That is FFI, so it belongs in a crate that
   may hold `unsafe` (CLAUDE.md §Code conventions), or behind a registered
   dependency, which needs flagging first.
