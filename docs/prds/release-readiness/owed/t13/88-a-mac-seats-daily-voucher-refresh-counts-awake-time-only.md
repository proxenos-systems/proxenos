# owed/release-readiness/t13/88 — a Mac seat's daily voucher refresh counts awake time only

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Nothing today. Triaged at the release-readiness close; fixed with the next change
> to the daemon's entitlement loop if one comes first (operator ruling rr-sleep-refresh-1,
> 2026-11-12).
> **Filed:** 2026-11-15 — proxenos-cf, from a risk rr-arbiter-session read in the code while the W3
> kickoff was refreshed, measured the same day on mac-dev; number assigned by proxenos-cf

## The gap

**Read from the code** (`crates/proxenos-daemon/src/entitlement.rs`, the same at origin/main
`7fb7e168` and beta-2 `bcd2b08d`): the voucher refresh loop waits `refresh_secs` (default 86,400 s,
`:51`) with `tokio::time::sleep` (`:422`). That timer runs on Rust's `Instant`, which on macOS is
`CLOCK_UPTIME_RAW`. That clock does not advance while the Mac sleeps (Rust 1.98.0,
`library/std/src/sys/time/unix.rs:55-67`). On Linux the same file selects `CLOCK_MONOTONIC`
(`:69-70`), which by `clock_gettime(2)` does not count time the system is suspended either: read,
not measured, since no Linux seat here suspends. Windows is not checked. So on macOS, "daily" means a day of AWAKE time. A Mac seat
that sleeps most of the day refreshes much later than daily. If its 7-day voucher lapses first, the
relay denies the seat once, and that deny cuts the wait short and forces a refresh (`:423-428`): the
deny, forced refresh and rebind shape W2 measured on 2026-11-11. This last step is read from the
code, not run against a lapsed voucher.

**Measured** on mac-dev, one proxd process (started 2026-11-10 18:18:22 PST): a refresh at start at
2026-11-11T02:19:45Z, and the next at 2026-11-12T04:49:50Z, 26 h 30 m later (2 h 30 m late), across
a window with about 200 sleep/wake cycles in `pmset -g log`. The same seat's refreshes from 11-03 to
11-06 came 24 h plus about 1.4 s apart. The total time asleep in the window
was not summed.

No consequence has been observed: the voucher lasts 7 days, so one late refresh leaves about 6 days
of margin. It matters for seats that sleep for long stretches, such as testers on laptops, and for
any reading that expects a refresh at a wall-clock time. W3's kickoff carries the reading rule (keep
mac-dev awake from its switch to its D+1 read, or read it after its own refresh line).

## What is owed

A refresh cadence that follows wall-clock time on macOS, and on Linux if the reading above holds. For example, wake on a wall-clock
deadline, or re-check the cached voucher's expiry after a wake. Close with a test that proves the
cadence discriminates: under a clock that stops for a simulated sleep, the refresh still fires by the
wall-clock deadline.

Noted on 2026-12-31, by reading: the 10 minutes that a forced refresh and a rebind each keep since the
last one are counted by the seat's own clock (`FORCED_REFRESH_MIN_INTERVAL_SECS`,
`REBIND_MIN_INTERVAL_SECS`, `crates/proxenos-mesh/src/supervisor.rs`), as the distance between the two
times (#1220). A clock that is set back by up to 10 minutes right after one of them holds the next one
up longer by as much. One that is set back by more lets the next one through at once; if none comes, one
is held up from when the clock is within 10 minutes of the old time until 10 minutes after it.

## Related

- The deny-forced refresh (H7, `entitlement.rs:423-428`).
- W2's D+1 read on the test mesh (2026-11-12), which ran on seats that never slept.
