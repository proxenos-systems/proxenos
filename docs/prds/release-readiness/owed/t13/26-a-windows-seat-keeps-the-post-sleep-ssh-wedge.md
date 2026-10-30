# owed/release-readiness/t13/26 — a Windows seat keeps the post-sleep ssh wedge

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Filed:** 2026-10-29 — release-readiness t13-12 builder (#779's residual; the operator chose its own owed item over a note in `docs/future/0154` at merge words; the number assigned by the release-readiness coordinator)

## The gap

owed/release-readiness/t13/12 (#779) retires the cached outbound ssh and agent connections when
proxd reports a host sleep longer than the QUIC idle timeout (30 s). A peer that heard nothing for
that long has discarded the connection, so the cached one is dead. It may still receive datagrams,
which defeats the dial leg's 10 s silence test.

proxd learns of the sleep from its one suspend detector, `host_clock` in proxenos-daemon. That
detector compares the wall clock with `Instant`, and on Windows `Instant` is
`QueryPerformanceCounter`, which counts sleep. gortyn/8.0 measured the detector blind on Windows
(`docs/future/0154`).

So on a Windows seat no wake is reported, nothing is retired, and the post-sleep wedge t13/12
fixed on macOS and Linux remains. After a sleep past 30 s, the first `ssh <seat>` through the mesh
waits on the dead cached connection until the dial leg's `FIRST_FRAME_TIMEOUT` (30 s) or QUIC's
own idle timeout. The repro measured 31-32 s after the wake on macOS's pre-fix builds. A cached
`proxenos/agent/1` connection wedges the same way.

## Bounds

- **Windows seats that sleep** (laptops) while holding a cached outbound ssh or agent connection.
  It wedges once per such wake, for about 30 s. Nothing needs restarting.
- **macOS and Linux are fixed;** their `Instant` does not count suspend.
- **An awake network move is unaffected:** the silence test still applies on Windows.

## Candidate fixes

- **Make the detector see sleep on Windows** (future/0154's fix). One option is a clock that
  excludes suspend, `QueryUnbiasedInterruptTime`, against the wall clock. The other is the OS
  power-broadcast notification (`WM_POWERBROADCAST` / `PowerRegisterSuspendResumeNotification`).
  Both need the platform-specific code the detector deliberately avoids, and a Windows measurement
  (mjolnir) of the chosen signal.
- **The supervisor half needs no change:** `HostResumeClient::host_resumed` takes the slept
  duration from whatever detector reports it.
