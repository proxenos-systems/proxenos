// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Swift `String` operations the ported texts depend on.

use unicode_segmentation::UnicodeSegmentation;

/// Swift's `value.prefix(n)`: the first `n` Characters, which are extended
/// grapheme clusters, not scalars or bytes.
pub(crate) fn prefix(value: &str, n: usize) -> &str {
    match value.grapheme_indices(true).nth(n) {
        Some((end, _)) => &value[..end],
        None => value,
    }
}

/// `Data(hexString:)`: an even count of hex digits of either case, else
/// `None`. The empty string is zero bytes.
pub(crate) fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    pairs
        .iter()
        .map(|[high, low]| Some(nibble(*high)? << 4 | nibble(*low)?))
        .collect()
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `Data.hexString`: lowercase, two digits a byte.
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
