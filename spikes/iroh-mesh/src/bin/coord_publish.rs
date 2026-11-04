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
//! A publish that REVOKES (future/0056 item 5; release-readiness grant-plane
//! Part B(ii)) is not durable until the coordinator's boot file is refreshed:
//! agora keeps membership in RAM and restarts onto that file, so a skipped
//! refresh admits the revoked device again at the next restart
//! (`owed/release-readiness/t13/48`). So `publish` states its baseline, the
//! snapshot that is DURABLE now: `--previous <snapshot.bin>` is the snapshot
//! agora's boot file holds (self-hosted), or the last snapshot published
//! (a hosted tenant, which has no boot file); `--no-previous` is the first
//! publish to a coordinator that holds nothing. When the publish takes a
//! member key away from that baseline it ends with exit 4 and names the
//! durable step for the coordinator the operator STATES with `--target
//! hosted|self-hosted` (required then, refused with usage when absent),
//! unless the operator passes `--durable-confirmed`. The baseline is a FILE the
//! operator names, never what the coordinator serves: members re-feed it
//! within one poll, so it can hold an epoch the boot file never got, and only
//! the boot file is what agora restarts onto (grant-plane-14, after a
//! served-epoch heuristic steered the operator away from it). Two prefetch
//! answers are acted on: `Newer` under `--no-previous` (the coordinator
//! already holds an epoch, so this is no first publish) refuses with usage,
//! and `send_me_yours` under `--previous` (the coordinator is BELOW the stated
//! baseline, so the durable copy is older than stated) makes the publish not
//! durable: exit 4, like a revocation. `publish` also fetches first on the same
//! connection (a hosted relay refuses a publish on an unbound session), and
//! `--voucher <file>` carries a relay voucher on the relay's FIRST connect
//! (iroh resolves a relay's auth token once, at bind).
//!
//! Output contract (the m22 aggregator parses these lines):
//!   `publish_sent ts_unix_ms=<ms>`
//!   `RESULT ts_unix_ms=<ms> publish installed epoch=<n>`     (exit 0, or 4 below)
//!   `RESULT ts_unix_ms=<ms> publish refused reason=<r>`      (exit 3)
//!   `REVOCATION dropped=<n> newly_revoked=<n> durable=<unconfirmed|confirmed>`
//!       after an installed publish that takes a key away     (exit 4 if unconfirmed)
//!   `STALE coordinator_below_previous durable=<unconfirmed|confirmed>`
//!       after an installed publish whose prefetch said the coordinator is below
//!       `--previous`                                         (exit 4 if unconfirmed)
//!   `RESULT ts_unix_ms=<ms> fetch newer epoch=<n> verified=<bool>`
//!   `RESULT ts_unix_ms=<ms> fetch not_newer|send_me_yours`
//!   `RESULT ts_unix_ms=<ms> fetch refused reason=<r>`        (all fetch: exit 0)
//! Transport/protocol failure exits 1; usage exits 2.

use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh_mesh_spike::publish_diff::{Membership, Revocations, durable_step, revocations};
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
         \x20   (--previous <snapshot.bin> | --no-previous) [--durable-confirmed] \\\n\
         \x20   [--target hosted|self-hosted]  (required when the publish revokes) \\\n\
         \x20   (--previous = the snapshot agora's boot file holds now; hosted: the last you published)\n\
         \x20   [--relay-url <url> [--voucher <file>]] [--lan] [--policy production|allow-dev-software]\n\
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
    /// `publish`: the signed snapshot the published one replaces.
    previous: Option<std::path::PathBuf>,
    /// `--durable-confirmed`: the operator has refreshed the durable copy.
    durable_confirmed: bool,
    /// A relay voucher, carried on the relay's first connect.
    voucher: Option<std::path::PathBuf>,
    /// `--target hosted|self-hosted`: which coordinator this publish reaches,
    /// so a revoking publish names the right durable step. STATED, never
    /// guessed: a hosted relay reached by `--hint` carries no voucher, and a
    /// self-hosted agora behind a managed relay does. `Some(true)` = hosted.
    target_hosted: Option<bool>,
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
    let (mut previous, mut no_previous, mut durable_confirmed, mut voucher) =
        (None, false, false, None);
    let mut target_hosted = None;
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
            "--previous" => previous = Some(value().into()),
            "--no-previous" => no_previous = true,
            "--durable-confirmed" => durable_confirmed = true,
            "--voucher" => voucher = Some(value().into()),
            "--target" => {
                target_hosted = Some(match value().as_str() {
                    "hosted" => true,
                    "self-hosted" => false,
                    _ => usage(),
                })
            }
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
    // A publish states its baseline, exactly one way; a fetch takes none.
    if cmd == "publish" && previous.is_some() == no_previous {
        eprintln!("publish needs exactly one of --previous <snapshot.bin> or --no-previous");
        usage();
    }
    if cmd == "fetch" && (previous.is_some() || no_previous || durable_confirmed) {
        usage();
    }
    if voucher.is_some() && relay_url.is_none() {
        eprintln!("--voucher rides a relay: give --relay-url");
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
        previous,
        durable_confirmed,
        voucher,
        target_hosted,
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

/// The fetch arm's name, for the `prefetch` line.
fn fetch_arm(resp: &CoordResponse) -> &'static str {
    match resp.body {
        Some(coord_response::Body::Newer(_)) => "newer",
        Some(coord_response::Body::NotNewer(_)) => "not_newer",
        Some(coord_response::Body::SendMeYours(_)) => "send_me_yours",
        Some(coord_response::Body::FetchRefused(_)) => "refused",
        _ => "other",
    }
}

/// The revocation line, the durable step for the stated `--target`, and the
/// exit code: 4 until the operator confirms the durable copy, 0 after.
fn report_revocation(revoking: &Revocations, confirmed: bool, hosted: bool) -> i32 {
    println!(
        "REVOCATION dropped={} newly_revoked={} durable={}",
        revoking.dropped.len(),
        revoking.newly_revoked.len(),
        if confirmed {
            "confirmed"
        } else {
            "unconfirmed"
        }
    );
    for (uuid, endpoint, capability) in &revoking.dropped {
        println!("  takes away: {uuid} endpoint {endpoint} capability {capability}");
    }
    for uuid in &revoking.newly_revoked {
        println!("  newly revoked: {uuid}");
    }
    if confirmed {
        return 0;
    }
    eprintln!("{}", durable_step(hosted));
    4
}

/// The `STALE` line for a publish whose prefetch found the coordinator BELOW
/// `--previous` (its durable copy is older than stated), and the exit code: 4
/// until the operator confirms the durable copy, 0 after. The durable step is
/// the stated target's, or, with no `--target` (nothing was revoked, so none
/// was required), a request to state it.
fn report_stale(confirmed: bool, target_hosted: Option<bool>) -> i32 {
    println!(
        "STALE coordinator_below_previous durable={}",
        if confirmed {
            "confirmed"
        } else {
            "unconfirmed"
        }
    );
    if confirmed {
        return 0;
    }
    eprintln!(
        "The coordinator was BELOW --previous before this publish: its durable copy is older \
         than the snapshot you named, so what it restarts onto may still admit a device a \
         later epoch revoked."
    );
    match target_hosted {
        Some(hosted) => eprintln!("{}", durable_step(hosted)),
        None => eprintln!(
            "Re-run with --target hosted|self-hosted for its durable step, then pass \
             --durable-confirmed."
        ),
    }
    4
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

    // Judged before any network step: a wrong baseline refuses here.
    let candidate = Membership::decode(&snapshot_bytes)
        .map_err(|e| anyhow::anyhow!("--snapshot {}: {e}", args.snapshot.display()))?;
    let (claim_for_publish, revoking) = match &args.previous {
        Some(path) => {
            let previous_bytes =
                std::fs::read(path).map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
            let previous = Membership::decode(&previous_bytes)
                .map_err(|e| anyhow::anyhow!("--previous {}: {e}", path.display()))?;
            (previous.epoch, revocations(&previous, &candidate)?)
        }
        None => (0, Revocations::default()),
    };
    // A revoking publish must say which coordinator it reaches, before any
    // network step: the durable step differs, and the wrong advice on a hosted
    // relay (a reload) clears every tenant's epoch floors.
    if revoking.any() && args.target_hosted.is_none() {
        eprintln!(
            "this publish revokes ({} key(s) taken away, {} newly revoked): state the \
             coordinator with --target hosted|self-hosted",
            revoking.dropped.len(),
            revoking.newly_revoked.len()
        );
        usage();
    }

    let secret = load_secret(&args.secret)?;
    let agora_id = resolve_id(&args.agora_id)?;
    let relay = match &args.relay_url {
        Some(url) => {
            let parsed: iroh::RelayUrl = url
                .parse()
                .map_err(|e| anyhow::anyhow!("--relay-url {url}: {e}"))?;
            let config = iroh::RelayConfig::from(parsed);
            let config = match &args.voucher {
                Some(path) => {
                    let token = std::fs::read_to_string(path)
                        .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
                    config.with_auth_token(token.trim())
                }
                None => config,
            };
            iroh::RelayMode::Custom(iroh::RelayMap::from_iter([config]))
        }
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
            // Bind the session first: a hosted relay refuses a publish on an
            // unbound one. The answer is advisory; the publish decides.
            let prefetch = round_trip(
                &conn,
                CoordRequest {
                    body: Some(coord_request::Body::Fetch(FetchRequest {
                        authority_key_sec1: root_pub.clone(),
                        installed_epoch: claim_for_publish,
                    })),
                },
            )
            .await?;
            println!(
                "prefetch claim_epoch={claim_for_publish} answer={}",
                fetch_arm(&prefetch)
            );
            // With --previous, a coordinator BELOW it means its durable copy
            // (agora's boot file) is older than the operator stated: this
            // publish is not durable either, whatever it takes away.
            let below_previous = args.previous.is_some()
                && matches!(prefetch.body, Some(coord_response::Body::SendMeYours(_)));
            // `--no-previous` claims a FIRST publish: the coordinator holds
            // nothing, so the claim-0 prefetch is never answered `Newer`. When
            // it is, the claim is false (a self-hosted agora cannot even start
            // without a boot snapshot), and accepting it would let a revoking
            // publish skip the check above. Refuse before publishing.
            if args.previous.is_none()
                && let Some(coord_response::Body::Newer(n)) = &prefetch.body
            {
                let served = Membership::decode(&n.snapshot)
                    .map(|m| m.epoch.to_string())
                    .unwrap_or_else(|_| "?".to_owned());
                eprintln!(
                    "--no-previous claims a first publish, but the coordinator already serves \
                     epoch {served}: pass the snapshot its boot file holds (self-hosted), or the \
                     last one you published (hosted), as --previous"
                );
                conn.close(proxenos_mesh::CLOSE_SHUTDOWN, b"done");
                std::process::exit(2);
            }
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
                    if revoking.any() {
                        report_revocation(
                            &revoking,
                            args.durable_confirmed,
                            args.target_hosted.expect(
                                "a revoking publish states --target, checked before the dial",
                            ),
                        )
                    } else if below_previous {
                        report_stale(args.durable_confirmed, args.target_hosted)
                    } else {
                        0
                    }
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
