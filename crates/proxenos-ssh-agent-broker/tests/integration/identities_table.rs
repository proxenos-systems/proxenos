// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The identities filter's deterministic twin (P3-5): the answer grammar
//! parsed to its last byte with the count judged first, and the filter's
//! partition — covered keys in upstream order, every comment rewritten to
//! the fingerprint, certificates withheld, the advisory posture listing what
//! enforcement would withhold. Every row asserts the typed error or the
//! counts AND the bytes, never the bytes alone; the fixture comments differ
//! from the fingerprints so a filter that leaks a comment cannot pass.

use proxenos_ssh_agent_broker::MAX_FRAME_LEN;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::{FrameDecoder, encode_frame};
use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey};
use proxenos_ssh_agent_broker::identities::{
    Coverage, IdentitiesCounts, IdentitiesError, Identity, MAX_AGENT_IDENTITIES,
    encode_identities_answer, filter, parse_identities_answer,
};
use proxenos_ssh_agent_broker::message::reply;
use proxenos_ssh_agent_broker::wire::{WireError, Writer};

/// Three upstream keys with operator-style comments — none equal to a
/// fingerprint.
struct Upstream {
    blobs: [Vec<u8>; 3],
}

impl Upstream {
    fn new() -> Self {
        Self {
            blobs: [
                TestKey::generate(KeyAlgorithm::Ed25519).public_blob(),
                TestKey::generate(KeyAlgorithm::EcdsaP256).public_blob(),
                TestKey::generate(KeyAlgorithm::Ed25519).public_blob(),
            ],
        }
    }

    const COMMENTS: [&'static [u8]; 3] = [b"record-client", b"/home/op/.ssh/id_b", b"op@laptop"];

    fn identities(&self) -> Vec<Identity<'_>> {
        self.blobs
            .iter()
            .zip(Self::COMMENTS)
            .map(|(blob, comment)| Identity { blob, comment })
            .collect()
    }

    fn fp(&self, i: usize) -> Fingerprint {
        Fingerprint::of_blob(&self.blobs[i])
    }
}

/// The bytes the sandbox must receive for `entries`, built without the
/// module under test: `12 || n || (blob || fp) × n`, framed.
fn expected_answer(entries: &[&[u8]]) -> Vec<u8> {
    let mut body = Writer::new();
    body.put_u32(u32::try_from(entries.len()).unwrap());
    for blob in entries {
        body.put_string(blob);
        body.put_string(Fingerprint::of_blob(blob).as_str().as_bytes());
    }
    encode_frame(reply::IDENTITIES_ANSWER, &body.into_bytes()).unwrap()
}

/// An `IDENTITIES_ANSWER` payload (after the type byte) with the given
/// count word and pairs — the count is free so rows can lie with it.
fn answer_payload(count: u32, pairs: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut w = Writer::new();
    w.put_u32(count);
    for (blob, comment) in pairs {
        w.put_string(blob);
        w.put_string(comment);
    }
    w.into_bytes()
}

fn counts(
    listed: u32,
    withheld: u32,
    withheld_certificates: u32,
    would_withhold: u32,
) -> IdentitiesCounts {
    IdentitiesCounts {
        listed,
        withheld,
        withheld_certificates,
        would_withhold,
    }
}

fn enforcing(keys: &[Fingerprint]) -> Coverage<'_> {
    Coverage {
        keys,
        advisory: false,
    }
}

fn advisory(keys: &[Fingerprint]) -> Coverage<'_> {
    Coverage {
        keys,
        advisory: true,
    }
}

#[test]
fn the_answer_grammar_parses_zero_one_and_three_pairs() {
    let up = Upstream::new();
    assert_eq!(parse_identities_answer(&answer_payload(0, &[])), Ok(vec![]));
    let one = answer_payload(1, &[(&up.blobs[0], b"record-client")]);
    assert_eq!(
        parse_identities_answer(&one),
        Ok(vec![Identity {
            blob: &up.blobs[0],
            comment: b"record-client",
        }])
    );
    let pairs: Vec<(&[u8], &[u8])> = up
        .blobs
        .iter()
        .zip(Upstream::COMMENTS)
        .map(|(b, c)| (b.as_slice(), c))
        .collect();
    let three = answer_payload(3, &pairs);
    assert_eq!(parse_identities_answer(&three), Ok(up.identities()));
}

#[test]
fn the_cap_is_judged_from_the_count_word_before_any_pair_is_read() {
    // 2048 pairs are accepted (the cap is inclusive, as OpenSSH's `>` is).
    let blob = TestKey::generate(KeyAlgorithm::Ed25519).public_blob();
    let pairs: Vec<(&[u8], &[u8])> = (0..MAX_AGENT_IDENTITIES)
        .map(|_| (blob.as_slice(), &b"c"[..]))
        .collect();
    let full = answer_payload(MAX_AGENT_IDENTITIES, &pairs);
    assert_eq!(parse_identities_answer(&full).map(|v| v.len()), Ok(2048));
    // A BARE count word of 2049 — nothing behind it. The reason is the cap,
    // not truncation: the count decides before anything is read.
    assert_eq!(
        parse_identities_answer(&answer_payload(2049, &[])),
        Err(IdentitiesError::TooManyIdentities { n: 2049 })
    );
    assert_eq!(
        parse_identities_answer(&answer_payload(u32::MAX, &[])),
        Err(IdentitiesError::TooManyIdentities { n: u32::MAX })
    );
    // A bare count word WITHIN the cap and nothing behind it is truncation.
    assert_eq!(
        parse_identities_answer(&answer_payload(1, &[])),
        Err(IdentitiesError::Wire(WireError::Truncated {
            needed: 4,
            remaining: 0,
        }))
    );
    // No count word at all.
    assert_eq!(
        parse_identities_answer(&[]),
        Err(IdentitiesError::Wire(WireError::Truncated {
            needed: 4,
            remaining: 0,
        }))
    );
}

#[test]
fn trailing_bytes_and_a_short_pair_are_refused_typed() {
    let up = Upstream::new();
    let mut trailing = answer_payload(1, &[(&up.blobs[0], b"c")]);
    trailing.push(0);
    assert_eq!(
        parse_identities_answer(&trailing),
        Err(IdentitiesError::Wire(WireError::TrailingBytes(1)))
    );
    // A count of 2 over one pair: the second blob's length word is missing.
    let short = answer_payload(2, &[(&up.blobs[0], b"c")]);
    assert_eq!(
        parse_identities_answer(&short),
        Err(IdentitiesError::Wire(WireError::Truncated {
            needed: 4,
            remaining: 0,
        }))
    );
    // A comment announcing more than remains.
    let mut overrun = answer_payload(1, &[(&up.blobs[0], b"")]);
    let at = overrun.len() - 4;
    overrun[at..].copy_from_slice(&9u32.to_be_bytes());
    assert_eq!(
        parse_identities_answer(&overrun),
        Err(IdentitiesError::Wire(WireError::StringOverrun {
            len: 9,
            remaining: 0,
        }))
    );
}

#[test]
fn comments_are_arbitrary_bytes_on_the_way_in() {
    let up = Upstream::new();
    for comment in [&b""[..], b"\xff\xfe not utf-8", b"nul\0inside"] {
        let payload = answer_payload(1, &[(&up.blobs[0], comment)]);
        let parsed = parse_identities_answer(&payload).expect("tolerated");
        assert_eq!(parsed[0].comment, comment);
        // …and never on the way out.
        let keys = [up.fp(0)];
        let out = filter(&parsed, &enforcing(&keys)).unwrap();
        assert_eq!(out.frame, expected_answer(&[&up.blobs[0]]));
    }
}

#[test]
fn one_covered_key_of_three_is_listed_with_its_fingerprint_as_comment() {
    let up = Upstream::new();
    let keys = [up.fp(1)];
    let out = filter(&up.identities(), &enforcing(&keys)).unwrap();
    assert_eq!(out.frame, expected_answer(&[&up.blobs[1]]));
    assert_eq!(out.counts, counts(1, 2, 0, 0));
    // The frame is one well-formed IDENTITIES_ANSWER whose only comment IS
    // the fingerprint — the upstream's comment never crosses.
    let mut dec = FrameDecoder::new();
    dec.push(&out.frame).unwrap();
    let frame = dec.next_frame().unwrap().expect("one frame");
    assert_eq!(frame.kind(), reply::IDENTITIES_ANSWER);
    let listed = parse_identities_answer(frame.payload()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].blob, &up.blobs[1][..]);
    assert_eq!(listed[0].comment, up.fp(1).as_str().as_bytes());
    assert_ne!(listed[0].comment, Upstream::COMMENTS[1]);
    assert!(dec.next_frame().unwrap().is_none());
}

#[test]
fn upstream_order_is_preserved_whatever_the_coverage_order() {
    let up = Upstream::new();
    let keys = [up.fp(2), up.fp(0)];
    let out = filter(&up.identities(), &enforcing(&keys)).unwrap();
    assert_eq!(out.frame, expected_answer(&[&up.blobs[0], &up.blobs[2]]));
    assert_eq!(out.counts, counts(2, 1, 0, 0));
}

#[test]
fn no_coverage_lists_nothing_and_a_locked_upstream_stays_empty() {
    let up = Upstream::new();
    let out = filter(&up.identities(), &enforcing(&[])).unwrap();
    assert_eq!(out.frame, expected_answer(&[]));
    assert_eq!(out.frame, [0, 0, 0, 5, 12, 0, 0, 0, 0]);
    assert_eq!(out.counts, counts(0, 3, 0, 0));
    // A locked agent answers `12 || 0`; so does the filter, with nothing to
    // count — the daemon's health line tells the two apart, not the counts.
    let empty = answer_payload(0, &[]);
    let locked = parse_identities_answer(&empty).unwrap();
    let keys = [up.fp(0), up.fp(1)];
    let out = filter(&locked, &enforcing(&keys)).unwrap();
    assert_eq!(out.frame, [0, 0, 0, 5, 12, 0, 0, 0, 0]);
    assert_eq!(out.counts, counts(0, 0, 0, 0));
    // And under advisory, the same empty answer.
    let out = filter(&locked, &advisory(&keys)).unwrap();
    assert_eq!(out.counts, counts(0, 0, 0, 0));
}

#[test]
fn a_certificate_is_withheld_and_counted_in_both_postures() {
    let up = Upstream::new();
    let mut cert = Writer::new();
    cert.put_string(b"ssh-ed25519-cert-v01@openssh.com");
    cert.put_string(&[9u8; 32]);
    cert.put_raw(&up.blobs[0]);
    let cert = cert.into_bytes();
    let list = [
        Identity {
            blob: &up.blobs[0],
            comment: b"plain",
        },
        Identity {
            blob: &cert,
            comment: b"the cert",
        },
    ];
    assert!(list[1].is_certificate());
    assert!(!list[0].is_certificate());
    // Even a grant naming the certificate blob's own hash does not list it.
    let keys = [up.fp(0), Fingerprint::of_blob(&cert)];
    let out = filter(&list, &enforcing(&keys)).unwrap();
    assert_eq!(out.frame, expected_answer(&[&up.blobs[0]]));
    assert_eq!(out.counts, counts(1, 0, 1, 0));
    let out = filter(&list, &advisory(&keys)).unwrap();
    assert_eq!(out.frame, expected_answer(&[&up.blobs[0]]));
    assert_eq!(out.counts, counts(1, 0, 1, 0));
    // A blob whose name does not parse is not a certificate.
    assert!(
        !Identity {
            blob: &[0, 0, 0, 9],
            comment: b"",
        }
        .is_certificate()
    );
}

#[test]
fn duplicate_blobs_are_kept_independently() {
    let up = Upstream::new();
    let list = [
        Identity {
            blob: &up.blobs[0],
            comment: b"first",
        },
        Identity {
            blob: &up.blobs[0],
            comment: b"second",
        },
    ];
    let keys = [up.fp(0)];
    let out = filter(&list, &enforcing(&keys)).unwrap();
    assert_eq!(out.frame, expected_answer(&[&up.blobs[0], &up.blobs[0]]));
    assert_eq!(out.counts, counts(2, 0, 0, 0));
}

#[test]
fn advisory_lists_every_plain_key_and_counts_what_enforcement_would_withhold() {
    let up = Upstream::new();
    let keys = [up.fp(1)];
    let out = filter(&up.identities(), &advisory(&keys)).unwrap();
    assert_eq!(
        out.frame,
        expected_answer(&[&up.blobs[0], &up.blobs[1], &up.blobs[2]])
    );
    assert_eq!(out.counts, counts(3, 0, 0, 2));
    // Comments are rewritten under advisory too.
    let listed = parse_identities_answer(&out.frame[5..]).unwrap();
    for (id, i) in listed.iter().zip(0..) {
        assert_eq!(id.comment, up.fp(i).as_str().as_bytes());
    }
    // With full coverage the two postures agree and nothing would be withheld.
    let all = [up.fp(0), up.fp(1), up.fp(2)];
    assert_eq!(
        filter(&up.identities(), &advisory(&all)).unwrap(),
        filter(&up.identities(), &enforcing(&all)).unwrap()
    );
    assert_eq!(
        filter(&up.identities(), &advisory(&all)).unwrap().counts,
        counts(3, 0, 0, 0)
    );
}

#[test]
fn an_in_ceiling_upstream_answer_can_re_encode_over_the_ceiling() {
    // 2048 P-256-shaped blobs (104 bytes each) with empty comments: the
    // upstream answer is under the ceiling, the rewrite (a 50-byte fingerprint
    // per pair) is not — a legitimate operator state, refused typed.
    let mut blob = Writer::new();
    blob.put_string(b"ecdsa-sha2-nistp256");
    blob.put_string(b"nistp256");
    blob.put_string(&[0x04; 65]);
    let blob = blob.into_bytes();
    let blobs: Vec<Vec<u8>> = (0..2048u32)
        .map(|i| {
            let mut b = blob.clone();
            let n = b.len();
            b[n - 4..].copy_from_slice(&i.to_be_bytes());
            b
        })
        .collect();
    let list: Vec<Identity<'_>> = blobs
        .iter()
        .map(|b| Identity {
            blob: b,
            comment: b"",
        })
        .collect();
    let inbound = encode_identities_answer(&list).expect("arrives in one frame");
    assert!(inbound.len() <= MAX_FRAME_LEN + 4, "{}", inbound.len());
    let mut dec = FrameDecoder::new();
    dec.push(&inbound).unwrap();
    let frame = dec.next_frame().unwrap().expect("one frame");
    let parsed = parse_identities_answer(frame.payload()).expect("parses");
    assert_eq!(parsed.len(), 2048);
    let all: Vec<Fingerprint> = blobs.iter().map(|b| Fingerprint::of_blob(b)).collect();
    assert_eq!(
        filter(&parsed, &enforcing(&all)),
        Err(IdentitiesError::AnswerOverCeiling)
    );
    assert_eq!(
        filter(&parsed, &advisory(&[])),
        Err(IdentitiesError::AnswerOverCeiling)
    );
}

#[test]
fn an_answer_the_ceiling_cannot_carry_is_refused_typed_never_a_panic() {
    // Three covered 100 KiB blobs re-encode past 256 KiB.
    let big: Vec<Vec<u8>> = (0..3u8).map(|i| vec![i; 100 * 1024]).collect();
    let list: Vec<Identity<'_>> = big
        .iter()
        .map(|b| Identity {
            blob: b,
            comment: b"",
        })
        .collect();
    let keys: Vec<Fingerprint> = big.iter().map(|b| Fingerprint::of_blob(b)).collect();
    assert_eq!(
        filter(&list, &enforcing(&keys)),
        Err(IdentitiesError::AnswerOverCeiling)
    );
    assert_eq!(
        encode_identities_answer(&list),
        Err(IdentitiesError::AnswerOverCeiling)
    );
    // One blob under the ceiling encodes; exactly at the ceiling too.
    let fits = vec![7u8; MAX_FRAME_LEN - 1 - 4 - 4 - 4 - 50];
    let one = [Identity {
        blob: &fits,
        comment: &[b'x'; 50],
    }];
    let frame = encode_identities_answer(&one).expect("fits exactly");
    assert_eq!(frame.len(), 4 + MAX_FRAME_LEN);
}
