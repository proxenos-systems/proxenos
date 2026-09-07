// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `session_bind_table` (P3-4): for every generated host
//! key algorithm, a real bind verifies and any single damaged byte in the
//! signature, the session id or the host key never does — and never taints,
//! since the forwarding byte is the one byte a damage may not touch here.

use arbitrary::{Arbitrary, Unstructured};
use proptest::prelude::*;
use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey, encode_session_bind};
use proxenos_ssh_agent_broker::session_bind::{BindOutcome, BindRefusal, ConnectionState};

/// The repo's case count. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

fn arb<T: for<'a> Arbitrary<'a> + std::fmt::Debug>() -> impl Strategy<Value = T> {
    proptest::collection::vec(any::<u8>(), 0..=64).prop_filter_map("arbitrary", |bytes| {
        T::arbitrary_take_rest(Unstructured::new(&bytes)).ok()
    })
}

/// One server per algorithm, seeded once (a regression seed must name the
/// same key in every process).
fn server(alg: KeyAlgorithm) -> &'static TestKey {
    use std::sync::OnceLock;
    static KEYS: OnceLock<[TestKey; 4]> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        [
            (KeyAlgorithm::Ed25519, 0x21),
            (KeyAlgorithm::EcdsaP256, 0x22),
            (KeyAlgorithm::EcdsaP384, 0x23),
            (KeyAlgorithm::EcdsaP521, 0x24),
        ]
        .map(|(a, salt)| TestKey::from_seed(a, [salt; 32]))
    });
    match alg {
        KeyAlgorithm::Ed25519 => &keys[0],
        KeyAlgorithm::EcdsaP256 => &keys[1],
        KeyAlgorithm::EcdsaP384 => &keys[2],
        KeyAlgorithm::EcdsaP521 => &keys[3],
    }
}

fn body(payload: &[u8]) -> &[u8] {
    &payload[4 + b"session-bind@openssh.com".len()..]
}

proptest! {
    #![proptest_config(cfg())]

    /// A real bind verifies for every algorithm and any session id in bounds;
    /// the recorded bind is exactly the key and the session.
    #[test]
    fn a_real_bind_verifies(
        alg in arb::<KeyAlgorithm>(),
        session_id in proptest::collection::vec(any::<u8>(), 1..=128),
    ) {
        let key = server(alg);
        let blob = key.public_blob();
        let payload = encode_session_bind(&blob, &session_id, &key.sign(&session_id), 0).bytes;
        let mut state = ConnectionState::new();
        prop_assert_eq!(state.apply_bind(body(&payload)), Ok(()));
        prop_assert_eq!(state.bind_attempt(), Some(BindOutcome::Verified));
        let bind = state.verified_bind().expect("recorded");
        prop_assert_eq!(&bind.session_id[..], &session_id[..]);
        let expected_fp = proxenos_ssh_agent_broker::fingerprint::Fingerprint::of_blob(&blob);
        prop_assert_eq!(bind.host_key_fp.as_str(), expected_fp.as_str());
        prop_assert!(!state.tainted());
    }

    /// One damaged byte anywhere in the host key, session id or signature —
    /// never the forwarding byte — is refused, records the refusal, and does
    /// not taint.
    #[test]
    fn a_single_damaged_byte_never_verifies(
        alg in arb::<KeyAlgorithm>(),
        session_id in proptest::collection::vec(any::<u8>(), 1..=64),
        at in any::<u16>(),
        xor in 1..=255u8,
    ) {
        let key = server(alg);
        let blob = key.public_blob();
        let payload = encode_session_bind(&blob, &session_id, &key.sign(&session_id), 0).bytes;
        let mut damaged = payload.clone();
        // Everything after the extension name up to, not including, the
        // forwarding byte.
        let start = 4 + b"session-bind@openssh.com".len();
        let end = damaged.len() - 1;
        let i = start + usize::from(at) % (end - start);
        damaged[i] ^= xor;
        let mut state = ConnectionState::new();
        let outcome = state.apply_bind(body(&damaged));
        prop_assert!(outcome.is_err(), "damage at {} accepted", i);
        prop_assert!(!matches!(outcome, Err(BindRefusal::Forwarding | BindRefusal::Tainted)));
        prop_assert!(!state.tainted());
        prop_assert!(state.verified_bind().is_none());
        prop_assert!(matches!(state.bind_attempt(), Some(BindOutcome::Refused(_))));
    }
}
