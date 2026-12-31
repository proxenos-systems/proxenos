// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the arrivals at a hosted relay's coordinator count, as tables (the
//! property sibling is `arrivals_proptest`; the relay and the coordinator around
//! it are in `replace`).

use proxenos_agora::arrivals::{Count, PARTS};
use proxenos_agora::replace::REPLACE_AFTER_ARRIVALS;

type Machine = [u8; 32];
const A: Machine = [0xA; 32];
const B: Machine = [0xB; 32];

/// What comes to a relay and its coordinator.
#[derive(Debug, Clone, Copy)]
enum Comes {
    /// A relay connection of this machine's.
    Opened(Machine),
    /// The end of one.
    Closed(Machine),
    /// A handshake that finished under this machine's key.
    Finished(Machine),
    /// One that was refused or failed.
    Failed,
    /// A new endpoint.
    Replaced,
}
use Comes::{Closed, Failed, Finished, Opened, Replaced};

fn after(all: &[Comes]) -> Count {
    let mut count = Count::new(REPLACE_AFTER_ARRIVALS);
    for one in all {
        match *one {
            Opened(machine) => count.opened(machine),
            Closed(machine) => count.closed(machine),
            Finished(machine) => count.handshake_ended(Some(machine)),
            Failed => count.handshake_ended(None),
            Replaced => count.start_anew(),
        }
    }
    count
}

/// Whole arrivals and 64ths. The number of parts is written out here, so that a
/// change of it shows.
#[test]
fn a_machines_first_arrival_counts_one_and_each_further_one_a_64th_table() {
    assert_eq!(PARTS, 64);
    let returns = [Opened(A); 65];
    let cases: &[(&str, &[Comes], (u64, u64))] = &[
        ("nothing", &[], (0, 0)),
        ("a machine", &[Opened(A)], (1, 0)),
        ("two machines", &[Opened(A), Opened(B)], (2, 0)),
        ("a return", &[Opened(A), Closed(A), Opened(A)], (1, 1)),
        ("63 returns", &returns[..64], (1, 63)),
        ("64 returns", &returns, (2, 0)),
        ("a dial by relay", &[Opened(A), Finished(A)], (1, 1)),
        ("a direct dial", &[Finished(A)], (1, 0)),
        ("two direct dials", &[Finished(A), Finished(A)], (1, 1)),
        (
            "a direct dial, then by relay",
            &[Finished(A), Opened(A)],
            (1, 1),
        ),
        (
            "over another's connection",
            &[Opened(A), Finished(B)],
            (2, 0),
        ),
        (
            "the same again",
            &[Opened(A), Finished(B), Finished(B)],
            (2, 1),
        ),
        ("one refused or failed", &[Failed], (1, 0)),
        ("each of them", &[Failed, Failed, Failed], (3, 0)),
        ("also of a machine that came", &[Opened(A), Failed], (2, 0)),
    ];
    for (case, all, (whole, parts)) in cases {
        let count = after(all);
        assert_eq!(count.parts(), whole * 64 + parts, "{case}");
        assert_eq!(count.arrivals(), *whole, "{case}: a part is left out");
    }
}

/// A new endpoint begins with the relay connections that are open then.
#[test]
fn a_new_endpoint_counts_the_open_relay_connections_and_all_others_anew_table() {
    let cases: &[(&str, &[Comes], u64)] = &[
        ("nobody", &[Replaced], 0),
        ("one that is open", &[Opened(A), Replaced], 64),
        ("one that is not", &[Opened(A), Closed(A), Replaced], 0),
        ("two of one machine", &[Opened(A), Opened(A), Replaced], 65),
        (
            "one of its two",
            &[Opened(A), Opened(A), Closed(A), Replaced],
            64,
        ),
        ("two machines", &[Opened(A), Opened(B), Replaced], 128),
        ("handshakes", &[Finished(A), Failed, Replaced], 0),
        (
            "an open one that comes again",
            &[Opened(A), Replaced, Opened(A)],
            65,
        ),
        (
            "one that is gone and comes again",
            &[Opened(A), Closed(A), Replaced, Opened(A)],
            64,
        ),
        (
            "an end after it takes nothing off",
            &[Opened(A), Replaced, Closed(A)],
            64,
        ),
        ("two in a row", &[Opened(A), Replaced, Replaced], 64),
    ];
    for (case, all, parts) in cases {
        assert_eq!(after(all).parts(), *parts, "{case}");
    }
}

/// While no replacement comes, no key is kept beyond the count, and a new endpoint
/// gives the room back, not only the keys.
#[test]
fn the_keys_kept_have_a_bound_and_their_room_goes_back() {
    let machine = |n: u32| {
        let mut key = [0; 32];
        key[..4].copy_from_slice(&n.to_le_bytes());
        key
    };
    let mut count = Count::new(1000);
    count.opened(machine(0));
    for n in 1..5000 {
        count.handshake_ended(Some(machine(n)));
    }
    let (kept, room) = count.kept();
    assert_eq!(kept, 1000);
    assert!(room < 4000, "{room}");
    assert_eq!(
        count.arrivals(),
        5000,
        "a key that is not kept counts whole"
    );
    count.start_anew();
    let (kept, room) = count.kept();
    assert_eq!(kept, 1, "the open one");
    assert!(room < 100, "{room}");
}
