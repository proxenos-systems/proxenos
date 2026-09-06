// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `driver_table` (P3-7): an arbitrary op sequence, encoded
//! to the sandbox byte stream and driven through a `Rig`, never panics and
//! satisfies the driver invariants (`assert_invariants`, PRD gate G2). The
//! op grammar and the invariants are shared with the S2b fuzz targets.

use arbitrary::{Arbitrary, Unstructured};
use proptest::prelude::*;
use proxenos_ssh_agent_broker::generators::{FakeUpstream, Op, Rig, assert_invariants, program};

const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn arb_ops() -> impl Strategy<Value = Vec<Op>> {
    proptest::collection::vec(any::<u8>(), 0..=512).prop_filter_map("arbitrary", |bytes| {
        Vec::<Op>::arbitrary_take_rest(Unstructured::new(&bytes)).ok()
    })
}

proptest! {
    #![proptest_config(cfg())]

    /// Any op sequence drives without panic and holds the invariants.
    #[test]
    fn op_sequences_drive_and_hold_the_invariants(ops in arb_ops()) {
        let (bytes, script, covered) = program(&ops);
        // The fake holds every pool key, so an allowed covered sign relays.
        let fake = FakeUpstream::new(pool_keys());
        let mut rig = Rig::new(fake, covered).with_script(script);
        let records = rig.drive(&bytes);
        assert_invariants(&records, rig.fake());
    }
}

/// The generators' fixed pool, rebuilt here for the fake to hold.
fn pool_keys() -> Vec<proxenos_ssh_agent_broker::generators::TestKey> {
    use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey};
    [
        KeyAlgorithm::Ed25519,
        KeyAlgorithm::EcdsaP256,
        KeyAlgorithm::EcdsaP384,
        KeyAlgorithm::EcdsaP521,
    ]
    .into_iter()
    .map(TestKey::generate)
    .collect()
}
