// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `tbs_table` (P3-3), driven by the SAME generators the
//! fuzz targets will use: a well-formed blob parses to its fields and
//! re-encodes byte-identically; one damage never panics and, if the result is
//! still accepted, it is canonical — `encode(parse(b)) == b`; the request
//! splitter round-trips.

use arbitrary::{Arbitrary, Unstructured};
use proptest::prelude::*;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, Mutation, SshsigSpec, TestKey, UserKeyBlob, UserauthSpec, encode_sign_request,
    encode_tbs,
};
use proxenos_ssh_agent_broker::tbs::{
    SignRequest, SshsigHash, Tbs, UserauthMethod, parse_sign_request, parse_tbs,
};

/// The repo's case count. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// Drive an `Arbitrary` type from proptest's bytes — the bridge that makes
/// one generator set serve two engines.
fn arb<T: for<'a> Arbitrary<'a> + std::fmt::Debug>() -> impl Strategy<Value = T> {
    proptest::collection::vec(any::<u8>(), 0..=2048).prop_filter_map("arbitrary", |bytes| {
        T::arbitrary_take_rest(Unstructured::new(&bytes)).ok()
    })
}

/// One host key per algorithm, seeded once: key generation is not what these
/// properties measure, and a regression seed must name the same key in every
/// process.
fn host_blob(alg: KeyAlgorithm) -> &'static [u8] {
    use std::sync::OnceLock;
    static KEYS: OnceLock<[Vec<u8>; 4]> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        [
            (KeyAlgorithm::Ed25519, 0x11),
            (KeyAlgorithm::EcdsaP256, 0x12),
            (KeyAlgorithm::EcdsaP384, 0x13),
            (KeyAlgorithm::EcdsaP521, 0x14),
        ]
        .map(|(a, salt)| TestKey::from_seed(a, [salt; 32]).public_blob())
    });
    match alg {
        KeyAlgorithm::Ed25519 => &keys[0],
        KeyAlgorithm::EcdsaP256 => &keys[1],
        KeyAlgorithm::EcdsaP384 => &keys[2],
        KeyAlgorithm::EcdsaP521 => &keys[3],
    }
}

fn key_algorithm_name(key: &UserKeyBlob) -> &'static str {
    if key.rsa {
        "rsa-sha2-512"
    } else {
        "ssh-ed25519"
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// A well-formed userauth blob parses to the spec's fields, and the parse
    /// re-encodes to the bytes it came from.
    #[test]
    fn well_formed_userauth_round_trips(
        key in arb::<UserKeyBlob>(),
        spec in arb::<UserauthSpec>(),
        host_alg in arb::<KeyAlgorithm>(),
    ) {
        let key_blob = key.encode();
        let host = host_blob(host_alg);
        let encoded = spec.encode(&key_blob, key_algorithm_name(&key), host);
        let request = SignRequest { key_blob: &key_blob, data: &encoded.bytes, flags: key.well_formed_flags() };
        let tbs = parse_tbs(&request).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let Tbs::Userauth { session_id, user, method, algorithm, host_key } = &tbs else {
            return Err(TestCaseError::fail("parsed as SSHSIG"));
        };
        prop_assert_eq!(*session_id, &spec.session_id()[..]);
        let expected_user = spec.user();
        prop_assert_eq!(*user, expected_user.as_str());
        prop_assert_eq!(*algorithm, key_algorithm_name(&key));
        if spec.hostbound {
            prop_assert_eq!(*method, UserauthMethod::PublickeyHostbound);
            let hk = host_key.as_ref().expect("hostbound carries a host key");
            prop_assert_eq!(hk.fingerprint(), &Fingerprint::of_blob(host));
            prop_assert_eq!(hk.algorithm().as_str(), host_alg.name());
        } else {
            prop_assert_eq!(*method, UserauthMethod::Publickey);
            prop_assert!(host_key.is_none());
        }
        prop_assert_eq!(encode_tbs(&tbs, &key_blob), encoded.bytes);
    }

    /// A well-formed SSHSIG blob parses to the spec's fields and re-encodes
    /// byte-identically.
    #[test]
    fn well_formed_sshsig_round_trips(key in arb::<UserKeyBlob>(), spec in arb::<SshsigSpec>()) {
        let key_blob = key.encode();
        let encoded = spec.encode();
        let request = SignRequest { key_blob: &key_blob, data: &encoded.bytes, flags: key.well_formed_flags() };
        let tbs = parse_tbs(&request).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let Tbs::Sshsig { namespace, hash, digest } = &tbs else {
            return Err(TestCaseError::fail("parsed as userauth"));
        };
        let expected_ns = spec.namespace();
        prop_assert_eq!(*namespace, expected_ns.as_str());
        prop_assert_eq!(*hash, if spec.sha512 { SshsigHash::Sha512 } else { SshsigHash::Sha256 });
        prop_assert_eq!(*digest, &spec.digest()[..]);
        prop_assert_eq!(encode_tbs(&tbs, &key_blob), encoded.bytes);
    }

    /// One damage to a well-formed blob never panics, and whatever is still
    /// accepted is canonical: it re-encodes to exactly the damaged bytes.
    /// (Shape-changing damage is refused in every case the table pins; a
    /// bit flip inside free bytes may legitimately still parse.)
    #[test]
    fn damaged_blobs_never_panic_and_accepted_ones_are_canonical(
        key in arb::<UserKeyBlob>(),
        spec in arb::<UserauthSpec>(),
        sshsig in arb::<SshsigSpec>(),
        as_sshsig in any::<bool>(),
        mutation in arb::<Mutation>(),
    ) {
        let key_blob = key.encode();
        let encoded = if as_sshsig {
            sshsig.encode()
        } else {
            spec.encode(&key_blob, key_algorithm_name(&key), host_blob(KeyAlgorithm::Ed25519))
        };
        let damaged = mutation.apply(&encoded);
        let request = SignRequest { key_blob: &key_blob, data: &damaged, flags: key.well_formed_flags() };
        if let Ok(tbs) = parse_tbs(&request) {
            prop_assert_eq!(encode_tbs(&tbs, &key_blob), damaged);
        }
    }

    /// The request splitter round-trips its three fields.
    #[test]
    fn sign_request_round_trips(
        key in proptest::collection::vec(any::<u8>(), 0..=200),
        data in proptest::collection::vec(any::<u8>(), 0..=400),
        flags in any::<u32>(),
    ) {
        let encoded = encode_sign_request(&key, &data, flags);
        prop_assert_eq!(
            parse_sign_request(&encoded.bytes),
            Ok(SignRequest { key_blob: &key, data: &data, flags })
        );
    }
}

proptest! {
    #![proptest_config(cfg())]
    #[test]
    fn request_scalar_validation_matches_the_grant_field_contract(
        scalar in prop_oneof![any::<char>(), (0u8..=31).prop_map(char::from), Just('\u{202e}'), Just('\u{2066}')],
    ) {
        use proxenos_ssh_agent_broker::wire::Writer;
        let text = format!("x{scalar}y");
        let mut key = Writer::new();
        key.put_string(b"ssh-ed25519").put_string(&[7; 32]);
        let key = key.into_bytes();
        let mut sig = Writer::new();
        sig.put_raw(b"SSHSIG").put_string(text.as_bytes()).put_string(b"").put_string(b"sha256").put_string(&[1; 32]);
        let mut auth = Writer::new();
        auth.put_string(&[2; 32]).put_u8(50).put_string(text.as_bytes()).put_string(b"ssh-connection").put_string(b"publickey").put_u8(1).put_string(b"ssh-ed25519").put_string(&key);
        for data in [sig.into_bytes(), auth.into_bytes()] {
            let request = SignRequest { key_blob: &key, data: &data, flags: 0 };
            prop_assert_eq!(parse_tbs(&request).is_ok(), proxenos_grants::binding::request_string_is_renderable(&text));
        }
    }
}
