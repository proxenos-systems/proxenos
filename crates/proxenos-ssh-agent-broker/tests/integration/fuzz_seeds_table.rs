// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The committed cargo-fuzz seed corpus (`fuzz/corpus/<target>/`, P3-8) is
//! derived from the recorded vectors, so this table re-derives it: every
//! recorded frame, `SIGN_REQUEST` payload and client→agent connection stream
//! must be present as a seed under the extractor's name with the bytes the
//! recording carries (a re-recording without a re-extraction fails here), and
//! every committed seed must drive the way its fuzz target's raw half drives
//! it. The framing rows also call its shared raw/structured checks directly. The corpus grows append-only — a minimized finding lands beside the
//! recorded seeds with a twin case — so the expected set is a SUBSET of what
//! is committed, and the "drives clean" rows run over everything committed.
//!
//! The `session_bind` rows mirror the fuzz target's raw half exactly: a
//! healthy fake holding the seeded pool, a script ALLOWING every sign, and
//! two covered sets — the pool ∪ the recorded user key (a recorded sign
//! reaches the fake, which lacks the key and refuses: the forward and relay
//! arms run on every seed) and the pool only (the same sign refuses
//! `key_not_covered` before any verdict and the fake sees no type 13). The
//! forwarded channel's seed (`ssh-A-forwarded` connection 3) must record
//! `bind_forwarding` then only `tainted` FAILUREs under both; every other
//! stream's bind must verify.

use std::collections::BTreeMap;
use std::path::PathBuf;

use proxenos_ssh_agent_broker::connection::Outcome;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{
    FakeUpstream, Rig, ScriptedVerdict, assert_invariants, encode_tbs, pool_keys,
};
use proxenos_ssh_agent_broker::message::{extension_failure, failure, kind, success};
use proxenos_ssh_agent_broker::session_bind::BindOutcome;
use proxenos_ssh_agent_broker::tbs::{parse_sign_request, parse_tbs};

use crate::vectors::{Leg, legs};

fn corpus_dir(target: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("fuzz/corpus/{target}"))
}

/// Every committed seed of one target, by file name.
fn committed(target: &str) -> BTreeMap<String, Vec<u8>> {
    let dir = corpus_dir(target);
    let seeds: BTreeMap<String, Vec<u8>> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("dir entry"))
        .filter(|e| e.file_type().expect("file type").is_file())
        .map(|e| {
            let name = e.file_name().to_str().expect("utf-8 seed name").to_owned();
            (name, std::fs::read(e.path()).expect("readable seed"))
        })
        .collect();
    assert!(!seeds.is_empty(), "{}: no seeds committed", dir.display());
    seeds
}

/// The extractor's framing seeds: every recorded frame, both directions,
/// de-duplicated by content, named after its first occurrence.
fn expected_framing(legs: &[Leg]) -> BTreeMap<String, Vec<u8>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = BTreeMap::new();
    for leg in legs {
        for f in &leg.frames {
            if seen.insert(f.bytes.clone()) {
                let dir = if f.client_to_agent { "c2a" } else { "a2c" };
                out.insert(
                    format!("{}.c{}.s{}.{dir}.t{}", leg.name, f.conn, f.seq, f.kind),
                    f.bytes.clone(),
                );
            }
        }
    }
    out
}

/// The extractor's tbs seeds: every recorded `SIGN_REQUEST` payload.
fn expected_tbs(legs: &[Leg]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for leg in legs {
        for f in &leg.frames {
            if f.client_to_agent && f.kind == kind::SIGN_REQUEST {
                out.insert(
                    format!("{}.c{}.s{}", leg.name, f.conn, f.seq),
                    f.bytes[5..].to_vec(),
                );
            }
        }
    }
    out
}

/// One expected session_bind seed: a connection's client stream and what the
/// recording says about it.
struct Stream {
    name: String,
    bytes: Vec<u8>,
    /// The header's host-key fingerprint, when the leg had a host key.
    host_key_fp: Option<Fingerprint>,
    /// Whether the connection's first client frame is a bind at all.
    starts_with_bind: bool,
}

/// The extractor's session_bind seeds: every client→agent connection stream
/// with at least one frame (the client's empty probe is not a seed).
fn expected_session_bind(legs: &[Leg]) -> Vec<Stream> {
    let mut out = Vec::new();
    for leg in legs {
        let host_key_fp = leg.header["host_key_fp"]
            .as_str()
            .filter(|s| s.starts_with("SHA256:"))
            .map(|s| Fingerprint::parse(s).expect("the header's host fp is grant-shaped"));
        let mut per_conn: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        let mut first_kind: BTreeMap<u64, u8> = BTreeMap::new();
        for f in leg.frames.iter().filter(|f| f.client_to_agent) {
            per_conn
                .entry(f.conn)
                .or_default()
                .extend_from_slice(&f.bytes);
            first_kind.entry(f.conn).or_insert(f.kind);
        }
        for (conn, bytes) in per_conn {
            out.push(Stream {
                name: format!("{}.c{conn}", leg.name),
                bytes,
                host_key_fp: host_key_fp.clone(),
                starts_with_bind: first_kind[&conn] == kind::EXTENSION,
            });
        }
    }
    out
}

/// The recorded user key's fingerprint, the same in every leg.
fn recorded_user_fp(legs: &[Leg]) -> Fingerprint {
    let mut fps: Vec<&str> = legs
        .iter()
        .map(|l| l.header["user_key_fp"].as_str().expect("user_key_fp"))
        .collect();
    fps.dedup();
    assert_eq!(fps.len(), 1, "one recorded user key across the legs");
    Fingerprint::parse(fps[0]).expect("grant-shaped")
}

/// The fuzz target's raw half, exactly: the pool fake, every sign allowed,
/// the pool covered — plus the recorded user key when `cover_recorded`.
fn drive_as_the_raw_half(
    bytes: &[u8],
    user_fp: &Fingerprint,
    cover_recorded: bool,
) -> (Rig, Vec<Record>) {
    let mut covered: Vec<Fingerprint> = pool_keys()
        .iter()
        .map(|k| Fingerprint::of_blob(&k.public_blob()))
        .collect();
    if cover_recorded {
        covered.push(user_fp.clone());
    }
    let allows = std::iter::repeat_n(ScriptedVerdict::Allow, bytes.len() / 5 + 1);
    let mut rig = Rig::new(FakeUpstream::new(pool_keys()), covered).with_script(allows);
    let records = rig.drive(bytes);
    (rig, records)
}

/// How many type-13s the fake logged.
fn fake_signs(rig: &Rig) -> usize {
    rig.fake()
        .seen()
        .iter()
        .filter(|&&t| t == kind::SIGN_REQUEST)
        .count()
}

use proxenos_ssh_agent_broker::connection::Record;

#[test]
fn every_recorded_frame_is_a_committed_framing_seed() {
    let committed = committed("framing");
    let expected = expected_framing(&legs());
    assert!(!expected.is_empty());
    for (name, bytes) in &expected {
        assert_eq!(
            committed.get(name),
            Some(bytes),
            "framing seed {name} missing or stale — re-extract the corpus"
        );
    }
}

#[test]
fn every_recorded_sign_request_is_a_committed_tbs_seed_and_parses() {
    let committed = committed("tbs");
    let expected = expected_tbs(&legs());
    assert_eq!(expected.len(), 11, "the eleven recorded SIGN_REQUESTs");
    for (name, bytes) in &expected {
        assert_eq!(
            committed.get(name),
            Some(bytes),
            "tbs seed {name} missing or stale — re-extract the corpus"
        );
        // A recorded request splits, parses and is canonical.
        let request = parse_sign_request(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let tbs = parse_tbs(&request).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(encode_tbs(&tbs, request.key_blob), request.data, "{name}");
    }
    // Everything committed — a minimized finding included — splits or
    // refuses without a panic.
    for (name, bytes) in &committed {
        if let Ok(request) = parse_sign_request(bytes) {
            let _ = parse_tbs(&request)
                .map(|tbs| assert_eq!(encode_tbs(&tbs, request.key_blob), request.data, "{name}"));
        }
    }
}

#[test]
fn every_client_stream_is_a_committed_session_bind_seed() {
    let committed = committed("session_bind");
    let expected = expected_session_bind(&legs());
    assert_eq!(expected.len(), 11, "eleven non-empty client streams");
    for s in &expected {
        assert_eq!(
            committed.get(&s.name),
            Some(&s.bytes),
            "session_bind seed {} missing or stale — re-extract the corpus",
            s.name
        );
    }
}

#[test]
fn the_forwarded_channel_seed_taints_and_every_other_seed_binds_or_never_binds() {
    let legs = legs();
    let user_fp = recorded_user_fp(&legs);
    let mut forwarded = Vec::new();
    let streams = expected_session_bind(&legs);
    for (s, cover_recorded) in streams.iter().flat_map(|s| [(s, true), (s, false)]) {
        let (rig, records) = drive_as_the_raw_half(&s.bytes, &user_fp, cover_recorded);
        assert_invariants(&records, &rig);
        let first_forwarding = matches!(
            records.first().map(|r| &r.outcome),
            Some(Outcome::Refused {
                reason: "bind_forwarding",
                ..
            })
        );
        if first_forwarding {
            if cover_recorded {
                forwarded.push(s.name.clone());
            }
            // 28 to the forwarding bind, then FAILURE + `tainted` to everything.
            assert_eq!(rig.sent[0], extension_failure(), "{}", s.name);
            assert!(
                records.len() > 1,
                "{}: the forwarded channel carries more",
                s.name
            );
            for (rec, sent) in records[1..].iter().zip(&rig.sent[1..]) {
                assert!(
                    matches!(
                        rec.outcome,
                        Outcome::Refused {
                            reason: "tainted",
                            ..
                        }
                    ),
                    "{}: {:?}",
                    s.name,
                    rec.outcome
                );
                assert_eq!(*sent, failure(), "{}", s.name);
            }
            assert!(
                rig.fake().seen().is_empty(),
                "{}: nothing reaches the fake",
                s.name
            );
            continue;
        }
        // A normal stream: every bind verifies (6), the identities answer is
        // served, and the one sign — allowed by the script — either reaches
        // the fake and comes back refused (the fake lacks the recorded key)
        // or, uncovered, refuses before any verdict; its context carries the
        // bind's verdict and the recorded destination either way.
        let mut signs = 0;
        for (rec, sent) in records.iter().zip(&rig.sent) {
            match rec.request {
                kind::EXTENSION => {
                    assert_eq!(rec.outcome, Outcome::Served, "{}: bind", s.name);
                    assert_eq!(*sent, success(), "{}: bind ack", s.name);
                }
                kind::REQUEST_IDENTITIES => {
                    assert_eq!(rec.outcome, Outcome::Served, "{}: identities", s.name);
                }
                kind::SIGN_REQUEST => {
                    signs += 1;
                    let want = if cover_recorded {
                        Outcome::Refused {
                            reason: "upstream_failed",
                            detail: Some("upstream_refused"),
                        }
                    } else {
                        Outcome::Refused {
                            reason: "key_not_covered",
                            detail: None,
                        }
                    };
                    assert_eq!(rec.outcome, want, "{} (covered={cover_recorded})", s.name);
                    assert_eq!(*sent, failure(), "{}", s.name);
                    assert_eq!(rec.key_fp.as_ref(), Some(&user_fp), "{}", s.name);
                    let ctx = rec
                        .context
                        .as_ref()
                        .expect("a refused sign carries its context");
                    assert_eq!(ctx.key_covered, cover_recorded, "{}", s.name);
                    if s.starts_with_bind {
                        assert_eq!(ctx.bind_attempt, Some(BindOutcome::Verified), "{}", s.name);
                        assert_eq!(ctx.dest_hostkey_fp, s.host_key_fp, "{}", s.name);
                    } else {
                        assert_eq!(ctx.bind_attempt, None, "{}", s.name);
                        assert_eq!(ctx.dest_hostkey_fp, None, "{}", s.name);
                    }
                    assert!(!ctx.tainted, "{}", s.name);
                }
                other => panic!("{}: unexpected request type {other}", s.name),
            }
        }
        assert_eq!(signs, 1, "{}: one sign per recorded connection", s.name);
        // The fake saw the one sign iff the recorded key was covered.
        assert_eq!(
            fake_signs(&rig),
            usize::from(cover_recorded),
            "{} (covered={cover_recorded}): the fake's sign count",
            s.name
        );
    }
    // The README's leg table: exactly one forwarded channel, ssh-A conn 3.
    assert_eq!(forwarded, ["ssh-A-forwarded.c3"]);
}

#[test]
fn every_committed_session_bind_seed_drives_clean() {
    let user_fp = recorded_user_fp(&legs());
    for (name, bytes) in committed("session_bind") {
        let (rig, records) = drive_as_the_raw_half(&bytes, &user_fp, true);
        assert_invariants(&records, &rig);
        // The pool-only rig: a sign reaches the fake only for a key the pool
        // holds — a minimized finding committed later may carry one, the
        // recorded streams do not.
        let (rig, records) = drive_as_the_raw_half(&bytes, &user_fp, false);
        assert_invariants(&records, &rig);
        let pool: Vec<Fingerprint> = pool_keys()
            .iter()
            .map(|k| Fingerprint::of_blob(&k.public_blob()))
            .collect();
        let pool_key_round_trips = records
            .iter()
            .filter(|r| {
                r.request == kind::SIGN_REQUEST
                    && matches!(
                        &r.outcome,
                        Outcome::Served
                            | Outcome::Refused {
                                reason: "upstream_unavailable" | "upstream_failed",
                                ..
                            }
                    )
                    && r.key_fp.as_ref().is_some_and(|fp| pool.contains(fp))
            })
            .count();
        assert_eq!(
            fake_signs(&rig),
            pool_key_round_trips,
            "{name}: a key no grant covers reached the fake"
        );
    }
}

#[test]
fn framing_fuzz_generates_valid_frames_even_from_an_invalid_or_empty_stream() {
    for bytes in [
        vec![],
        vec![0xff; 100],
        vec![0; 4],
        vec![0x11, 0x22, 0x33],
        vec![0, 0, 0, 1, 11],
    ] {
        let mut expected = vec![(0, vec![])];
        if !bytes.is_empty() {
            expected.push((bytes[0], bytes.clone()));
        }
        expected.push((255, vec![]));
        let checked = crate::framing_fuzz::check(&bytes);
        assert_eq!(checked.structured_frames, expected);
        match bytes.as_slice() {
            [] | [0x11, 0x22, 0x33] => {
                assert!(checked.raw_frames.is_empty());
                assert_eq!(checked.raw_fault, None);
            }
            [0, 0, 0, 1, 11] => {
                assert_eq!(checked.raw_frames, [(11, vec![])]);
                assert_eq!(checked.raw_fault, None);
            }
            [0, 0, 0, 0] => {
                assert!(checked.raw_frames.is_empty());
                assert_eq!(
                    checked.raw_fault,
                    Some(proxenos_ssh_agent_broker::framing::FrameError::ZeroLength)
                );
            }
            _ => {
                assert!(checked.raw_frames.is_empty());
                assert_eq!(
                    checked.raw_fault,
                    Some(
                        proxenos_ssh_agent_broker::framing::FrameError::OverCeiling {
                            len: u32::MAX
                        }
                    )
                );
            }
        }
    }
}

#[test]
fn framing_fuzz_splits_payloads_at_the_ceiling_and_preserves_every_byte() {
    use proxenos_ssh_agent_broker::MAX_FRAME_LEN;
    for (len, lengths) in [
        (MAX_FRAME_LEN - 2, vec![MAX_FRAME_LEN - 2]),
        (MAX_FRAME_LEN - 1, vec![MAX_FRAME_LEN - 1]),
        (MAX_FRAME_LEN, vec![MAX_FRAME_LEN - 1, 1]),
        (2 * (MAX_FRAME_LEN - 1), vec![MAX_FRAME_LEN - 1; 2]),
    ] {
        let bytes = vec![7; len];
        let got = crate::framing_fuzz::check(&bytes).structured_frames;
        assert_eq!(got.first(), Some(&(0, vec![])));
        assert_eq!(got.last(), Some(&(255, vec![])));
        let payloads = &got[1..got.len() - 1];
        assert_eq!(
            payloads.iter().map(|(_, p)| p.len()).collect::<Vec<_>>(),
            lengths
        );
        assert!(payloads.iter().all(|(kind, _)| *kind == 7));
        assert_eq!(
            payloads
                .iter()
                .flat_map(|(_, p)| p.iter().copied())
                .collect::<Vec<_>>(),
            bytes
        );
    }
}

#[test]
fn every_framing_seed_drives_both_raw_and_structured_checks() {
    for (name, bytes) in committed("framing") {
        let got = crate::framing_fuzz::check(&bytes).structured_frames;
        assert!(got.len() >= 2, "{name}: the structured pass must run");
        assert_eq!(got.first(), Some(&(0, vec![])), "{name}");
        assert_eq!(got.last(), Some(&(255, vec![])), "{name}");
        assert_eq!(
            got[1..got.len() - 1]
                .iter()
                .flat_map(|(_, p)| p.iter().copied())
                .collect::<Vec<_>>(),
            bytes,
            "{name}: structured payloads must retain every input byte"
        );
    }
}
