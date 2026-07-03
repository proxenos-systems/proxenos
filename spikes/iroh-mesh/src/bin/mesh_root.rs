//! mesh-root — the phone-root stand-in (P-256 CA), byzantion/1.1 shape.
//!
//! `provision` emits a complete M1.1 artifacts directory in ONE invocation —
//! device iroh secrets, the pinned root public key, and BOTH membership
//! snapshots (stage 1 = everyone provisioned; stage 2 = one device revoked at
//! seq 1) — so the P-256 root private key never touches disk: it lives for
//! exactly this process, the same never-persisted property the H9 scenario
//! had in-process. The mid-run revocation event in an evidence run is a file
//! swap (copy `snapshot-2.bin` over the relay's live snapshot path).
//!
//! A `--stranger` device gets an iroh secret but NO cert — the valid-key,
//! non-member endpoint the M1.1 "unauthorized refused at the relay" criterion
//! dials with.

use iroh_mesh_spike::snapshot::{ArtifactsDir, Snapshot, hex_encode};
use proxenos_mesh_cert::{CertPayload, MeshRoot};
use rand_core::{OsRng, RngCore};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_VALIDITY_SECS: u64 = 30 * 24 * 3600;

fn usage() -> ! {
    eprintln!(
        "usage: mesh-root provision --out <dir> --device <name>... \
         [--stranger <name>] [--revoke <name>] [--validity-secs <n>]\n\
         \n\
         Emits into <dir>: root-pub.sec1, <name>.secret + <name>.endpoint-id per\n\
         device (strangers get a secret but no cert), snapshot-1.bin (everyone\n\
         provisioned), and — with --revoke — snapshot-2.bin (that device revoked\n\
         at seq 1). The root private key is never written anywhere."
    );
    std::process::exit(2);
}

struct Args {
    out: std::path::PathBuf,
    devices: Vec<String>,
    strangers: Vec<String>,
    revoke: Option<String>,
    validity_secs: u64,
}

fn parse_args() -> Args {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("provision") {
        usage();
    }
    let mut out = None;
    let mut devices = Vec::new();
    let mut strangers = Vec::new();
    let mut revoke = None;
    let mut validity_secs = DEFAULT_VALIDITY_SECS;
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--out" => out = Some(value().into()),
            "--device" => devices.push(value()),
            "--stranger" => strangers.push(value()),
            "--revoke" => revoke = Some(value()),
            "--validity-secs" => {
                validity_secs = value().parse().unwrap_or_else(|_| usage());
            }
            _ => usage(),
        }
    }
    let Some(out) = out else { usage() };
    if devices.is_empty() {
        usage();
    }
    if let Some(r) = &revoke
        && !devices.contains(r)
    {
        eprintln!("--revoke {r}: not one of the provisioned --device names");
        std::process::exit(2);
    }
    Args {
        out,
        devices,
        strangers,
        revoke,
        validity_secs,
    }
}

fn main() -> anyhow::Result<()> {
    let args = parse_args();
    std::fs::create_dir_all(&args.out)?;
    let dir = ArtifactsDir(args.out.clone());

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let root = MeshRoot::generate();
    std::fs::write(dir.root_pub_path(), root.root_public_sec1())?;

    let mut certs = Vec::new();
    for (name, minted) in args
        .devices
        .iter()
        .map(|d| (d, true))
        .chain(args.strangers.iter().map(|s| (s, false)))
    {
        let mut seed = [0u8; 32];
        OsRng.fill_bytes(&mut seed);
        let secret = iroh::SecretKey::from_bytes(&seed);
        let endpoint_id = *secret.public().as_bytes();
        std::fs::write(dir.secret_path(name), hex_encode(&seed))?;
        std::fs::write(dir.endpoint_id_path(name), hex_encode(&endpoint_id))?;
        if minted {
            certs.push(root.mint(CertPayload {
                endpoint_id: endpoint_id.to_vec(),
                device_uuid: name.clone(),
                user_id: "operator".to_string(),
                role: "member".to_string(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: now + args.validity_secs,
                format_version: 0, // stamped by mint
                capability_pubkey: vec![],
                transport_key_kind: 0, // stamped by mint
                not_before_unix: 0,
            })?);
        }
        println!(
            "{name}: endpoint_id={} ({})",
            hex_encode(&endpoint_id),
            if minted {
                "member"
            } else {
                "stranger — no cert"
            }
        );
    }

    let stage1 = Snapshot {
        certs: certs.clone(),
        revocation: None,
    };
    stage1.save(&dir.snapshot_path(1))?;
    println!(
        "snapshot-1.bin: {} member cert(s), no revocation",
        certs.len()
    );

    if let Some(revoked) = &args.revoke {
        let stage2 = Snapshot {
            certs,
            revocation: Some(root.sign_revocation(1, &[revoked.as_str()])),
        };
        stage2.save(&dir.snapshot_path(2))?;
        println!("snapshot-2.bin: {revoked} revoked at seq 1 (the mid-run swap artifact)");
    }

    println!(
        "root-pub.sec1 written; the root PRIVATE key was never persisted \
         (it dies with this process)"
    );
    Ok(())
}
