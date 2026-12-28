// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The two daily totals of the BASIC routes, for the operator's Prometheus
//! (release-readiness T8.5): new registrations, and failures.
//!
//! Only a FINISHED day is shown. A live counter, read every few seconds, would
//! put a time on each single registration, which the row avoids by holding no
//! date. No sample has a label: none could name a mesh, a caller or an address.
//!
//! The failures are internal errors, and registrations refused because the
//! table is full. They are one sum, which does not tell the two apart: a new
//! registration answered `registrations_full` shows a full table. A request
//! refused for load (`busy`, `nonce_capacity`) is in neither total, and a
//! registration or a failure whose caller left before the answer may be missing.
//!
//! In memory only. A restart loses the running day's count, and the day it
//! falls on is then counted from the restart.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::response::IntoResponse;
use axum::routing::get;

use crate::basic_routes::BasicRelays;

const DAY_SECS: u64 = 86_400;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Day {
    registrations: u64,
    failures: u64,
}

struct Days {
    /// The UTC day `running` counts, in days since 1970.
    number: u64,
    running: Day,
    /// The day before it, once there was one.
    finished: Option<Day>,
}

impl Days {
    /// Make the day of `now_unix` the running one.
    fn turn_to(&mut self, now_unix: u64) {
        let today = now_unix / DAY_SECS;
        // A clock set back over midnight goes on counting into the day it had
        // reached: closing it twice would show a day of a few seconds.
        if today == self.number || today + 1 == self.number {
            return;
        }
        self.finished = if today == self.number + 1 {
            Some(self.running)
        } else if today > self.number {
            // Whole days passed without a request, yesterday among them.
            Some(Day::default())
        } else {
            // The clock was far ahead. Neither count belongs to a day we know.
            None
        };
        self.running = Day::default();
        self.number = today;
    }
}

/// The counts of the running and of the last finished day.
pub(crate) struct DailyTotals(Mutex<Days>);

impl DailyTotals {
    pub(crate) fn new(now_unix: u64) -> Self {
        Self(Mutex::new(Days {
            number: now_unix / DAY_SECS,
            running: Day::default(),
            finished: None,
        }))
    }

    fn at<T>(&self, now_unix: u64, read: impl FnOnce(&mut Days) -> T) -> T {
        let mut days = self.0.lock().expect("daily totals mutex poisoned");
        days.turn_to(now_unix);
        read(&mut days)
    }

    /// A mesh registered that held no live registration.
    pub(crate) fn count_registration(&self, now_unix: u64) {
        self.at(now_unix, |days| days.running.registrations += 1);
    }

    /// A request failed inside the service, or found the table full.
    pub(crate) fn count_failure(&self, now_unix: u64) {
        self.at(now_unix, |days| days.running.failures += 1);
    }

    /// The Prometheus text form. Until a day has finished there is no sample:
    /// a zero would claim a quiet day.
    pub(crate) fn render(&self, now_unix: u64) -> String {
        let finished = self.at(now_unix, |days| days.finished);
        let mut page = String::new();
        for (name, help, count) in [
            (
                "proxenos_basic_registrations_last_day",
                "New free relay registrations on the last finished UTC day.",
                finished.map(|day| day.registrations),
            ),
            (
                "proxenos_basic_failures_last_day",
                "Internal errors and registrations refused at the cap on the last finished UTC day.",
                finished.map(|day| day.failures),
            ),
        ] {
            let _ = writeln!(page, "# HELP {name} {help}\n# TYPE {name} gauge");
            if let Some(count) = count {
                let _ = writeln!(page, "{name} {count}");
            }
        }
        page
    }
}

/// `GET /metrics`, for a listener of its own (`serve --metrics-listen`): the
/// public one never has this route.
pub fn metrics_router(basic: Arc<BasicRelays>) -> Router {
    Router::new()
        .route("/metrics", get(metrics))
        .with_state(basic)
}

async fn metrics(State(basic): State<Arc<BasicRelays>>) -> impl IntoResponse {
    (
        [(CONTENT_TYPE, "text/plain; version=0.0.4")],
        basic.daily_totals(crate::routes::now_unix()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 20_000 * DAY_SECS + 100;

    fn finished(totals: &DailyTotals, now: u64) -> Option<(u64, u64)> {
        totals.at(now, |days| {
            days.finished.map(|day| (day.registrations, day.failures))
        })
    }

    #[test]
    fn a_count_shows_on_the_next_day_and_only_then() {
        let totals = DailyTotals::new(START);
        let midnight = 20_001 * DAY_SECS;
        totals.count_registration(START);
        totals.count_registration(midnight - 1);
        totals.count_failure(midnight - 1);
        assert_eq!(finished(&totals, midnight - 1), None, "it still runs");
        assert_eq!(finished(&totals, midnight), Some((2, 1)));

        totals.count_registration(midnight + 5);
        assert_eq!(finished(&totals, midnight + DAY_SECS - 1), Some((2, 1)));
        assert_eq!(finished(&totals, midnight + DAY_SECS), Some((1, 0)));
        assert_eq!(finished(&totals, midnight + 2 * DAY_SECS), Some((0, 0)));
    }

    /// The first request after quiet days must not show an old day's count as
    /// yesterday's.
    #[test]
    fn a_day_without_a_request_counts_nothing() {
        let totals = DailyTotals::new(START);
        totals.count_registration(START);
        totals.count_registration(START + 3 * DAY_SECS);
        assert_eq!(finished(&totals, START + 3 * DAY_SECS), Some((0, 0)));
        assert_eq!(finished(&totals, START + 4 * DAY_SECS), Some((1, 0)));
    }

    #[test]
    fn a_clock_set_back_does_not_close_a_day_twice() {
        let totals = DailyTotals::new(START);
        let midnight = 20_001 * DAY_SECS;
        totals.count_registration(START);
        assert_eq!(finished(&totals, midnight + 1), Some((1, 0)));
        totals.count_registration(midnight - 1);
        assert_eq!(finished(&totals, midnight + 2), Some((1, 0)));
        assert_eq!(finished(&totals, midnight + DAY_SECS), Some((1, 0)));

        // Far ahead, then corrected: nothing is claimed until a day ends.
        assert_eq!(finished(&totals, START + 400 * DAY_SECS), Some((0, 0)));
        assert_eq!(finished(&totals, START), None);
        totals.count_failure(START);
        assert_eq!(finished(&totals, midnight), Some((0, 1)));
    }

    #[test]
    fn the_page_has_two_samples_without_a_label() {
        let totals = DailyTotals::new(START);
        totals.count_registration(START);
        let samples = |now| -> Vec<String> {
            let page = totals.render(now);
            let lines = page.lines().filter(|line| !line.starts_with('#'));
            lines.map(str::to_owned).collect()
        };
        assert_eq!(samples(START), Vec::<String>::new());
        assert_eq!(
            samples(START + DAY_SECS),
            [
                "proxenos_basic_registrations_last_day 1",
                "proxenos_basic_failures_last_day 0"
            ]
        );
    }
}
