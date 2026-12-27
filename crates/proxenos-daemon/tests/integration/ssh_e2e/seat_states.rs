// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Two real `proxd` that say to each other what they have (`future/0102`): what `main.rs`
//! wires, the handler, the asking task and the table that tag 99 reads, seen from outside.

use super::rig::*;
use crate::common::{LiveDaemon, open_session, round_trip, serial_guard, state_tempdir};
use anyhow::{Result, bail, ensure};
use proxenos_mesh::{load_or_create_capability_key, load_or_create_transport_key};
use proxenos_mesh_cert::MeshRoot;
use proxenos_proto::ipc as proto;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Each names the other and says that it has the same list and the same set. Only one of
/// them can dial: the other learns it from the exchange that it accepted.
#[tokio::test]
async fn two_proxd_show_that_the_other_has_the_same_list_and_set() -> Result<()> {
    let _serial = serial_guard().await;
    let shared = TempDir::new()?;
    let root = MeshRoot::generate();
    let dirs = [state_tempdir()?, state_tempdir()?];
    let mut members = Vec::new();
    for ((_, dir), uuid) in dirs.iter().zip([TARGET, DIALER]) {
        let mesh = dir.path().join("mesh");
        let id = load_or_create_transport_key(&mesh.join("transport.key"))?.endpoint_id();
        let key = load_or_create_capability_key(&mesh.join("capability.key"))?;
        members.push((id, uuid, key.public_bytes().to_vec()));
        std::fs::write(
            mesh.join("grant-set.bin"),
            grant_set_bytes(&root, "00000000-0000-4000-8000-0000000000aa", 4, true),
        )?;
    }
    // One set for both: a second signature would be another content.
    let set = std::fs::read(dirs[0].1.path().join("mesh/grant-set.bin"))?;
    std::fs::write(dirs[1].1.path().join("mesh/grant-set.bin"), set)?;
    let root_pub = shared.path().join("root-pub.sec1");
    let snapshot = shared.path().join("snapshot.bin");
    std::fs::write(&root_pub, root.root_public_sec1())?;
    std::fs::write(&snapshot, snapshot_bytes_with_keys(&root, &members))?;
    let mesh = format!(
        "[mesh]\nroot_pub_path = {root_pub:?}\nsnapshot_path = {snapshot:?}\n\
         snapshot_poll_secs = {SNAPSHOT_POLL_SECS}\nverifier_policy = \"allow-dev-software\"\n\
         relay_urls = []\nlan_discovery = false\n"
    );
    let [target, dialer] = dirs;
    write_config(target.1.path(), &mesh)?;
    let mut target = LiveDaemon::spawn_prepared(target, &[]).await?;
    open_session(&mut target).await?;
    let hints = dial_hints(&wait_installed(&mut target, TARGET).await?.bound_addrs);
    write_config(
        dialer.1.path(),
        &format!(
            "{mesh}\n[[mesh.peers]]\nendpoint_id = \"{}\"\ndirect_hints = {hints:?}\n",
            proxenos_types::hex(&members[0].0),
        ),
    )?;
    let mut dialer = LiveDaemon::spawn_prepared(dialer, &[]).await?;
    open_session(&mut dialer).await?;

    for (seat, other) in [(&mut dialer, TARGET), (&mut target, DIALER)] {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let id = seat.req_id();
            let ask = proto::client_frame::Body::QueryInstalledGrants(
                proto::QueryInstalledGrantsRequest {},
            );
            let answer = match round_trip(&mut seat.conn, id, ask).await? {
                proto::server_frame::Body::QueryInstalledGrants(answer) => answer,
                other => bail!("unexpected tag-99 answer: {other:?}"),
            };
            ensure!(answer.members.len() == 1, "{:?}", answer.members);
            let member = &answer.members[0];
            ensure!(member.device_uuid == other, "{member:?}");
            let has = |what: &Option<proto::SignedArtifactStateProto>, seq| {
                what.as_ref()
                    .is_some_and(|what| what.state == "in_force" && what.seq == Some(seq))
            };
            if has(&member.list, 1) && has(&member.set, 4) {
                ensure!(member.last_exchange_at_unix.is_some(), "{member:?}");
                ensure!(member.posture == "off", "{member:?}");
                break;
            }
            ensure!(Instant::now() < deadline, "{other}: {member:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Ok(())
}
