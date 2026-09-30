// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The recorded golden frames (`tests/vectors/README.md`) replayed through
//! the codec, the allow-list and the to-be-signed parsers, and compared field
//! by field with what the survey's tap — a second implementation in another
//! language — recorded for the same run, and with the `ssh-keygen -lf`
//! fingerprints in each header. Expected values never come from the crate
//! under test.

use std::collections::BTreeMap;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::framing::FrameDecoder;
use proxenos_ssh_agent_broker::message::{Disposition, Extension, classify, parse_extension};
use proxenos_ssh_agent_broker::tbs::{Tbs, UserauthMethod, parse_sign_request, parse_tbs};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The committed vector directory. Read unconditionally — no environment
/// variable can redirect the default gate away from the committed contract.
fn vectors_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/vectors")
}

/// One recorded frame, whole.
pub struct RecordedFrame {
    pub conn: u64,
    pub seq: u64,
    pub client_to_agent: bool,
    pub kind: u8,
    pub bytes: Vec<u8>,
}

pub struct Leg {
    pub name: String,
    pub header: Value,
    pub frames: Vec<RecordedFrame>,
    /// The tap's per-message records, in order, per connection.
    pub tap: BTreeMap<u64, Vec<Value>>,
}

fn jsonl(path: &PathBuf) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .collect()
}

/// Every committed leg. Panics on a redacted frame: a redaction means the
/// recorder saw a request type that can carry a secret, which no vector run
/// against the rig's throwaway agent should produce.
pub fn legs() -> Vec<Leg> {
    let dir = vectors_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("tests/vectors is committed")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".frames.jsonl"))
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no *.frames.jsonl committed");
    names
        .into_iter()
        .map(|name| {
            let lines = jsonl(&dir.join(format!("{name}.frames.jsonl")));
            let header = lines
                .iter()
                .find(|l| l["header"] == Value::Bool(true))
                .cloned()
                .unwrap_or_else(|| panic!("{name}: no header line"));
            let frames = lines
                .iter()
                .filter(|l| l.get("seq").is_some())
                .map(|l| {
                    assert!(
                        l.get("redacted").is_none(),
                        "{name}: a redacted frame was recorded"
                    );
                    RecordedFrame {
                        conn: l["conn"].as_u64().expect("conn"),
                        seq: l["seq"].as_u64().expect("seq"),
                        client_to_agent: l["dir"] == "c2a",
                        kind: u8::try_from(l["type"].as_u64().expect("type")).expect("a byte"),
                        bytes: STANDARD
                            .decode(l["b64"].as_str().expect("b64"))
                            .expect("valid base64"),
                    }
                })
                .collect();
            let mut tap: BTreeMap<u64, Vec<Value>> = BTreeMap::new();
            for rec in jsonl(&dir.join(format!("{name}.tap.jsonl"))) {
                if matches!(
                    rec["event"].as_str(),
                    Some("request" | "sign_request" | "extension" | "response")
                ) {
                    tap.entry(rec["conn"].as_u64().expect("conn"))
                        .or_default()
                        .push(rec);
                }
            }
            Leg {
                name,
                header,
                frames,
                tap,
            }
        })
        .collect()
}

/// The tap's `session_digest`: the first 16 hex characters of SHA-256 over
/// the raw session id.
fn session_digest(session_id: &[u8]) -> String {
    let digest = Sha256::digest(session_id);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_expected_legs_are_committed() {
    let names: Vec<String> = legs().into_iter().map(|l| l.name).collect();
    for expected in [
        "ssh-ed25519",
        "ssh-ecdsa-p256",
        "ssh-ecdsa-p384",
        "ssh-ecdsa-p521",
        "ssh-rsa-sha2-512",
        "git-push",
        "git-sshsig",
        "ssh-A-forwarded",
        "old-client-8.4p1",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "leg {expected} missing from {names:?}"
        );
    }
}

#[test]
fn every_recorded_frame_decodes_whole_and_re_frames_identically() {
    for leg in legs() {
        // Each connection's client stream as one chunk, and byte by byte:
        // both deliver exactly the recorded frames.
        let mut per_conn: BTreeMap<u64, Vec<&RecordedFrame>> = BTreeMap::new();
        for f in &leg.frames {
            per_conn.entry(f.conn).or_default().push(f);
        }
        for (conn, frames) in per_conn {
            let wire: Vec<u8> = frames.iter().flat_map(|f| f.bytes.clone()).collect();
            let mut whole = FrameDecoder::new();
            whole
                .push(&wire)
                .unwrap_or_else(|e| panic!("{}/{conn}: {e}", leg.name));
            let mut bytewise = FrameDecoder::new();
            let mut got_bytewise = Vec::new();
            for b in &wire {
                bytewise.push(&[*b]).expect("well-formed");
                while let Some(f) = bytewise.next_frame().expect("well-formed") {
                    got_bytewise.push((f.kind(), f.payload().to_vec()));
                }
            }
            for f in &frames {
                let decoded = whole
                    .next_frame()
                    .expect("well-formed")
                    .unwrap_or_else(|| panic!("{}/{conn}: frame missing", leg.name));
                assert_eq!(decoded.kind(), f.kind, "{}/{conn}", leg.name);
                assert_eq!(
                    decoded.declared_len() + 4,
                    f.bytes.len(),
                    "{}/{conn}",
                    leg.name
                );
                assert_eq!(&f.bytes[5..], decoded.payload(), "{}/{conn}", leg.name);
            }
            assert!(whole.next_frame().expect("well-formed").is_none());
            assert_eq!(whole.buffered(), 0);
            assert_eq!(got_bytewise.len(), frames.len(), "{}/{conn}", leg.name);
        }
    }
}

#[test]
fn client_frames_classify_and_match_the_taps_message_records() {
    for leg in legs() {
        let mut per_conn: BTreeMap<u64, Vec<&RecordedFrame>> = BTreeMap::new();
        for f in &leg.frames {
            per_conn.entry(f.conn).or_default().push(f);
        }
        for (conn, frames) in per_conn {
            let tap = leg
                .tap
                .get(&conn)
                .unwrap_or_else(|| panic!("{}/{conn}: no tap records", leg.name));
            assert_eq!(
                tap.len(),
                frames.len(),
                "{}/{conn}: tap and recorder disagree on the frame count",
                leg.name
            );
            for (frame, rec) in frames.iter().zip(tap) {
                assert_eq!(
                    rec["type"].as_u64(),
                    Some(u64::from(frame.kind)),
                    "{}/{conn}",
                    leg.name
                );
                let payload = &frame.bytes[5..];
                if frame.client_to_agent {
                    match classify(frame.kind) {
                        Disposition::RequestIdentities => assert_eq!(rec["event"], "request"),
                        Disposition::SignRequest => assert_eq!(rec["event"], "sign_request"),
                        Disposition::Extension => {
                            assert_eq!(rec["event"], "extension");
                            let (ext, _) = parse_extension(payload).expect("a served extension");
                            assert_eq!(ext, Extension::SessionBind);
                            assert_eq!(rec["extension"], "session-bind@openssh.com");
                        }
                        other => panic!("{}/{conn}: a real client sent {other:?}", leg.name),
                    }
                } else {
                    assert_eq!(rec["event"], "response", "{}/{conn}", leg.name);
                    assert!(
                        matches!(frame.kind, 5 | 6 | 12 | 14 | 28 | 29),
                        "{}/{conn}: reply {}",
                        leg.name,
                        frame.kind
                    );
                }
            }
        }
    }
}

#[test]
fn every_sign_request_parses_to_the_taps_fields_and_the_headers_fingerprints() {
    let mut userauth = 0;
    let mut hostbound = 0;
    let mut sshsig = 0;
    for leg in legs() {
        let user_key_fp = leg.header["user_key_fp"]
            .as_str()
            .expect("user_key_fp in the header");
        let host_key_fp = leg.header["host_key_fp"].as_str();
        let mut tap_iter: BTreeMap<u64, std::vec::IntoIter<Value>> = leg
            .tap
            .iter()
            .map(|(c, v)| (*c, v.clone().into_iter()))
            .collect();
        for frame in &leg.frames {
            let rec = tap_iter
                .get_mut(&frame.conn)
                .expect("conn")
                .next()
                .expect("record");
            if !(frame.client_to_agent && frame.kind == 13) {
                continue;
            }
            let request =
                parse_sign_request(&frame.bytes[5..]).expect("a real SIGN_REQUEST splits");
            assert_eq!(request.flags, rec["flags"].as_u64().expect("flags") as u32);
            assert_eq!(
                request.data.len(),
                rec["tbs_bytes"].as_u64().expect("tbs_bytes") as usize
            );
            // Three fingerprint implementations agree: the tap's, ssh-keygen's, ours.
            let fp = Fingerprint::of_blob(request.key_blob);
            assert_eq!(
                fp.as_str(),
                rec["key_fp"].as_str().expect("key_fp"),
                "{}",
                leg.name
            );
            assert_eq!(fp.as_str(), user_key_fp, "{}", leg.name);
            let tbs = parse_tbs(&request)
                .unwrap_or_else(|e| panic!("{}: real TBS refused: {e}", leg.name));
            let expect = &rec["tbs"];
            match tbs {
                Tbs::Userauth {
                    session_id,
                    user,
                    method,
                    algorithm,
                    host_key,
                } => {
                    userauth += 1;
                    assert_eq!(expect["kind"], "userauth");
                    assert_eq!(expect["user"], user);
                    assert_eq!(expect["service"], "ssh-connection");
                    assert_eq!(expect["algorithm"], algorithm);
                    assert_eq!(expect["session_digest"], session_digest(session_id));
                    let method_name = match method {
                        UserauthMethod::Publickey => "publickey",
                        UserauthMethod::PublickeyHostbound => "publickey-hostbound-v00@openssh.com",
                    };
                    assert_eq!(expect["method"], method_name, "{}", leg.name);
                    match host_key {
                        Some(hk) => {
                            hostbound += 1;
                            assert_eq!(
                                expect["server_hostkey_fp"],
                                hk.fingerprint().as_str(),
                                "{}",
                                leg.name
                            );
                            // ssh-keygen -lf of the sshd's key, from the header.
                            assert_eq!(
                                Some(hk.fingerprint().as_str()),
                                host_key_fp,
                                "{}",
                                leg.name
                            );
                            // The header names the NEGOTIATED algorithm (the client
                            // pinned HostKeyAlgorithms); for RSA that is the signature
                            // name, the key type is `ssh-rsa`.
                            let negotiated = leg.header["host_key_alg"].as_str().expect("alg");
                            let key_type = match negotiated {
                                "rsa-sha2-256" | "rsa-sha2-512" => "ssh-rsa",
                                other => other,
                            };
                            assert_eq!(hk.algorithm().as_str(), key_type, "{}", leg.name);
                        }
                        None => assert!(expect["server_hostkey_fp"].is_null(), "{}", leg.name),
                    }
                }
                Tbs::Sshsig {
                    namespace,
                    hash,
                    digest: _,
                } => {
                    sshsig += 1;
                    assert_eq!(expect["kind"], "sshsig");
                    assert_eq!(expect["namespace"], namespace);
                    let hash_name = match hash {
                        proxenos_ssh_agent_broker::tbs::SshsigHash::Sha256 => "sha256",
                        proxenos_ssh_agent_broker::tbs::SshsigHash::Sha512 => "sha512",
                    };
                    assert_eq!(expect["hash_algorithm"], hash_name);
                }
            }
        }
    }
    // Five ssh legs + git-push + the two hops of ssh -A are hostbound; the
    // 8.4p1 client is classic; two SSHSIGs (git commit -S, ssh-keygen -Y).
    assert_eq!((userauth, hostbound, sshsig), (9, 8, 2));
}

// ---- appended to vectors.rs in commit 5 ----

/// Replay each recorded connection through the connection state: the real
/// bind verifies (five host-key algorithms, real sshd KEX signatures), the
/// signature that follows resolves to BOTH channels naming the tap's host
/// key, the forwarded channel taints at its first frame and refuses the rest,
/// and the pre-8.9 client is unbound.
#[test]
fn every_recorded_connection_replays_through_the_connection_state() {
    use proxenos_ssh_agent_broker::session_bind::{
        BindOutcome, BindRefusal, BoundBy, ConnectionState, DestinationRefusal,
    };
    let mut verified_binds = 0;
    let mut forwarding_taints = 0;
    let mut both = 0;
    let mut unbound = 0;
    let mut tainted_identities = 0;
    for leg in legs() {
        let mut per_conn: BTreeMap<u64, Vec<&RecordedFrame>> = BTreeMap::new();
        for f in &leg.frames {
            per_conn.entry(f.conn).or_default().push(f);
        }
        for (conn, frames) in per_conn {
            let tap = &leg.tap[&conn];
            let mut state = ConnectionState::new();
            for (frame, rec) in frames.iter().zip(tap) {
                if !frame.client_to_agent {
                    continue;
                }
                let payload = &frame.bytes[5..];
                let where_ = format!("{}/{conn}", leg.name);
                match classify(frame.kind) {
                    Disposition::Extension => {
                        let (_, bind_body) = parse_extension(payload).expect("session-bind");
                        let forwarding = rec["is_forwarding"] == Value::Bool(true);
                        let outcome = state.apply_bind(bind_body);
                        if state.tainted() && !forwarding {
                            // A bind after the taint (the inner hop's) is refused as tainted.
                            assert_eq!(outcome, Err(BindRefusal::Tainted), "{where_}");
                        } else if forwarding {
                            assert_eq!(outcome, Err(BindRefusal::Forwarding), "{where_}");
                            assert!(state.tainted(), "{where_}");
                            forwarding_taints += 1;
                        } else {
                            assert_eq!(
                                outcome,
                                Ok(()),
                                "{where_}: a real sshd signature must verify"
                            );
                            assert_eq!(state.bind_attempt(), Some(BindOutcome::Verified));
                            let bind = state.verified_bind().expect("recorded");
                            assert_eq!(
                                Some(bind.host_key_fp.as_str()),
                                rec["hostkey_fp"].as_str(),
                                "{where_}"
                            );
                            assert_eq!(
                                session_digest(&bind.session_id),
                                rec["session_digest"],
                                "{where_}"
                            );
                            verified_binds += 1;
                        }
                    }
                    Disposition::SignRequest => {
                        let request = parse_sign_request(payload).expect("splits");
                        let tbs = parse_tbs(&request).expect("a real TBS parses");
                        let resolved = state.resolve_destination(&tbs);
                        if state.tainted() {
                            assert_eq!(resolved, Err(DestinationRefusal::Tainted), "{where_}");
                            continue;
                        }
                        let dest = resolved.unwrap_or_else(|e| panic!("{where_}: {e}"));
                        match rec["tbs"]["kind"].as_str() {
                            Some("userauth")
                                if rec["session_bind_matches"] == Value::Bool(true) =>
                            {
                                // Both channels agree on the tap's host key.
                                assert_eq!(dest.bound_by, BoundBy::Both, "{where_}");
                                assert_eq!(rec["hostkey_agreement"], Value::Bool(true), "{where_}");
                                assert_eq!(
                                    dest.host_key_fp.as_ref().map(|f| f.as_str()),
                                    rec["hostkey_fp"].as_str(),
                                    "{where_}"
                                );
                                both += 1;
                            }
                            Some("userauth") => {
                                assert_eq!(dest.bound_by, BoundBy::None, "{where_}");
                                assert!(dest.host_key_fp.is_none());
                                unbound += 1;
                            }
                            _ => {
                                assert_eq!(dest.bound_by, BoundBy::None, "{where_}");
                            }
                        }
                    }
                    Disposition::RequestIdentities => {
                        // Allowed in any untainted state — the driver answers it from
                        // the identities filter; on the forwarded channel it arrives
                        // after the taint and is refused like everything else.
                        if state.tainted() {
                            tainted_identities += 1;
                        }
                    }
                    other => panic!("{where_}: {other:?}"),
                }
            }
        }
    }
    // Five ssh legs + git-push + the outer hop of ssh -A verified; the
    // forwarded channel tainted once; seven signatures bound by both channels
    // (the inner hop's is refused as tainted); one classic 8.4p1 signature
    // unbound; the inner hop's identities request refused as tainted.
    assert_eq!(
        (
            verified_binds,
            forwarding_taints,
            both,
            unbound,
            tainted_identities
        ),
        (7, 1, 7, 1, 1)
    );
}

/// The recorded RSA leg is the only RSA fixture (RSA keygen is seconds in a
/// debug build): its real `rsa-sha2-512` bind verifies, and the same
/// signature relabelled pins the other RSA arms — `rsa-sha2-256` is checked
/// and fails (a SHA-512 signature under SHA-256), `ssh-rsa` (SHA-1) is
/// "cannot check", an ECDSA name on an RSA key is a mismatch.
#[test]
fn the_recorded_rsa_bind_pins_every_rsa_signature_arm() {
    use proxenos_ssh_agent_broker::hostkey::{HostKey, HostKeyAlgorithm, VerifyError};
    use proxenos_ssh_agent_broker::session_bind::parse_session_bind;
    use proxenos_ssh_agent_broker::wire::{Reader, Writer};
    let leg = legs()
        .into_iter()
        .find(|l| l.name == "ssh-rsa-sha2-512")
        .expect("the RSA leg is committed");
    let bind_frame = leg
        .frames
        .iter()
        .find(|f| f.client_to_agent && f.kind == 27)
        .expect("one session-bind");
    let (_, body) = parse_extension(&bind_frame.bytes[5..]).expect("session-bind");
    let raw = parse_session_bind(body).expect("four fields");
    let host = HostKey::parse(raw.host_key_blob).expect("an RSA host key");
    assert_eq!(host.algorithm(), HostKeyAlgorithm::Rsa);
    assert_eq!(host.verify(raw.signature, raw.session_id), Ok(()));
    let mut sig = Reader::new(raw.signature);
    let name = sig.read_string().expect("name");
    let data = sig.read_string().expect("data");
    assert_eq!(name, b"rsa-sha2-512");
    let relabel = |name: &[u8]| {
        let mut w = Writer::new();
        w.put_string(name);
        w.put_string(data);
        w.into_bytes()
    };
    assert_eq!(
        host.verify(&relabel(b"rsa-sha2-256"), raw.session_id),
        Err(VerifyError::Invalid)
    );
    assert_eq!(
        host.verify(&relabel(b"ssh-rsa"), raw.session_id),
        Err(VerifyError::UnsupportedSignatureAlgorithm)
    );
    assert_eq!(
        host.verify(&relabel(b"ecdsa-sha2-nistp256"), raw.session_id),
        Err(VerifyError::AlgorithmMismatch)
    );
    // And the real signature over another session id does not verify.
    assert_eq!(
        host.verify(raw.signature, b"another session"),
        Err(VerifyError::Invalid)
    );
}

// ---- appended in the second session (P3-5) ----

/// Every recorded IDENTITIES_ANSWER parses to the tap's list, and the filter
/// — with the covered set built from the tap's STRINGS through
/// `Fingerprint::parse`, never from the blob — hands the sandbox the recorded
/// blob byte for byte with the tap's string as its comment. The recording is
/// the blob's source (the tap carries none); with no coverage it hands back
/// `12 || 0`.
#[test]
fn every_recorded_identities_answer_filters_to_the_recorded_blob_with_the_fingerprint_as_comment() {
    use proxenos_ssh_agent_broker::framing::encode_frame;
    use proxenos_ssh_agent_broker::identities::{
        Coverage, IdentitiesCounts, filter, parse_identities_answer,
    };
    use proxenos_ssh_agent_broker::wire::Writer;
    let mut answers = 0;
    for leg in legs() {
        let mut per_conn: BTreeMap<u64, Vec<&RecordedFrame>> = BTreeMap::new();
        for f in &leg.frames {
            per_conn.entry(f.conn).or_default().push(f);
        }
        for (conn, frames) in per_conn {
            let tap = &leg.tap[&conn];
            for (frame, rec) in frames.iter().zip(tap) {
                if frame.client_to_agent || frame.kind != 12 {
                    continue;
                }
                let where_ = format!("{}/{conn}", leg.name);
                let listed = parse_identities_answer(&frame.bytes[5..])
                    .unwrap_or_else(|e| panic!("{where_}: {e}"));
                let tap_strings: Vec<&str> = rec["identities"]
                    .as_array()
                    .expect("identities")
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect();
                let ours: Vec<String> = listed
                    .iter()
                    .map(|i| Fingerprint::of_blob(i.blob).as_str().to_owned())
                    .collect();
                assert_eq!(ours, tap_strings, "{where_}");
                // The recorded comment is the operator's label, not the fp.
                assert_eq!(listed[0].comment, b"record-client", "{where_}");
                // The consumer's path: grant strings → Fingerprint::parse.
                let keys: Vec<Fingerprint> = tap_strings
                    .iter()
                    .map(|s| Fingerprint::parse(s).expect("the tap's string is grant-shaped"))
                    .collect();
                let out = filter(
                    &listed,
                    &Coverage {
                        keys: &keys,
                        advisory: false,
                        approval: None,
                    },
                )
                .unwrap();
                let mut body = Writer::new();
                body.put_u32(u32::try_from(listed.len()).unwrap());
                for (id, s) in listed.iter().zip(&tap_strings) {
                    body.put_string(id.blob);
                    body.put_string(s.as_bytes());
                }
                let expected = encode_frame(12, &body.into_bytes()).unwrap();
                assert_eq!(out.frame, expected, "{where_}");
                assert_eq!(
                    out.counts,
                    IdentitiesCounts {
                        listed: 1,
                        ..IdentitiesCounts::default()
                    },
                    "{where_}"
                );
                let none = filter(
                    &listed,
                    &Coverage {
                        keys: &[],
                        advisory: false,
                        approval: None,
                    },
                )
                .unwrap();
                assert_eq!(none.frame, [0, 0, 0, 5, 12, 0, 0, 0, 0], "{where_}");
                answers += 1;
            }
        }
    }
    assert_eq!(answers, 11);
}

// ---- the driver end-to-end (P3-7) ----

/// Every recorded leg replayed through the full connection driver against a
/// fake scripted BY REQUEST TYPE from that leg's agent→client frames (the
/// recorded 12 answers the 11, the 14 answers the 13; the recorded 6s are
/// OpenSSH's own bind acks and are the DRIVER's to produce, so they are not
/// scripted). The driver verifies each bind itself, filters the identities to
/// the recorded blob with the fingerprint for a comment, and relays the
/// signature verbatim. The forwarded channel taints at its first frame and the
/// fake is never touched on it.
#[test]
fn every_leg_replays_end_to_end_through_the_driver() {
    use proxenos_ssh_agent_broker::generators::{FakeUpstream, Rig};
    let mut forwarded_conns = 0;
    let mut signed_conns = 0;
    for leg in legs() {
        let user_fp = Fingerprint::parse(leg.header["user_key_fp"].as_str().unwrap())
            .expect("the header's user fp is grant-shaped");
        let mut per_conn: BTreeMap<u64, Vec<&RecordedFrame>> = BTreeMap::new();
        for f in &leg.frames {
            per_conn.entry(f.conn).or_default().push(f);
        }
        for (conn, frames) in per_conn {
            let where_ = format!("{}/{conn}", leg.name);
            // The client's stream, and the fake's script from the a2c frames.
            let client: Vec<u8> = frames
                .iter()
                .filter(|f| f.client_to_agent)
                .flat_map(|f| f.bytes.clone())
                .collect();
            if client.is_empty() {
                continue; // conn 2 of ssh-A: the client's empty probe.
            }
            let script: Vec<(u8, Vec<u8>)> = frames
                .iter()
                .filter(|f| !f.client_to_agent)
                .filter_map(|f| match f.kind {
                    12 => Some((11u8, f.bytes.clone())),
                    14 => Some((13u8, f.bytes.clone())),
                    _ => None, // 6 (bind ack) is the driver's to produce.
                })
                .collect();
            let mut rig = Rig::new(FakeUpstream::scripted(script), vec![user_fp.clone()]);
            let records = rig.drive(&client);

            // Is this the forwarded channel (a forwarding bind first)?
            let forwarding_first = frames
                .iter()
                .find(|f| f.client_to_agent && f.kind == 27)
                .map(|f| {
                    let (_, body) = parse_extension(&f.bytes[5..]).unwrap();
                    proxenos_ssh_agent_broker::session_bind::parse_session_bind(body)
                        .unwrap()
                        .is_forwarding
                        != 0
                })
                .unwrap_or(false);

            if forwarding_first {
                forwarded_conns += 1;
                // 28 to the forwarding bind, then FAILURE to everything.
                assert_eq!(
                    records[0].outcome,
                    proxenos_ssh_agent_broker::connection::Outcome::Refused {
                        reason: "bind_forwarding",
                        detail: None,
                    },
                    "{where_}"
                );
                assert_eq!(rig.sent[0], [0, 0, 0, 1, 28], "{where_}");
                for (rec, sent) in records[1..].iter().zip(&rig.sent[1..]) {
                    assert!(
                        matches!(
                            rec.outcome,
                            proxenos_ssh_agent_broker::connection::Outcome::Refused {
                                reason: "tainted",
                                ..
                            }
                        ),
                        "{where_}: {:?}",
                        rec.outcome
                    );
                    assert_eq!(*sent, [0, 0, 0, 1, 5], "{where_}");
                }
                // Nothing reached the fake on a tainted connection.
                assert!(rig.fake().seen().is_empty(), "{where_}");
                continue;
            }

            // A normal connection: each bind served, identities filtered, sign
            // relayed.
            let mut saw_sign = false;
            for (frame, rec) in frames.iter().filter(|f| f.client_to_agent).zip(&records) {
                match frame.kind {
                    27 => assert_eq!(
                        rec.outcome,
                        proxenos_ssh_agent_broker::connection::Outcome::Served,
                        "{where_} bind"
                    ),
                    11 => {
                        assert_eq!(rec.identities.expect("counts").listed, 1, "{where_}");
                    }
                    13 => {
                        assert_eq!(
                            rec.outcome,
                            proxenos_ssh_agent_broker::connection::Outcome::Served,
                            "{where_} sign"
                        );
                        saw_sign = true;
                    }
                    other => panic!("{where_}: unexpected client frame {other}"),
                }
            }
            if saw_sign {
                signed_conns += 1;
                // The relayed sign response is the recorded 14, verbatim.
                let recorded_14 = frames
                    .iter()
                    .find(|f| !f.client_to_agent && f.kind == 14)
                    .expect("a recorded sign response");
                assert_eq!(*rig.sent.last().unwrap(), recorded_14.bytes, "{where_}");
                // The fake saw exactly the identities and sign requests.
                assert_eq!(
                    rig.fake().seen(),
                    &[11u8, 13u8],
                    "{where_}: fake request log"
                );
            }
        }
    }
    // The one forwarded channel; ten signing connections (five ssh legs +
    // git-push + git-sshsig + the two 8.4p1 hops + ssh-A conn 1).
    assert_eq!(forwarded_conns, 1);
    assert_eq!(signed_conns, 10);
}
