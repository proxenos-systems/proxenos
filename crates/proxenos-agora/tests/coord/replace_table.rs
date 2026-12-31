// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! When the hosted coordinator's endpoint is replaced: the decision and the
//! pause between two tries of a failed bind, as tables (the property sibling
//! is `replace_proptest`).

use std::time::Duration;

use proxenos_agora::replace::{
    BIND_RETRY_PAUSE_FIRST, Due, OLD_ENDPOINT_OUT_BOUND, ON_OWN_RELAY_REPEAT, ON_OWN_RELAY_WITHIN,
    OWN_CLOSE_GAP, OnOwnRelay, Policy, REPLACE_AFTER_ARRIVALS, REPLACE_MIN_GAP, due,
    next_bind_retry_pause,
};

const POLICY: Policy = Policy {
    after_arrivals: 8,
    min_gap: Duration::from_secs(10),
    own_close_gap: Duration::ZERO,
    old_endpoint_out: Duration::from_secs(1),
    on_own_relay: None,
};

/// Not due below the count, however long ago the last replacement was; at
/// the count it waits for the gap's end, and is due from the gap on.
#[test]
fn a_replacement_is_due_at_the_count_once_the_gap_has_passed() {
    let secs = Duration::from_secs;
    for (arrivals, since_last, want) in [
        (0, secs(0), Due::No),
        (7, secs(0), Due::No),
        (7, secs(10), Due::No),
        (7, secs(3600), Due::No),
        (8, secs(0), Due::Waits),
        (8, secs(9), Due::Waits),
        (8, Duration::from_millis(9_999), Due::Waits),
        (8, secs(10), Due::Yes),
        (8, secs(11), Due::Yes),
        (9, secs(10), Due::Yes),
        (u64::MAX, secs(0), Due::Waits),
        (u64::MAX, secs(10), Due::Yes),
    ] {
        assert_eq!(
            due(arrivals, since_last, &POLICY),
            want,
            "{arrivals} arrivals, {since_last:?} after the last replacement"
        );
    }
}

/// A hosted relay runs with the named constants.
#[test]
fn a_hosted_relay_replaces_by_the_named_constants() {
    let hosted = Policy::HOSTED;
    assert_eq!(
        (
            hosted.after_arrivals,
            hosted.min_gap,
            hosted.own_close_gap,
            hosted.old_endpoint_out
        ),
        (
            REPLACE_AFTER_ARRIVALS,
            REPLACE_MIN_GAP,
            OWN_CLOSE_GAP,
            OLD_ENDPOINT_OUT_BOUND
        )
    );
    assert_eq!(REPLACE_AFTER_ARRIVALS, 450_000);
    assert_eq!(REPLACE_MIN_GAP, Duration::from_secs(120));
    assert_eq!(OWN_CLOSE_GAP, Duration::from_secs(30));
    assert_eq!(OLD_ENDPOINT_OUT_BOUND, Duration::from_secs(5));
}

/// A hosted relay checks that its coordinator's endpoint reaches the box's
/// own relay, by the named constants, when the coordinator is given a relay
/// address; with none it checks nothing. Everything else is the same.
#[test]
fn a_hosted_relay_with_no_relay_named_has_no_relay_check() {
    let checked = Some(OnOwnRelay {
        within: ON_OWN_RELAY_WITHIN,
        repeat: ON_OWN_RELAY_REPEAT,
    });
    assert_eq!(ON_OWN_RELAY_WITHIN, Duration::from_secs(30));
    assert_eq!(ON_OWN_RELAY_REPEAT, Duration::from_secs(300));
    for (relays_named, want) in [(0, None), (1, checked), (2, checked)] {
        let policy = Policy::hosted(relays_named);
        assert_eq!(policy.on_own_relay, want, "{relays_named} named");
        assert_eq!(
            (
                policy.after_arrivals,
                policy.min_gap,
                policy.old_endpoint_out
            ),
            (
                REPLACE_AFTER_ARRIVALS,
                REPLACE_MIN_GAP,
                OLD_ENDPOINT_OUT_BOUND
            ),
            "{relays_named} named"
        );
    }
}

/// The pause between two tries of a failed bind doubles from one second and
/// stops at thirty.
#[test]
fn the_pause_after_a_failed_bind_doubles_up_to_its_bound() {
    let mut pause = BIND_RETRY_PAUSE_FIRST;
    let mut seen = Vec::new();
    for _ in 0..8 {
        seen.push(pause.as_secs());
        pause = next_bind_retry_pause(pause);
    }
    assert_eq!(seen, [1, 2, 4, 8, 16, 30, 30, 30]);
}
