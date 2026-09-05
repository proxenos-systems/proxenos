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
