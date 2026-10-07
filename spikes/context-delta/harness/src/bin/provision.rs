// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! provision — mint the spike's software mesh root + member artifacts
//! (milestone 3), the `mesh-root provision` shape from the iroh spike.
//!
//! Emits into `--out` (default `mesh-fixtures/`, gitignored):
//! `root-pub.sec1`, `<device>.secret` (hex iroh Ed25519 seed),
//! `<device>.endpoint-id` (hex), `<device>.capability.{key,pub}` (the v2
//! cert payload requires a capability pubkey per member — unused on the
//! spike ALPN, emitted for payload completeness), and `snapshot-1.bin`
//! (epoch 1, everyone provisioned). The P-256 root PRIVATE key is never
//! persisted — it dies with this process (the standing precedent).
//!
//! This is the spike's OWN root and membership: never fsn1, never the live
//! fleet's snapshots or epochs (the fleet is at epoch 13 and stays there).
//!
//! Usage: cargo run --bin provision -- [--out mesh-fixtures] \
//!   [--device initiator --device node]

use std::time::{SystemTime, UNIX_EPOCH};

use prost::Message;
use proxenos_context_canon::hex as hex32;
use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot};
use rand_core::{OsRng, RngCore};

const VALIDITY_SECS: u64 = 30 * 24 * 3600;

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut out = std::path::PathBuf::from(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mesh-fixtures"),
    );
    let mut devices: Vec<String> = Vec::new();
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().expect("--out <dir>").into(),
            "--device" => devices.push(it.next().expect("--device <name>").clone()),
            other => anyhow::bail!("unknown flag {other}"),
        }
    }
    if devices.is_empty() {
        devices = vec!["initiator".into(), "node".into()];
    }

    std::fs::create_dir_all(&out)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let root = MeshRoot::generate();
    std::fs::write(out.join("root-pub.sec1"), root.root_public_sec1())?;

    let mut certs = Vec::new();
    for name in &devices {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let secret = iroh::SecretKey::from_bytes(&seed);
        let endpoint_id = *secret.public().as_bytes();
        std::fs::write(out.join(format!("{name}.secret")), hex_encode(&seed))?;
        std::fs::write(
            out.join(format!("{name}.endpoint-id")),
            hex32(&endpoint_id),
        )?;
        let mut cap_seed = [0u8; 32];
        OsRng.fill_bytes(&mut cap_seed);
        let cap_key = CapabilityKey::from_seed(&cap_seed);
        std::fs::write(
            out.join(format!("{name}.capability.key")),
            hex_encode(&cap_seed),
        )?;
        std::fs::write(
            out.join(format!("{name}.capability.pub")),
            hex_encode(&cap_key.public_bytes()),
        )?;
        certs.push(root.mint(CertPayload {
            endpoint_id: endpoint_id.to_vec(),
            device_uuid: name.clone(),
            user_id: "spike-operator".to_string(),
            role: "member".to_string(),
            chain_depth: 1,
            allowed_routes: vec![],
            not_after_unix: now + VALIDITY_SECS,
            format_version: 0, // stamped by mint
            capability_pubkey: cap_key.public_bytes().to_vec(),
            transport_key_kind: 0, // stamped by mint
            not_before_unix: 0,
            key_provenance: 0,       // stamped by mint (dev_software)
            issuer_key_sec1: vec![], // stamped by mint (self-rooted)
        })?);
        println!("{name}: endpoint_id={}", hex32(&endpoint_id));
    }

    let snapshot = root.sign_snapshot(1, &certs, &[])?;
    std::fs::write(out.join("snapshot-1.bin"), snapshot.encode_to_vec())?;
    println!(
        "snapshot-1.bin: epoch 1 — {} member cert(s); root-pub.sec1 written; \
         the root PRIVATE key was never persisted",
        certs.len()
    );
    Ok(())
}
