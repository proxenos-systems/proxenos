// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Case 2: the hosted relay's admission of a non-member, over REAL relay
//! connections on loopback (`common::hosted`).
//!
//! One slot's life, in order: the first machine at an EMPTY slot is admitted
//! inside the warming window and its publish fills the slot; then a
//! voucher-valid machine the slot's snapshot does not name is denied beside a
//! member that is admitted; then a machine named only by a NEWER snapshot
//! (the joining machine) is denied until a member publishes that snapshot,
//! and admitted after. Case 3's probe rides the same rig: the joining machine
//! cannot hand that snapshot to the coordinator itself, by either path.
//!
//! Demonstrations, run and cited as run; each refusal sits beside a positive
//! control in the same rig.

mod common;

use common::hosted::*;
use common::*;
use proxenos_ipc::MeshTransport as _;
use proxenos_mesh::COORD_ALPN;
use proxenos_mesh::coord::coord_response;
use proxenos_mesh_cert::{AuthorizedSet, MeshRoot};
use tempfile::TempDir;

const COORD: &str = "00000000-0000-4000-8000-0000000000c1";
const FIRST: &str = "00000000-0000-4000-8000-0000000000a1";
const SECOND: &str = "00000000-0000-4000-8000-0000000000a2";
const JOINER: &str = "00000000-0000-4000-8000-0000000000f1";

fn kinds(events: &[serde_json::Value]) -> Vec<String> {
    events
        .iter()
        .map(|e| {
            format!(
                "{}{}",
                e["event"].as_str().unwrap_or("?"),
                e["detail"]
                    .as_str()
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default()
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slots_life_warming_fill_nonmember_denied_joiner_admitted_after_a_member_publishes() {
    capture_logs();
    let dir = TempDir::new().unwrap();
    let hosted = Hosted::start(dir.path()).await;
    let root = MeshRoot::generate();
    let token = hosted.token(&root);

    let first_id = key_id(&dir.path().join("first"));
    let second_id = key_id(&dir.path().join("second"));
    let stranger_id = key_id(&dir.path().join("stranger"));
    let joiner_id = key_id(&dir.path().join("joiner"));
    let s1 = snapshot_bytes(
        &root,
        1,
        &[
            (hosted.coord_id, COORD),
            (first_id, FIRST),
            (second_id, SECOND),
        ],
    );
    let s2 = snapshot_bytes(
        &root,
        2,
        &[
            (hosted.coord_id, COORD),
            (first_id, FIRST),
            (second_id, SECOND),
            (joiner_id, JOINER),
        ],
    );
    let set1 = set_from(&s1, &root.root_public_sec1());
    let set2 = set_from(&s2, &root.root_public_sec1());

    // --- 2b. The first machine at an EMPTY slot: admitted while warming. ---
    assert!(
        hosted
            .registry
            .resolve_by_authority(&root.root_public_sec1())
            .is_none(),
        "no slot exists before the first voucher-valid connect"
    );
    let first = hosted
        .seat(&dir.path().join("first"), Some(&token), set1.clone())
        .await;
    let first_admitted = relay_connected(&first).await;
    let slot = hosted
        .registry
        .resolve_by_authority(&root.root_public_sec1())
        .expect("the voucher-valid connect created the slot");
    let warming_members = slot.is_member(&first_id);
    show(
        "2b first machine at an empty slot",
        &format!(
            "relay connected={first_admitted}\nfirst is a slot member before publish={warming_members}\n\
             relay events for first={:?}",
            kinds(&hosted.events_for(&first_id))
        ),
    );
    assert!(
        first_admitted,
        "the first machine is admitted at an empty slot"
    );
    assert!(!warming_members, "…by the warming arm, not membership");

    // Its publish, over the relay, fills the slot.
    let conn = dial_coord_via_relay(&first, &hosted)
        .await
        .expect("the warming member reaches the hosted coordinator");
    let bound = request(conn.as_ref(), fetch(&root.root_public_sec1(), 1))
        .await
        .expect("fetch");
    show(
        "2b fetch binding the session to the slot",
        &format!("{:?}", bound.body),
    );
    let resp = request(conn.as_ref(), publish(&s1)).await.expect("publish");
    let installed = matches!(resp.body, Some(coord_response::Body::Installed(_)));
    show("2b publish of epoch 1", &format!("{:?}", resp.body));
    assert!(installed, "the publish installs epoch 1 into the slot");
    assert!(
        slot.is_member(&first_id),
        "the slot is filled and names the first machine"
    );

    // --- 2a. A filled slot: a voucher-valid NON-member is denied … ---
    let stranger = hosted
        .seat(
            &dir.path().join("stranger"),
            Some(&token),
            AuthorizedSet::default(),
        )
        .await;
    let stranger_err = relay_error(&stranger).await;
    let stranger_connected = stranger.home_relay_status().iter().any(|(_, c, _)| *c);
    show(
        "2a stranger at a filled slot",
        &format!(
            "error={stranger_err:?}\nconnected={stranger_connected}\nrelay events={:?}",
            kinds(&hosted.events_for(&stranger_id))
        ),
    );
    assert!(
        stranger_err
            .as_deref()
            .is_some_and(|e| e.contains("endpoint not in mesh membership")),
        "the non-member is denied by the membership arm"
    );
    assert!(!stranger_connected);

    // … beside a member that is admitted (control).
    let second = hosted
        .seat(&dir.path().join("second"), Some(&token), set1.clone())
        .await;
    let second_admitted = relay_connected(&second).await;
    show(
        "2a member at a filled slot (control)",
        &format!(
            "connected={second_admitted}\nrelay events={:?}",
            kinds(&hosted.events_for(&second_id))
        ),
    );
    assert!(second_admitted, "a member of the filled slot is admitted");

    // --- 2c. The joining machine: named by epoch 2, the relay holds epoch 1. ---
    let joiner = hosted
        .seat(&dir.path().join("joiner"), Some(&token), set2.clone())
        .await;
    let joiner_err = relay_error(&joiner).await;
    show(
        "2c joiner before any member publishes epoch 2",
        &format!("error={joiner_err:?}"),
    );
    assert!(
        joiner_err
            .as_deref()
            .is_some_and(|e| e.contains("endpoint not in mesh membership")),
        "the joining machine holds the newer snapshot and a voucher, and is still denied"
    );

    // --- Case 3's probe: can the joiner hand epoch 2 to the coordinator? ---
    // (i) Through the relay: it has no relay path (denied above).
    let via_relay = dial_coord_via_relay(&joiner, &hosted).await;
    // (ii) Straight to the coordinator endpoint, by its loopback address: the
    // coordinator's hook admits members of any slot, or anyone while a slot
    // warms; this slot is filled and the joiner is in no slot.
    let direct = tokio::time::timeout(
        PATIENCE,
        joiner.dial(
            hosted.coord_id,
            &hosted.coord_transport.bound_sockets(),
            COORD_ALPN,
        ),
    )
    .await;
    // A dial "completes" on the dialer's side when ITS handshake does; the
    // coordinator's `after_handshake` verdict lands after. So the proof is
    // whether a request is served on it.
    let direct_text = match direct {
        Ok(Ok(c)) => {
            let served = request(c.as_ref(), fetch(&root.root_public_sec1(), 2)).await;
            match served {
                Ok(r) => format!("dial completed; fetch SERVED: {:?}", r.body),
                Err(e) => format!("dial completed on the dialer's side; fetch failed: {e:#}"),
            }
        }
        Ok(Err(e)) => format!("dial error: {e}"),
        Err(_) => "dial timed out".to_string(),
    };
    let joiner_hex = hex(&joiner_id);
    let coord_lines: Vec<String> = logs()
        .lines()
        .filter(|l| {
            l.contains(&joiner_hex) && (l.contains("conn_closed") || l.contains("unauthorized"))
        })
        .map(str::to_owned)
        .collect();
    show(
        "3 probe: the joiner submits epoch 2 itself",
        &format!(
            "via relay={:?}\ndirect to the coordinator endpoint={direct_text}\n\
             log lines naming the joiner's close:\n{}",
            via_relay.as_ref().err().map(|e| e.to_string()),
            coord_lines.join("\n")
        ),
    );
    assert!(via_relay.is_err(), "no relay path for the joiner");
    assert!(
        !direct_text.contains("SERVED"),
        "the coordinator endpoint serves nothing to the joiner"
    );
    assert!(
        !slot.is_member(&joiner_id),
        "the slot still does not name the joiner"
    );

    // --- 2c continued: a MEMBER publishes epoch 2 (the PRD's D1) … ---
    let resp2 = request(conn.as_ref(), publish(&s2))
        .await
        .expect("publish 2");
    show("2c member publishes epoch 2", &format!("{:?}", resp2.body));
    assert!(matches!(
        resp2.body,
        Some(coord_response::Body::Installed(_))
    ));
    assert!(
        slot.is_member(&joiner_id),
        "the relay's copy now names the joiner"
    );

    // … and the joining machine is admitted (a fresh bind, same key).
    drop(joiner);
    let joiner = hosted
        .seat(&dir.path().join("joiner"), Some(&token), set2)
        .await;
    let joiner_admitted = relay_connected(&joiner).await;
    show(
        "2c joiner after the member's publish",
        &format!(
            "connected={joiner_admitted}\nrelay events for joiner={:?}",
            kinds(&hosted.events_for(&joiner_id))
        ),
    );
    assert!(
        joiner_admitted,
        "named by the relay's copy, the joiner is admitted"
    );

    show(
        "all relay events, in order",
        &kinds(&hosted.events()).join("\n"),
    );
    hosted.stop();
}
