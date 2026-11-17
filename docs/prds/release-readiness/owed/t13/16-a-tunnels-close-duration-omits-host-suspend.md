# owed/release-readiness/t13/16 — a tunnel's close duration omits host suspend

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (track T13's gate; REL-9): `duration_ms` on the permanent
> `network.connection_closed` kind means awake time on Linux and macOS and wall time on Windows,
> and no doc says which; the item leaves the choice (change it, or document it) to its fate, and
> it is cheaper to settle before `1.0.0` fixes the field's meaning than after
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-26 — the owed/release-readiness/t13/04 suspend-measurement builder (rr-t13-04-suspend), on the arbiter's ruling of the same day: found by the measurement, filed rather than fixed in a measurement-only PR

## The gap

An egress tunnel that stays open across a host suspend records only its
awake time in the `duration_ms` of its `network.connection_closed` audit row.
The proxy takes `started = Instant::now()` when the connection is admitted and
writes `started.elapsed()` at the close
(`crates/proxenos-sandbox/src/egress/proxy.rs`, `serve` and `emit_closed`).
std's `Instant` is `CLOCK_MONOTONIC` on Linux and `CLOCK_UPTIME_RAW` on Apple,
and neither counts sleep (the same gap `proxenos-daemon`'s `host_clock`
relies on; `docs/future/0154`).

Measured 2026-10-26 on odin (Linux 7.2.11-200.fc44.x86_64, S3 `deep`) in the
owed/release-readiness/t13/04 suspend run, with an in-process test rig (egress
proxy, engine and audit log in one process; client an in-process duplex): a
tunnel admitted at 04:51:21.58Z and cut at 04:55:38.84Z, 257.3 s of wall clock
across a ~242 s suspend, recorded `duration_ms = 14824`, its awake time.

## Bounds

- Linux and macOS seats that sleep with a tunnel open. On Windows `Instant`
  counts sleep (`docs/future/0154`), so the field already reads wall time
  there; the platforms disagree.
- The row's own `timestamp` and the `network.connection_allowed` row's
  timestamp are wall-clock, so the true span is recoverable by subtracting
  them; only the field is short.
- Every close path writes the same field: clean, cut, shutdown and copy error
  (the cut's byte counts are owed/release-readiness/t13/13).

## Candidate fixes (unverified)

- Measure the span from the wall clock already read at admission
  (`started_wall`) instead of the `Instant`, accepting that a wall-clock step
  (NTP, a manual set) moves it too.
- Keep the field as awake time and document it as such in the payload's
  comment and `docs/architecture/network-policy.md`.
- Which one is the operator's call at this item's fate: the audit kind is
  append-only, and the field's meaning is part of it.
