// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The session-bind twin (P3-4): the refusal order, the taint in both
//! orderings, the destination rule on both channels, and the state read-back
//! after every row. Most refusals are one reply byte on the wire, so every
//! row asserts the typed reason AND the post-state, never just the byte.

use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{
    KeyAlgorithm, SshsigSpec, TestKey, UserKeyBlob, UserauthSpec, encode_session_bind,
};
use proxenos_ssh_agent_broker::hostkey::{HostKey, HostKeyError, VerifyError};
use proxenos_ssh_agent_broker::message::reply;
use proxenos_ssh_agent_broker::session_bind::{
    BindOutcome, BindRefusal, BoundBy, ConnectionState, Destination, DestinationRefusal,
    parse_session_bind,
};
use proxenos_ssh_agent_broker::tbs::{MAX_SESSION_ID_LEN, SignRequest, parse_tbs};
use proxenos_ssh_agent_broker::wire::{Reader, WireError, Writer};

/// A server, a session, and the bind that server would let a client send.
struct Server {
    key: TestKey,
    session_id: Vec<u8>,
}

impl Server {
    fn new(alg: KeyAlgorithm, sid_byte: u8) -> Self {
        Self {
            key: TestKey::generate(alg),
            session_id: vec![sid_byte; 32],
        }
    }

    fn blob(&self) -> Vec<u8> {
        self.key.public_blob()
    }

    fn fp(&self) -> Fingerprint {
        Fingerprint::of_blob(&self.blob())
    }

    /// A well-formed bind payload with the real KEX signature.
    fn bind(&self, forwarding: u8) -> Vec<u8> {
        let sig = self.key.sign(&self.session_id);
        encode_session_bind(&self.blob(), &self.session_id, &sig, forwarding).bytes
    }

    /// A bind with `session_id` and `host` substituted; the signature stays
    /// the server's over ITS session id, so it only verifies when both are
    /// the server's own.
    fn bind_with(&self, host: &[u8], session_id: &[u8], forwarding: u8) -> Vec<u8> {
        let sig = self.key.sign(&self.session_id);
        encode_session_bind(host, session_id, &sig, forwarding).bytes
    }
}

/// The user key every request names.
fn user_key() -> Vec<u8> {
    UserKeyBlob {
        rsa: false,
        body: vec![7u8; 36],
    }
    .encode()
}

/// A userauth blob for `session_id`, hostbound to `host` when given.
fn userauth(session_id: &[u8], host: Option<&[u8]>) -> Vec<u8> {
    let spec = UserauthSpec {
        session_id: session_id.to_vec(),
        user: "git".to_owned(),
        hostbound: host.is_some(),
    };
    spec.encode(&user_key(), "ssh-ed25519", host.unwrap_or(&[]))
        .bytes
}

fn sshsig() -> Vec<u8> {
    SshsigSpec {
        namespace: "git".to_owned(),
        sha512: true,
        digest: vec![],
    }
    .encode()
    .bytes
}

/// Parse a request's data and resolve its destination on `state`.
fn resolve(state: &ConnectionState, data: &[u8]) -> Result<Destination, DestinationRefusal> {
    let key = user_key();
    let request = SignRequest {
        key_blob: &key,
        data,
        flags: 0,
    };
    let tbs = parse_tbs(&request).expect("well-formed test blob");
    state.resolve_destination(&tbs)
}

/// The payload after the extension name — the bytes `apply_bind` takes.
fn body(bind_payload: &[u8]) -> &[u8] {
    &bind_payload[4 + b"session-bind@openssh.com".len()..]
}

fn fresh() -> ConnectionState {
    ConnectionState::new()
}

fn bound(dest: Fingerprint, by: BoundBy) -> Result<Destination, DestinationRefusal> {
    Ok(Destination {
        host_key_fp: Some(dest),
        bound_by: by,
    })
}

fn unbound() -> Result<Destination, DestinationRefusal> {
    Ok(Destination {
        host_key_fp: None,
        bound_by: BoundBy::None,
    })
}

#[test]
fn the_payload_splits_into_four_fields_and_nothing_more() {
    let server = Server::new(KeyAlgorithm::Ed25519, 1);
    let payload = server.bind(0);
    let raw = parse_session_bind(body(&payload)).expect("well-formed");
    assert_eq!(raw.host_key_blob, &server.blob()[..]);
    assert_eq!(raw.session_id, &server.session_id[..]);
    assert_eq!(raw.is_forwarding, 0);
    assert!(!raw.signature.is_empty());
    let mut trailing = payload.clone();
    trailing.push(0);
    assert_eq!(
        parse_session_bind(body(&trailing)),
        Err(WireError::TrailingBytes(1))
    );
    let short = &payload[..payload.len() - 1];
    assert_eq!(
        parse_session_bind(body(short)),
        Err(WireError::Truncated {
            needed: 1,
            remaining: 0
        })
    );
}

#[test]
fn an_over_limit_bind_refuses_28_and_a_later_in_limit_bind_still_verifies() {
    // OpenSSH V_10_3_P1 and the inspected master acknowledge this over-limit
    // request without checking the signature or recording a bind. Preserve
    // the broker's explicit refusal, including when the signature is valid.
    let server = Server {
        key: TestKey::generate(KeyAlgorithm::Ed25519),
        session_id: vec![0x22; 128],
    };
    let over_limit = vec![0x11; 129];
    for signature in [server.key.sign(&over_limit), vec![]] {
        let payload = encode_session_bind(&server.blob(), &over_limit, &signature, 0).bytes;
        let mut state = fresh();
        let refusal = state
            .apply_bind(body(&payload))
            .expect_err("over-limit bind");
        assert_eq!(refusal, BindRefusal::SessionIdTooLong { len: 129 });
        assert_eq!(refusal.reply_code(), 28);
        assert_eq!(refusal.as_str(), "bind_session_id_too_long");
        assert_eq!(state.bind_attempt(), Some(BindOutcome::Refused(refusal)));
        assert!(state.verified_bind().is_none());
        assert!(!state.tainted());
        assert_eq!(
            resolve(&state, &userauth(&server.session_id, None)),
            unbound()
        );
        // The failure neither binds nor poisons; the inclusive 128-byte
        // boundary remains usable on the same connection afterwards.
        assert_eq!(state.apply_bind(body(&server.bind(0))), Ok(()));
        assert_eq!(state.bind_attempt(), Some(BindOutcome::Verified));
        let bind = state.verified_bind().expect("later bind recorded");
        assert_eq!(bind.host_key_fp, server.fp());
        assert_eq!(bind.session_id.as_slice(), server.session_id);
    }
}

#[test]
fn bind_then_identities_then_sign_is_the_real_order_and_binds_both_channels() {
    let server = Server::new(KeyAlgorithm::Ed25519, 1);
    let mut state = fresh();
    assert_eq!(state.apply_bind(body(&server.bind(0))), Ok(()));
    assert_eq!(state.bind_attempt(), Some(BindOutcome::Verified));
    assert!(!state.tainted());
    let bind = state.verified_bind().expect("recorded");
    assert_eq!(bind.host_key_fp, server.fp());
    assert_eq!(bind.session_id[..], server.session_id[..]);
    // REQUEST_IDENTITIES and query are the driver's; the state says the
    // connection is not tainted, which is all they consult.
    // Hostbound + bind, agreeing.
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, Some(&server.blob()))),
        bound(server.fp(), BoundBy::Both)
    );
    // Classic + bind: the bind alone proves it (the GitHub shape).
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, None)),
        bound(server.fp(), BoundBy::SessionBind)
    );
}

#[test]
fn every_generated_algorithm_verifies_a_real_bind_and_refuses_a_flipped_one() {
    for alg in [
        KeyAlgorithm::Ed25519,
        KeyAlgorithm::EcdsaP256,
        KeyAlgorithm::EcdsaP384,
        KeyAlgorithm::EcdsaP521,
    ] {
        let server = Server::new(alg, 3);
        let payload = server.bind(0);
        let mut state = fresh();
        assert_eq!(state.apply_bind(body(&payload)), Ok(()), "{alg:?}");
        // Flip the last byte of the signature data: verified false, not
        // "cannot check".
        let mut flipped = payload.clone();
        let n = flipped.len();
        flipped[n - 2] ^= 0x01;
        let mut state = fresh();
        assert_eq!(
            state.apply_bind(body(&flipped)),
            Err(BindRefusal::Signature(VerifyError::Invalid)),
            "{alg:?}"
        );
        assert!(state.verified_bind().is_none());
        assert!(!state.tainted());
        assert_eq!(
            state.bind_attempt(),
            Some(BindOutcome::Refused(BindRefusal::Signature(
                VerifyError::Invalid
            )))
        );
    }
}

/// Redundant leading zeros in an ECDSA signature's two integers are skipped,
/// as OpenSSH skips them (`ssh-key` 0.6 refused them). They change no value:
/// the same signature verifies, and only over its own message.
#[test]
fn an_ecdsa_signature_with_a_padded_integer_still_verifies_for_every_curve() {
    const MESSAGE: &[u8] = b"a session id";
    for alg in [
        KeyAlgorithm::EcdsaP256,
        KeyAlgorithm::EcdsaP384,
        KeyAlgorithm::EcdsaP521,
    ] {
        let key = TestKey::generate(alg);
        let host = HostKey::parse(&key.public_blob()).expect("a generated key parses");
        let signed = key.sign(MESSAGE);
        let mut fields = Reader::new(&signed);
        let name = fields.read_string().unwrap();
        let mut integers = Reader::new(fields.read_string().unwrap());
        let r = integers.read_string().unwrap();
        let s = integers.read_string().unwrap();
        let encode = |r: &[u8], s: &[u8]| {
            let mut data = Writer::new();
            data.put_string(r).put_string(s);
            let mut blob = Writer::new();
            blob.put_string(name).put_string(&data.into_bytes());
            blob.into_bytes()
        };
        let pad = |integer: &[u8]| [&[0u8][..], integer].concat();
        assert_eq!(host.verify(&encode(r, s), MESSAGE), Ok(()), "{alg:?}");
        for (what, blob) in [("r", encode(&pad(r), s)), ("s", encode(r, &pad(s)))] {
            assert_eq!(host.verify(&blob, MESSAGE), Ok(()), "{alg:?}: {what}");
            assert_eq!(
                host.verify(&blob, b"another session"),
                Err(VerifyError::Invalid),
                "{alg:?}: {what}"
            );
        }
    }
}

#[test]
fn sign_before_bind_is_unbound_and_the_bind_then_takes_effect() {
    let server = Server::new(KeyAlgorithm::EcdsaP256, 2);
    let mut state = fresh();
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, None)),
        unbound()
    );
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, Some(&server.blob()))),
        bound(server.fp(), BoundBy::Hostbound)
    );
    assert_eq!(state.apply_bind(body(&server.bind(0))), Ok(()));
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, None)),
        bound(server.fp(), BoundBy::SessionBind)
    );
}

#[test]
fn a_forwarding_bind_taints_before_anything_else_is_looked_at() {
    let server = Server::new(KeyAlgorithm::Ed25519, 4);
    // A perfectly valid bind, flag set: refused and tainted.
    let mut state = fresh();
    assert_eq!(
        state.apply_bind(body(&server.bind(1))),
        Err(BindRefusal::Forwarding)
    );
    assert!(state.tainted());
    assert!(state.verified_bind().is_none());
    assert_eq!(
        state.bind_attempt(),
        Some(BindOutcome::Refused(BindRefusal::Forwarding))
    );
    // Everything after it answers tainted — a sign, a further bind, even a
    // perfectly good one.
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, Some(&server.blob()))),
        Err(DestinationRefusal::Tainted)
    );
    assert_eq!(resolve(&state, &sshsig()), Err(DestinationRefusal::Tainted));
    assert_eq!(
        state.apply_bind(body(&server.bind(0))),
        Err(BindRefusal::Tainted)
    );
    assert_eq!(BindRefusal::Tainted.reply_code(), reply::FAILURE);
    assert_eq!(
        BindRefusal::Forwarding.reply_code(),
        reply::EXTENSION_FAILURE
    );

    // The flag is judged before the signature: a forged forwarding bind
    // still taints.
    let mut forged = server.bind(1);
    let n = forged.len();
    forged[n - 2] ^= 0x01;
    let mut state = fresh();
    assert_eq!(
        state.apply_bind(body(&forged)),
        Err(BindRefusal::Forwarding)
    );
    assert!(state.tainted());
    // ... and before the host key: a forwarding bind naming a certificate, or
    // an unsupported algorithm, still taints.
    for host in [
        &b"ssh-ed25519-cert-v01@openssh.com"[..],
        b"sk-ssh-ed25519@openssh.com",
    ] {
        let mut blob = (u32::try_from(host.len()).unwrap()).to_be_bytes().to_vec();
        blob.extend_from_slice(host);
        blob.extend_from_slice(&[0, 0, 0, 1, 9]);
        let mut state = fresh();
        assert_eq!(
            state.apply_bind(body(&server.bind_with(&blob, &server.session_id, 1))),
            Err(BindRefusal::Forwarding)
        );
        assert!(state.tainted(), "{host:?}");
    }
    // Any nonzero byte is forwarding, as OpenSSH reads it.
    let mut state = fresh();
    assert_eq!(
        state.apply_bind(body(&server.bind(2))),
        Err(BindRefusal::Forwarding)
    );
    assert!(state.tainted());
    let mut state = fresh();
    assert_eq!(
        state.apply_bind(body(&server.bind(0xFF))),
        Err(BindRefusal::Forwarding)
    );
    assert!(state.tainted());
}

#[test]
fn a_sign_then_a_forwarding_bind_then_a_sign_refuses_only_the_last() {
    let server = Server::new(KeyAlgorithm::Ed25519, 5);
    let mut state = fresh();
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, Some(&server.blob()))),
        bound(server.fp(), BoundBy::Hostbound)
    );
    assert_eq!(
        state.apply_bind(body(&server.bind(1))),
        Err(BindRefusal::Forwarding)
    );
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, Some(&server.blob()))),
        Err(DestinationRefusal::Tainted)
    );
}

#[test]
fn a_malformed_bind_changes_nothing() {
    let server = Server::new(KeyAlgorithm::Ed25519, 6);
    let mut state = fresh();
    let payload = server.bind(0);
    let short = &payload[..payload.len() - 1];
    assert_eq!(
        state.apply_bind(body(short)),
        Err(BindRefusal::Malformed(WireError::Truncated {
            needed: 1,
            remaining: 0
        }))
    );
    assert!(!state.tainted());
    assert!(state.verified_bind().is_none());
    // A malformed FORWARDING bind is malformed first: the flag was never read.
    let fwd = server.bind(1);
    assert_eq!(
        state.apply_bind(body(&fwd[..fwd.len() - 1])),
        Err(BindRefusal::Malformed(WireError::Truncated {
            needed: 1,
            remaining: 0
        }))
    );
    assert!(!state.tainted());
    // The connection is still usable.
    assert_eq!(state.apply_bind(body(&payload)), Ok(()));
}

#[test]
fn the_session_id_bounds_are_openssh_agent_max_sid_len() {
    let server = Server::new(KeyAlgorithm::Ed25519, 7);
    let mut state = fresh();
    assert_eq!(
        state.apply_bind(body(&server.bind_with(&server.blob(), b"", 0))),
        Err(BindRefusal::SessionIdEmpty)
    );
    let long = vec![7u8; MAX_SESSION_ID_LEN + 1];
    assert_eq!(
        state.apply_bind(body(&server.bind_with(&server.blob(), &long, 0))),
        Err(BindRefusal::SessionIdTooLong {
            len: MAX_SESSION_ID_LEN + 1
        })
    );
    // At the cap, with a real signature over it: fine.
    let max = Server {
        key: TestKey::generate(KeyAlgorithm::Ed25519),
        session_id: vec![8u8; MAX_SESSION_ID_LEN],
    };
    assert_eq!(fresh().apply_bind(body(&max.bind(0))), Ok(()));
    assert!(!state.tainted());
}

#[test]
fn host_key_and_signature_refusals_are_typed_and_distinct() {
    let ed = Server::new(KeyAlgorithm::Ed25519, 8);
    let p256 = Server::new(KeyAlgorithm::EcdsaP256, 8);
    // Certificate host key.
    let mut cert = (32u32).to_be_bytes().to_vec();
    cert.extend_from_slice(b"ssh-ed25519-cert-v01@openssh.com");
    cert.extend_from_slice(&[0, 0, 0, 1, 9]);
    assert_eq!(
        fresh().apply_bind(body(&ed.bind_with(&cert, &ed.session_id, 0))),
        Err(BindRefusal::HostKey(HostKeyError::Certificate))
    );
    // Unsupported algorithm.
    let mut dss = (7u32).to_be_bytes().to_vec();
    dss.extend_from_slice(b"ssh-dss");
    dss.extend_from_slice(&[0, 0, 0, 1, 9]);
    assert_eq!(
        fresh().apply_bind(body(&ed.bind_with(&dss, &ed.session_id, 0))),
        Err(BindRefusal::HostKey(HostKeyError::UnsupportedAlgorithm))
    );
    // A signature of another algorithm class than the key: mismatch, not
    // "invalid" — the audit must tell the two apart.
    let sig_p256 = p256.key.sign(&ed.session_id);
    let payload = encode_session_bind(&ed.blob(), &ed.session_id, &sig_p256, 0).bytes;
    assert_eq!(
        fresh().apply_bind(body(&payload)),
        Err(BindRefusal::Signature(VerifyError::AlgorithmMismatch))
    );
    // A signature blob that does not even parse.
    let payload =
        encode_session_bind(&ed.blob(), &ed.session_id, b"\0\0\0\x0bssh-ed25519", 0).bytes;
    assert_eq!(
        fresh().apply_bind(body(&payload)),
        Err(BindRefusal::Signature(VerifyError::MalformedSignature))
    );
    // Right key class, wrong session: the server signed another session id.
    let mut state = fresh();
    assert_eq!(
        state.apply_bind(body(&ed.bind_with(&ed.blob(), &[9u8; 32], 0))),
        Err(BindRefusal::Signature(VerifyError::Invalid))
    );
    // Right session, another server's key of the same class.
    let ed2 = Server::new(KeyAlgorithm::Ed25519, 8);
    assert_eq!(
        state.apply_bind(body(&ed.bind_with(&ed2.blob(), &ed.session_id, 0))),
        Err(BindRefusal::Signature(VerifyError::Invalid))
    );
    assert!(!state.tainted());
    assert!(state.verified_bind().is_none());
    // A refused bind leaves the connection UNBOUND, not poisoned: the next
    // signature is judged as never bound.
    assert_eq!(resolve(&state, &userauth(&ed.session_id, None)), unbound());
    assert_eq!(
        state.bind_attempt(),
        Some(BindOutcome::Refused(BindRefusal::Signature(
            VerifyError::Invalid
        )))
    );
    // Reason strings: the two classes differ.
    assert_eq!(
        BindRefusal::Signature(VerifyError::Invalid).as_str(),
        "bind_signature_invalid"
    );
    assert_eq!(
        BindRefusal::Signature(VerifyError::AlgorithmMismatch).as_str(),
        "bind_signature_unsupported"
    );
    assert_eq!(
        BindRefusal::HostKey(HostKeyError::Certificate).as_str(),
        "hostkey_certificate_unsupported"
    );
}

#[test]
fn a_second_bind_is_refused_identical_or_not_and_does_not_taint() {
    let server = Server::new(KeyAlgorithm::Ed25519, 9);
    let other = Server::new(KeyAlgorithm::EcdsaP384, 10);
    let mut state = fresh();
    assert_eq!(state.apply_bind(body(&server.bind(0))), Ok(()));
    let before = state.clone();
    assert_eq!(
        state.apply_bind(body(&server.bind(0))),
        Err(BindRefusal::AlreadyBound)
    );
    assert_eq!(
        state.apply_bind(body(&other.bind(0))),
        Err(BindRefusal::AlreadyBound)
    );
    assert!(!state.tainted());
    assert_eq!(state.verified_bind(), before.verified_bind());
    assert_eq!(
        state.bind_attempt(),
        Some(BindOutcome::Refused(BindRefusal::AlreadyBound))
    );
    // The first bind still governs.
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, None)),
        bound(server.fp(), BoundBy::SessionBind)
    );
    // And it is judged AFTER the signature: a forged second bind is a
    // signature failure, not "already bound".
    let mut forged = other.bind(0);
    let n = forged.len();
    forged[n - 2] ^= 1;
    assert_eq!(
        state.apply_bind(body(&forged)),
        Err(BindRefusal::Signature(VerifyError::Invalid))
    );
}

#[test]
fn the_bound_session_must_match_and_the_channels_must_agree() {
    let server = Server::new(KeyAlgorithm::Ed25519, 11);
    let other = Server::new(KeyAlgorithm::Ed25519, 12);
    let mut state = fresh();
    assert_eq!(state.apply_bind(body(&server.bind(0))), Ok(()));
    // Another session's blob on this bound connection.
    assert_eq!(
        resolve(&state, &userauth(&other.session_id, None)),
        Err(DestinationRefusal::BindSessionMismatch)
    );
    // Even one bit off in the session id.
    let mut sid = server.session_id.clone();
    sid[0] ^= 1;
    assert_eq!(
        resolve(&state, &userauth(&sid, Some(&server.blob()))),
        Err(DestinationRefusal::BindSessionMismatch)
    );
    // A session id sharing the first sixteen bytes and differing later: the
    // comparison is over every byte, never a prefix or a digest (the tap's
    // 16-hex-char digest idiom is for correlation, not for authorization).
    let mut late = server.session_id.clone();
    late[20] ^= 0x80;
    assert_eq!(
        resolve(&state, &userauth(&late, Some(&server.blob()))),
        Err(DestinationRefusal::BindSessionMismatch)
    );
    // A strict prefix of the bound id (16 of its 32 bytes) and the bound id
    // extended by a byte, both hostbound to the same server so only the
    // length can refuse them: the comparison is whole-id equality.
    assert_eq!(
        resolve(
            &state,
            &userauth(&server.session_id[..16], Some(&server.blob()))
        ),
        Err(DestinationRefusal::BindSessionMismatch)
    );
    let mut extended = server.session_id.clone();
    extended.push(0);
    assert_eq!(
        resolve(&state, &userauth(&extended, Some(&server.blob()))),
        Err(DestinationRefusal::BindSessionMismatch)
    );
    // The right session but a hostbound key naming another server.
    assert_eq!(
        resolve(&state, &userauth(&server.session_id, Some(&other.blob()))),
        Err(DestinationRefusal::DestinationDisagreement)
    );
    // The mismatch is judged before the disagreement.
    assert_eq!(
        resolve(&state, &userauth(&other.session_id, Some(&other.blob()))),
        Err(DestinationRefusal::BindSessionMismatch)
    );
    // Neither refusal taints.
    assert!(!state.tainted());
}

#[test]
fn sshsig_is_refused_on_a_bound_connection_and_fine_on_an_unbound_one() {
    let server = Server::new(KeyAlgorithm::Ed25519, 13);
    let state = fresh();
    assert_eq!(resolve(&state, &sshsig()), unbound());
    let mut state = fresh();
    assert_eq!(state.apply_bind(body(&server.bind(0))), Ok(()));
    assert_eq!(
        resolve(&state, &sshsig()),
        Err(DestinationRefusal::BoundConnectionNonUserauth)
    );
    assert!(!state.tainted());
}

#[test]
fn reason_strings_are_distinct_snake_case() {
    let reasons = [
        BindRefusal::Tainted.as_str(),
        BindRefusal::Malformed(WireError::TrailingBytes(1)).as_str(),
        BindRefusal::Forwarding.as_str(),
        BindRefusal::SessionIdEmpty.as_str(),
        BindRefusal::SessionIdTooLong { len: 129 }.as_str(),
        BindRefusal::HostKey(HostKeyError::Certificate).as_str(),
        BindRefusal::HostKey(HostKeyError::UnsupportedAlgorithm).as_str(),
        BindRefusal::HostKey(HostKeyError::InvalidKey).as_str(),
        BindRefusal::HostKey(HostKeyError::WeakKey).as_str(),
        BindRefusal::Signature(VerifyError::Invalid).as_str(),
        BindRefusal::Signature(VerifyError::MalformedSignature).as_str(),
        BindRefusal::AlreadyBound.as_str(),
        DestinationRefusal::BindSessionMismatch.as_str(),
        DestinationRefusal::DestinationDisagreement.as_str(),
        DestinationRefusal::BoundConnectionNonUserauth.as_str(),
    ];
    let set: std::collections::BTreeSet<&str> = reasons.iter().copied().collect();
    assert_eq!(set.len(), reasons.len());
    for r in reasons {
        assert!(
            r.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "{r}"
        );
    }
    assert_eq!(
        DestinationRefusal::Tainted.as_str(),
        BindRefusal::Tainted.as_str()
    );
    for (by, s) in [
        (BoundBy::Both, "both"),
        (BoundBy::SessionBind, "session_bind"),
        (BoundBy::Hostbound, "hostbound"),
        (BoundBy::None, "none"),
    ] {
        assert_eq!(by.as_str(), s);
    }
}

/// The host-key refusal splits four ways (P3-6): a certificate, an
/// unsupported plain algorithm, a non-canonical key, and a small-order
/// (weak) key — the last a forgery signal that must NOT collapse into
/// "unsupported". `Malformed` and `InvalidKey` share `hostkey_invalid`
/// (both "the bytes are not a canonical key"); `WeakKey` and `Certificate`
/// stand alone. The bind refusal delegates to `HostKeyError::as_str`.
#[test]
fn the_host_key_refusal_reason_splits_four_ways() {
    assert_eq!(
        HostKeyError::Certificate.as_str(),
        "hostkey_certificate_unsupported"
    );
    assert_eq!(
        HostKeyError::UnsupportedAlgorithm.as_str(),
        "unsupported_hostkey_algorithm"
    );
    assert_eq!(HostKeyError::InvalidKey.as_str(), "hostkey_invalid");
    assert_eq!(
        HostKeyError::Malformed(WireError::TrailingBytes(1)).as_str(),
        "hostkey_invalid"
    );
    assert_eq!(HostKeyError::WeakKey.as_str(), "hostkey_weak");
    // The four strings are three distinct values (Malformed/InvalidKey share).
    let all = [
        HostKeyError::Certificate.as_str(),
        HostKeyError::UnsupportedAlgorithm.as_str(),
        HostKeyError::InvalidKey.as_str(),
        HostKeyError::WeakKey.as_str(),
    ];
    assert_eq!(
        all.iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        4
    );
    // The bind refusal delegates: same string through either door.
    for e in [
        HostKeyError::Certificate,
        HostKeyError::UnsupportedAlgorithm,
        HostKeyError::InvalidKey,
        HostKeyError::WeakKey,
        HostKeyError::Malformed(WireError::TrailingBytes(1)),
    ] {
        assert_eq!(BindRefusal::HostKey(e).as_str(), e.as_str());
    }
}

#[test]
fn debug_of_a_raw_bind_redacts_every_unverified_field() {
    let marker = b"PRIVATE-UNVERIFIED-BYTES";
    // These fields are arbitrary client input until apply_bind validates them.
    let bind = encode_session_bind(marker, marker, marker, 0);
    let raw = parse_session_bind(body(&bind.bytes)).unwrap();
    super::assert_debug_redacts(&raw, marker);
}
