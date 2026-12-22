// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.4 C7 end-to-end test: drive `proxenos-test-client cap
//! arm-agent-forward` as a real subprocess against a live `proxd`.
//!
//! The unit tests beside the verb pin the payload BYTES and the selection
//! rule; this suite pins what only a real daemon can answer:
//!
//! - both halves land as User-bound rows that OUTLIVE the session that issued
//!   them (every CLI invocation opens and closes its own session, so every
//!   read below is from a fresh one — a session-bound issue would vanish);
//! - the `user:live` scope the verb depends on exists and is narrow;
//! - the per-half guard: a second arm of the SAME seat refuses, while a
//!   second SEAT reuses the seatless tag-28 half rather than minting a
//!   second one;
//! - revoking the tag-29 half disarms that seat and nothing else.
//!
//! The CLI binary is located as a sibling of `proxd`; under a narrow
//! `-p proxenos-daemon` run it may be unbuilt, so the test self-skips (CI
//! runs `--workspace`, where it is present).

use crate::common::*;
use anyhow::Result;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::capabilities as cap_proto;
use serde_json::Value;
use std::path::Path;
use std::process::Output;

/// The key-holding seat this suite arms for, and a second one for the
/// tag-28 reuse leg. Canonical lowercase hyphenated, as the verb demands.
const SEAT_A: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
const SEAT_B: &str = "1b2c3d4e-5f6a-4b8c-9d0e-1f2a3b4c5d6e";

fn cli_err(out: &Output) -> String {
    assert!(
        !out.status.success(),
        "expected failure; stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn arm(state_dir: &Path, seat: &str) -> Output {
    run_cli(state_dir, &["cap", "arm-agent-forward", seat])
}

/// `(capability_id, state)` for one half of an arm verb's output.
fn half<'a>(armed: &'a Value, kind: &str) -> (&'a str, &'a str) {
    let h = &armed[kind];
    (
        h["capability_id"].as_str().expect("a capability id"),
        h["state"].as_str().expect("issued | reused"),
    )
}

/// Read a capability back from a FRESH session and return its decoded grant
/// beside its summary.
fn read_back(state_dir: &Path, id: &str) -> (Value, cap_proto::CapabilityGrantProto) {
    let got = cli_ok(&run_cli(state_dir, &["cap", "get", id]));
    let bytes = B64
        .decode(
            got["grant_payload_base64"]
                .as_str()
                .expect("cap get prints the payload"),
        )
        .expect("the payload is base64");
    let grant = cap_proto::CapabilityGrantProto::decode(&bytes[..]).expect("a capability grant");
    (got["summary"].clone(), grant)
}

fn live_ids(state_dir: &Path) -> Vec<String> {
    cli_ok(&run_cli(
        state_dir,
        &["cap", "list", "--scope", "user:live"],
    ))
    .as_array()
    .expect("cap list is a JSON array")
    .iter()
    .map(|c| c["id"].as_str().expect("an id").to_string())
    .collect()
}

#[tokio::test]
async fn arming_the_host_agent_door_through_cli() -> Result<()> {
    let _serial = serial_guard().await;
    if locate_test_client_bin().is_none() {
        eprintln!(
            "skipping arming_the_host_agent_door_through_cli: proxenos-test-client binary not \
             found (run via `cargo test --workspace`)"
        );
        return Ok(());
    }
    let d = LiveDaemon::spawn().await?;
    let state_dir = d.state_dir.path().to_path_buf();

    // --- a fresh owner has no armed pair: the scope answers, and it is empty.
    assert!(
        live_ids(&state_dir).is_empty(),
        "the seeded owner capabilities are session-bound, so nothing is user-live yet"
    );

    // --- the arm itself: both halves issued, tag 29 first.
    let armed = cli_ok(&arm(&state_dir, SEAT_A));
    assert_eq!(armed["seat"], SEAT_A);
    assert_eq!(armed["label"], format!("ssh-agent-forward:{SEAT_A}"));
    let (forward_a, state) = half(&armed, "agent_forward");
    assert_eq!(state, "issued");
    let (presence, state) = half(&armed, "agent_brokering");
    assert_eq!(state, "issued");
    let (forward_a, presence) = (forward_a.to_string(), presence.to_string());

    // --- both rows survive the issuing session's close, which is what makes
    //     them arming material at all: this read is a NEW session.
    let (summary, grant) = read_back(&state_dir, &forward_a);
    assert_eq!(summary["binding"], "user");
    assert_eq!(summary["grant_kind"], "agent_forward");
    assert_eq!(summary["expires_at"], Value::Null, "no expiry: {summary}");
    assert_eq!(summary["revoked"], false);
    match grant.variant {
        Some(cap_proto::capability_grant_proto::Variant::AgentForward(g)) => {
            assert_eq!(g.target_device_uuids, vec![SEAT_A.to_string()]);
        }
        other => panic!("expected an AgentForward grant, got {other:?}"),
    }
    let (summary, grant) = read_back(&state_dir, &presence);
    assert_eq!(summary["binding"], "user");
    assert_eq!(summary["grant_kind"], "agent_brokering");
    assert!(matches!(
        grant.variant,
        Some(cap_proto::capability_grant_proto::Variant::AgentBrokering(
            _
        ))
    ));

    // --- the scope the verb runs on now sees exactly the two halves.
    let live = live_ids(&state_dir);
    assert_eq!(live.len(), 2, "two halves and nothing else: {live:?}");

    // --- arming the SAME seat again refuses, naming both halves and the
    //     revoke that disarms.
    let err = cli_err(&arm(&state_dir, SEAT_A));
    assert!(err.contains("already armed"), "{err}");
    assert!(err.contains(&forward_a), "{err}");
    assert!(err.contains(&presence), "{err}");
    assert!(
        err.contains(&format!("cap revoke {forward_a}")),
        "the refusal must carry the copyable disarm line: {err}"
    );
    assert_eq!(
        live_ids(&state_dir).len(),
        2,
        "a refused arm issues nothing"
    );

    // --- a SECOND seat reuses the seatless tag-28 half rather than minting a
    //     second one. This is the per-half guard: "refuse while either half is
    //     live" would have forced disarming seat A to arm seat B.
    let armed_b = cli_ok(&arm(&state_dir, SEAT_B));
    let (forward_b, state) = half(&armed_b, "agent_forward");
    assert_eq!(state, "issued");
    assert_ne!(forward_b, forward_a);
    let (presence_b, state) = half(&armed_b, "agent_brokering");
    assert_eq!(state, "reused");
    assert_eq!(
        presence_b, presence,
        "the same tag-28 row, not a second one"
    );
    let forward_b = forward_b.to_string();
    let (_, grant) = read_back(&state_dir, &forward_b);
    match grant.variant {
        Some(cap_proto::capability_grant_proto::Variant::AgentForward(g)) => {
            assert_eq!(g.target_device_uuids, vec![SEAT_B.to_string()]);
        }
        other => panic!("expected an AgentForward grant, got {other:?}"),
    }

    // --- revoking seat A's tag-29 half disarms seat A and NOTHING else: the
    //     re-arm issues a fresh forward half and reuses the same presence one,
    //     and seat B's half is untouched.
    cli_ok(&run_cli(&state_dir, &["cap", "revoke", &forward_a]));
    let live = live_ids(&state_dir);
    assert!(!live.contains(&forward_a), "revoked is not live: {live:?}");
    assert!(live.contains(&forward_b));

    let rearmed = cli_ok(&arm(&state_dir, SEAT_A));
    let (forward_a2, state) = half(&rearmed, "agent_forward");
    assert_eq!(state, "issued");
    assert_ne!(forward_a2, forward_a, "a revoked row is never reused");
    let (presence_again, state) = half(&rearmed, "agent_brokering");
    assert_eq!(state, "reused");
    assert_eq!(presence_again, presence);

    // --- the seat is refused at the PARSE door, before any connection: this
    //     invocation names a state dir with no daemon at all, and still gets
    //     clap's exit 2 rather than a connection error.
    let nowhere = tempfile::tempdir()?;
    let out = run_cli(
        nowhere.path(),
        &["cap", "arm-agent-forward", &SEAT_A.to_uppercase()],
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "clap's usage exit; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("canonical"), "{err}");

    // --- the ORDER is tag 29 then tag 28, read off the audit chain.
    //
    // The forward half is the one whose CONTENT an older daemon can refuse
    // (an unknown grant variant), so it goes first: a refusal then leaves
    // nothing behind, where "presence first" would strand a seatless tag-28
    // row the operator never asked for. Nothing else in this suite can see
    // the order — both rows land in the same millisecond.
    let audit = SqliteAuditLog::open(open_side_pool(&state_dir).await?).await?;
    let issued = audit
        .query(AuditQuery {
            event_kind: Some("capability.issued".into()),
            limit: Some(1000),
            ..Default::default()
        })
        .await?;
    let label_a = format!("ssh-agent-forward:{SEAT_A}");
    let mut arm_a: Vec<audit_proto::CapabilityIssuedPayload> = issued
        .iter()
        .filter_map(|e| {
            audit_proto::CapabilityIssuedPayload::decode(&e.payload[..])
                .ok()
                .map(|p| (e.sequence, p))
        })
        .filter(|(_, p)| p.label == label_a)
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_values()
        .collect();
    assert_eq!(
        arm_a.len(),
        3,
        "seat A was armed, re-armed after a revoke, and refused once"
    );
    assert_eq!(arm_a[0].grant_kind, "agent_forward");
    assert_eq!(arm_a[1].grant_kind, "agent_brokering");
    for p in arm_a.drain(..) {
        assert_eq!(p.binding, "user", "the halves outlive the session");
        assert_eq!(p.expires_at, "", "the halves carry no expiry");
    }

    // Dropping `LiveDaemon` SIGKILLs and reaps the child; the audit above was
    // read from a side pool on the live WAL, so nothing here needs a graceful
    // stop.
    drop(d);
    Ok(())
}

/// A manually issued second pair still arms the door after either selected
/// pair is revoked. The CLI must show every qualifying row needed to disarm,
/// excluding another seat's forward row and rows already revoked.
#[tokio::test]
async fn an_already_armed_refusal_lists_every_qualifying_half() -> Result<()> {
    let _serial = serial_guard().await;
    if locate_test_client_bin().is_none() {
        eprintln!("skipping: build proxenos-test-client before this integration test");
        return Ok(());
    }
    let d = LiveDaemon::spawn().await?;
    let state_dir = d.state_dir.path();
    let armed = cli_ok(&arm(state_dir, SEAT_A));
    let forward = half(&armed, "agent_forward").0.to_string();
    let presence = half(&armed, "agent_brokering").0.to_string();
    let mut duplicates = Vec::new();
    for original in [&forward, &presence] {
        let (_, grant) = read_back(state_dir, original);
        let payload = B64.encode(grant.encode_to_vec());
        let issued = cli_ok(&run_cli(
            state_dir,
            &[
                "cap",
                "issue",
                "--grant-base64",
                &payload,
                "--binding",
                "user",
                "--label",
                "a deliberately duplicated half",
            ],
        ));
        duplicates.push(issued["capability_id"].as_str().unwrap().to_string());
    }
    let armed_b = cli_ok(&arm(state_dir, SEAT_B));
    let other_seat = half(&armed_b, "agent_forward").0;
    let before = live_ids(state_dir);
    assert_eq!(before.len(), 5);

    let error = cli_err(&arm(state_dir, SEAT_A));
    for id in [&forward, &presence, &duplicates[0], &duplicates[1]] {
        assert!(
            error.contains(&format!("cap revoke {id}")),
            "missing a qualifying half {id}: {error}"
        );
    }
    assert!(
        !error.contains(other_seat),
        "another seat's forward half: {error}"
    );
    assert!(error.contains("ALL agent_forward"), "{error}");
    assert!(error.contains("ALL agent_brokering"), "{error}");
    assert!(
        !error.contains("EITHER half"),
        "one revoke can leave authority: {error}"
    );
    assert_eq!(
        live_ids(state_dir),
        before,
        "the refusal must issue nothing"
    );

    cli_ok(&run_cli(state_dir, &["cap", "revoke", &forward]));
    let error = cli_err(&arm(state_dir, SEAT_A));
    assert!(
        !error.contains(&forward),
        "a revoked row must disappear: {error}"
    );
    assert!(
        error.contains(&duplicates[0]),
        "the surviving half still arms: {error}"
    );
    Ok(())
}
