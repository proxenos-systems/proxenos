// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Structural dump of an installed `SignedSnapshot` artifact — the
//! COMPOSER'S view. Deliberately verification-free (the same discipline as
//! `compose-request --installed`), so it reads the v2 artifact the gortyn/1.1
//! transition starts from as well as every v3 artifact after. Members come
//! through [`ceremony::installed_members`] — the exact rows the composer
//! sees, INCLUDING revoked-but-carried certs, which a daemon's `fleet status`
//! filters out; the delta between the two views is the standing-revocation
//! set the B4 runbook must disposition before composing. JSON on stdout.
//!
//!   cargo run --example dump_members -- <snapshot.bin>
//!
//! [`ceremony::installed_members`]: iroh_mesh_spike::ceremony::installed_members

fn main() -> anyhow::Result<()> {
    let path = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("usage: dump_members <snapshot.bin>  (JSON on stdout)"))?;
    let bytes = std::fs::read(&path)?;
    let installed = iroh_mesh_spike::ceremony::installed_members(&bytes)?;
    let (epoch, members, revoked) = (installed.epoch, &installed.members, &installed.revoked);
    let out = serde_json::json!({
        "epoch": epoch,
        "format_version": installed.format_version,
        "member_count": members.len(),
        "members": members
            .iter()
            .map(|(uuid, endpoint, capability)| serde_json::json!({
                "device_uuid": uuid,
                "endpoint_id": endpoint,
                "capability_pubkey": capability,
            }))
            .collect::<Vec<_>>(),
        "revoked_device_uuids": revoked,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}
