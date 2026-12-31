// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Two real `proxd` that say to each other what they have (`future/0102`): what `main.rs`
//! wires, the handler, the asking task and the table that tag 99 reads, seen from outside.

use super::rig::*;
use crate::common::{
    LiveDaemon, locate_proxenos_ssh_bin, open_session, round_trip, serial_guard, state_tempdir,
};
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use prost::Message as _;
use proxenos_audit::{AuditLog as _, AuditQuery};
use proxenos_mesh::{load_or_create_capability_key, load_or_create_transport_key};
use proxenos_mesh_cert::MeshRoot;
use proxenos_proto::{audit as audit_proto, ipc as proto};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// P1, with the default poll of 5 s. A new list and a new set, copied to one machine one
/// right after the other, are in force on the other within seconds, also if only the
/// machine that has them can dial. Before, the first question came before the set could be
/// given, and the next one 30 s later, or after 10 minutes.
#[tokio::test]
async fn a_new_list_and_set_reach_the_other_proxd_within_seconds() -> Result<()> {
    const POLL: Duration = Duration::from_secs(5);
    let _serial = serial_guard().await;
    let root = MeshRoot::generate();
    let dirs = [state_tempdir()?, state_tempdir()?];
    let subject = "00000000-0000-4000-8000-0000000000aa";
    let mut members = Vec::new();
    for ((_, dir), uuid) in dirs.iter().zip([TARGET, DIALER]) {
        let mesh = dir.path().join("mesh");
        let id = load_or_create_transport_key(&mesh.join("transport.key"))?.endpoint_id();
        let key = load_or_create_capability_key(&mesh.join("capability.key"))?;
        members.push((id, uuid, key.public_bytes().to_vec()));
    }
    let first = grant_set_bytes(&root, subject, 1, true);
    let mut paths = Vec::new();
    for (_, dir) in &dirs {
        let mesh = dir.path().join("mesh");
        std::fs::write(mesh.join("grant-set.bin"), &first)?;
        let files = ["root-pub.sec1", "snapshot.bin"].map(|name| mesh.join(name));
        std::fs::write(&files[0], root.root_public_sec1())?;
        std::fs::write(&files[1], snapshot_bytes_with_keys(&root, &members))?;
        paths.push(files);
    }
    let config = |[root_pub, snapshot]: &[std::path::PathBuf; 2]| {
        format!(
            "[mesh]\nroot_pub_path = {root_pub:?}\nsnapshot_path = {snapshot:?}\n\
             verifier_policy = \"allow-dev-software\"\nrelay_urls = []\nlan_discovery = false\n"
        )
    };
    let [target, dialer] = dirs;
    write_config(target.1.path(), &config(&paths[0]))?;
    let mut target = LiveDaemon::spawn_prepared(target, &[]).await?;
    open_session(&mut target).await?;
    let hints = dial_hints(&wait_installed(&mut target, TARGET).await?.bound_addrs);
    let peer = format!(
        "\n[[mesh.peers]]\nendpoint_id = \"{}\"\ndirect_hints = {hints:?}\n",
        proxenos_types::hex(&members[0].0),
    );
    write_config(dialer.1.path(), &(config(&paths[1]) + &peer))?;
    let giver = dialer.1.path().join("mesh");
    let mut dialer = LiveDaemon::spawn_prepared(dialer, &[]).await?;
    open_session(&mut dialer).await?;
    for seat in [&mut dialer, &mut target] {
        wait_grant_seq(seat, 1, Instant::now()).await?;
    }
    // Past the exchange at the start.
    tokio::time::sleep(POLL).await;

    std::fs::write(&paths[1][1], snapshot_bytes_at(&root, 2, &members))?;
    std::fs::write(
        giver.join("grant-set.bin"),
        grant_set_bytes(&root, subject, 2, false),
    )?;
    wait_grant_seq(&mut dialer, 2, Instant::now()).await?;
    let began = Instant::now();
    wait_grant_seq(&mut target, 2, began).await?;
    let took = began.elapsed();
    ensure!(took < Duration::from_secs(20), "it took {took:?}");
    let status = mesh_status(&mut target).await?;
    ensure!(status.installed_epoch == 2, "{status:?}");
    Ok(())
}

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
    // One of the two hands nothing on, the other says nothing about it.
    let off = format!("{mesh}serve_signed_state = false\n");
    write_config(target.1.path(), &off)?;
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
                let gives = Some(other == DIALER);
                ensure!(member.serves_signed_state == gives, "{member:?}");
                break;
            }
            ensure!(Instant::now() < deadline, "{other}: {member:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Ok(())
}

/// Test 25. A set put on one machine is in force on the other by itself. A session that
/// lives by a grant which that set leaves out ends there, and a new one is refused; also
/// after a restart without the machine's own file.
#[tokio::test]
async fn a_revocation_put_on_one_proxd_reaches_the_other_and_stays() -> Result<()> {
    let _serial = serial_guard().await;
    let Some(client) = locate_proxenos_ssh_bin() else {
        eprintln!("skip: proxenos-ssh is not built beside proxd (narrow -p run)");
        return Ok(());
    };
    let sshd_port = spawn_echo_held_sshd().await?;
    let host_key = format!("{HOST_KEY_ONE} root@target\n");
    let mut pair = boot_pair_with(client, sshd_port, &host_key, true).await?;

    // The dialer has no set of its own: it gets the target's.
    wait_grant_seq(&mut pair.dialer, 1, Instant::now()).await?;
    let mut held = spawn_client_held(&pair.client, &pair.dialer_state, &pair.host)?;
    held.stdin.write_all(b"hello\n").await?;
    let mut echo = [0; 6];
    tokio::time::timeout(PATIENCE, held.stdout.read_exact(&mut echo))
        .await
        .context("INSTRUMENT: the grant admits a session")??;
    ensure!(&echo == b"hello\n", "{echo:?}");

    // The set without the grant goes to the dialer's folder only.
    let revoked = grant_set_bytes(&pair.root, &pair.subject_user, 2, false);
    std::fs::write(pair.dialer_state.join("mesh/grant-set.bin"), &revoked)?;
    let ended = tokio::time::timeout(PATIENCE, held.child.wait()).await;
    let ended = ended.map_err(|_| anyhow!("the session lives on"))??;
    ensure!(!ended.success(), "{ended:?}");
    wait_grant_seq(&mut pair.target, 2, Instant::now()).await?;
    let refused = async |pair: &Pair, at: &str| -> Result<()> {
        let args = ["dial", pair.host.as_str()];
        let run = run_client(&pair.client, &pair.dialer_state, &args, b"hello\n").await?;
        ensure!(
            run.code != 0 && run.stdout.is_empty(),
            "{at}: {}",
            run.stderr
        );
        ensure!(
            run.stderr.contains("no_matching_grant"),
            "{at}: {}",
            run.stderr
        );
        Ok(())
    };
    refused(&pair, "before the restart").await?;

    // Its own file is gone, and what it saved is all that it starts with: the other proxd
    // is not running.
    let target_dir = pair.target.state_dir.path().to_path_buf();
    let kept = target_dir.join("mesh/grant-set.kept.bin");
    let deadline = Instant::now() + PATIENCE;
    while !std::fs::read(&kept).is_ok_and(|kept| kept == revoked) {
        ensure!(Instant::now() < deadline, "the set was not saved");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    std::fs::remove_file(&pair.grant_set_path)?;
    pair.dialer.kill().await?;
    pair.target.restart().await?;
    open_session(&mut pair.target).await?;
    let hints = dial_hints(&wait_installed(&mut pair.target, TARGET).await?.bound_addrs);
    wait_grant_seq(&mut pair.target, 2, Instant::now()).await?;
    let config = std::fs::read_to_string(pair.dialer_state.join("config.toml"))?;
    let (before, _) = config
        .split_once("direct_hints = ")
        .context("the dialer's hints")?;
    let config = format!("{before}direct_hints = {hints:?}\n");
    write_config(&pair.dialer_state, &config)?;
    pair.dialer.start_again().await?;
    open_session(&mut pair.dialer).await?;
    wait_installed(&mut pair.dialer, DIALER).await?;
    refused(&pair, "after the restart").await?;

    let (_store, audit) = pair.target.shutdown_and_open_audit().await?;
    let rows = audit.query(AuditQuery::default()).await?;
    let mut installed = Vec::new();
    for row in rows
        .iter()
        .filter(|r| r.event_kind == "grant.set_installed")
    {
        let row = audit_proto::GrantSetInstalledPayload::decode(row.payload.as_slice())?;
        installed.push((row.seq, row.source, row.peer_device_uuid));
    }
    installed.sort();
    let row = |seq, source: &str, peer: &str| (seq, source.to_owned(), peer.to_owned());
    ensure!(
        installed
            == [
                row(1, "file", ""),
                row(2, "kept", ""),
                row(2, "peer", DIALER)
            ],
        "{installed:?}"
    );
    Ok(())
}
