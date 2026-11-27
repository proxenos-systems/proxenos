// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The root-key confirmation (the PRD's §The root-key confirmation, in the
//! operator's form rr-join-q5-1): the machine shows NOTHING of the root it
//! received until the person types the 16 characters the phone shows and they
//! match. A wrong entry says only that it did not match. After a match the
//! fingerprint may be shown. The unattended form takes the 16 characters as an
//! argument, compared the same way.
//!
//! Nothing in this module returns or formats the computed fingerprint except
//! [`fingerprint`] itself, whose one caller prints it only after
//! [`matches()`] is true.

use sha2::{Digest, Sha256};

/// The root's fingerprint as the phone shows it (`RootQR.swift`
/// `RootFingerprint.short`): the first 8 bytes of SHA-256 over the 65-byte
/// SEC1 key, as 16 lowercase hex characters in four groups of 4.
pub fn fingerprint(root_pub: &[u8]) -> String {
    let hex = proxenos_types::hex(&Sha256::digest(root_pub)[..8]);
    [&hex[0..4], &hex[4..8], &hex[8..12], &hex[12..16]].join(" ")
}

/// Whether `typed` is this root's fingerprint. Whitespace anywhere and letter
/// case are ignored; anything else (a missing or extra character, a dash)
/// does not match.
pub fn matches(root_pub: &[u8], typed: &str) -> bool {
    let typed: String = typed
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let expected: String = fingerprint(root_pub).replace(' ', "");
    typed == expected
}

/// The prompt shown before the person types (it carries nothing of the root).
pub const PROMPT: &str = "Type the 16 characters the phone shows under the mesh's root key: ";

/// What a wrong entry prints, all of it.
pub const NO_MATCH: &str = "That did not match.";

#[cfg(test)]
mod tests {
    use super::*;

    /// The rendering against an independently computed value: SHA-256 of
    /// sixty-five 0x04 bytes, first 8 bytes (Python hashlib).
    #[test]
    fn the_fingerprint_is_the_phones_rendering() {
        assert_eq!(fingerprint(&[4u8; 65]), "9bda 95bd a1ef 8f1b");
    }

    #[test]
    fn matching_ignores_whitespace_and_case_and_nothing_else() {
        let root = [9u8; 65];
        let fp = fingerprint(&root);
        let bare = fp.replace(' ', "");
        assert!(matches(&root, &fp));
        assert!(matches(&root, &bare.to_uppercase()));
        assert!(matches(
            &root,
            &format!("  {}\t{}\n", &bare[..8], &bare[8..])
        ));
        assert!(!matches(&root, &bare[..15]));
        assert!(!matches(&root, &format!("{bare}0")));
        assert!(!matches(&root, &fp.replace(' ', "-")));
        assert!(!matches(&root, ""));
        assert!(!matches(&[8u8; 65], &fp), "another root's fingerprint");
    }
}
