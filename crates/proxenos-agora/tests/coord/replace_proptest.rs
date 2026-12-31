// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! When the hosted coordinator's endpoint is replaced: the decision, as
//! properties (the table sibling is `replace_table`).

use std::time::Duration;

use proptest::prelude::*;
use proxenos_agora::replace::{Due, Policy, due};

/// How far along an answer is: a later one never comes before an earlier.
fn rank(answer: Due) -> u8 {
    match answer {
        Due::No => 0,
        Due::Waits => 1,
        Due::Yes => 2,
    }
}

/// A count or a time at, just under or just over `at`, or anywhere.
fn around(at: u64) -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(at.saturating_sub(1)),
        Just(at),
        Just(at.saturating_add(1)),
        any::<u64>().prop_map(|n| n % 4_000_000),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Due exactly when the count is reached and the gap has passed; never
    /// "not due" at the count; and more arrivals or more time never take an
    /// answer back.
    #[test]
    fn due_follows_the_count_and_then_the_gap(
        (after, arrivals) in (1u64..2_000_000).prop_flat_map(|after| (Just(after), around(after))),
        (gap_ms, since_ms) in (0u64..2_000_000).prop_flat_map(|gap| (Just(gap), around(gap))),
        more in 0u64..1_000,
    ) {
        let policy = Policy {
            after_arrivals: after,
            min_gap: Duration::from_millis(gap_ms),
            own_close_gap: Duration::ZERO,
            old_endpoint_out: Duration::from_secs(1),
            on_own_relay: None,
        };
        let since = Duration::from_millis(since_ms);
        let answer = due(arrivals, since, &policy);
        prop_assert_eq!(answer == Due::Yes, arrivals >= after && since_ms >= gap_ms);
        prop_assert_eq!(answer == Due::No, arrivals < after);
        let later = due(
            arrivals.saturating_add(more),
            since + Duration::from_millis(more),
            &policy,
        );
        prop_assert!(rank(later) >= rank(answer));
    }
}
