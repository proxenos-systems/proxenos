// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! How old this release is (owed release-readiness t13/61). The update file is
//! unsigned and has no expiry, so whoever serves it can keep serving an old one.
//! A release build therefore carries its own date, and Settings says so once that
//! date is more than 90 days ago. It never blocks anything, asks no server, and
//! trusts this computer's clock.

use std::sync::LazyLock;

use time::{Duration, OffsetDateTime};

/// The commit time of the release's tag, in seconds since 1970. Only release.yml
/// sets it. It must reach rustc from the build's own environment: cargo compiles
/// again when such a value changes, but not for one that a build script sets.
const RELEASE_TIME: Option<&str> = option_env!("PROXENOS_RELEASE_TIME");

/// `docs/build/release.md` promises a release every 60 days.
const MAX_AGE: Duration = Duration::days(90);

/// Read once, so that a bad value is logged once.
static RELEASED: LazyLock<Option<OffsetDateTime>> = LazyLock::new(|| {
    // docs/build/release.md's check 7 looks for these digits in the built app. Without
    // `black_box` the compiler keeps only the date it computes from them.
    let raw = std::hint::black_box(RELEASE_TIME)?;
    let released = released_at(raw);
    if released.is_none() {
        tracing::warn!(value = raw, "this build's release time is not a valid time");
    }
    released
});

fn released_at(raw: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(raw.parse().ok()?).ok()
}

/// The release's date as text once it is more than [`MAX_AGE`] ago, else `None`:
/// also when the clock stands before the release.
fn notice(released: Option<OffsetDateTime>, now: OffsetDateTime) -> Option<String> {
    let released = released?;
    (now - released > MAX_AGE).then(|| {
        format!(
            "{} {} {}",
            released.day(),
            released.month(),
            released.year()
        )
    })
}

/// The date for the line in Settings, or `None` when there is nothing to say.
#[tauri::command]
pub fn release_age_notice() -> Option<String> {
    notice(*RELEASED, OffsetDateTime::now_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3 March 2027, 23:59:59 UTC: another day in most other zones.
    const RELEASED_AT: &str = "1804118399";
    const DAY: i64 = 24 * 60 * 60;

    #[test]
    fn the_notice_shows_only_after_90_days() {
        let released = released_at(RELEASED_AT);
        let start = released.expect("a valid time");
        for (seconds, shows) in [
            (-DAY, false),
            (0, false),
            (60 * DAY + 1, false),
            (89 * DAY, false),
            (90 * DAY, false),
            (90 * DAY + 1, true),
            (91 * DAY, true),
            (5 * 365 * DAY, true),
        ] {
            assert_eq!(
                notice(released, start + Duration::seconds(seconds)).as_deref(),
                shows.then_some("3 March 2027"),
                "{seconds} s after the release"
            );
        }
    }

    #[test]
    fn a_build_without_a_valid_release_time_says_nothing() {
        for raw in [
            "",
            "soon",
            "1804118399 ",
            "9223372036854775807",
            "99999999999999999999",
        ] {
            assert_eq!(released_at(raw), None, "{raw:?}");
        }
        assert_eq!(notice(None, OffsetDateTime::now_utc()), None);
    }
}
