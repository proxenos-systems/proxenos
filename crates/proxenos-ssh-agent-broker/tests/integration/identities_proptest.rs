// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `identities_table` (P3-5): for any upstream list and any
//! covered set, the kept entries are exactly the covered ones, in upstream
//! order, each commented with its own fingerprint; the encoder and the
//! parser are inverses.

use proptest::prelude::*;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::identities::{
    Coverage, Identity, encode_identities_answer, filter, parse_identities_answer,
};
use proxenos_ssh_agent_broker::message::reply;

/// The repo's case count. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

/// An upstream list: (blob, comment, "a grant covers this one").
fn upstream() -> impl Strategy<Value = Vec<(Vec<u8>, Vec<u8>, bool)>> {
    proptest::collection::vec(
        (
            proptest::collection::vec(any::<u8>(), 1..=64),
            proptest::collection::vec(any::<u8>(), 0..=32),
            any::<bool>(),
        ),
        0..=16,
    )
}

proptest! {
    #![proptest_config(cfg())]

    /// The filter keeps the covered sub-sequence (by fingerprint equality —
    /// a duplicate blob is covered with its twin), in order, comments
    /// rewritten; advisory keeps everything and counts the difference.
    #[test]
    fn the_kept_entries_are_the_covered_ones_in_order(
        list in upstream(),
        advisory in any::<bool>(),
    ) {
        let identities: Vec<Identity<'_>> = list
            .iter()
            .map(|(b, c, _)| Identity { blob: b, comment: c })
            .collect();
        let keys: Vec<Fingerprint> = list
            .iter()
            .filter(|(_, _, covered)| *covered)
            .map(|(b, _, _)| Fingerprint::of_blob(b))
            .collect();
        let coverage = Coverage { keys: &keys, advisory };
        // What the test computes, independently: no random blob is a
        // certificate (its first string would have to end in the suffix).
        let expected: Vec<&[u8]> = list
            .iter()
            .filter(|(b, _, _)| advisory || keys.contains(&Fingerprint::of_blob(b)))
            .map(|(b, _, _)| b.as_slice())
            .collect();
        let out = filter(&identities, &coverage).expect("small lists fit");
        prop_assert_eq!(out.frame[4], reply::IDENTITIES_ANSWER);
        let kept = parse_identities_answer(&out.frame[5..]).expect("the filter's output parses");
        let kept_blobs: Vec<&[u8]> = kept.iter().map(|i| i.blob).collect();
        prop_assert_eq!(&kept_blobs, &expected);
        for id in &kept {
            let fp = Fingerprint::of_blob(id.blob);
            prop_assert_eq!(id.comment, fp.as_str().as_bytes());
        }
        let n = u32::try_from(list.len()).unwrap();
        let c = out.counts;
        prop_assert_eq!(c.listed + c.withheld + c.withheld_certificates, n);
        prop_assert_eq!(c.withheld_certificates, 0);
        prop_assert_eq!(c.listed, u32::try_from(expected.len()).unwrap());
        if advisory {
            prop_assert_eq!(c.withheld, 0);
            let uncovered = list
                .iter()
                .filter(|(b, _, _)| !keys.contains(&Fingerprint::of_blob(b)))
                .count();
            prop_assert_eq!(c.would_withhold, u32::try_from(uncovered).unwrap());
        } else {
            prop_assert_eq!(c.would_withhold, 0);
        }
    }

    /// `parse(encode(x)) == x` for any list, and the frame is one
    /// IDENTITIES_ANSWER.
    #[test]
    fn encode_and_parse_are_inverses(list in upstream()) {
        let identities: Vec<Identity<'_>> = list
            .iter()
            .map(|(b, c, _)| Identity { blob: b, comment: c })
            .collect();
        let frame = encode_identities_answer(&identities).expect("small lists fit");
        prop_assert_eq!(frame[4], reply::IDENTITIES_ANSWER);
        let declared = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        prop_assert_eq!(declared + 4, frame.len());
        prop_assert_eq!(parse_identities_answer(&frame[5..]).unwrap(), identities);
    }
}
