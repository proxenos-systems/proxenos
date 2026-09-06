// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The committed cargo-fuzz seed corpus (`fuzz/corpus/<target>/`, P3-8) is
//! derived from the recorded vectors, so this table re-derives it: every
//! recorded frame, `SIGN_REQUEST` payload and client→agent connection stream
//! must be present as a seed under the extractor's name with the bytes the
//! recording carries (a re-recording without a re-extraction fails here), and
//! every committed seed must drive the way its fuzz target's raw half drives
//! it. The corpus grows append-only — a minimized finding lands beside the
//! recorded seeds with a twin case — so the expected set is a SUBSET of what
//! is committed, and the "drives clean" rows run over everything committed.
//!
//! The `session_bind` rows mirror the fuzz target exactly: a healthy fake
//! holding the seeded pool, the covered set = the pool ∪ the recorded user
//! key, and a script denying EVERY sign — so the forwarded channel's seed
//! (`ssh-A-forwarded` connection 3) must record `bind_forwarding` then only
//! `tainted` FAILUREs, every other stream's bind must verify, and the fake
//! must never see a type 13.

use std::collections::BTreeMap;
use std::path::PathBuf;

use proxenos_ssh_agent_broker::connection::Outcome;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{
    DenyReason, FakeUpstream, Rig, ScriptedVerdict, assert_invariants, encode_tbs, pool_keys,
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

/// The fuzz target's raw half, exactly: the pool fake, the pool ∪ the
/// recorded user key covered, every sign denied.
fn drive_as_the_raw_half(bytes: &[u8], user_fp: &Fingerprint) -> (Rig, Vec<Record>) {
    let mut covered: Vec<Fingerprint> = pool_keys()
        .iter()
        .map(|k| Fingerprint::of_blob(&k.public_blob()))
        .collect();
    covered.push(user_fp.clone());
    let denies = std::iter::repeat_n(
        ScriptedVerdict::Deny(DenyReason::NoMatchingGrant),
        bytes.len() / 5 + 1,
    );
    let mut rig = Rig::new(FakeUpstream::new(pool_keys()), covered).with_script(denies);
    let records = rig.drive(bytes);
    (rig, records)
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
    for s in expected_session_bind(&legs) {
        let (rig, records) = drive_as_the_raw_half(&s.bytes, &user_fp);
        assert_invariants(&records, &rig);
        assert!(
            !rig.fake().seen().contains(&kind::SIGN_REQUEST),
            "{}: the fake saw a sign the script denied",
            s.name
        );
        let first_forwarding = matches!(
            records.first().map(|r| &r.outcome),
            Some(Outcome::Refused {
                reason: "bind_forwarding",
                ..
            })
        );
        if first_forwarding {
            forwarded.push(s.name.clone());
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
        // served, and the one sign is denied by the script with its context
        // carrying the bind's verdict and the recorded destination.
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
                    assert_eq!(
                        rec.outcome,
                        Outcome::Refused {
                            reason: DenyReason::NoMatchingGrant.as_str(),
                            detail: None,
                        },
                        "{}: the scripted deny",
                        s.name
                    );
                    assert_eq!(*sent, failure(), "{}", s.name);
                    assert_eq!(rec.key_fp.as_ref(), Some(&user_fp), "{}", s.name);
                    let ctx = rec
                        .context
                        .as_ref()
                        .expect("a denied sign carries its context");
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
    }
    // The README's leg table: exactly one forwarded channel, ssh-A conn 3.
    assert_eq!(forwarded, ["ssh-A-forwarded.c3"]);
}

#[test]
fn every_committed_session_bind_seed_drives_clean() {
    let user_fp = recorded_user_fp(&legs());
    for (name, bytes) in committed("session_bind") {
        let (rig, records) = drive_as_the_raw_half(&bytes, &user_fp);
        assert_invariants(&records, &rig);
        assert!(
            !rig.fake().seen().contains(&kind::SIGN_REQUEST),
            "{name}: the fake saw a sign the script denied"
        );
    }
}
