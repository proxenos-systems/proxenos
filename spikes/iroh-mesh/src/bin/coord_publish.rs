// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! coord-publish — the Mac-side publisher over `proxenos/coord/1`
//! (byzantion/2.2): the ceremony's distribution leg.
//!
//! Publishes a root-signed `SignedSnapshot` to a running agora as an
//! ORDINARY MEMBER (any-member publish — agora verifies on ingest against
//! ITS pinned anchor; hygiene, not trust), and `fetch`-probes what agora
//! currently serves (the m22 criteria read the arms back). Drives the
//! GRADUATED protocol crate (`proxenos_mesh::coord`) — never a spike copy —
//! so the recorded evidence exercises the code that ships. byzantion/2.3's
//! phone ceremony plugs its snapshot output into `publish` unchanged.
//!
//! The publisher's own identity is a provisioned member device (its id must
//! be in the snapshot that admits it — symmetric admission, the join-packet
//! rule; agora's id must be in that snapshot too, or the DIAL side refuses).
//!
//! Output contract (the m22 aggregator parses these lines):
//!   `publish_sent ts_unix_ms=<ms>`
//!   `RESULT ts_unix_ms=<ms> publish installed epoch=<n>`     (exit 0)
//!   `RESULT ts_unix_ms=<ms> publish refused reason=<r>`      (exit 3)
//!   `RESULT ts_unix_ms=<ms> fetch newer epoch=<n> verified=<bool>`
//!   `RESULT ts_unix_ms=<ms> fetch not_newer|send_me_yours`
//!   `RESULT ts_unix_ms=<ms> fetch refused reason=<r>`        (all fetch: exit 0)
//! Transport/protocol failure exits 1; usage exits 2.

use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh_mesh_spike::snapshot::hex_decode32;
use prost::Message;
use proxenos_ipc::{AdmissionHook, IrohTransport, MeshConn, MeshTransport};
use proxenos_mesh::COORD_ALPN;
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, FetchRequest, PublishRequest, coord_request, coord_response,
    read_frame, write_frame,
};
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, VerifierPolicy};

/// Generous outer bound per network step (relay dial can take seconds).
const PATIENCE: Duration = Duration::from_secs(30);

fn usage() -> ! {
    eprintln!(
        "usage:\n\
         coord-publish publish --snapshot <file> --secret <hex-seed-file> \\\n\
         \x20   --root-pub <file> --agora-id <64-hex | file> \\\n\
         \x20   [--relay-url <url>] [--lan] [--policy production|allow-dev-software]\n\
         coord-publish fetch --claim-epoch <n> --snapshot <file> --secret <f> \\\n\
         \x20   --root-pub <f> --agora-id <id> [--relay-url <url>] [--lan] [--policy <p>]\n\
         \n\
         `--snapshot` is the publish payload AND the admission set (fetch uses\n\
         it for admission only). Dial needs --relay-url and/or --lan (mDNS\n\
         lookup under the `proxenosv1` service — the LAN-coordinator posture\n\
         and the pre-cutover smoke). Policy defaults to allow-dev-software —\n\
         the software-root m22 posture, named per run; 2.4 passes production."
    );
    std::process::exit(2);
}

struct Args {
    cmd: String,
    snapshot: std::path::PathBuf,
    secret: std::path::PathBuf,
    root_pub: std::path::PathBuf,
    agora_id: String,
    relay_url: Option<String>,
    lan: bool,
    hints: Vec<std::net::SocketAddr>,
    claim_epoch: u64,
    policy: VerifierPolicy,
}

fn parse_args() -> Args {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| usage());
    if cmd != "publish" && cmd != "fetch" {
        usage();
    }
    let (mut snapshot, mut secret, mut root_pub, mut agora_id, mut relay_url) =
        (None, None, None, None, None);
    let mut lan = false;
    let mut hints: Vec<std::net::SocketAddr> = Vec::new();
    let mut claim_epoch = 0u64;
    let mut policy = VerifierPolicy::AllowDevSoftware;
    while let Some(flag) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--snapshot" => snapshot = Some(value().into()),
            "--secret" => secret = Some(value().into()),
            "--root-pub" => root_pub = Some(value().into()),
            "--agora-id" => agora_id = Some(value()),
            "--relay-url" => relay_url = Some(value()),
            "--lan" => lan = true,
            "--hint" => hints.push(value().parse().unwrap_or_else(|_| usage())),
            "--claim-epoch" => claim_epoch = value().parse().unwrap_or_else(|_| usage()),
            "--policy" => {
                policy = match value().as_str() {
                    "production" => VerifierPolicy::Production,
                    "allow-dev-software" => VerifierPolicy::AllowDevSoftware,
                    _ => usage(),
                }
            }
            _ => usage(),
        }
    }
    let (Some(snapshot), Some(secret), Some(root_pub), Some(agora_id)) =
        (snapshot, secret, root_pub, agora_id)
    else {
        usage()
    };
    if relay_url.is_none() && !lan && hints.is_empty() {
        eprintln!("need --relay-url, --lan, and/or --hint to reach agora");
        usage();
    }
    Args {
        cmd,
        snapshot,
        secret,
        root_pub,
        agora_id,
        relay_url,
        lan,
        hints,
        claim_epoch,
        policy,
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `--agora-id`: a 64-hex string, or a file holding one (the artifacts'
/// `<name>.endpoint-id` convenience shape).
fn resolve_id(arg: &str) -> anyhow::Result<[u8; 32]> {
    let text = if std::path::Path::new(arg).exists() {
        std::fs::read_to_string(arg)?
    } else {
        arg.to_string()
    };
    hex_decode32(text.trim())
        .ok_or_else(|| anyhow::anyhow!("--agora-id {arg}: not 32 hex-encoded bytes"))
}

fn load_secret(path: &std::path::Path) -> anyhow::Result<iroh::SecretKey> {
    let hex = std::fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
    let bytes = hex_decode32(hex.trim())
        .ok_or_else(|| anyhow::anyhow!("{}: not 32 hex-encoded bytes", path.display()))?;
    Ok(iroh::SecretKey::from_bytes(&bytes))
}

async fn round_trip(conn: &Arc<dyn MeshConn>, req: CoordRequest) -> anyhow::Result<CoordResponse> {
    tokio::time::timeout(PATIENCE, async {
        let mut stream = conn
            .open_stream()
            .await
            .map_err(|e| anyhow::anyhow!("open stream: {e}"))?;
        write_frame(&mut stream, &req)
            .await
            .map_err(|e| anyhow::anyhow!("write frame: {e}"))?;
        read_frame(&mut stream)
            .await
            .map_err(|e| anyhow::anyhow!("read frame: {e}"))
    })
    .await
    .map_err(|_| anyhow::anyhow!("coord round-trip timed out ({PATIENCE:?})"))?
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args = parse_args();

    let snapshot_bytes = std::fs::read(&args.snapshot)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", args.snapshot.display()))?;
    let root_pub = std::fs::read(&args.root_pub)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", args.root_pub.display()))?;
    let snapshot = SignedSnapshot::decode(snapshot_bytes.as_slice())
        .map_err(|e| anyhow::anyhow!("decode {}: {e}", args.snapshot.display()))?;

    // The admission set: the carried snapshot, verified under the NAMED
    // policy against the pinned root — the same set both sides gate on.
    let set = AuthorizedSet::from_snapshot(&snapshot, &root_pub, now_secs(), args.policy)
        .map_err(|e| anyhow::anyhow!("admission snapshot failed verification: {e}"))?;
    println!(
        "admission: epoch={} members={} policy={:?}",
        set.epoch(),
        set.len(),
        args.policy
    );

    let secret = load_secret(&args.secret)?;
    let agora_id = resolve_id(&args.agora_id)?;
    let relay = match &args.relay_url {
        Some(url) => iroh::RelayMode::Custom(
            iroh::RelayMap::try_from_iter([url.as_str()])
                .map_err(|e| anyhow::anyhow!("--relay-url {url}: {e}"))?,
        ),
        None => iroh::RelayMode::Disabled,
    };

    let transport = IrohTransport::bind(
        secret,
        vec![COORD_ALPN.to_vec()],
        relay,
        AdmissionHook::new(Arc::new(RwLock::new(set))),
        /* loopback_only= */ false,
        args.lan
            .then_some(proxenos_mesh::LAN_DISCOVERY_SERVICE_NAME),
    )
    .await
    .map_err(|e| anyhow::anyhow!("bind endpoint: {e}"))?;

    let dial = async {
        match &args.relay_url {
            Some(url) => {
                transport
                    .dial_with_relay(agora_id, url, &args.hints, COORD_ALPN)
                    .await
            }
            None => transport.dial(agora_id, &args.hints, COORD_ALPN).await,
        }
    };
    let conn: Arc<dyn MeshConn> = Arc::from(
        tokio::time::timeout(PATIENCE, dial)
            .await
            .map_err(|_| anyhow::anyhow!("dial timed out ({PATIENCE:?})"))?
            .map_err(|e| anyhow::anyhow!("dial agora: {e}"))?,
    );

    let exit = match args.cmd.as_str() {
        "publish" => {
            println!("publish_sent ts_unix_ms={}", now_ms());
            let resp = round_trip(
                &conn,
                CoordRequest {
                    body: Some(coord_request::Body::Publish(PublishRequest {
                        snapshot: snapshot_bytes.clone(),
                    })),
                },
            )
            .await?;
            match resp.body {
                Some(coord_response::Body::Installed(p)) => {
                    println!(
                        "RESULT ts_unix_ms={} publish installed epoch={}",
                        now_ms(),
                        p.epoch
                    );
                    0
                }
                Some(coord_response::Body::PublishRefused(r)) => {
                    println!(
                        "RESULT ts_unix_ms={} publish refused reason={}",
                        now_ms(),
                        r.reason
                    );
                    3
                }
                other => anyhow::bail!("unexpected publish response: {other:?}"),
            }
        }
        "fetch" => {
            let resp = round_trip(
                &conn,
                CoordRequest {
                    body: Some(coord_request::Body::Fetch(FetchRequest {
                        authority_key_sec1: root_pub.clone(),
                        installed_epoch: args.claim_epoch,
                    })),
                },
            )
            .await?;
            match resp.body {
                Some(coord_response::Body::Newer(n)) => {
                    // The probe VERIFIES what agora serves (pinned root, named
                    // policy) — a claim about served bytes, not trust in agora.
                    let verified =
                        SignedSnapshot::decode(n.snapshot.as_slice())
                            .ok()
                            .and_then(|s| {
                                AuthorizedSet::from_snapshot(&s, &root_pub, now_secs(), args.policy)
                                    .ok()
                            });
                    match verified {
                        Some(served) => println!(
                            "RESULT ts_unix_ms={} fetch newer epoch={} verified=true",
                            now_ms(),
                            served.epoch()
                        ),
                        None => println!(
                            "RESULT ts_unix_ms={} fetch newer epoch=? verified=false",
                            now_ms()
                        ),
                    }
                    0
                }
                Some(coord_response::Body::NotNewer(_)) => {
                    println!("RESULT ts_unix_ms={} fetch not_newer", now_ms());
                    0
                }
                Some(coord_response::Body::SendMeYours(_)) => {
                    println!("RESULT ts_unix_ms={} fetch send_me_yours", now_ms());
                    0
                }
                Some(coord_response::Body::FetchRefused(r)) => {
                    println!(
                        "RESULT ts_unix_ms={} fetch refused reason={}",
                        now_ms(),
                        r.reason
                    );
                    0
                }
                other => anyhow::bail!("unexpected fetch response: {other:?}"),
            }
        }
        _ => unreachable!(),
    };

    conn.close(proxenos_mesh::CLOSE_SHUTDOWN, b"done");
    std::process::exit(exit);
}
