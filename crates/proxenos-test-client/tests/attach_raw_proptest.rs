// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `attach_raw_table.rs`: however the output frames split
//! the guest's bytes, the handshake gives the same result — the program's
//! bytes after the marker, untouched; what came before it, dropped; and no
//! input admitted until the last byte of the marker has arrived.

#[allow(dead_code)]
#[path = "../src/attach_raw.rs"]
mod attach_raw;

use attach_raw::RawRelay;
use proptest::prelude::*;

const NONCE: &str = "PXR0123456789abcdef0123456789abcdef";

/// Cut points into `len` bytes, sorted and deduplicated.
fn cuts(len: usize) -> impl Strategy<Value = Vec<usize>> {
    prop::collection::vec(0..=len, 0..8).prop_map(|mut v| {
        v.sort_unstable();
        v.dedup();
        v
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    #[test]
    fn chunking_never_changes_the_result(
        // The guest prints nothing before `stty`, but a prefix is still
        // dropped, never passed; it may not contain the nonce.
        prefix in prop::collection::vec(any::<u8>(), 0..64)
            .prop_filter("prefix holds no P", |p| !p.contains(&b'P')),
        suffix in prop::collection::vec(any::<u8>(), 0..512),
        seed_cuts in cuts(64 + 41 + 512),
    ) {
        let marker = format!("{NONCE}-READY").into_bytes();
        let whole: Vec<u8> = [&prefix[..], &marker, &suffix[..]].concat();
        let marker_end = prefix.len() + marker.len();
        let mut points: Vec<usize> = seed_cuts.into_iter().filter(|&c| c <= whole.len()).collect();
        points.push(whole.len());

        let mut relay = RawRelay::new(NONCE);
        let (mut stdout, mut dropped, mut start) = (Vec::new(), Vec::new(), 0);
        for end in points {
            if end < start {
                continue;
            }
            let step = relay.on_output(&whole[start..end]);
            prop_assert_eq!(step.error, None);
            stdout.extend(step.stdout);
            dropped.extend(step.dropped);
            // Input is admitted exactly when the marker is complete.
            prop_assert_eq!(relay.admits_stdin(), end >= marker_end);
            start = end;
        }
        prop_assert_eq!(stdout, suffix);
        prop_assert_eq!(dropped, prefix);
    }
}
