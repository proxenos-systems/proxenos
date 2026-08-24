// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fleet-SSH doors (IPC tags 102–103, gortyn/2.2) against a REAL
//! `proxd`. The mesh-less case proves the production wiring the kernel
//! rig cannot: `main.rs` sets the pin store on EVERY daemon (tag 103
//! answers EMPTY, never `unavailable`) while the dial seam stays unset
//! without `[mesh]` (tag 102 answers `unavailable`). Runs identically in
//! the `--no-default-features` opt-out lane.

#![cfg(unix)]

use crate::common::{LiveDaemon, open_session, round_trip, serial_guard};
use anyhow::{Result, bail};
use proxenos_proto::ipc as proto;

const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

#[tokio::test]
async fn ssh_doors_on_a_mesh_less_daemon_answer_empty_pins_and_unavailable_dial() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    open_session(&mut d).await?;

    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SshKnownHosts(proto::SshKnownHostsRequest {
            host: format!("{SEAT}.mesh"),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SshKnownHosts(r) => {
            assert!(r.lines.is_empty(), "an unpinned seat is an EMPTY answer");
        }
        proto::server_frame::Body::Error(e) => bail!(
            "tag 103 must answer on every daemon (the pin store is set at startup); got {}: {}",
            e.code,
            e.message
        ),
        other => bail!("unexpected body: {other:?}"),
    }

    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SshDial(proto::SshDialRequest {
            target_device_uuid: SEAT.into(),
            target_service: String::new(),
            dial_capability_id: "not-consulted".into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::Error(e) => {
            assert_eq!(e.code, "unavailable");
            assert!(e.message.contains("not configured"), "{}", e.message);
        }
        other => bail!("a mesh-less daemon must refuse the dial unavailable; got {other:?}"),
    }

    // Still in RPC mode: the session closes cleanly.
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::Ping(proto::PingRequest {}),
    )
    .await?;
    assert!(matches!(body, proto::server_frame::Body::Ping(_)));
    Ok(())
}
