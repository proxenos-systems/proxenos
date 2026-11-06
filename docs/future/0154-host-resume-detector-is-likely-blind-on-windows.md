# future/0154 — The host-resume detector is likely blind on Windows

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. Track windows-parity (T6, gortyn/phase-8) of the
> release-readiness PRD hoisted it 2026-10-06; gortyn/8.0 measured the detector
> blind on Windows (2026-10-13), and by the operator's ruling that day the fix is
> deferred, and the gortyn/phase-8 close leaves it open. It cost only log
> attribution, on a Windows seat that sleeps, until 2026-10-29: since #779
> (owed/release-readiness/t13/12) the mesh supervisor also retires the cached
> ssh and agent connections on this signal after a sleep past the QUIC idle
> timeout, so a Windows laptop seat keeps that post-sleep wedge (about 30 s
> after a few minutes' sleep): the ssh leg falls back only to its silence
> test, which a real sleep defeats, and the agent leg has none
> (`owed/release-readiness/t13/23`); owed as
> `owed/release-readiness/t13/26`. proxd's `host_resumed` line
> (`crates/proxenos-daemon/src/host_clock.rs`) detects a suspend as wall-clock
> time the monotonic clock did not see. std's `Instant` is `CLOCK_UPTIME_RAW` on
> Apple and `CLOCK_MONOTONIC` on Linux, and neither counts sleep. On Windows it
> is `QueryPerformanceCounter`, which counts both Modern Standby and hibernate
> (measured, §Measured), so the gap stays near zero and a Windows seat never
> logs the line, and the relay and peer resets after its wake stay
> unattributed.
> **Trigger:** a Windows laptop seat, or a Windows seat whose resets need
> attributing.
> **Related:** `tools/selfhost/README.md` §A laptop seat and sleep,
> `docs/architecture/endpoint.md` (the unreachable-peer `503`),
> `docs/prds/release-readiness/owed/t13/26-a-windows-seat-keeps-the-post-sleep-wedge.md`.

## What is known

std documents that whether `Instant` counts a suspend "varies across
platforms"; on this fleet's Windows seat it counts both Modern Standby and
hibernate (measured blind 2026-10-13, §Measured). The
2026-09-26 investigation that motivated the line was a macOS laptop in
lid-closed sleep. The detector's arithmetic is unit-tested on every platform;
whether the clocks diverge across a suspend is platform behaviour, and on
Windows they do not (§Measured).

## Two ways to close it

1. Measure first: on a Windows seat, sleep the host for a few minutes and
   check whether `host_resumed` appears. If it does, this note is Declined.
2. If it does not, read a sleep-excluding counter on Windows
   (`QueryUnbiasedInterruptTime`). That is FFI, so it belongs in a crate that
   may hold `unsafe` (CLAUDE.md §Code conventions), or behind a registered
   dependency, which needs flagging first.

## Measured (2026-10-13, gortyn/8.0 — P8-4)

On mjolnir (Windows 11 build 26300, desktop; proxd 0.29.0 as the seat),
across each sleep a read-only instrument compared the wall clock with
`QueryPerformanceCounter` (what std's `Instant` reads on Windows),
`QueryUnbiasedInterruptTime` and `GetTickCount64`:

| Sleep state | Duration (System log) | wall Δ | QPC Δ | unbiased Δ | `host_resumed` |
|---|---|---|---|---|---|
| Modern Standby (S0 Low Power Idle — the only standby this box offers) | 390.6 s | 482.226 s | 482.229 s | 482.226 s | none |
| Hibernate (S4, `shutdown /h`) | 403.7 s | 486.839 s | 490.072 s | 91.392 s | none |

So `Instant` counts both states and the detector is **blind on Windows**
for each of them — measured, no longer "likely". In both, proxd was frozen
for the duration and its peers' connections timed out and reconnected on
wake with no attribution — the cost this note names. Classic S3 sleep was
not measured (the firmware and Device Guard disable it here).

The second close path above is now PARTIAL: `QueryUnbiasedInterruptTime`
excluded hibernate (a ~395 s gap, far over the detector's 10 s threshold)
but counted Modern Standby. Ruled by the operator 2026-10-13: the fix stays
**deferred**; that wrapper is kept as a named partial option (hibernate
only); Modern Standby needs a different mechanism, not designed yet. Raw
readings: [`M8.0-mjolnir.txt`](../prds/gortyn/results/transcripts/M8.0-mjolnir.txt)
§G4 and §G4b.
