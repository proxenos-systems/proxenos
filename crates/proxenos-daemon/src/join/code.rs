// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join code (rr-join-j2-code-1): the short code a machine shows once its
//! join has verified and installed, which the person types into the phone.
//! The phone (J3) computes the same code from the snapshot it composed and the
//! machine's endpoint id, so the code says "this machine installed exactly
//! that snapshot". It is NOT an authentication against an attacker (the PRD:
//! it need not resist one); the 40 bits are a usability choice, unmeasured.
//!
//! Construction, pinned by `tests/vectors/join-code-v1.json`:
//! `SHA-256("proxenos/join-code/v1" || snapshot file bytes || endpoint id)`,
//! the first 40 bits as 8 Crockford base32 characters, most significant bit
//! first, in two groups of 4 separated by one space. The label and the
//! endpoint id are fixed width, so the snapshot needs no length framing.

use sha2::{Digest, Sha256};

/// The domain label, exactly as ruled (no terminator).
pub const JOIN_CODE_LABEL: &[u8] = b"proxenos/join-code/v1";

/// Crockford's base32 alphabet (no I, L, O, U).
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The join code over the INSTALLED snapshot file's exact bytes and this
/// machine's endpoint id.
pub fn join_code(snapshot_bytes: &[u8], endpoint_id: &[u8; 32]) -> String {
    let digest = Sha256::new()
        .chain_update(JOIN_CODE_LABEL)
        .chain_update(snapshot_bytes)
        .chain_update(endpoint_id)
        .finalize();
    let bits = digest[..5]
        .iter()
        .fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
    let chars: Vec<u8> = (0..8)
        .map(|i| CROCKFORD[((bits >> (35 - 5 * i)) & 0x1f) as usize])
        .collect();
    format!(
        "{} {}",
        std::str::from_utf8(&chars[..4]).expect("ascii"),
        std::str::from_utf8(&chars[4..]).expect("ascii")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed vectors are the cross-language contract with the phone:
    /// every vector's code is recomputed here from its inputs.
    #[test]
    fn join_code_matches_the_committed_vectors() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/vectors/join-code-v1.json")).unwrap();
        assert_eq!(
            file["domain_label"].as_str().unwrap().as_bytes(),
            JOIN_CODE_LABEL
        );
        let vectors = file["vectors"].as_array().unwrap();
        assert!(vectors.len() >= 4, "the vector file lost its vectors");
        for v in vectors {
            let snapshot = decode(v["snapshot_hex"].as_str().unwrap());
            let endpoint: [u8; 32] = decode(v["endpoint_id_hex"].as_str().unwrap())
                .try_into()
                .unwrap();
            assert_eq!(
                join_code(&snapshot, &endpoint),
                v["code"].as_str().unwrap(),
                "vector {}",
                v["name"]
            );
        }
    }

    /// The rendering: 9 characters, a space at index 4, every other one from
    /// the Crockford alphabet.
    #[test]
    fn the_code_is_two_groups_of_four_crockford_characters() {
        let code = join_code(b"any snapshot", &[7; 32]);
        assert_eq!(code.len(), 9);
        assert_eq!(code.as_bytes()[4], b' ');
        assert!(
            code.bytes()
                .enumerate()
                .all(|(i, b)| i == 4 || CROCKFORD.contains(&b)),
            "{code}"
        );
    }

    fn decode(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }
}
