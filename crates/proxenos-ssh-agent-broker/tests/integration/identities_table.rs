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
    ApprovalKeys, ApprovalPointer, Coverage, IdentitiesCounts, IdentitiesError, Identity,
    MAX_AGENT_IDENTITIES, encode_identities_answer, filter, parse_identities_answer,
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
        approval: None,
    }
}

fn advisory(keys: &[Fingerprint]) -> Coverage<'_> {
    Coverage {
        keys,
        advisory: true,
        approval: None,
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

// ============================================================
// gortyn/6.2 P6-7: the approval pointer on a human-in-loop key's comment.
// Inert in production until 6.4c fills `Coverage::approval`; these rows
// drive the hook directly.
// ============================================================

/// G7's two final texts, spelled out here rather than read from the crate,
/// so a drifted constant cannot pass by agreeing with itself.
const ASKABLE: &str =
    "proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal";
const UNAVAILABLE: &str =
    "proxenos: some uses may not be available to this sandbox; why: /run/proxenos/agent-refusal";

fn with_approval<'a>(
    standing: &'a [Fingerprint],
    human_in_loop: &'a [Fingerprint],
    pointer: ApprovalPointer,
    advisory: bool,
) -> Coverage<'a> {
    Coverage {
        keys: standing,
        advisory,
        approval: Some(ApprovalKeys {
            keys: human_in_loop,
            pointer,
        }),
    }
}

/// The frame the sandbox must receive for `entries` of `(blob, comment)`,
/// built without the module under test.
fn expected_with_comments(entries: &[(&[u8], String)]) -> Vec<u8> {
    let mut body = Writer::new();
    body.put_u32(u32::try_from(entries.len()).unwrap());
    for (blob, comment) in entries {
        body.put_string(blob);
        body.put_string(comment.as_bytes());
    }
    encode_frame(reply::IDENTITIES_ANSWER, &body.into_bytes()).unwrap()
}

/// P6-7's identities table over posture × pointer × coverage. Key 0 is
/// standing-only, key 1 allowance-only, key 2 BOTH — mixed coverage, and
/// equally the FULLY shadowed allowance (R2-Q11: a standing record covering
/// every operation the allowance does; the hint still shows, since the
/// comment claims a possibility about the KEY). At an enforcing posture the
/// human-in-loop keys (1 and 2) carry `<fingerprint> <pointer>` — the
/// askable text exactly where the sandbox can ask — and the standing-only
/// key `Unavailable`'s text; at `off`/`audit` (advisory) every key carries
/// `Unavailable`'s text, never the askable one (`future/0214`: the local
/// door's keys all point at the notice; the operator's Q5 ruling,
/// 2026-11-04). No upstream comment byte ever reaches the answer. Splices:
/// the askable pointer at advisory, or dropping either decoration, each turn
/// this red.
///
/// gortyn/6.4c: 6.2 pinned the enforcing answer in UPSTREAM order while the
/// order was still P6-22's to decide; it is now the three tiers — standing
/// only (0), mixed (2), allowance only (1) — and upstream order at advisory
/// (`the_listing_runs_in_three_tiers_only_at_enforcement` pins the order
/// itself).
#[test]
fn the_approval_pointer_decorates_human_in_loop_keys_only_where_the_posture_enforces() {
    let up = Upstream::new();
    let standing = vec![up.fp(0), up.fp(2)];
    let human_in_loop = vec![up.fp(1), up.fp(2)];
    for pointer in [ApprovalPointer::Askable, ApprovalPointer::Unavailable] {
        let text = match pointer {
            ApprovalPointer::Askable => ASKABLE,
            ApprovalPointer::Unavailable => UNAVAILABLE,
        };
        for advisory in [false, true] {
            let coverage = with_approval(&standing, &human_in_loop, pointer, advisory);
            let got = filter(&up.identities(), &coverage).unwrap();
            let comment = |i: usize, decorated: bool| {
                if decorated {
                    format!("{} {text}", up.fp(i))
                } else {
                    format!("{} {UNAVAILABLE}", up.fp(i))
                }
            };
            let enforcing = !advisory;
            let want = if enforcing {
                expected_with_comments(&[
                    (&up.blobs[0], comment(0, false)),
                    (&up.blobs[2], comment(2, true)),
                    (&up.blobs[1], comment(1, true)),
                ])
            } else {
                expected_with_comments(&[
                    (&up.blobs[0], comment(0, false)),
                    (&up.blobs[1], comment(1, false)),
                    (&up.blobs[2], comment(2, false)),
                ])
            };
            assert_eq!(got.frame, want, "{pointer:?}, advisory {advisory}");
            assert_eq!(
                got.counts,
                counts(3, 0, 0, 0),
                "{pointer:?}, advisory {advisory}"
            );
            for leaked in Upstream::COMMENTS {
                assert!(
                    !got.frame.windows(leaked.len()).any(|w| w == leaked),
                    "an upstream comment leaked: {pointer:?}, advisory {advisory}"
                );
            }
        }
    }
}

/// gortyn/6.4c (P6-22, Q13): with the hook at an enforcing posture the
/// listing runs in three tiers — keys only standing records cover, then keys
/// both cover, then keys only allowances cover — upstream order WITHIN a
/// tier (a stable order). Q13's case: key A (standing for `sshsig`, an
/// allowance for `userauth`: mixed) listed upstream FIRST, key B (standing
/// only) second — B is listed first. At advisory, and with no hook, the
/// upstream order stands; the reorder moves no count. Splices: the sort
/// unstable within a tier, applied at advisory, or dropped — each red.
#[test]
fn the_listing_runs_in_three_tiers_only_at_enforcement() {
    let keys: Vec<Vec<u8>> = (0..6u8)
        .map(|seed| TestKey::from_seed(KeyAlgorithm::Ed25519, [seed + 1; 32]).public_blob())
        .collect();
    let fp = |i: usize| Fingerprint::of_blob(&keys[i]);
    let identities: Vec<Identity<'_>> = keys
        .iter()
        .map(|blob| Identity {
            blob,
            comment: b"operator label",
        })
        .collect();
    // Upstream order 0..6: 0 mixed, 1 standing, 2 allowance, 3 standing,
    // 4 mixed, 5 allowance.
    let standing = vec![fp(0), fp(1), fp(3), fp(4)];
    let human_in_loop = vec![fp(0), fp(2), fp(4), fp(5)];
    let order = |coverage: &Coverage<'_>| -> Vec<Fingerprint> {
        let out = filter(&identities, coverage).unwrap();
        parse_identities_answer(&out.frame[5..])
            .unwrap()
            .iter()
            .map(|id| Fingerprint::of_blob(id.blob))
            .collect()
    };
    let on = with_approval(&standing, &human_in_loop, ApprovalPointer::Askable, false);
    assert_eq!(
        order(&on),
        [fp(1), fp(3), fp(0), fp(4), fp(2), fp(5)],
        "standing only, then mixed, then allowance only — upstream order within each"
    );
    assert_eq!(
        filter(&identities, &on).unwrap().counts,
        counts(6, 0, 0, 0),
        "the order moves no count"
    );
    let audit = with_approval(&standing, &human_in_loop, ApprovalPointer::Askable, true);
    assert_eq!(
        order(&audit),
        (0..6).map(fp).collect::<Vec<_>>(),
        "advisory: the upstream order"
    );
    let no_hook = enforcing(&standing);
    assert_eq!(
        order(&no_hook),
        [fp(0), fp(1), fp(3), fp(4)],
        "no hook (the tenant, the forwarding door): upstream order"
    );
    // Q13's case, exactly: A mixed and listed first upstream, B standing.
    let (a, b) = (fp(0), fp(1));
    let q13 = [identities[0], identities[1]];
    let out = filter(
        &q13,
        &with_approval(
            &[a.clone(), b.clone()],
            std::slice::from_ref(&a),
            ApprovalPointer::Unavailable,
            false,
        ),
    )
    .unwrap();
    let listed: Vec<Fingerprint> = parse_identities_answer(&out.frame[5..])
        .unwrap()
        .iter()
        .map(|id| Fingerprint::of_blob(id.blob))
        .collect();
    assert_eq!(listed, [b, a], "Q13: B (standing only) before A (mixed)");
}

/// A key no record covers is still withheld at enforcement with the hook
/// present, and the hook with an EMPTY set lists exactly what no hook lists,
/// in the same order with the same counts. Only the comment differs: the
/// hook marks the local door, whose listed keys carry `Unavailable`'s
/// notice pointer (`future/0214`, the operator's Q5 ruling, 2026-11-04);
/// without it (the tenant, the forwarding door) the plain fingerprint.
#[test]
fn the_approval_hook_changes_nothing_for_keys_it_does_not_name() {
    let up = Upstream::new();
    let standing = vec![up.fp(0)];
    let hooked = with_approval(&standing, &[], ApprovalPointer::Askable, false);
    let plain = enforcing(&standing);
    let a = filter(&up.identities(), &hooked).unwrap();
    let b = filter(&up.identities(), &plain).unwrap();
    assert_eq!(a.counts, b.counts);
    assert_eq!(b.frame, expected_answer(&[&up.blobs[0]]));
    assert_eq!(
        a.frame,
        expected_with_comments(&[(&up.blobs[0], format!("{} {UNAVAILABLE}", up.fp(0)))])
    );
    assert_eq!(a.counts, counts(1, 2, 0, 0));
}

/// The one mapping from a sandbox's two facts to its pointer: askable iff
/// the axis is `prompt` AND a factor is enrolled (O6); and the texts are
/// G7's, byte for byte.
#[test]
fn the_pointer_is_askable_only_with_the_prompt_axis_and_an_enrolled_factor() {
    for (axis_prompt, factor_enrolled, want) in [
        (true, true, ApprovalPointer::Askable),
        (true, false, ApprovalPointer::Unavailable),
        (false, true, ApprovalPointer::Unavailable),
        (false, false, ApprovalPointer::Unavailable),
    ] {
        assert_eq!(
            ApprovalPointer::for_sandbox(axis_prompt, factor_enrolled),
            want,
            "axis prompt {axis_prompt}, factor {factor_enrolled}"
        );
    }
    assert_eq!(ApprovalPointer::Askable.text(), ASKABLE);
    assert_eq!(ApprovalPointer::Unavailable.text(), UNAVAILABLE);
}

/// P6-22's second read, through the same hook: a sign request naming a
/// key only a human-in-loop record covers passes the pure core's
/// pre-check to the verdict (`Step::Sign`) — where "this sandbox may not
/// ask" is decided and refused `prompt_unavailable` — instead of being
/// refused `key_not_covered` here. A key no record covers still is.
#[test]
fn a_key_only_an_allowance_covers_reaches_the_verdict_not_key_not_covered() {
    use proxenos_ssh_agent_broker::connection::{Connection, Outcome, Step};
    use proxenos_ssh_agent_broker::generators::{UserauthSpec, encode_sign_request};
    use proxenos_ssh_agent_broker::message::kind;

    let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [0x62; 32]);
    let blob = key.public_blob();
    let fp = Fingerprint::of_blob(&blob);
    let data = UserauthSpec {
        session_id: vec![0x11; 32],
        user: "git".to_owned(),
        hostbound: false,
    }
    .encode(&blob, "ssh-ed25519", &[])
    .bytes;
    let frame = encode_frame(
        kind::SIGN_REQUEST,
        &encode_sign_request(&blob, &data, 0).bytes,
    )
    .unwrap();
    for (human_in_loop, reaches_verdict) in [(vec![fp.clone()], true), (vec![], false)] {
        let coverage = with_approval(&[], &human_in_loop, ApprovalPointer::Unavailable, false);
        let mut conn = Connection::new();
        conn.push(&frame).unwrap();
        match conn.next(&coverage).unwrap().expect("one frame, one step") {
            Step::Sign(pending) => {
                assert!(reaches_verdict, "an uncovered key reached the verdict");
                assert!(pending.context().key_covered);
                drop(pending.deny(proxenos_grants::DenyReason::PromptUnavailable));
            }
            Step::Reply { record, .. } => {
                assert!(!reaches_verdict, "refused before the verdict: {record:?}");
                assert_eq!(
                    record.outcome,
                    Outcome::Refused {
                        reason: "key_not_covered",
                        detail: None
                    }
                );
            }
            Step::Identities(_) => panic!("a sign request is not an identities request"),
        }
    }
}

/// `future/0214` (pin 16): only the LOCAL door's listing gains the notice
/// pointer. With no hook — the `proxenos/ssh-agent/1` tenant and the forwarding
/// door, neither of which writes a notice — every listed key's comment is its
/// plain fingerprint at an enforcing AND an advisory posture, byte-identical
/// to before. A splice that decorates on `None` turns this red.
#[test]
fn without_the_hook_every_comment_stays_the_plain_fingerprint() {
    let up = Upstream::new();
    let standing = vec![up.fp(0), up.fp(2)];
    let on = filter(&up.identities(), &enforcing(&standing)).unwrap();
    assert_eq!(on.frame, expected_answer(&[&up.blobs[0], &up.blobs[2]]));
    let off = filter(&up.identities(), &advisory(&standing)).unwrap();
    assert_eq!(
        off.frame,
        expected_answer(&[&up.blobs[0], &up.blobs[1], &up.blobs[2]])
    );
    for frame in [&on.frame, &off.frame] {
        assert!(
            !frame.windows(b"proxenos:".len()).any(|w| w == b"proxenos:"),
            "a pointer on a hookless listing"
        );
    }
}
