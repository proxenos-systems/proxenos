// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Noticing that the host was asleep.
//!
//! A seat on a laptop drops off the mesh whenever the machine sleeps: peers
//! time its connections out and the relay drops its session, so the first
//! writes after a wake meet a TCP reset from the relay and QUIC stateless
//! resets from peers. Nothing in those lines says "this host was asleep" —
//! they read as a relay or peer fault (the 2026-09-26 fsn1 investigation spent
//! a session on exactly that). This task logs one `host_resumed` line at the
//! wake, so the burst that follows is attributable.
//!
//! The detector needs no platform API: the wall clock ([`SystemTime`]) keeps
//! running while the host sleeps and the monotonic clock ([`Instant`]) does
//! not — `CLOCK_UPTIME_RAW` on Apple, `CLOCK_MONOTONIC` on Linux — so between
//! two ticks, wall-elapsed minus monotonic-elapsed is the time spent asleep.
//! std itself warns that suspend accounting "varies across platforms", and on
//! Windows `Instant` is `QueryPerformanceCounter`, reported to count sleep —
//! there the gap stays near zero and this task never fires (`docs/future/0154`).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio_util::sync::CancellationToken;

/// The smallest wall-over-monotonic gap reported as a suspend.
///
/// Tick jitter cannot open a gap — both clocks advance while the host is
/// awake — so a false positive needs a wall-clock step, and NTP steps on a
/// synced host are sub-second. On the 2026-09-26 mac-dev night, no wake after
/// a sleep of 17 s or less was followed by relay or peer resets; 10 s keeps
/// every wake that can cause them.
pub(crate) const MIN_SUSPEND_GAP: Duration = Duration::from_secs(10);

/// How often the clocks are compared. After a wake the next tick fires within
/// one period of monotonic time, and the resets land 0–1 s after the wake
/// (measured), so one second puts the line alongside them.
pub(crate) const RESUME_WATCH_PERIOD: Duration = Duration::from_secs(1);

/// The seat's most recent wake from host sleep, as the mesh-status read
/// (tag 98, field 11) reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HostResume {
    /// RFC 3339 `Z`, the instant the wake was detected.
    pub(crate) resumed_at: String,
    /// Wall time the monotonic clock did not see.
    pub(crate) slept_secs: u64,
}

/// The last [`HostResume`], shared between the watch task (the one writer)
/// and the mesh-status adapter. RAM-only: a restart forgets it.
pub(crate) type HostResumeSlot = Arc<Mutex<Option<HostResume>>>;

/// The time the host spent suspended between two readings, if it clears
/// [`MIN_SUSPEND_GAP`]. `wall_elapsed` is `None` when the wall clock went
/// backwards — a clock step, never a suspend.
pub(crate) fn suspend_gap(
    wall_elapsed: Option<Duration>,
    mono_elapsed: Duration,
) -> Option<Duration> {
    let gap = wall_elapsed?.checked_sub(mono_elapsed)?;
    (gap > MIN_SUSPEND_GAP).then_some(gap)
}

/// Compare the two clocks every [`RESUME_WATCH_PERIOD`] and log
/// `host_resumed` when the host was suspended in between, recording it in
/// `slot` and, on a mesh seat, reporting the sleep on `resumed` — the mesh
/// supervisor retires the cached ssh connections a long sleep killed
/// (owed/release-readiness/t13/12). Spawned on every seat, mesh or not.
pub(crate) async fn resume_watch_task(
    slot: HostResumeSlot,
    resumed: Option<tokio::sync::mpsc::Sender<Duration>>,
    shutdown: CancellationToken,
) {
    let mut ticker = tokio::time::interval(RESUME_WATCH_PERIOD);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut prev = (SystemTime::now(), Instant::now());
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = ticker.tick() => {
                let now = (SystemTime::now(), Instant::now());
                let wall_elapsed = now.0.duration_since(prev.0).ok();
                if let Some(gap) = suspend_gap(wall_elapsed, now.1 - prev.1) {
                    record_resume(&slot, resumed.as_ref(), gap);
                }
                prev = now;
            }
        }
    }
}

/// One detected wake: log `host_resumed`, record it in `slot`, and report
/// the sleep on `resumed` when the seat runs a mesh.
fn record_resume(
    slot: &HostResumeSlot,
    resumed: Option<&tokio::sync::mpsc::Sender<Duration>>,
    gap: Duration,
) {
    let resumed_at = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default();
    tracing::info!(
        target: "mesh",
        slept_secs = gap.as_secs(),
        resumed_at = %resumed_at,
        "host_resumed"
    );
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(HostResume {
        resumed_at,
        slept_secs: gap.as_secs(),
    });
    // Never block the clock loop on the mesh: wakes are rare, and a full
    // queue already holds a wake to act on.
    if let Some(resumed) = resumed {
        let _ = resumed.try_send(gap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn suspend_gap_table() {
        let cases: &[(&str, Option<Duration>, Duration, Option<Duration>)] = &[
            ("awake: clocks agree", Some(S(1)), S(1), None),
            ("awake, late tick", Some(S(7)), S(7), None),
            ("a two-minute sleep", Some(S(121)), S(1), Some(S(120))),
            (
                "exactly the threshold is not a suspend",
                Some(S(11)),
                S(1),
                None,
            ),
            ("just over the threshold", Some(S(12)), S(1), Some(S(11))),
            ("a short DarkWake gap", Some(S(9)), S(1), None),
            ("wall clock stepped backwards", None, S(1), None),
            ("wall behind monotonic (slew)", Some(S(0)), S(1), None),
        ];
        for (name, wall, mono, want) in cases {
            assert_eq!(suspend_gap(*wall, *mono), *want, "{name}");
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig {
            cases: 1024,
            ..proptest::prelude::ProptestConfig::default()
        })]

        /// A gap is reported iff wall ran ahead of monotonic by more than the
        /// threshold, and then it is exactly that excess.
        #[test]
        fn reports_exactly_the_excess_over_the_threshold(
            mono_ms in 0u64..10_000_000,
            extra_ms in 0u64..10_000_000,
        ) {
            let mono = Duration::from_millis(mono_ms);
            let wall = mono + Duration::from_millis(extra_ms);
            let got = suspend_gap(Some(wall), mono);
            if Duration::from_millis(extra_ms) > MIN_SUSPEND_GAP {
                proptest::prop_assert_eq!(got, Some(Duration::from_millis(extra_ms)));
            } else {
                proptest::prop_assert_eq!(got, None);
            }
        }
    }

    /// owed/release-readiness/t13/12: a detected wake reaches the mesh
    /// supervisor's forwarder with its sleep length, and a full queue drops
    /// the report instead of blocking the clock loop.
    #[test]
    fn a_detected_wake_is_reported_to_the_mesh_without_blocking() {
        let slot = HostResumeSlot::default();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        record_resume(&slot, Some(&tx), S(120));
        assert_eq!(rx.try_recv().unwrap(), S(120));
        assert_eq!(
            slot.lock().unwrap().as_ref().map(|r| r.slept_secs),
            Some(120)
        );
        // Full queue: the second report is dropped, never awaited.
        record_resume(&slot, Some(&tx), S(40));
        record_resume(&slot, Some(&tx), S(50));
        assert_eq!(rx.try_recv().unwrap(), S(40));
        assert!(rx.try_recv().is_err());
        // No mesh: the slot is still recorded.
        record_resume(&slot, None, S(60));
        assert_eq!(
            slot.lock().unwrap().as_ref().map(|r| r.slept_secs),
            Some(60)
        );
    }
}
