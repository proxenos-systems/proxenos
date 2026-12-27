// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for the two presence-machine invariants (byzantion/1.3):
//!
//! 1. **Gone is absorbing**: under ANY input sequence, once a machine reaches
//!    `Gone` no further input produces a transition, a close directive, or a
//!    health change.
//! 2. **Miss counters are monotone between pongs**: the counter only ever
//!    resets on `Pong` (to zero) — every other input leaves it unchanged or
//!    grows it.
//!
//! Default case count is 1024 per test (set in code so PR runs are
//! deterministic); `PROPTEST_CASES` still takes precedence for the nightly
//! lane. Deterministic table-driven cases for the same matrix live in the
//! sibling `presence_table.rs` (the repo's proptest+table convention).

use proptest::prelude::*;
use proxenos_mesh::presence::{ConnHealth, ConnMachine, Input, KeylessEnd, Step, Thresholds};

const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn input_strategy() -> impl Strategy<Value = Input> {
    prop_oneof![
        4 => Just(Input::Pong),
        8 => Just(Input::MissedPing),
        1 => (any::<u64>(), ".{0,16}")
            .prop_map(|(code, reason)| Input::PeerClosed { code, reason }),
        1 => Just(Input::Revoked),
        1 => prop_oneof![Just(KeylessEnd::Peer), any::<bool>().prop_map(|dialed| KeylessEnd::Local { dialed })]
            .prop_map(|end| Input::Keyless { end }),
        1 => Just(Input::RelayDeauthorized),
        1 => Just(Input::LocalShutdown),
        1 => ".{0,16}".prop_map(Input::TransportError),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn gone_is_absorbing_and_misses_are_monotone_between_pongs(
        inputs in proptest::collection::vec(input_strategy(), 0..64),
        degraded_misses in 1u32..8,
        gone_gap in 0u32..8,
    ) {
        let mut machine = ConnMachine::new(Thresholds {
            degraded_misses,
            gone_misses: degraded_misses + gone_gap,
        });
        let mut gone = false;
        let mut prev_misses = machine.misses();
        for input in inputs {
            let is_pong = matches!(input, Input::Pong);
            let step = machine.on_input(input);
            if gone {
                // Absorbing: no transition, no close, health pinned.
                prop_assert_eq!(&step, &Step::default());
                prop_assert!(matches!(machine.health(), ConnHealth::Gone(_)));
            }
            if matches!(machine.health(), ConnHealth::Gone(_)) {
                gone = true;
            }
            if !gone {
                if is_pong {
                    prop_assert_eq!(machine.misses(), 0);
                } else {
                    prop_assert!(
                        machine.misses() >= prev_misses,
                        "misses shrank without a pong: {} -> {}",
                        prev_misses,
                        machine.misses()
                    );
                }
            }
            prev_misses = machine.misses();
        }
    }
}
