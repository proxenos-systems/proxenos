// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the arrivals at a hosted relay's coordinator count, as a property (the
//! table sibling is `arrivals_table`).

use std::collections::BTreeSet;

use proptest::prelude::*;
use proxenos_agora::arrivals::Count;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Whatever comes, in any order: 64 parts for each machine that came since the
    /// last replacement, one for each time that it came again, 64 for each
    /// handshake that proved no key. A count that keeps few keys says as often
    /// that it is reached, and keeps no more than that.
    #[test]
    fn the_count_is_what_the_arrivals_since_the_last_replacement_add_up_to(
        comes in prop::collection::vec((0u8..12, 0u8..4), 0..200),
        few in 1u64..8,
    ) {
        let mut count = Count::new(u64::MAX);
        let mut keeps_few = Count::new(few);
        // The machines of the open relay connections, and what came under a proven
        // key and without one.
        let (mut open, mut proven, mut without) = (Vec::new(), Vec::new(), 0);
        for (what, machine) in comes {
            let key = [machine; 32];
            match what {
                0..4 => {
                    open.push(machine);
                    proven.push(machine);
                    count.opened(key);
                    keeps_few.opened(key);
                }
                4..7 => {
                    if let Some(at) = open.iter().position(|one| *one == machine) {
                        open.remove(at);
                        count.closed(key);
                        keeps_few.closed(key);
                    }
                }
                7..10 => {
                    proven.push(machine);
                    count.handshake_ended(Some(key));
                    keeps_few.handshake_ended(Some(key));
                }
                10 => {
                    without += 1;
                    count.handshake_ended(None);
                    keeps_few.handshake_ended(None);
                }
                _ => {
                    proven.clone_from(&open);
                    without = 0;
                    count.start_anew();
                    keeps_few.start_anew();
                }
            }
            let machines = proven.iter().collect::<BTreeSet<_>>().len();
            let parts = 64 * (machines + without) + proven.len() - machines;
            prop_assert_eq!(count.parts(), parts as u64);
            prop_assert_eq!(count.arrivals(), parts as u64 / 64);
            prop_assert_eq!(count.kept().0, machines);
            prop_assert_eq!(keeps_few.arrivals() >= few, count.arrivals() >= few);
            prop_assert!(keeps_few.kept().0 as u64 <= few);
        }
    }
}
