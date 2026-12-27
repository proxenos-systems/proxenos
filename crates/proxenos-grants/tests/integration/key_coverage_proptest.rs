// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The local door's two coverage reads (gortyn/phase-6, P6-22) against an
//! INDEPENDENT oracle, over generated grant sets — the proptest twin of
//! `verify_table`'s `the_door_listing_reads_standing_and_allowance_keys_apart`.
//!
//! The oracle restates the rule from the PRD, not from the walk: a key is in
//! the STANDING set iff a current, in-ceiling, NOT human-in-loop record naming
//! this seat's own requests covers it; in the ALLOWANCE set iff a current,
//! in-ceiling, human-in-loop one does (the records the approval entry can
//! spend). A seat with no capability key has neither, and names nothing.
//! Budgets are never read. Three properties:
//!
//! 1. `standing` is exactly the pre-phase-6 read, [`covered_signing_keys`];
//! 2. both sets match the oracle, so a key covered both ways is in BOTH (the
//!    mixed tier exists), which the union of named keys cannot tell;
//! 3. the partition of the RECORDS: standing ∪ allowance ∪ the keys of the
//!    current over-ceiling records naming this seat IS the naming read,
//!    [`signing_records_naming`]'s keys — no current record is lost or
//!    double-classed.

use std::collections::BTreeSet;

use proptest::prelude::*;
use proxenos_grants::binding::{SIGN_KIND_SSHSIG, SshSigningBindingV1};
use proxenos_grants::{
    Binding, GrantClass, Requester, covered_signing_keys, signing_key_coverage,
    signing_records_naming,
};
use proxenos_mesh_cert::{GrantRecordPayload, MeshRoot, VerifiedGrantSet};

use crate::fixtures::*;

const CASES: u32 = 512;

const KEYS: [&str; 3] = [
    "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBA",
    "SHA256:CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCA",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Window {
    Current,
    Expired,
    OverCeiling,
}

#[derive(Debug, Clone)]
struct Spec {
    keys: Vec<usize>,
    human: bool,
    counted: bool,
    window: Window,
    /// The record names this seat's own requests (else only a peer's).
    names_self: bool,
}

fn specs() -> impl Strategy<Value = Vec<Spec>> {
    let one = (
        proptest::sample::subsequence((0..KEYS.len()).collect::<Vec<_>>(), 1..=KEYS.len()),
        any::<bool>(),
        any::<bool>(),
        prop_oneof![
            4 => Just(Window::Current),
            1 => Just(Window::Expired),
            1 => Just(Window::OverCeiling)
        ],
        prop_oneof![4 => Just(true), 1 => Just(false)],
    );
    proptest::collection::vec(one, 0..=5).prop_map(|rows| {
        rows.into_iter()
            .map(|(keys, human, counted, window, names_self)| Spec {
                keys,
                human,
                counted,
                window,
                names_self,
            })
            .collect()
    })
}

fn payload(i: usize, spec: &Spec) -> GrantRecordPayload {
    let binding = Binding::SshSigningV1(SshSigningBindingV1 {
        allow_self_requester: spec.names_self,
        requester_device_uuids: if spec.names_self {
            vec![]
        } else {
            vec![PEER.into()]
        },
        key_fingerprints: sorted(&spec.keys.iter().map(|k| KEYS[*k]).collect::<Vec<_>>()),
        kinds: vec![SIGN_KIND_SSHSIG.into()],
        sshsig_namespaces: vec!["git".into()],
        ..Default::default()
    });
    let mut p = record_payload(&format!("r{i}"), GrantClass::SshSigning, &binding);
    p.human_in_loop = spec.human;
    p.use_count = spec.counted.then_some(1);
    match spec.window {
        Window::Current => {}
        Window::Expired => {
            p.not_before_unix = NOW - 7200;
            p.expires_at_unix = NOW - 60;
        }
        Window::OverCeiling => {
            p.expires_at_unix = p.not_before_unix
                + proxenos_grants::class_max_validity_secs(GrantClass::SshSigning)
                + 1;
        }
    }
    p
}

fn ctx<'a>(
    snapshot: &'a proxenos_mesh_cert::AuthorizedSet,
    set: Option<&'a VerifiedGrantSet>,
    now: u64,
) -> proxenos_grants::VerifyCtx<'a> {
    proxenos_grants::VerifyCtx {
        snapshot,
        set,
        subject_user: USER,
        local_device_uuid: SEAT,
        local_endpoint_id: snapshot.endpoint_of(SEAT).unwrap_or([u8::MAX; 32]),
        now_unix: now,
        max_set_staleness_secs: proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS,
    }
}

fn oracle(specs: &[Spec], human: bool) -> Vec<String> {
    specs
        .iter()
        .filter(|s| s.names_self && s.window == Window::Current && s.human == human)
        .flat_map(|s| s.keys.iter().map(|k| KEYS[*k].to_owned()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    #[test]
    fn the_two_reads_match_the_oracle_and_the_naming_read(
        specs in specs(),
        seat_keyed in proptest::bool::weighted(0.8),
        peer_keyed in any::<bool>(),
    ) {
        let root = MeshRoot::generate();
        let snap = snapshot_of(
            &root,
            &[(SEAT, seat_keyed, NOW + 86_400), (PEER, peer_keyed, NOW + 86_400)],
        );
        let set: VerifiedGrantSet =
            signed_set(&root, specs.iter().enumerate().map(|(i, s)| payload(i, s)).collect());
        // On a seat with no capability key no record counts. A peer's key is no
        // part of this seat's own requests.
        let specs = if seat_keyed { specs } else { vec![] };
        let context = ctx(&snap, Some(&set), NOW);
        let coverage = signing_key_coverage(Requester::SelfSeat, &context);
        prop_assert_eq!(
            &coverage.standing,
            &covered_signing_keys(Requester::SelfSeat, &context),
            "the standing read is the pre-phase-6 read"
        );
        prop_assert_eq!(&coverage.standing, &oracle(&specs, false));
        prop_assert_eq!(&coverage.allowance, &oracle(&specs, true));
        let named: BTreeSet<String> = signing_records_naming(Requester::SelfSeat, &context)
            .map(|found| found.keys.into_iter().collect())
            .unwrap_or_default();
        let over_ceiling: BTreeSet<String> = specs
            .iter()
            .filter(|s| s.names_self && s.window == Window::OverCeiling)
            .flat_map(|s| s.keys.iter().map(|k| KEYS[*k].to_owned()))
            .collect();
        let classed: BTreeSet<String> = coverage
            .standing
            .iter()
            .chain(&coverage.allowance)
            .cloned()
            .chain(over_ceiling)
            .collect();
        prop_assert_eq!(classed, named, "the records partition into the three classes");
    }
}
