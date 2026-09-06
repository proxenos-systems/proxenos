// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Fuzz target `session_bind` (P3-4/P3-7): both halves from one input, each
//! a whole client connection driven through the `Rig` against the in-process
//! fake upstream, with the driver invariants I0–I4 (`assert_invariants`, PRD
//! gate G2) asserted after each.
//!
//! Raw: the bytes as ONE client stream against a healthy fake holding the
//! seeded key pool, driven twice with the script answering `Allow` to EVERY
//! sign effect — so on every seed the forward, the relay and the `upstream_*`
//! arms run, not only the deny arm:
//!
//! - covered = the pool ∪ the recorded user key's fingerprint: a recorded
//!   `SIGN_REQUEST` passes the coverage pre-check and reaches the fake, which
//!   does not hold the recorded key and refuses (`upstream_failed` /
//!   `upstream_refused`) — I1 counts that round trip against the fake's log,
//!   with its `key_covered` clause live;
//! - covered = the pool only: the same request must refuse `key_not_covered`
//!   before any verdict, and the fake must see a type 13 only for a key the
//!   pool holds (I1's sharpest form — a driver that lets an uncovered key
//!   through fails here on every committed seed, whatever the script says).
//!
//! Structured: the same bytes as `Unstructured` → a `covered` bitmask (bits
//! 0–3 pick which pool keys a grant covers, bit 4 the advisory posture) and a
//! `Vec<Op>` → `program` → the same `Rig` with the script the ops imply. With
//! the ops in hand, I2 is checked in full: every session-bound destination is
//! the verified bind's server key.
//!
//! Seeds: every recorded client→agent connection stream
//! (`fuzz/corpus/session_bind/`), connection 3 of `ssh-A-forwarded` — the
//! forwarding bind — included. `fuzz_seeds_table` drives every seed the way
//! the raw half does and pins the outcomes by name.

#![no_main]

use std::sync::OnceLock;

use arbitrary::{Arbitrary, Unstructured};
use libfuzzer_sys::fuzz_target;
use proxenos_ssh_agent_broker::connection::{Outcome, Record};
use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
use proxenos_ssh_agent_broker::generators::{
    FakeUpstream, Op, Rig, ScriptedVerdict, TestKey, assert_invariants, pool_keys, program,
};
use proxenos_ssh_agent_broker::message::kind;
use proxenos_ssh_agent_broker::session_bind::BoundBy;

/// The recorded user key's fingerprint (`tests/vectors/README.md`, every leg).
const RECORDED_USER_KEY_FP: &str = "SHA256:fjUxSWFMDpm2s2YfyyXwvLqFKOuvpGuvAaaciRDDFLE";

/// The generators' seeded pool, cloned once per process.
fn pool() -> &'static Vec<TestKey> {
    static POOL: OnceLock<Vec<TestKey>> = OnceLock::new();
    POOL.get_or_init(pool_keys)
}

fn pool_fps() -> Vec<Fingerprint> {
    pool()
        .iter()
        .map(|k| Fingerprint::of_blob(&k.public_blob()))
        .collect()
}

/// One raw drive: the pool fake, `covered`, every sign allowed.
fn drive_allowing(data: &[u8], covered: Vec<Fingerprint>) -> (Rig, Vec<Record>) {
    let allows = std::iter::repeat_n(ScriptedVerdict::Allow, data.len() / 5 + 1);
    let mut rig = Rig::new(FakeUpstream::new(pool().clone()), covered).with_script(allows);
    let records = rig.drive(data);
    (rig, records)
}

/// A sign record that came back from the upstream (I1's set).
fn via_upstream(r: &Record) -> bool {
    r.request == kind::SIGN_REQUEST
        && match &r.outcome {
            Outcome::Served => true,
            Outcome::Refused { reason, .. } => {
                *reason == "upstream_unavailable" || *reason == "upstream_failed"
            }
        }
}

fn raw(data: &[u8]) {
    // Rig 1: the recorded key covered — the forward and relay arms run.
    let mut covered = pool_fps();
    covered.push(Fingerprint::parse(RECORDED_USER_KEY_FP).expect("grant-shaped"));
    let (rig, records) = drive_allowing(data, covered);
    assert_invariants(&records, &rig);

    // Rig 2: the pool only covered — an uncovered key never reaches the fake.
    let pool = pool_fps();
    let (rig, records) = drive_allowing(data, pool.clone());
    assert_invariants(&records, &rig);
    let fake_signs = rig
        .fake()
        .seen()
        .iter()
        .filter(|&&t| t == kind::SIGN_REQUEST)
        .count();
    let pool_key_round_trips = records
        .iter()
        .filter(|r| via_upstream(r) && r.key_fp.as_ref().is_some_and(|fp| pool.contains(fp)))
        .count();
    assert_eq!(
        fake_signs, pool_key_round_trips,
        "I1: a key no grant covers reached the fake under enforcement"
    );
    for r in records.iter().filter(|r| r.request == kind::SIGN_REQUEST) {
        if r.key_fp.as_ref().is_some_and(|fp| !pool.contains(fp)) {
            assert!(
                !via_upstream(r),
                "I1: an uncovered key's request went upstream: {:?}",
                r.outcome
            );
        }
    }
}

/// The structured half's free fields.
#[derive(Arbitrary, Debug)]
struct Structured {
    covered: u8,
    ops: Vec<Op>,
}

fn structured(data: &[u8]) {
    let Ok(s) = Structured::arbitrary_take_rest(Unstructured::new(data)) else {
        return;
    };
    let (bytes, script, all) = program(&s.ops);
    let covered: Vec<Fingerprint> = all
        .into_iter()
        .enumerate()
        .filter(|(i, _)| s.covered & (1 << i) != 0)
        .map(|(_, fp)| fp)
        .collect();
    let advisory = s.covered & 0x10 != 0;
    let mut rig = Rig::new(FakeUpstream::new(pool().clone()), covered).with_script(script);
    if advisory {
        rig = rig.advisory();
    }
    let records = rig.drive(&bytes);
    assert_invariants(&records, &rig);
    // Every op is one well-formed frame, so every op has its record.
    assert_eq!(records.len(), s.ops.len(), "one record per op");
    // I1, with the ops in hand: the fake signs at most once per allowed op.
    let allowed = s
        .ops
        .iter()
        .filter(|op| matches!(op, Op::Sign { allow: true, .. }))
        .count();
    let fake_signs = rig
        .fake()
        .seen()
        .iter()
        .filter(|&&t| t == kind::SIGN_REQUEST)
        .count();
    assert!(
        fake_signs <= allowed,
        "I1: {fake_signs} sign(s) reached the fake, {allowed} allowed"
    );
    // I2, with the ops in hand: the verified bind is the first non-forwarding
    // bind before any forwarding one; every session-bound destination is that
    // server's key.
    let mut verified: Option<Fingerprint> = None;
    for op in &s.ops {
        match op {
            Op::Bind {
                forwarding: true, ..
            } => break,
            Op::Bind {
                server,
                forwarding: false,
            } if verified.is_none() => {
                let key = &pool()[usize::from(server.0) % pool().len()];
                verified = Some(Fingerprint::of_blob(&key.public_blob()));
            }
            _ => {}
        }
    }
    for r in &records {
        let Some(ctx) = &r.context else {
            continue;
        };
        if matches!(ctx.bound_by, Some(BoundBy::SessionBind | BoundBy::Both)) {
            assert_eq!(
                ctx.dest_hostkey_fp, verified,
                "I2: a session-bound destination that is not the verified bind's key"
            );
        }
    }
}

fuzz_target!(|data: &[u8]| {
    raw(data);
    structured(data);
});
