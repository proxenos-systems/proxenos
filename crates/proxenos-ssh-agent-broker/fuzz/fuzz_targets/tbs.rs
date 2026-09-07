// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fuzz target `tbs` (P3-3): both halves from one input.
//!
//! Raw: the bytes as a `SIGN_REQUEST` payload → `parse_sign_request` →
//! `parse_tbs`; whatever is accepted is canonical (`encode_tbs(parse) ==
//! data`) and builds a `SignContext` that fills a `SignKind`. Structured: the
//! same bytes as `Unstructured` → a user key blob, a userauth or SSHSIG spec,
//! a host-key algorithm and an optional `Mutation` → the generators encode it
//! → parse. Well-formed ⇒ accepted, every field round-trips, canonical, and
//! the whole request splits back to its three fields; damaged ⇒ never a panic
//! and whatever is still accepted is canonical (at the blob level and at the
//! request level).
//!
//! Seeds: the eleven recorded `SIGN_REQUEST` payloads (`fuzz/corpus/tbs/`).

#![no_main]

use std::sync::OnceLock;

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, Mutation, SshsigSpec, TestKey, UserKeyBlob, UserauthSpec, encode_sign_request,
    encode_tbs,
};
use proxenos_ssh_agent_broker::tbs::{
    SignRequest, SshsigHash, Tbs, UserauthMethod, parse_sign_request, parse_tbs,
};
use proxenos_ssh_agent_broker::verdict::SignContext;

/// The structured half's free fields.
#[derive(Arbitrary, Debug)]
struct Structured {
    key: UserKeyBlob,
    blob: Blob,
    host: KeyAlgorithm,
    mutation: Option<Mutation>,
}

#[derive(Arbitrary, Debug)]
enum Blob {
    Userauth(UserauthSpec),
    Sshsig(SshsigSpec),
}

/// One seeded host key per algorithm: the same keys in every process, so an
/// artifact replays.
fn host_blob(alg: KeyAlgorithm) -> &'static [u8] {
    static KEYS: OnceLock<[Vec<u8>; 4]> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        [
            (KeyAlgorithm::Ed25519, 0x31),
            (KeyAlgorithm::EcdsaP256, 0x32),
            (KeyAlgorithm::EcdsaP384, 0x33),
            (KeyAlgorithm::EcdsaP521, 0x34),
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

fn raw(data: &[u8]) {
    let Ok(request) = parse_sign_request(data) else {
        return;
    };
    let key_fp = Fingerprint::of_blob(request.key_blob);
    let Ok(tbs) = parse_tbs(&request) else {
        return;
    };
    // Accepted ⇒ canonical.
    assert_eq!(
        encode_tbs(&tbs, request.key_blob),
        request.data,
        "canonical"
    );
    // The owned context builds from any accepted blob and fills a SignKind.
    let context = SignContext::from_tbs(&tbs, key_fp, false, None);
    let _ = context.sign_kind();
}

fn structured(data: &[u8]) {
    let Ok(s) = Structured::arbitrary_take_rest(Unstructured::new(data)) else {
        return;
    };
    let key_blob = s.key.encode();
    let alg = key_algorithm_name(&s.key);
    let encoded = match &s.blob {
        Blob::Userauth(spec) => spec.encode(&key_blob, alg, host_blob(s.host)),
        Blob::Sshsig(spec) => spec.encode(),
    };
    let flags = s.key.well_formed_flags();
    let Some(mutation) = s.mutation else {
        // Well-formed ⇒ accepted, the fields round-trip, canonical.
        let request = SignRequest {
            key_blob: &key_blob,
            data: &encoded.bytes,
            flags,
        };
        let tbs = parse_tbs(&request).expect("a well-formed blob parses");
        match (&s.blob, &tbs) {
            (
                Blob::Userauth(spec),
                Tbs::Userauth {
                    session_id,
                    user,
                    method,
                    algorithm,
                    host_key,
                },
            ) => {
                assert_eq!(*session_id, &spec.session_id()[..]);
                assert_eq!(*user, spec.user());
                assert_eq!(*algorithm, alg);
                if spec.hostbound {
                    assert_eq!(*method, UserauthMethod::PublickeyHostbound);
                    let hk = host_key.as_ref().expect("hostbound carries a host key");
                    assert_eq!(hk.fingerprint(), &Fingerprint::of_blob(host_blob(s.host)));
                    assert_eq!(hk.algorithm().as_str(), s.host.name());
                } else {
                    assert_eq!(*method, UserauthMethod::Publickey);
                    assert!(host_key.is_none());
                }
            }
            (
                Blob::Sshsig(spec),
                Tbs::Sshsig {
                    namespace,
                    hash,
                    digest,
                },
            ) => {
                assert_eq!(*namespace, spec.namespace());
                assert_eq!(
                    *hash,
                    if spec.sha512 {
                        SshsigHash::Sha512
                    } else {
                        SshsigHash::Sha256
                    }
                );
                assert_eq!(*digest, &spec.digest()[..]);
            }
            _ => panic!("parsed as the other grammar: {tbs:?}"),
        }
        assert_eq!(encode_tbs(&tbs, &key_blob), encoded.bytes, "canonical");
        // The whole request splits back to its three fields.
        let wire = encode_sign_request(&key_blob, &encoded.bytes, flags);
        assert_eq!(parse_sign_request(&wire.bytes), Ok(request));
        return;
    };
    // Damaged at the blob level: never a panic; accepted ⇒ canonical.
    let damaged = mutation.apply(&encoded);
    let request = SignRequest {
        key_blob: &key_blob,
        data: &damaged,
        flags,
    };
    if let Ok(tbs) = parse_tbs(&request) {
        assert_eq!(
            encode_tbs(&tbs, &key_blob),
            damaged,
            "canonical after damage"
        );
    }
    // Damaged at the request level: the split refuses or the parse judges.
    let wire = encode_sign_request(&key_blob, &encoded.bytes, flags);
    let damaged_wire = mutation.apply(&wire);
    if let Ok(request) = parse_sign_request(&damaged_wire)
        && let Ok(tbs) = parse_tbs(&request)
    {
        assert_eq!(
            encode_tbs(&tbs, request.key_blob),
            request.data,
            "canonical after damage"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    raw(data);
    structured(data);
});
