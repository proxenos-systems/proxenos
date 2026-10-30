// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay connect token (release-readiness T8.4; ADR 0028 decision 12 and
//! binding rule 14): what a seat presents to a free relay at connect — its
//! BASIC voucher and its own [`DeviceCert`], carried together as one Bearer
//! token.
//!
//! **It is UNSIGNED and adds no authority.** Both artifacts inside are already
//! signed (the voucher by the BASIC issuer, the cert by the mesh root); the
//! container only carries them, and no human approves it. A free relay runs
//! the four admission checks over the two artifacts (the T8 PRD's rule 2);
//! nothing here verifies.
//!
//! **Its length is capped BEFORE any decode** ([`CONNECT_TOKEN_MAX_LEN`],
//! N8): the token is attacker-supplied, so the cap bounds the work a relay does
//! for one connect attempt. [`encode_connect_token`] refuses to build a token
//! over the cap, so a seat never emits one a relay would refuse for length.
//!
//! **It cannot be mistaken for a bare voucher token, either way.** Field 1 is
//! a varint `format_version` here and a length-delimited `payload` in
//! [`RelayVoucher`], so a paid relay's [`crate::decode_token`] refuses a
//! connect token as `malformed` by wire type, and [`decode_connect_token`]
//! refuses a bare voucher token the same way — deterministically, not by luck
//! of the bytes.
//!
//! Carriage is base64url without padding, as for the voucher token
//! ([`crate::encode_token`]): the one encoding correct in both of
//! iroh-relay's carriages (the header and the `?token=` fallback).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use prost::Message;

use crate::{DeviceCert, RelayVoucher};

/// The connect-token format version this crate builds and accepts. A new
/// version is refused BY NAME, never silently read.
pub const CONNECT_TOKEN_FORMAT_VERSION: u32 = 1;

/// N8: the maximum connect-token length, in base64url characters, checked
/// before any decode. Ruled 2026-10-30 (the T8 PRD's rule 2: "the operator's
/// number"); the derivation is `connect_token_cap_derivation` in this
/// module's tests.
pub const CONNECT_TOKEN_MAX_LEN: usize = 4096;

/// The connect-token container. Field tags are **append-only from birth**;
/// the format is golden-vectored in `tests/vectors/`. Crate-private on
/// purpose: the only way in is [`decode_connect_token`], so the length cap
/// runs before every decode by construction, not by each caller's care.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct RelayConnectToken {
    /// See [`CONNECT_TOKEN_FORMAT_VERSION`]. A varint at tag 1, which is what
    /// keeps a connect token and a bare voucher token mutually undecodable.
    #[prost(uint32, tag = "1")]
    pub format_version: u32,
    /// The encoded [`RelayVoucher`] (a BASIC voucher, on a free relay).
    #[prost(bytes = "vec", tag = "2")]
    pub voucher: Vec<u8>,
    /// The encoded [`DeviceCert`]: the presenting seat's own cert.
    #[prost(bytes = "vec", tag = "3")]
    pub device_cert: Vec<u8>,
}

/// Why a connect token could not be built or read. Variants map 1:1 onto the
/// append-only reason strings ([`ConnectTokenError::reason`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConnectTokenError {
    /// The token is longer than [`CONNECT_TOKEN_MAX_LEN`] (at decode, before
    /// anything else; at encode, so a seat never builds one).
    #[error("connect token exceeds the length cap")]
    TooLong,
    /// The token is not base64url, the container or either artifact does not
    /// decode, or an artifact lacks its payload or its signature (at decode,
    /// and at encode so a seat never builds one).
    #[error("malformed connect token")]
    Malformed,
    /// The container's `format_version` is not [`CONNECT_TOKEN_FORMAT_VERSION`].
    #[error("unsupported connect token format_version")]
    UnsupportedVersion,
}

impl ConnectTokenError {
    /// The append-only reason string. Strings are frozen from birth; a new
    /// failure mode is a NEW variant + string, never a rename.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::TooLong => "too_long",
            Self::Malformed => "malformed",
            Self::UnsupportedVersion => "unsupported_version",
        }
    }
}

/// Both artifacts carry a payload and a signature. Checked on the DECODED
/// artifacts, never on the container's bytes: non-empty bytes can decode to
/// an empty artifact (only unknown or default fields), and such a token would
/// decode once and then refuse after a re-encode.
fn artifacts_present(voucher: &RelayVoucher, cert: &DeviceCert) -> bool {
    !voucher.payload.is_empty()
        && !voucher.signature.is_empty()
        && !cert.payload.is_empty()
        && !cert.root_sig.is_empty()
}

/// Build the base64url connect token for `voucher` and `cert`. Refuses an
/// artifact without its payload or signature ([`ConnectTokenError::Malformed`])
/// and a token over [`CONNECT_TOKEN_MAX_LEN`] ([`ConnectTokenError::TooLong`]).
/// Verifies nothing: the caller presents what it holds.
pub fn encode_connect_token(
    voucher: &RelayVoucher,
    cert: &DeviceCert,
) -> Result<String, ConnectTokenError> {
    if !artifacts_present(voucher, cert) {
        return Err(ConnectTokenError::Malformed);
    }
    let container = RelayConnectToken {
        format_version: CONNECT_TOKEN_FORMAT_VERSION,
        voucher: voucher.encode_to_vec(),
        device_cert: cert.encode_to_vec(),
    };
    let token = URL_SAFE_NO_PAD.encode(container.encode_to_vec());
    if token.len() > CONNECT_TOKEN_MAX_LEN {
        return Err(ConnectTokenError::TooLong);
    }
    Ok(token)
}

/// Read a connect token into its two artifacts, in order: the length cap, the
/// base64url and container decode, the version, then each artifact's decode
/// and its payload and signature. Whatever it returns re-encodes, under
/// [`encode_connect_token`], to a token that reads back the same.
/// Does NOT verify either artifact — the relay's admission does
/// (`verify_basic_voucher`, then `verify_cert` against the voucher's root).
pub fn decode_connect_token(token: &str) -> Result<(RelayVoucher, DeviceCert), ConnectTokenError> {
    if token.len() > CONNECT_TOKEN_MAX_LEN {
        return Err(ConnectTokenError::TooLong);
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(token)
        .map_err(|_| ConnectTokenError::Malformed)?;
    let container =
        RelayConnectToken::decode(bytes.as_slice()).map_err(|_| ConnectTokenError::Malformed)?;
    if container.format_version != CONNECT_TOKEN_FORMAT_VERSION {
        return Err(ConnectTokenError::UnsupportedVersion);
    }
    let voucher = RelayVoucher::decode(container.voucher.as_slice())
        .map_err(|_| ConnectTokenError::Malformed)?;
    let cert = DeviceCert::decode(container.device_cert.as_slice())
        .map_err(|_| ConnectTokenError::Malformed)?;
    if !artifacts_present(&voucher, &cert) {
        return Err(ConnectTokenError::Malformed);
    }
    Ok((voucher, cert))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CertPayload, RelayVoucherPayload, VOUCHER_TIER_BASIC};

    /// The largest voucher a pinned issuer can sign: every field at its
    /// maximum encoded width (the timestamps at `u64::MAX`, the widest varint).
    fn widest_voucher() -> RelayVoucher {
        RelayVoucher {
            payload: RelayVoucherPayload {
                format_version: 1,
                root_pub_sec1: vec![0x04; 65],
                tier: VOUCHER_TIER_BASIC,
                issued_at_unix: u64::MAX - 1,
                expires_at_unix: u64::MAX,
                issuer_key_id: vec![0xAA; 8],
            }
            .encode_to_vec(),
            signature: vec![0xBB; 64],
        }
    }

    /// A cert whose every fixed-width field is at its maximum encoded width,
    /// and whose three free-length fields carry what the caller gives.
    fn cert_with(user_id: &str, role: &str, routes: &[&str]) -> DeviceCert {
        DeviceCert {
            payload: CertPayload {
                endpoint_id: vec![0x11; 32],
                device_uuid: "00000000-0000-4000-8000-000000000000".to_string(),
                user_id: user_id.to_string(),
                role: role.to_string(),
                chain_depth: u32::MAX,
                allowed_routes: routes.iter().map(|r| r.to_string()).collect(),
                not_after_unix: u64::MAX,
                format_version: u32::MAX,
                capability_pubkey: vec![0x22; 32],
                transport_key_kind: u32::MAX,
                not_before_unix: u64::MAX,
                key_provenance: u32::MAX,
                issuer_key_sec1: vec![0x04; 65],
            }
            .encode_to_vec(),
            root_sig: vec![0xCC; 64],
        }
    }

    /// N8's derivation, measured rather than asserted from arithmetic: the
    /// widest voucher plus a cert with every fixed-width field at its widest
    /// encoding is the FIXED part of any token; what the cap leaves is the
    /// budget for the cert's three free-length fields (`user_id`, `role`,
    /// `allowed_routes`), which no verifier bounds today. The budget is in
    /// ENCODED bytes, shared by the three: each non-empty field, and each
    /// route entry, spends its own tag and length bytes from it, so
    /// `user_id` alone gets 2602 content bytes of the 2605, and many short
    /// routes get less content than few long ones.
    #[test]
    fn connect_token_cap_derivation() {
        let v = widest_voucher();
        assert_eq!(v.encode_to_vec().len(), 171, "the widest voucher");
        assert_eq!(
            cert_with("", "", &[]).encode_to_vec().len(),
            288,
            "the widest fixed cert"
        );
        let fixed = encode_connect_token(&v, &cert_with("", "", &[])).unwrap();
        assert_eq!(fixed.len(), 623, "the fixed part, in base64url characters");

        // The encoded budget the three fields share at the cap, measured over
        // two splits: one field alone, and all three with 68 routes. Each
        // fits at the budget and is refused one byte over it.
        let budget = 2605;
        let route = "r".repeat(20);
        let routes = vec![route.as_str(); 68];
        let role = "m".repeat(100);
        let splits: [(&str, &str, &[&str]); 2] =
            [("user_id alone", "", &[]), ("all three", &role, &routes)];
        let fixed_cert = cert_with("", "", &[]).encode_to_vec().len();
        for (name, role, routes) in splits {
            let with_user = |n: usize| cert_with(&"u".repeat(n), role, routes);
            // The user_id length that puts this split's encoding at `budget`.
            let mut n = 0;
            while with_user(n + 1).encode_to_vec().len() - fixed_cert <= budget {
                n += 1;
            }
            let at = with_user(n);
            assert_eq!(at.encode_to_vec().len() - fixed_cert, budget, "{name}");
            assert!(encode_connect_token(&v, &at).is_ok(), "{name}");
            assert_eq!(
                encode_connect_token(&v, &with_user(n + 1)).unwrap_err(),
                ConnectTokenError::TooLong,
                "{name}"
            );
            if routes.is_empty() {
                assert_eq!(n, 2602, "user_id's content bytes when it is alone");
            }
        }
    }

    #[test]
    fn round_trip_returns_both_artifacts_unchanged() {
        let v = widest_voucher();
        let c = cert_with("operator", "member", &[]);
        let token = encode_connect_token(&v, &c).unwrap();
        assert_eq!(decode_connect_token(&token).unwrap(), (v, c));
    }

    #[test]
    fn the_cap_runs_before_any_decode() {
        // Over-long garbage is refused for length, not as malformed: the cap
        // is the first check, so no decode work is spent on it.
        let garbage = "!".repeat(CONNECT_TOKEN_MAX_LEN + 1);
        assert_eq!(
            decode_connect_token(&garbage).unwrap_err(),
            ConnectTokenError::TooLong
        );
        // At the cap, the same bytes reach the decoder.
        let at_cap = "!".repeat(CONNECT_TOKEN_MAX_LEN);
        assert_eq!(
            decode_connect_token(&at_cap).unwrap_err(),
            ConnectTokenError::Malformed
        );
    }

    #[test]
    fn a_connect_token_and_a_bare_voucher_token_never_decode_as_each_other() {
        let v = widest_voucher();
        let token = encode_connect_token(&v, &cert_with("operator", "member", &[])).unwrap();
        assert_eq!(
            crate::decode_token(&token).unwrap_err(),
            crate::VoucherError::Malformed,
            "a paid relay reads a connect token as malformed"
        );
        assert_eq!(
            decode_connect_token(&crate::encode_token(&v)).unwrap_err(),
            ConnectTokenError::Malformed,
            "a free relay reads a bare voucher token as malformed"
        );
    }

    #[test]
    fn refusal_arms() {
        let v = widest_voucher().encode_to_vec();
        let c = cert_with("operator", "member", &[]).encode_to_vec();
        let enc = |t: RelayConnectToken| URL_SAFE_NO_PAD.encode(t.encode_to_vec());
        // Non-empty artifact bytes that decode to an EMPTY artifact: one
        // default-valued field (tag 1, length 0) — the fuzzer's first find.
        let empty_cert = vec![0x0a, 0x00];
        let sigless_voucher = RelayVoucher {
            payload: vec![0x08, 0x01],
            signature: vec![],
        }
        .encode_to_vec();
        let cases: [(&str, String, ConnectTokenError); 8] = [
            (
                "not base64url",
                "a+b/".to_string(),
                ConnectTokenError::Malformed,
            ),
            (
                "unknown version",
                enc(RelayConnectToken {
                    format_version: 2,
                    voucher: v.clone(),
                    device_cert: c.clone(),
                }),
                ConnectTokenError::UnsupportedVersion,
            ),
            (
                "absent version",
                enc(RelayConnectToken {
                    format_version: 0,
                    voucher: v.clone(),
                    device_cert: c.clone(),
                }),
                ConnectTokenError::UnsupportedVersion,
            ),
            (
                "no voucher",
                enc(RelayConnectToken {
                    format_version: 1,
                    voucher: vec![],
                    device_cert: c.clone(),
                }),
                ConnectTokenError::Malformed,
            ),
            (
                "no cert",
                enc(RelayConnectToken {
                    format_version: 1,
                    voucher: v.clone(),
                    device_cert: vec![],
                }),
                ConnectTokenError::Malformed,
            ),
            (
                "cert bytes decoding to an empty cert",
                enc(RelayConnectToken {
                    format_version: 1,
                    voucher: v.clone(),
                    device_cert: empty_cert,
                }),
                ConnectTokenError::Malformed,
            ),
            (
                "voucher without a signature",
                enc(RelayConnectToken {
                    format_version: 1,
                    voucher: sigless_voucher,
                    device_cert: c.clone(),
                }),
                ConnectTokenError::Malformed,
            ),
            (
                "undecodable cert",
                enc(RelayConnectToken {
                    format_version: 1,
                    voucher: v.clone(),
                    device_cert: vec![0xFF; 4],
                }),
                ConnectTokenError::Malformed,
            ),
        ];
        for (name, token, expected) in cases {
            assert_eq!(
                decode_connect_token(&token).unwrap_err(),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn encode_refuses_an_artifact_without_payload_or_signature() {
        let v = widest_voucher();
        let c = cert_with("operator", "member", &[]);
        let no_sig = RelayVoucher {
            signature: vec![],
            ..v.clone()
        };
        let no_payload = DeviceCert {
            payload: vec![],
            ..c.clone()
        };
        assert_eq!(
            encode_connect_token(&no_sig, &c).unwrap_err(),
            ConnectTokenError::Malformed
        );
        assert_eq!(
            encode_connect_token(&v, &no_payload).unwrap_err(),
            ConnectTokenError::Malformed
        );
    }

    #[test]
    fn reason_strings_are_the_frozen_vocabulary() {
        assert_eq!(ConnectTokenError::TooLong.reason(), "too_long");
        assert_eq!(ConnectTokenError::Malformed.reason(), "malformed");
        assert_eq!(
            ConnectTokenError::UnsupportedVersion.reason(),
            "unsupported_version"
        );
    }
}
