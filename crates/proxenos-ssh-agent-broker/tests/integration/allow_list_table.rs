// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The allow-list's exhaustive table (P3-2): every one of the 256 type bytes
//! with its disposition, the forbidden family's names and type bytes, the
//! extension-name sub-list, and the reply frames pinned byte for byte —
//! including the local `query` answer, whose shape (consecutive strings, no
//! count word) only a byte vector can pin, since no real client sends it.

use proxenos_ssh_agent_broker::message::{
    Disposition, Extension, ExtensionRefusal, ForbiddenKind, QUERY_EXTENSION,
    SESSION_BIND_EXTENSION, classify, extension_failure, failure, kind, parse_extension,
    query_response, reply, success,
};
use proxenos_ssh_agent_broker::wire::WireError;

const FORBIDDEN: &[(u8, ForbiddenKind, &str)] = &[
    (
        9,
        ForbiddenKind::RemoveAllRsaIdentities,
        "remove_all_rsa_identities",
    ),
    (17, ForbiddenKind::AddIdentity, "add_identity"),
    (18, ForbiddenKind::RemoveIdentity, "remove_identity"),
    (
        19,
        ForbiddenKind::RemoveAllIdentities,
        "remove_all_identities",
    ),
    (20, ForbiddenKind::AddSmartcardKey, "add_smartcard_key"),
    (
        21,
        ForbiddenKind::RemoveSmartcardKey,
        "remove_smartcard_key",
    ),
    (22, ForbiddenKind::Lock, "lock"),
    (23, ForbiddenKind::Unlock, "unlock"),
    (25, ForbiddenKind::AddIdConstrained, "add_id_constrained"),
    (
        26,
        ForbiddenKind::AddSmartcardKeyConstrained,
        "add_smartcard_key_constrained",
    ),
];

fn expected(type_byte: u8) -> Disposition {
    match type_byte {
        11 => Disposition::RequestIdentities,
        13 => Disposition::SignRequest,
        27 => Disposition::Extension,
        b => FORBIDDEN
            .iter()
            .find(|(fb, _, _)| *fb == b)
            .map_or(Disposition::Unknown(b), |(_, k, _)| {
                Disposition::Forbidden(*k)
            }),
    }
}

#[test]
fn every_type_byte_has_exactly_its_expected_disposition() {
    let mut handled = 0;
    let mut forbidden = 0;
    let mut unknown = 0;
    for type_byte in 0u8..=255 {
        let got = classify(type_byte);
        assert_eq!(got, expected(type_byte), "type byte {type_byte}");
        match got {
            Disposition::RequestIdentities | Disposition::SignRequest | Disposition::Extension => {
                handled += 1
            }
            Disposition::Forbidden(_) => forbidden += 1,
            Disposition::Unknown(b) => {
                assert_eq!(b, type_byte);
                unknown += 1;
            }
        }
    }
    assert_eq!((handled, forbidden, unknown), (3, 10, 243));
}

#[test]
fn the_named_constants_are_the_drafts_numbers() {
    assert_eq!(kind::REQUEST_IDENTITIES, 11);
    assert_eq!(kind::SIGN_REQUEST, 13);
    assert_eq!(kind::EXTENSION, 27);
    assert_eq!(reply::FAILURE, 5);
    assert_eq!(reply::SUCCESS, 6);
    assert_eq!(reply::IDENTITIES_ANSWER, 12);
    assert_eq!(reply::SIGN_RESPONSE, 14);
    assert_eq!(reply::EXTENSION_FAILURE, 28);
    assert_eq!(reply::EXTENSION_RESPONSE, 29);
    // The agent-to-client numbers arriving FROM a client are unknown requests.
    for b in [5u8, 6, 12, 14, 28, 29] {
        assert_eq!(classify(b), Disposition::Unknown(b));
    }
}

#[test]
fn forbidden_kinds_name_their_type_byte_and_reason() {
    let mut names = std::collections::BTreeSet::new();
    for (type_byte, k, name) in FORBIDDEN {
        assert_eq!(k.type_byte(), *type_byte);
        assert_eq!(k.as_str(), *name);
        assert_eq!(classify(k.type_byte()), Disposition::Forbidden(*k));
        assert!(names.insert(*name), "duplicate reason {name}");
    }
    assert_eq!(names.len(), 10);
}

fn string(bytes: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(bytes.len()).unwrap().to_be_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

#[test]
fn extension_names_admit_exactly_the_two_served() {
    // session-bind: the name is consumed, the body is the extension's.
    let mut payload = string(SESSION_BIND_EXTENSION);
    payload.extend_from_slice(b"BODY");
    assert_eq!(
        parse_extension(&payload),
        Ok((Extension::SessionBind, &b"BODY"[..]))
    );
    // query: nothing may follow the name.
    assert_eq!(
        parse_extension(&string(QUERY_EXTENSION)),
        Ok((Extension::Query, &[][..]))
    );
    let mut trailing = string(QUERY_EXTENSION);
    trailing.push(0);
    assert_eq!(
        parse_extension(&trailing),
        Err(ExtensionRefusal::MalformedBody(WireError::TrailingBytes(1)))
    );
    // Unsupported names — including OpenSSH's own constraint extensions and
    // a near-miss spelling — are refused by length, never echoed.
    for name in [
        &b"restrict-destination-v00@openssh.com"[..],
        b"associated-certs-v00@openssh.com",
        b"session-bind@openssh.com ",
        b"Session-Bind@openssh.com",
        b"",
    ] {
        assert_eq!(
            parse_extension(&string(name)),
            Err(ExtensionRefusal::UnsupportedName {
                name_len: name.len(),
            }),
            "{name:?}"
        );
    }
    // A truncated name string is malformed, not unsupported.
    assert_eq!(
        parse_extension(&[0, 0, 0, 9, b'q']),
        Err(ExtensionRefusal::Malformed(WireError::StringOverrun {
            len: 9,
            remaining: 1,
        }))
    );
    assert_eq!(
        parse_extension(&[]),
        Err(ExtensionRefusal::Malformed(WireError::Truncated {
            needed: 4,
            remaining: 0,
        }))
    );
}

#[test]
fn reply_frames_are_pinned_byte_for_byte() {
    assert_eq!(failure(), vec![0, 0, 0, 1, 5]);
    assert_eq!(success(), vec![0, 0, 0, 1, 6]);
    assert_eq!(extension_failure(), vec![0, 0, 0, 1, 28]);
    // 29 || string "query" || string "session-bind@openssh.com": 1 + 9 + 28 = 38.
    let mut expected = vec![0, 0, 0, 38, 29];
    expected.extend_from_slice(&string(b"query"));
    expected.extend_from_slice(&string(b"session-bind@openssh.com"));
    assert_eq!(query_response(), expected);
}
