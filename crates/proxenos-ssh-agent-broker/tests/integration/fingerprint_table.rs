// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fingerprint's shape: OpenSSH's `SHA256:` + 43 unpadded base64 over
//! the raw blob, the same string through `as_str`, `Display` and `Debug`, and
//! equal to what `ssh-keygen -lf` printed for a recorded key.

use proxenos_ssh_agent_broker::fingerprint::Fingerprint;

#[test]
fn fingerprint_is_sha256_of_the_raw_blob_in_openssh_form() {
    // SHA-256 of the empty blob, base64 without padding.
    let fp = Fingerprint::of_blob(b"");
    assert_eq!(
        fp.as_str(),
        "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU"
    );
    assert_eq!(fp.as_str().len(), 7 + 43);
    assert!(!fp.as_str().ends_with('='));
    // The three renderings agree.
    assert_eq!(format!("{fp}"), fp.as_str());
    assert_eq!(format!("{fp:?}"), fp.as_str());
    // One bit in the blob changes the fingerprint.
    assert_ne!(Fingerprint::of_blob(b"\0"), fp);
}

// ---- the string door (P3-5) ----

use proxenos_ssh_agent_broker::fingerprint::FingerprintError;
use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey};

/// SHA-256 of the empty blob — a real fingerprint whose final character `U`
/// (value 20, low bits 00) can be swapped to probe the padding rule.
const EMPTY_FP: &str = "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU";

#[test]
fn parse_accepts_exactly_what_of_blob_produces() {
    // Every generated algorithm's blob round-trips through the string door.
    for alg in [
        KeyAlgorithm::Ed25519,
        KeyAlgorithm::EcdsaP256,
        KeyAlgorithm::EcdsaP384,
        KeyAlgorithm::EcdsaP521,
    ] {
        let fp = Fingerprint::of_blob(&TestKey::generate(alg).public_blob());
        assert_eq!(Fingerprint::parse(fp.as_str()), Ok(fp.clone()), "{alg:?}");
    }
    assert_eq!(Fingerprint::parse(EMPTY_FP), Ok(Fingerprint::of_blob(b"")));
    // A different last character with zero low bits is another valid
    // fingerprint — the padding rule is about the bits, not the character.
    let y = format!("{}Y", &EMPTY_FP[..EMPTY_FP.len() - 1]);
    assert!(Fingerprint::parse(&y).is_ok());
    assert_ne!(Fingerprint::parse(&y).unwrap(), Fingerprint::of_blob(b""));
}

/// The consumer's path: the daemon holds a grant's STRING, the recorded
/// blob is what the wire carried, and the two must meet. The tap's
/// identities string and the recorded SIGN_REQUEST's key blob come from the
/// same run; neither was produced by this crate.
#[test]
fn parse_of_the_taps_string_equals_of_blob_of_the_recorded_key() {
    use proxenos_ssh_agent_broker::message::parse_extension;
    use proxenos_ssh_agent_broker::session_bind::parse_session_bind;
    use proxenos_ssh_agent_broker::tbs::parse_sign_request;
    let mut user_checked = 0;
    let mut host_checked = 0;
    for leg in crate::vectors::legs() {
        for frame in leg.frames.iter().filter(|f| f.client_to_agent) {
            let payload = &frame.bytes[5..];
            match frame.kind {
                13 => {
                    let request = parse_sign_request(payload).unwrap();
                    let from_blob = Fingerprint::of_blob(request.key_blob);
                    let tap_string = leg.header["user_key_fp"].as_str().unwrap();
                    assert_eq!(
                        Fingerprint::parse(tap_string),
                        Ok(from_blob),
                        "{}",
                        leg.name
                    );
                    user_checked += 1;
                }
                27 => {
                    let (_, body) = parse_extension(payload).unwrap();
                    let raw = parse_session_bind(body).unwrap();
                    let from_blob = Fingerprint::of_blob(raw.host_key_blob);
                    let header_string = leg.header["host_key_fp"].as_str().unwrap();
                    assert_eq!(
                        Fingerprint::parse(header_string),
                        Ok(from_blob),
                        "{}",
                        leg.name
                    );
                    host_checked += 1;
                }
                _ => {}
            }
        }
        // The tap's identities list, as the daemon would receive a grant.
        for recs in leg.tap.values() {
            for rec in recs.iter().filter(|r| r["type"] == 12) {
                for s in rec["identities"].as_array().unwrap() {
                    let parsed = Fingerprint::parse(s.as_str().unwrap()).unwrap();
                    assert_eq!(parsed.as_str(), leg.header["user_key_fp"].as_str().unwrap());
                }
            }
        }
    }
    // 11 SIGN_REQUESTs; 9 binds (seven verified, the forwarding one, the
    // inner hop's) — every one names the header's key.
    assert_eq!((user_checked, host_checked), (11, 9));
}

#[test]
fn parse_refuses_each_grammar_rule_typed() {
    let digest = &EMPTY_FP["SHA256:".len()..];
    // Prefix.
    for s in [
        format!("MD5:{digest}"),
        format!("sha256:{digest}"),
        digest.to_owned(),
        String::new(),
        format!(" {EMPTY_FP}"),
    ] {
        assert_eq!(
            Fingerprint::parse(&s),
            Err(FingerprintError::MissingPrefix),
            "{s:?}"
        );
    }
    // Length: 42, 44, and the padded spelling (44 with `=`).
    assert_eq!(
        Fingerprint::parse(&EMPTY_FP[..EMPTY_FP.len() - 1]),
        Err(FingerprintError::Length { len: 42 })
    );
    assert_eq!(
        Fingerprint::parse(&format!("{EMPTY_FP}A")),
        Err(FingerprintError::Length { len: 44 })
    );
    assert_eq!(
        Fingerprint::parse(&format!("{EMPTY_FP}=")),
        Err(FingerprintError::Length { len: 44 })
    );
    assert_eq!(
        Fingerprint::parse("SHA256:"),
        Err(FingerprintError::Length { len: 0 })
    );
    // Alphabet: `=` inside 43, the URL-safe characters, a space.
    for c in ['=', '-', '_', ' ', '.'] {
        let s = format!("{}{c}", &EMPTY_FP[..EMPTY_FP.len() - 1]);
        assert_eq!(
            Fingerprint::parse(&s),
            Err(FingerprintError::Alphabet),
            "{s:?}"
        );
        let s = format!("SHA256:{c}{}", &digest[1..]);
        assert_eq!(
            Fingerprint::parse(&s),
            Err(FingerprintError::Alphabet),
            "{s:?}"
        );
    }
    // Padding bits: the final sextet's two low bits must be zero. `U` (20)
    // passes above; `V` (21), `W` (22), `X` (23) do not; `B` (1) does not.
    for c in ['V', 'W', 'X', 'B', '/'] {
        let s = format!("{}{c}", &EMPTY_FP[..EMPTY_FP.len() - 1]);
        assert_eq!(
            Fingerprint::parse(&s),
            Err(FingerprintError::PaddingBits),
            "{s:?}"
        );
    }
    assert!(Fingerprint::parse(&format!("{}A", &EMPTY_FP[..EMPTY_FP.len() - 1])).is_ok());
}
