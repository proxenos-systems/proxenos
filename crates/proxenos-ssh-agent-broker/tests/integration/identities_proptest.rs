// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property twin of `identities_table` (P3-5): for any upstream list and any
//! covered set, the kept entries are exactly the covered ones, in upstream
//! order, each commented with its own fingerprint; the encoder and the
//! parser are inverses. gortyn/6.2 (P6-7): with the approval hook, the
//! pointer rides exactly the human-in-loop keys, and only at enforcement.

use proptest::prelude::*;
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::identities::{
    ApprovalKeys, ApprovalPointer, Coverage, Identity, encode_identities_answer, filter,
    parse_identities_answer,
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
        let coverage = Coverage {
            keys: &keys,
            advisory,
            approval: None,
        };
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

/// An upstream list for P6-7: (blob, comment, standing covers it,
/// a human-in-loop record covers it).
fn upstream_with_approval() -> impl Strategy<Value = Vec<(Vec<u8>, Vec<u8>, bool, bool)>> {
    proptest::collection::vec(
        (
            proptest::collection::vec(any::<u8>(), 1..=64),
            proptest::collection::vec(any::<u8>(), 0..=32),
            any::<bool>(),
            any::<bool>(),
        ),
        0..=16,
    )
}

proptest! {
    #![proptest_config(cfg())]

    /// gortyn/6.2 P6-7's twin: with the approval hook present, a key is
    /// listed iff a standing OR a human-in-loop record covers it (or the
    /// posture is advisory); its comment is exactly its fingerprint,
    /// followed by the sandbox's pointer iff a human-in-loop record covers it
    /// AND the posture enforces, and by `Unavailable`'s text otherwise — the
    /// hook marks the local door, every key of which carries a pointer at
    /// every posture (`future/0214`, the operator's Q5 ruling, 2026-11-04).
    /// So the only text beyond a fingerprint is one of the two fixed
    /// pointers, and no upstream comment byte survives.
    ///
    /// gortyn/6.4c (P6-22, Q13): and the ORDER is the three tiers at
    /// enforcement — standing only, mixed, allowance only, each in upstream
    /// order (a stable partition) — and the upstream order at advisory. 6.2
    /// pinned upstream order here while the order was still P6-22's.
    #[test]
    fn the_pointer_rides_exactly_the_human_in_loop_keys_at_enforcement(
        list in upstream_with_approval(),
        advisory in any::<bool>(),
        askable in any::<bool>(),
    ) {
        let identities: Vec<Identity<'_>> = list
            .iter()
            .map(|(b, c, _, _)| Identity { blob: b, comment: c })
            .collect();
        let standing: Vec<Fingerprint> = list
            .iter()
            .filter(|(_, _, s, _)| *s)
            .map(|(b, _, _, _)| Fingerprint::of_blob(b))
            .collect();
        let human_in_loop: Vec<Fingerprint> = list
            .iter()
            .filter(|(_, _, _, h)| *h)
            .map(|(b, _, _, _)| Fingerprint::of_blob(b))
            .collect();
        let pointer = if askable {
            ApprovalPointer::Askable
        } else {
            ApprovalPointer::Unavailable
        };
        let coverage = Coverage {
            keys: &standing,
            advisory,
            approval: Some(ApprovalKeys {
                keys: &human_in_loop,
                pointer,
            }),
        };
        let tier = |b: &[u8]| {
            let fp = Fingerprint::of_blob(b);
            match (advisory, standing.contains(&fp), human_in_loop.contains(&fp)) {
                (true, _, _) | (false, _, false) => 0,
                (false, true, true) => 1,
                (false, false, true) => 2,
            }
        };
        let covered: Vec<&[u8]> = list
            .iter()
            .filter(|(b, _, _, _)| {
                let fp = Fingerprint::of_blob(b);
                advisory || standing.contains(&fp) || human_in_loop.contains(&fp)
            })
            .map(|(b, _, _, _)| b.as_slice())
            .collect();
        let expected: Vec<&[u8]> = (0..=2)
            .flat_map(|t| covered.iter().copied().filter(move |b| tier(b) == t))
            .collect();
        let out = filter(&identities, &coverage).expect("small lists fit");
        let kept = parse_identities_answer(&out.frame[5..]).expect("the filter's output parses");
        let kept_blobs: Vec<&[u8]> = kept.iter().map(|i| i.blob).collect();
        prop_assert_eq!(&kept_blobs, &expected);
        for id in &kept {
            let fp = Fingerprint::of_blob(id.blob);
            let want = if !advisory && human_in_loop.contains(&fp) {
                format!("{fp} {}", pointer.text())
            } else {
                format!("{fp} {}", ApprovalPointer::Unavailable.text())
            };
            prop_assert_eq!(id.comment, want.as_bytes());
        }
    }
}
