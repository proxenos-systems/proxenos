# owed/release-readiness/t13/26 — a Windows seat keeps the post-sleep wedge on its cached ssh and agent connections

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A Windows laptop seat's first ssh or agent dial after a sleep waits
> about 30 s (about 2 min after an hour's sleep), once per wake; Gate BETA has no Windows testers
> (`README.md:175-176`) and `future/0154`, which owns the detector, reads "Not blocking"
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — release-readiness t13-12 builder (#779's residual; the operator chose its own owed item over a note in `docs/future/0154` at merge words; the number assigned by the release-readiness coordinator)

## The gap

owed/release-readiness/t13/12 (#779) retires the cached outbound ssh and agent connections when
proxd reports a host sleep longer than the QUIC idle timeout (30 s). A peer that heard nothing for
that long has discarded the connection, so the cached one is dead. It may still receive datagrams,
which defeats the ssh dial leg's 10 s silence test.

proxd learns of the sleep from its one suspend detector, `host_clock` in proxenos-daemon. That
detector compares the wall clock with `Instant`. On Windows `Instant` is
`QueryPerformanceCounter`, which counts sleep: gortyn/8.0 measured the detector blind on Windows
across both Modern Standby and hibernate (`docs/future/0154` §Measured; P8-4).

So on a Windows seat no wake is reported, nothing is retired, and the post-sleep wedge #779 fixed
on macOS and Linux remains:
- **The ssh leg** falls back only to its silence test, which a real sleep's corpse defeats.
- **The agent leg** has no silence test at all (owed/release-readiness/t13/23).

The first dial after the wake waits on the dead cached connection until `FIRST_FRAME_TIMEOUT`
(30 s) or QUIC's own idle timeout.

## Bounds

- **Windows seats that sleep** (laptops) while holding a cached outbound ssh or agent connection,
  once per such wake.
- **How long it lasts:** about 31-32 s after a 2.5-3.5 min sleep, from t13/12's repro arms 1b and 2
  (`docs/prds/release-readiness/results/T13d.jsonl`, the T13d close-text block). About 2 min after
  an hour's sleep, from t13/12's A6. Nothing needs restarting.
- **macOS and Linux retire the corpse** after a single sleep past 30 s. Two sub-bound shapes stay
  open there too: a sleep fragmented by dark wakes, and a direct-only connection after a 15-30 s
  sleep (owed/release-readiness/t13/24).
- **An awake network move on Windows** behaves as on the other platforms: the ssh leg has its
  silence test, and the agent leg's awake case is owed/release-readiness/t13/23.

## Candidate fixes

- **Modern Standby, the usual laptop sleep, needs a mechanism that is not a clock comparison.**
  gortyn/8.0 measured every Windows clock it tried counting Modern Standby: wall,
  `QueryPerformanceCounter`, `QueryUnbiasedInterruptTime` and `GetTickCount64` all advanced
  482.2 s across a 390.6 s standby. The candidate is the OS power-broadcast notification
  (`PowerRegisterSuspendResumeNotification` / `WM_POWERBROADCAST`). P8-4's close text, by the
  operator's ruling of 2026-10-13, already says Modern Standby needs a different mechanism, not
  designed there.
- **`QueryUnbiasedInterruptTime` against the wall clock is a PARTIAL option** by the same ruling.
  It excluded hibernate (91.4 s against 486.8 s of wall), so it would attribute hibernate but not
  Modern Standby.
- **Measure the chosen signal on a Windows LAPTOP's lid-close Modern Standby.** mjolnir is a
  desktop: Modern Standby and hibernate only, with no S3 and no lid. It can confirm hibernate and a
  desktop's Modern Standby, but not a laptop's lid-close Modern Standby, the case this item names.
- **The supervisor half needs no change:** `HostResumeClient::host_resumed` takes the slept
  duration from whatever detector reports it.
