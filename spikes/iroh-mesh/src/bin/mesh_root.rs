//! mesh-root — the phone-root stand-in (P-256 CA), byzantion/1.2 shape.
//!
//! `provision` emits a complete artifacts directory in ONE invocation —
//! device iroh secrets, the pinned root public key, and BOTH membership
//! snapshots as byzantion/1.2 `SignedSnapshot`s (stage 1 = **epoch 1**,
//! everyone provisioned; stage 2 = **epoch 2**, one device revoked) — so the
//! P-256 root private key never touches disk: it lives for exactly this
//! process, the same never-persisted property the H9 scenario had in-process.
//! The mid-run revocation event in an evidence run is a file swap (copy
//! `snapshot-2.bin` over the relay's live snapshot path; the consumer's
//! install-iff-greater epoch check accepts 2 over 1 and refuses the reverse).
//!
//! A `--stranger` device gets an iroh secret but NO cert — the valid-key,
//! non-member endpoint the "unauthorized refused at the relay" criterion
//! dials with.
//!
//! `compose-request` (byzantion/3.3; v3 as of byzantion/5.2) composes the
//! ceremony request the REAL phone root signs, against an EXISTING fleet
//! artifacts dir: existing transport secrets are preserved (the live
//! fleet's endpoint ids must not change), missing ones are generated (the
//! throwaway seat's path), and capability keypairs are read-or-generated
//! beside each seat's transport artifacts — runbook step 1 and step 2 in
//! one idempotent invocation. The v3 relay ceiling is stated explicitly:
//! `--relay 'name=url[|region]'` per entry, or `--lan-only` for the
//! deliberate empty set — composing with NEITHER refuses, so a forgotten
//! ceiling can't silently cut the fleet's relay (the phone's diff screen
//! is the second gate).

use iroh_mesh_spike::ceremony::ceremony_request_v3;
use iroh_mesh_spike::m24::uuid_v4;
use iroh_mesh_spike::snapshot::{ArtifactsDir, hex_encode, save_signed_snapshot};
use proxenos_mesh_cert::{CapabilityKey, CertPayload, MeshRoot};
use rand_core::{OsRng, RngCore};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_VALIDITY_SECS: u64 = 30 * 24 * 3600;

fn usage() -> ! {
    eprintln!(
        "usage: mesh-root provision --out <dir> --device <name>... \
         [--stranger <name>] [--revoke <name>] [--validity-secs <n>]\n\
       mesh-root compose-request --artifacts <dir> --member <name>... --out <file>\n\
         (--relay 'name=url[|region]'... | --lan-only)\n\
         \n\
         provision emits into <dir>: root-pub.sec1, <name>.secret + <name>.endpoint-id +\n\
         <name>.capability.key + <name>.capability.pub per device (strangers get\n\
         keys but no cert), snapshot-1.bin (epoch 1 — everyone provisioned; member\n\
         certs carry their capability pubkey in the tag-9 slot), and — with\n\
         --revoke — snapshot-2.bin (epoch 2 — that device revoked). The root\n\
         private key is never written anywhere.\n\
         \n\
         compose-request writes a VERSION-3 ceremony request (fresh ceremony_id,\n\
         no epoch) for the named members + the STATED relay ceiling, preserving\n\
         existing transport secrets and reading-or-generating capability keypairs\n\
         in <dir>. The ceiling must be explicit: repeat --relay per entry, or pass\n\
         --lan-only for the deliberate empty set — neither refuses. An existing\n\
         --out file is preserved byte-identical (the on-device replay check\n\
         re-imports that exact artifact)."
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

struct ComposeArgs {
    artifacts: std::path::PathBuf,
    members: Vec<String>,
    out: std::path::PathBuf,
    /// The stated relay ceiling: `(name, url, region)` per `--relay`.
    relays: Vec<(String, String, Option<String>)>,
    /// The deliberate empty ceiling. Exactly one of `--relay.../--lan-only`
    /// shapes is required — an unstated ceiling refuses at parse.
    lan_only: bool,
}

/// One `--relay` value: `name=url[|region]`.
fn parse_relay(value: &str) -> (String, String, Option<String>) {
    let Some((name, rest)) = value.split_once('=') else {
        usage()
    };
    let (url, region) = match rest.split_once('|') {
        Some((url, region)) => (url, Some(region.to_string())),
        None => (rest, None),
    };
    if name.is_empty() || url.is_empty() {
        usage();
    }
    (name.to_string(), url.to_string(), region)
}

fn parse_compose_args(mut args: std::env::Args) -> ComposeArgs {
    let mut artifacts = None;
    let mut members = Vec::new();
    let mut out = None;
    let mut relays = Vec::new();
    let mut lan_only = false;
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--artifacts" => artifacts = Some(value().into()),
            "--member" => members.push(value()),
            "--out" => out = Some(value().into()),
            "--relay" => relays.push(parse_relay(&value())),
            "--lan-only" => lan_only = true,
            _ => usage(),
        }
    }
    let (Some(artifacts), Some(out)) = (artifacts, out) else {
        usage()
    };
    if members.is_empty() {
        usage();
    }
    // The ceiling must be STATED: relays given, or --lan-only, never both,
    // never neither (a forgotten flag must not compose an empty ceiling).
    if relays.is_empty() != lan_only {
        usage();
    }
    ComposeArgs {
        artifacts,
        members,
        out,
        relays,
        lan_only,
    }
}

/// Write with `create_new` + 0600 — key material never lands readable or
/// silently overwrites an existing artifact.
fn write_0600(path: &std::path::Path, bytes: &[u8]) -> anyhow::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut f = opts
        .open(path)
        .map_err(|e| anyhow::anyhow!("create {}: {e}", path.display()))?;
    std::io::Write::write_all(&mut f, bytes)?;
    Ok(())
}

fn compose_request(args: ComposeArgs) -> anyhow::Result<()> {
    std::fs::create_dir_all(&args.artifacts)?;
    let dir = ArtifactsDir(args.artifacts.clone());

    let mut members: Vec<(String, String, String)> = Vec::new();
    for name in &args.members {
        // Transport identity: existing = preserved (the live fleet's
        // endpoint ids must not change); missing = generated (the throwaway
        // seat's path).
        let endpoint_hex = if dir.secret_path(name).exists() {
            let id = *dir.secret(name)?.public().as_bytes();
            let hex = hex_encode(&id);
            println!("{name}: endpoint_id={hex} (existing — preserved)");
            hex
        } else {
            let mut seed = [0u8; 32];
            OsRng.fill_bytes(&mut seed);
            let secret = iroh::SecretKey::from_bytes(&seed);
            let hex = hex_encode(secret.public().as_bytes());
            write_0600(&dir.secret_path(name), hex_encode(&seed).as_bytes())?;
            println!("{name}: endpoint_id={hex} (generated)");
            hex
        };
        if !dir.endpoint_id_path(name).exists() {
            std::fs::write(dir.endpoint_id_path(name), &endpoint_hex)?;
        }

        // Capability keypair: read-or-generate beside the transport
        // artifacts (runbook step 1 — the `.key` file copies to a seat's
        // <state_dir>/mesh/capability.key at distribution time).
        let capability_hex = if dir.capability_secret_path(name).exists() {
            let hex = std::fs::read_to_string(dir.capability_secret_path(name))?;
            let seed: [u8; 32] = {
                let bytes = (0..hex.trim().len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex.trim()[i..i + 2], 16))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| {
                        anyhow::anyhow!("{}: not hex", dir.capability_secret_path(name).display())
                    })?;
                bytes.try_into().map_err(|_| {
                    anyhow::anyhow!(
                        "{}: not 32 hex-encoded bytes",
                        dir.capability_secret_path(name).display()
                    )
                })?
            };
            let hex = hex_encode(&CapabilityKey::from_seed(&seed).public_bytes());
            println!("{name}: capability_pubkey={hex} (existing — preserved)");
            hex
        } else {
            let mut seed = [0u8; 32];
            OsRng.fill_bytes(&mut seed);
            let key = CapabilityKey::from_seed(&seed);
            let hex = hex_encode(&key.public_bytes());
            write_0600(
                &dir.capability_secret_path(name),
                hex_encode(&seed).as_bytes(),
            )?;
            std::fs::write(dir.capability_pub_path(name), &hex)?;
            println!("{name}: capability_pubkey={hex} (generated)");
            hex
        };
        if !dir.capability_pub_path(name).exists() {
            std::fs::write(dir.capability_pub_path(name), &capability_hex)?;
        }

        members.push((name.clone(), endpoint_hex, capability_hex));
    }

    if args.out.exists() {
        println!(
            "{}: existing — preserved byte-identical (the on-device replay \
             check re-imports that exact artifact; delete it to compose fresh)",
            args.out.display()
        );
        return Ok(());
    }
    let mut id_bytes = [0u8; 16];
    OsRng.fill_bytes(&mut id_bytes);
    let request = ceremony_request_v3(&uuid_v4(id_bytes), &members, &args.relays);
    std::fs::write(&args.out, serde_json::to_vec_pretty(&request)?)?;
    println!(
        "wrote {} (version 3, {} members, {} relays{}, fresh ceremony_id)",
        args.out.display(),
        members.len(),
        args.relays.len(),
        if args.lan_only { " — LAN-only" } else { "" }
    );
    Ok(())
}

fn parse_provision_args(mut args: std::env::Args) -> Args {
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
    let mut argv = std::env::args();
    let _bin = argv.next();
    match argv.next().as_deref() {
        Some("provision") => provision(parse_provision_args(argv)),
        Some("compose-request") => compose_request(parse_compose_args(argv)),
        _ => usage(),
    }
}

fn provision(args: Args) -> anyhow::Result<()> {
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
        // byzantion/3.1: the distinct capability keypair, emitted for every
        // device (strangers too — symmetric with the transport secret; a
        // stranger's is the non-member-issuer negative-test artifact).
        let mut cap_seed = [0u8; 32];
        OsRng.fill_bytes(&mut cap_seed);
        let cap_key = CapabilityKey::from_seed(&cap_seed);
        std::fs::write(dir.capability_secret_path(name), hex_encode(&cap_seed))?;
        std::fs::write(
            dir.capability_pub_path(name),
            hex_encode(&cap_key.public_bytes()),
        )?;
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
                // byzantion/3.1: dev-provisioned certs attest the capability
                // key emitted beside them — the self-consistent artifact set
                // (the real fleet gets this via the epoch-4 ceremony).
                capability_pubkey: cap_key.public_bytes().to_vec(),
                transport_key_kind: 0, // stamped by mint
                not_before_unix: 0,
                key_provenance: 0,       // stamped by mint (dev_software)
                issuer_key_sec1: vec![], // stamped by mint (self-rooted)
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

    let stage1 = root.sign_snapshot(1, &certs, &[]);
    save_signed_snapshot(&stage1, &dir.snapshot_path(1))?;
    println!(
        "snapshot-1.bin: epoch 1 — {} member cert(s), no revocation",
        certs.len()
    );

    if let Some(revoked) = &args.revoke {
        let stage2 = root.sign_snapshot(2, &certs, &[revoked.as_str()]);
        save_signed_snapshot(&stage2, &dir.snapshot_path(2))?;
        println!("snapshot-2.bin: epoch 2 — {revoked} revoked (the mid-run swap artifact)");
    }

    println!(
        "root-pub.sec1 written; the root PRIVATE key was never persisted \
         (it dies with this process)"
    );
    Ok(())
}
