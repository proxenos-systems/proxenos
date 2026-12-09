// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `attach_raw_table.rs`: however the output frames split
//! the guest's bytes, the handshake gives the same result — the program's
//! bytes after the marker, untouched; what came before it, dropped; and no
//! input admitted until the last byte of the marker has arrived. A refusal
//! marker is never held as the guest's output, however it was split.

#[allow(dead_code)]
#[path = "../src/attach_raw.rs"]
mod attach_raw;

use attach_raw::{RawError, RawRelay};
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

fn marker() -> Vec<u8> {
    format!("{NONCE}-READY").into_bytes()
}

fn first_at(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// What the guest might print before the marker: noise mixed with the
/// marker's own leading bytes (false starts), up to 24 parts. Kept only
/// when the marker first completes after it and it holds no refusal
/// marker.
fn guest_prefix() -> impl Strategy<Value = Vec<u8>> {
    let part = prop_oneof![
        any::<u8>().prop_map(|b| vec![b]),
        (1..marker().len()).prop_map(|k| marker()[..k].to_vec()),
    ];
    prop::collection::vec(part, 0..24)
        .prop_map(|parts| parts.concat())
        .prop_filter("the marker first completes after the prefix", |p| {
            let refusals = [format!("{NONCE}-NOSTTY"), format!("{NONCE}-STTYFAIL")];
            first_at(&[&p[..], &marker()[..]].concat(), &marker()) == Some(p.len())
                && refusals.iter().all(|r| first_at(p, r.as_bytes()).is_none())
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    #[test]
    fn chunking_never_changes_the_result(
        // The guest prints nothing before `stty`, but a prefix is still
        // dropped, never passed, false starts of the marker included.
        prefix in guest_prefix(),
        suffix in prop::collection::vec(any::<u8>(), 0..512),
        seed_cuts in cuts(24 * 40 + 41 + 512),
    ) {
        let marker = marker();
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

    #[test]
    fn a_refusal_marker_is_never_held_however_it_is_split(
        stty_failed in any::<bool>(),
        parts in prop::collection::vec(refusal_prefix_part(), 0..24),
        // 24 heads of at most 43 bytes (the longest marker's), then a
        // refusal marker of at most 44.
        seed_cuts in cuts(24 * 43 + 44),
    ) {
        let (suffix, error) = if stty_failed {
            ("STTYFAIL", RawError::SttyFailed)
        } else {
            ("NOSTTY", RawError::NoStty)
        };
        let refusal = format!("{NONCE}-{suffix}").into_bytes();
        let prefix = parts.concat();
        let whole: Vec<u8> = [&prefix[..], &refusal].concat();
        // The refusal first completes at the end, and nothing else does.
        prop_assume!(first_at(&whole, &refusal) == Some(prefix.len()));
        for other in [marker(), format!("{NONCE}-NOSTTY").into_bytes(), format!("{NONCE}-STTYFAIL").into_bytes()] {
            prop_assume!(other == refusal || first_at(&whole, &other).is_none());
        }
        let mut points: Vec<usize> = seed_cuts.into_iter().filter(|&c| c < whole.len()).collect();
        points.push(whole.len());

        let mut relay = RawRelay::new(NONCE);
        let mut start = 0;
        for end in points {
            if end <= start {
                continue;
            }
            let step = relay.on_output(&whole[start..end]);
            let want = (end == whole.len()).then(|| error.clone());
            prop_assert_eq!(step.error, want);
            start = end;
        }
        prop_assert_eq!(relay.held(), &prefix[..]);
    }
}

/// One part of what the guest prints before a refusal marker: a byte, or
/// the leading bytes of any of the run's markers (false starts).
fn refusal_prefix_part() -> impl Strategy<Value = Vec<u8>> {
    let heads = |m: Vec<u8>| (1..m.len()).prop_map(move |k| m[..k].to_vec());
    prop_oneof![
        any::<u8>().prop_map(|b| vec![b]),
        heads(marker()),
        heads(format!("{NONCE}-NOSTTY").into_bytes()),
        heads(format!("{NONCE}-STTYFAIL").into_bytes()),
    ]
}
