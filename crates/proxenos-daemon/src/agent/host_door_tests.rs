// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.4: the host door's SELECTOR, as a pure function.
//!
//! Kept out of `host_door.rs` so that file stays scrapeable by
//! `door_sources()` — a test asserting on a reason string would otherwise red
//! the door's single-producer pin for the wrong reason. Kept out of
//! `forward_tests.rs` because that module is `cfg(all(test, unix))` and the
//! selection is platform-neutral: the Windows lane must judge it too.

use proxenos_capabilities::{Capability, CapabilityGrant};
use proxenos_types::{CapabilityId, SessionId, UserId};
use time::OffsetDateTime;

use super::host_door::pick_pair;

const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
const OTHER_SEAT: &str = "00000000-0000-4000-8000-0000000000aa";

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_700_000_000 + secs).unwrap()
}

/// A User-bound row: both `bound_to_*` absent, which is the shape the store's
/// query has already narrowed to by the time `pick_pair` sees anything.
fn user_bound(id: u128, grant: CapabilityGrant, issued: i64, expires: Option<i64>) -> Capability {
    Capability {
        id: CapabilityId(uuid::Uuid::from_u128(id)),
        parent_id: None,
        grant,
        bound_to_task: None,
        bound_to_session: None,
        owner_user: UserId(uuid::Uuid::from_u128(1)),
        issued_by_session: SessionId(uuid::Uuid::from_u128(2)),
        issued_at: at(issued),
        expires_at: expires.map(at),
        revoked_at: None,
        revoke_reason: None,
        label: "ssh-agent-forward".into(),
    }
}

fn forward_to(seats: &[&str]) -> CapabilityGrant {
    CapabilityGrant::AgentForward {
        target_device_uuids: seats.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn brokering(id: u128, issued: i64) -> Capability {
    user_bound(id, CapabilityGrant::AgentBrokering, issued, None)
}

fn forward(id: u128, seats: &[&str], issued: i64) -> Capability {
    user_bound(id, forward_to(seats), issued, None)
}

/// `now`, for every case that is not about expiry.
fn now() -> OffsetDateTime {
    at(10_000)
}

#[test]
fn the_selector_table() {
    struct Case {
        name: &'static str,
        rows: Vec<Capability>,
        want: Option<(u128, u128)>,
    }
    let cases = vec![
        Case {
            name: "an owner holding nothing arms nothing",
            rows: vec![],
            want: None,
        },
        Case {
            name: "the brokering half alone is not a pair",
            rows: vec![brokering(10, 0)],
            want: None,
        },
        Case {
            name: "the forward half alone is not a pair",
            rows: vec![forward(20, &[SEAT], 0)],
            want: None,
        },
        Case {
            name: "a full pair arms the door",
            rows: vec![brokering(10, 0), forward(20, &[SEAT], 0)],
            want: Some((10, 20)),
        },
        Case {
            name: "a forward capability for ANOTHER seat never covers this one",
            rows: vec![brokering(10, 0), forward(20, &[OTHER_SEAT], 0)],
            want: None,
        },
        Case {
            name: "a capability naming several seats, this one among them, covers",
            rows: vec![brokering(10, 0), forward(20, &[OTHER_SEAT, SEAT], 0)],
            want: Some((10, 20)),
        },
        Case {
            // The lattice BOTTOM, held rather than required: it forwards
            // nowhere, so it covers nothing — including this seat.
            name: "a forward capability naming NO seat covers nothing",
            rows: vec![brokering(10, 0), forward(20, &[], 0)],
            want: None,
        },
        Case {
            name: "the oldest live half of each kind is chosen",
            rows: vec![
                brokering(11, 50),
                brokering(10, 10),
                forward(21, &[SEAT], 60),
                forward(20, &[SEAT], 20),
            ],
            want: Some((10, 20)),
        },
        Case {
            name: "a tie on issued_at breaks on the id, deterministically",
            rows: vec![
                brokering(11, 0),
                brokering(10, 0),
                forward(21, &[SEAT], 0),
                forward(20, &[SEAT], 0),
            ],
            want: Some((10, 20)),
        },
        Case {
            // Filtering expiry AFTER the pick would let this expired oldest
            // shadow the live newer one and refuse a door that is armed.
            name: "an expired oldest half never shadows a live newer one",
            rows: vec![
                user_bound(9, CapabilityGrant::AgentBrokering, 0, Some(5)),
                brokering(10, 100),
                user_bound(19, forward_to(&[SEAT]), 0, Some(5)),
                forward(20, &[SEAT], 100),
            ],
            want: Some((10, 20)),
        },
        Case {
            name: "an expired pair arms nothing",
            rows: vec![
                user_bound(9, CapabilityGrant::AgentBrokering, 0, Some(5)),
                user_bound(19, forward_to(&[SEAT]), 0, Some(5)),
            ],
            want: None,
        },
        Case {
            // Decision 14's A→B→A story: tag 28 carries no seat, so one
            // brokering half serves every seat the owner ever arms, and the
            // two halves need never have been issued together.
            name: "the halves are chosen independently, from different pairs",
            rows: vec![
                brokering(10, 0),
                forward(21, &[OTHER_SEAT], 5),
                forward(22, &[SEAT], 900),
            ],
            want: Some((10, 22)),
        },
    ];
    for case in cases {
        let got = pick_pair(&case.rows, SEAT, now());
        let want = case.want.map(|(p, f)| (id_of(p), id_of(f)));
        assert_eq!(got, want, "{}", case.name);
    }
}

fn id_of(n: u128) -> CapabilityId {
    CapabilityId(uuid::Uuid::from_u128(n))
}

/// Expiry is read against the instant the caller passes, not a fresh clock
/// read inside the selector: one request judges every row by one `now`.
#[test]
fn expiry_is_judged_against_the_instant_the_caller_passes() {
    let rows = vec![
        user_bound(10, CapabilityGrant::AgentBrokering, 0, Some(100)),
        user_bound(20, forward_to(&[SEAT]), 0, Some(100)),
    ];
    assert!(pick_pair(&rows, SEAT, at(99)).is_some(), "live at 99");
    assert!(
        pick_pair(&rows, SEAT, at(100)).is_none(),
        "expiry is exclusive: a row expiring AT `now` is spent"
    );
    assert!(pick_pair(&rows, SEAT, at(101)).is_none(), "expired at 101");
}

/// A capability of an unrelated kind never stands in for either half — the
/// store filters by kind, and the selector matches on grant CONTENT, so a row
/// that reached it wrongly is still refused.
#[test]
fn an_unrelated_grant_is_never_either_half() {
    let rows = vec![
        user_bound(10, CapabilityGrant::SystemMetadata, 0, None),
        user_bound(20, CapabilityGrant::CapabilityIssue, 0, None),
    ];
    assert_eq!(pick_pair(&rows, SEAT, now()), None);
}

mod proptests {
    use super::*;
    use proptest::prelude::*;

    /// One generated row: a kind, an age, an optional expiry, and (for a
    /// forward grant) the seats it names.
    ///
    /// The `issued_at` range is deliberately TINY. A wide one makes ties
    /// vanishingly rare, and the order-independence property is exactly
    /// about ties — a first draft using `0..20_000` stayed green against a
    /// splice that dropped the id tie-break, which is how this range was
    /// chosen rather than guessed.
    fn row() -> impl Strategy<Value = (bool, Vec<bool>, i64, Option<i64>)> {
        (
            any::<bool>(),
            proptest::collection::vec(any::<bool>(), 0..3),
            0i64..3,
            proptest::option::of(0i64..20_000),
        )
    }

    fn build(rows: &[(bool, Vec<bool>, i64, Option<i64>)]) -> Vec<Capability> {
        rows.iter()
            .enumerate()
            .map(|(n, (is_brokering, seats, issued, expires))| {
                let grant = if *is_brokering {
                    CapabilityGrant::AgentBrokering
                } else {
                    forward_to(
                        &seats
                            .iter()
                            .map(|mine| if *mine { SEAT } else { OTHER_SEAT })
                            .collect::<Vec<_>>(),
                    )
                };
                user_bound(n as u128 + 1, grant, *issued, *expires)
            })
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Whatever the selector returns satisfies every predicate the door
        /// relies on: the ids exist among the rows, the brokering half is a
        /// tag 28, the forward half COVERS this seat under the engine's own
        /// lattice, and neither is expired.
        #[test]
        fn a_chosen_pair_always_satisfies_every_predicate(rows in proptest::collection::vec(row(), 0..8)) {
            use proxenos_capabilities::Attenuable as _;
            let rows = build(&rows);
            let Some((presence, forward)) = pick_pair(&rows, SEAT, now()) else { return Ok(()); };
            let required = forward_to(&[SEAT]);
            let find = |id: CapabilityId| rows.iter().find(|c| c.id == id).expect("a chosen id is one of the rows");
            let presence = find(presence);
            let forward = find(forward);
            prop_assert!(matches!(presence.grant, CapabilityGrant::AgentBrokering));
            prop_assert!(required.is_at_most_as_permissive_as(&forward.grant));
            for cap in [presence, forward] {
                prop_assert!(cap.expires_at.is_none_or(|e| e > now()));
            }
        }

        /// The pick does not depend on the order the store returned the rows
        /// in: two requests a millisecond apart name the same pair on their
        /// audit rows.
        #[test]
        fn the_pick_is_independent_of_row_order(rows in proptest::collection::vec(row(), 0..8)) {
            let rows = build(&rows);
            let forwards: Vec<Capability> = rows.iter().rev().cloned().collect();
            prop_assert_eq!(pick_pair(&rows, SEAT, now()), pick_pair(&forwards, SEAT, now()));
        }

        /// A pair EXISTS whenever the rows hold both halves — the selector
        /// never refuses a door that is in fact armed.
        #[test]
        fn a_door_whose_rows_hold_both_halves_is_never_refused(rows in proptest::collection::vec(row(), 0..8)) {
            use proxenos_capabilities::Attenuable as _;
            let rows = build(&rows);
            let required = forward_to(&[SEAT]);
            let live = |c: &Capability| c.expires_at.is_none_or(|e| e > now());
            let has_presence = rows.iter().any(|c| live(c) && matches!(c.grant, CapabilityGrant::AgentBrokering));
            let has_forward = rows.iter().any(|c| live(c) && required.is_at_most_as_permissive_as(&c.grant));
            prop_assert_eq!(pick_pair(&rows, SEAT, now()).is_some(), has_presence && has_forward);
        }
    }
}
