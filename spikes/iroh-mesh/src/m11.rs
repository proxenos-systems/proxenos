// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! byzantion/1.1 — the mesh-phase ENTRY-gate scenarios (M1.1): a proxd-frame
//! round-trip through the self-hosted, access-controlled `RelayMode::Custom`
//! relay, with relay-side refusal + revocation-disconnect evidence, recorded
//! in the spike's runtime-computed JSONL discipline (`results/M1.1.jsonl`).
//!
//! The scenarios drive the GRADUATED production seam — `IrohTransport::bind`
//! (the production constructor, Stage B), the real [`AdmissionHook`], and
//! `proxenos_ipc::Connection::from_iroh_stream` with real
//! `ClientFrame`/`ServerFrame`s — so the recorded evidence discharges the gate
//! for the code that ships. Relay-URL dial hints use the documented
//! `endpoint()` escape hatch (`EndpointAddr::with_relay_url`); the seam
//! deliberately does not model relay wiring.
//!
//! Direct-path forcing has two mechanisms, recorded verbatim per run:
//! - `--force path-selector` (Stage A LAN de-risk): a relay-only
//!   [`PathSelector`] (iroh's `unstable-custom-transports` feature — enabled
//!   in THIS spike only, never the workspace). App data is pinned to the
//!   relay path; direct paths may still open and are recorded, not hidden.
//! - `--force udp-firewall` (Stage B, the DISCHARGING run): all UDP except
//!   DNS is dropped on the peer box, so direct QUIC is physically impossible
//!   and the TCP-only relay is the sole path. No unstable API involved.
//!
//! Cast (from `mesh-root provision --device a --device b --device d
//! --stranger c --revoke d`): `a` = dialer that stays authorized, `b` = echo
//! server, `c` = valid-key stranger with NO cert, `d` = dialer revoked
//! mid-run by the snapshot-2 swap.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};
use iroh::endpoint::{Connection as RawConn, presets};
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode, RelayUrl, SecretKey};
use proxenos_ipc::Connection as IpcConnection;
use proxenos_ipc::{
    AdmissionHook, IrohTransport, MeshConn, MeshStream, MeshTransport, PlainMeshStream, Registrar,
};
use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
use proxenos_proto::ipc::{
    ClientFrame, PingRequest, PingResponse, ServerFrame, client_frame, server_frame,
};
use tokio_util::codec::Framed;

use crate::results::Results;
use crate::snapshot::{ArtifactsDir, hex_decode32, hex_encode, load_signed_snapshot};
use crate::wire::{EchoFrame, build_codec};

/// The scenarios' verifier posture, stated (the PRD M1.2 rule: recorded
/// evidence names its policy): the M1.x runs use SOFTWARE roots, so their
/// dev_software-provenance certs admit only under AllowDevSoftware — the
/// first Production-policy live evidence is M1.5's Secure-Enclave root.
const POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

/// Load + verify a membership set from a byzantion/1.2 SignedSnapshot file.
fn set_from_snapshot_file(
    path: &std::path::Path,
    root_pub: &[u8],
) -> anyhow::Result<AuthorizedSet> {
    Ok(AuthorizedSet::from_snapshot(
        &load_signed_snapshot(path)?,
        root_pub,
        now_unix(),
        POLICY,
    )?)
}

/// The gate round-trip protocol (real proxd frames).
const GATE_ALPN: &[u8] = b"proxenos-mesh-m11/0";
/// The H3c synthetic-load protocol (byte-transparent echo).
const LOAD_ALPN: &[u8] = b"proxenos-mesh-m11-load/0";

const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const ECHO_TIMEOUT: Duration = Duration::from_secs(10);

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Flags — minimal `--key value` parser (no clap in the spike).
// ---------------------------------------------------------------------------

/// Parsed `--key value` arguments.
pub struct Flags(HashMap<String, String>);

impl Flags {
    /// Parse alternating `--key value` pairs.
    pub fn parse(args: &[String]) -> anyhow::Result<Self> {
        let mut map = HashMap::new();
        let mut it = args.iter();
        while let Some(k) = it.next() {
            let key = k
                .strip_prefix("--")
                .ok_or_else(|| anyhow::anyhow!("expected --flag, got {k:?}"))?;
            let v = it
                .next()
                .ok_or_else(|| anyhow::anyhow!("--{key} needs a value"))?;
            map.insert(key.to_string(), v.clone());
        }
        Ok(Self(map))
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(|s| s.as_str())
    }

    fn require(&self, key: &str) -> anyhow::Result<&str> {
        self.get(key)
            .ok_or_else(|| anyhow::anyhow!("missing required --{key}"))
    }
}

/// How the direct path is being suppressed for this run (recorded verbatim).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Force {
    /// Stage A: relay-only [`PathSelector`] (iroh unstable API, spike-only).
    PathSelector,
    /// Stage B: all-UDP-except-DNS firewall on the peer box.
    UdpFirewall,
}

impl Force {
    fn parse(s: &str) -> anyhow::Result<Self> {
        match s {
            "path-selector" => Ok(Self::PathSelector),
            "udp-firewall" => Ok(Self::UdpFirewall),
            other => anyhow::bail!("--force must be path-selector|udp-firewall, got {other:?}"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::PathSelector => {
                "path-selector (iroh unstable-custom-transports; spike-only; Stage-A de-risk)"
            }
            Self::UdpFirewall => "udp-firewall (peer box drops all UDP except :53; Stage B)",
        }
    }
}

// ---------------------------------------------------------------------------
// Relay-only path selection (Stage A).
// ---------------------------------------------------------------------------

/// Pins application data to the relay path: selects the first open relay path
/// and never a direct one. Direct paths may still OPEN (hole-punch is not
/// suppressed) — the run records that honestly; physically blocking the
/// direct path is the Stage-B firewall's job.
#[derive(Debug)]
struct RelayOnlySelector;

impl PathSelector for RelayOnlySelector {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let mut selection = PathSelection::none();
        if let Some(relay_path) = ctx
            .paths()
            .find(|p| matches!(p.network_path(), FourTuple::Relay { .. }))
        {
            selection.set(&relay_path);
        }
        selection
    }
}

// ---------------------------------------------------------------------------
// Endpoint construction.
// ---------------------------------------------------------------------------

/// A bound endpoint. Stage B members use the graduated production constructor
/// (`IrohTransport::bind`, hook REQUIRED since byzantion/1.2); Stage A needs
/// a builder-level knob the seam deliberately does not model (the path
/// selector), and the certless stranger binds hookless — both of those build
/// the endpoint directly on the iroh builder (a hookless endpoint is
/// unrepresentable through the seam, which is exactly the attacker posture
/// the stranger wants).
enum Bound {
    Graduated(IrohTransport, Registrar),
    Direct(Endpoint),
}

impl Bound {
    // Owned since the 10.5a A1a rebind: `IrohTransport::endpoint` clones the
    // current inner endpoint out of its lock, so a reference can't outlive
    // the accessor. `Endpoint` is a cheap handle.
    fn endpoint(&self) -> Endpoint {
        match self {
            Self::Graduated(t, _) => t.endpoint(),
            Self::Direct(e) => e.clone(),
        }
    }
}

fn relay_map(url: &RelayUrl) -> anyhow::Result<RelayMap> {
    RelayMap::try_from_iter([url.to_string().as_str()])
        .map_err(|e| anyhow::anyhow!("relay map from {url}: {e}"))
}

async fn bind_member(
    secret: SecretKey,
    hook: Option<AdmissionHook>,
    relay_url: &RelayUrl,
    force: Force,
) -> anyhow::Result<Bound> {
    let alpns = vec![GATE_ALPN.to_vec(), LOAD_ALPN.to_vec()];
    let map = relay_map(relay_url)?;
    match (force, hook) {
        (Force::UdpFirewall, Some(hook)) => {
            let (transport, registrar) =
                IrohTransport::bind(secret, alpns, RelayMode::Custom(map), hook, false, None)
                    .await
                    .map_err(|e| anyhow::anyhow!("graduated bind: {e}"))?;
            Ok(Bound::Graduated(transport, registrar))
        }
        // The certless stranger: raw iroh, outside the seam.
        (Force::UdpFirewall, None) => Ok(Bound::Direct(
            Endpoint::builder(presets::Minimal)
                .secret_key(secret)
                .alpns(alpns)
                .relay_mode(RelayMode::Custom(map))
                .bind()
                .await?,
        )),
        (Force::PathSelector, hook) => {
            // The production hook is bound to the endpoint that carries it
            // (the keyless rule's local half, coordinator-roles part 1).
            let local = *secret.public().as_bytes();
            let mut builder = Endpoint::builder(presets::Minimal)
                .secret_key(secret)
                .alpns(alpns)
                .relay_mode(RelayMode::Custom(map))
                .path_selector(Arc::new(RelayOnlySelector));
            if let Some(hook) = hook {
                builder = builder.hooks(hook.for_endpoint(local));
            }
            Ok(Bound::Direct(builder.bind().await?))
        }
    }
}

/// Dial `peer` through the relay ONLY — the `EndpointAddr` carries the relay
/// URL and no IP hints (the graduated seam's documented escape hatch for
/// relay wiring).
async fn dial_raw(
    endpoint: &Endpoint,
    peer: [u8; 32],
    relay_url: &RelayUrl,
    alpn: &[u8],
    timeout: Duration,
) -> anyhow::Result<RawConn> {
    let id = iroh::PublicKey::from_bytes(&peer)?;
    let addr = EndpointAddr::new(id).with_relay_url(relay_url.clone());
    let conn = tokio::time::timeout(timeout, endpoint.connect(addr, alpn))
        .await
        .map_err(|_| anyhow::anyhow!("dial timed out"))??;
    Ok(conn)
}

/// (selected path is relay, open ip paths, open relay paths).
fn path_report(conn: &RawConn) -> (bool, usize, usize) {
    let paths = conn.paths();
    let (mut selected_is_relay, mut ip, mut relay) = (false, 0, 0);
    for p in paths.iter() {
        if p.is_relay() {
            relay += 1;
            if p.is_selected() {
                selected_is_relay = true;
            }
        }
        if p.is_ip() {
            ip += 1;
        }
    }
    (selected_is_relay, ip, relay)
}

// ---------------------------------------------------------------------------
// The proxd-frame echo protocol.
// ---------------------------------------------------------------------------

/// One real proxd-frame round-trip: `ClientFrame{Ping}` out,
/// `ServerFrame{Ping}` with a matching request id back.
async fn echo_roundtrip(framed: &mut IpcConnection, request_id: u64, timeout: Duration) -> bool {
    let ping = ClientFrame {
        request_id,
        body: Some(client_frame::Body::Ping(PingRequest {})),
    };
    match tokio::time::timeout(timeout, framed.send(&ping)).await {
        Ok(Ok(())) => {}
        _ => return false,
    }
    matches!(
        tokio::time::timeout(timeout, framed.recv::<ServerFrame>()).await,
        Ok(Ok(Some(reply)))
            if reply.request_id == request_id
                && matches!(reply.body, Some(server_frame::Body::Ping(_)))
    )
}

async fn frame_stream(conn: &RawConn) -> anyhow::Result<IpcConnection> {
    let (send, recv) = conn.open_bi().await?;
    Ok(IpcConnection::from_iroh_stream(
        tokio::io::join(recv, send),
        *conn.remote_id().as_bytes(),
    ))
}

/// Server side: answer gate pings over the graduated framed connection.
async fn echo_frames(mut framed: IpcConnection) {
    while let Ok(Some(frame)) = framed.recv::<ClientFrame>().await {
        let reply = ServerFrame {
            request_id: frame.request_id,
            body: Some(server_frame::Body::Ping(PingResponse {
                daemon_version: "m11-relay-echo".to_string(),
                sandbox_unavailable_reason: None,
            })),
        };
        if framed.send(&reply).await.is_err() {
            break;
        }
    }
}

/// Server side: byte-transparent length-delimited echo (the H3c load path).
async fn echo_bytes(stream: Box<dyn MeshStream>) {
    let mut framed = Framed::new(stream, build_codec());
    while let Some(Ok(bytes)) = framed.next().await {
        if framed.send(bytes.freeze()).await.is_err() {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// m11-serve — the echo peer (peer box on Stage B; also usable on the LAN).
// ---------------------------------------------------------------------------

/// `m11-serve --dir <artifacts> --device b --relay-url <url> --force <mech>`
/// — runs until killed. Graduated transport end-to-end: `IrohTransport::bind`
/// + `accept()` + `accept_stream()` + `Connection::from_iroh_stream`.
pub async fn serve(flags: &Flags) -> anyhow::Result<()> {
    let dir = ArtifactsDir(flags.require("dir")?.into());
    let device = flags.require("device")?;
    let relay_url: RelayUrl = flags.require("relay-url")?.parse()?;
    let force = Force::parse(flags.get("force").unwrap_or("udp-firewall"))?;

    let root_pub = dir.root_pub()?;
    let snapshot_path = flags
        .get("snapshot")
        .map(Into::into)
        .unwrap_or_else(|| dir.snapshot_path(1));
    let set = set_from_snapshot_file(&snapshot_path, &root_pub)?;
    anyhow::ensure!(!set.is_empty(), "snapshot yields an empty membership set");
    let hook = AdmissionHook::new(Arc::new(RwLock::new(set)));

    let bound = bind_member(dir.secret(device)?, Some(hook), &relay_url, force).await?;
    println!(
        "m11-serve: device={device} endpoint_id={} relay={relay_url} force={}",
        hex_encode(bound.endpoint().id().as_bytes()),
        force.label(),
    );

    match &bound {
        Bound::Graduated(t, registrar) => loop {
            // This server keeps one snapshot for its whole life, so the hook's
            // check at the handshake is the only one it has to make.
            let conn: Arc<dyn MeshConn> = match t.accept().await {
                Ok(c) => registrar
                    .promote(&c)
                    .ok_or_else(|| anyhow::anyhow!("a candidate of another bind"))?,
                Err(e) => anyhow::bail!("accept: {e}"),
            };
            tokio::spawn(async move {
                let peer = conn.peer_id();
                let alpn = conn.alpn();
                println!(
                    "m11-serve: admitted {} alpn={:?}",
                    hex_encode(&peer),
                    String::from_utf8_lossy(&alpn)
                );
                loop {
                    match conn.accept_stream().await {
                        Ok(stream) if alpn == LOAD_ALPN => {
                            tokio::spawn(echo_bytes(stream));
                        }
                        Ok(stream) => {
                            tokio::spawn(echo_frames(IpcConnection::from_iroh_stream(
                                stream, peer,
                            )));
                        }
                        Err(_) => break,
                    }
                }
            });
        },
        Bound::Direct(endpoint) => loop {
            // Stage-A inline variant: raw accept, graduated frame bridge.
            let Some(incoming) = endpoint.accept().await else {
                anyhow::bail!("endpoint closed");
            };
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else { return };
                let peer = *conn.remote_id().as_bytes();
                let alpn = conn.alpn().to_vec();
                loop {
                    match conn.accept_bi().await {
                        Ok((send, recv)) if alpn == LOAD_ALPN => {
                            // `MeshStream` lost its blanket impl at gortyn/4.1
                            // (an explicit `reset()`). The bytes still ride the
                            // real QUIC halves; `echo_bytes` never resets, so
                            // the wrapper's no-op reset is honest HERE — and
                            // `IrohBiStream`'s constructor is sealed in
                            // `proxenos-ipc` by design.
                            tokio::spawn(echo_bytes(Box::new(PlainMeshStream::new(
                                tokio::io::join(recv, send),
                            ))));
                        }
                        Ok((send, recv)) => {
                            tokio::spawn(echo_frames(IpcConnection::from_iroh_stream(
                                tokio::io::join(recv, send),
                                peer,
                            )));
                        }
                        Err(_) => break,
                    }
                }
            });
        },
    }
}

// ---------------------------------------------------------------------------
// m11-dial — the entry-gate evidence run.
// ---------------------------------------------------------------------------

fn run_cmd(cmd: &str) -> anyhow::Result<String> {
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .map_err(|e| anyhow::anyhow!("spawn {cmd:?}: {e}"))?;
    anyhow::ensure!(
        out.status.success(),
        "{cmd:?} exited {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A relay events JSONL dump (the emitter graduated to
/// `crates/proxenos-agora/src/access.rs` at byzantion/2.1; the closed M1.1
/// scenarios keep parsing the recorded evidence unchanged), parsed leniently.
struct RelayEvents(Vec<serde_json::Value>);

impl RelayEvents {
    fn parse(text: &str) -> Self {
        Self(
            text.lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect(),
        )
    }

    fn has(&self, event: &str, endpoint_hex: &str, detail_contains: Option<&str>) -> bool {
        self.0.iter().any(|v| {
            v["event"] == event
                && v["endpoint_id"] == endpoint_hex
                && detail_contains.is_none_or(|needle| {
                    v["detail"]
                        .as_str()
                        .map(|d| d.contains(needle))
                        .unwrap_or(false)
                })
        })
    }
}

/// The latest `H3c` record in `path` whose relay-side resource sample was
/// evaluated (an `H3c.relay_max_cpu_pct` criterion) and whose verdict is not
/// FAIL — the recorded evidence the gate's `h3c_cost_model` criterion
/// composes. Returns a one-line summary of the composed numbers.
fn latest_h3c_with_relay_sample(path: &str) -> anyhow::Result<Option<String>> {
    let text = std::fs::read_to_string(path)?;
    let mut latest = None;
    for record in text
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
    {
        if record["hypothesis"] != "H3c" || record["verdict"] == "FAIL" {
            continue;
        }
        let criteria = record["criteria"].as_array().cloned().unwrap_or_default();
        let value = |id: &str| {
            criteria
                .iter()
                .find(|c| c["id"] == id && c["status"] == "evaluated")
                .map(|c| c["actual"].to_string())
        };
        let Some(cpu) = value("H3c.relay_max_cpu_pct") else {
            continue;
        };
        latest = Some(format!(
            "run_id={} host={} streams={} aggregate_mbytes_per_sec={} \
             relay_max_cpu_pct={cpu} relay_max_rss_mb={} relay_egress_mbytes={}",
            record["run_id"],
            record["host"],
            value("H3c.streams").unwrap_or_default(),
            value("H3c.aggregate_mbytes_per_sec").unwrap_or_default(),
            value("H3c.relay_max_rss_mb").unwrap_or_default(),
            value("H3c.relay_egress_mbytes").unwrap_or_default(),
        ));
    }
    Ok(latest)
}

/// `m11-dial` — the M1.1 scenario. Required: `--dir --relay-url --force
/// --swap-cmd` (the command that swaps snapshot-2 over the relay's live
/// snapshot — `cp …` locally, `ssh relaybox cp …` on Stage B). Optional:
/// `--peer-id <hex>` (defaults to the artifacts' `b.endpoint-id`),
/// `--serve-inline true` (Stage A: run the echo peer in-process),
/// `--events-cmd` (prints the relay's events JSONL; criteria defer without
/// it), `--relay-stop-cmd` (the negative control), `--pcap-text <path>`
/// (a tcpdump text dump; the zero-n0 criterion defers without it), and — on
/// the udp-firewall arm — `--h3c-jsonl <path>` (the recorded `m11-load`
/// evidence the `h3c_cost_model` criterion composes; defers without it).
pub async fn dial(flags: &Flags) -> anyhow::Result<bool> {
    let dir = ArtifactsDir(flags.require("dir")?.into());
    let relay_url: RelayUrl = flags.require("relay-url")?.parse()?;
    let force = Force::parse(flags.require("force")?)?;
    let swap_cmd = flags.require("swap-cmd")?;

    let mut r = Results::new("M1.1");
    r.record("M1.1.direct_block_mechanism", force.label());
    r.record("M1.1.relay_url", relay_url.to_string());

    // --- membership + endpoints -------------------------------------------
    let root_pub = dir.root_pub()?;
    let set = set_from_snapshot_file(&dir.snapshot_path(1), &root_pub)?;
    let shared = Arc::new(RwLock::new(set));

    let a = bind_member(
        dir.secret("a")?,
        Some(AdmissionHook::new(shared.clone())),
        &relay_url,
        force,
    )
    .await?;
    let d = bind_member(
        dir.secret("d")?,
        Some(AdmissionHook::new(shared.clone())),
        &relay_url,
        force,
    )
    .await?;
    // The stranger: a valid iroh key, no cert, no hook (attacker posture).
    let c = bind_member(dir.secret("c")?, None, &relay_url, force).await?;
    let c_hex = hex_encode(c.endpoint().id().as_bytes());
    let d_hex = hex_encode(d.endpoint().id().as_bytes());

    // Inline echo peer (Stage A single-machine runs).
    let mut _inline: Option<tokio::task::JoinHandle<()>> = None;
    if flags.get("serve-inline") == Some("true") {
        let b = bind_member(
            dir.secret("b")?,
            Some(AdmissionHook::new(shared.clone())),
            &relay_url,
            force,
        )
        .await?;
        let b_hex = hex_encode(b.endpoint().id().as_bytes());
        _inline = Some(tokio::spawn(async move {
            let endpoint = b.endpoint().clone();
            loop {
                let Some(incoming) = endpoint.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let Ok(conn) = incoming.await else { return };
                    let peer = *conn.remote_id().as_bytes();
                    let alpn = conn.alpn().to_vec();
                    loop {
                        match conn.accept_bi().await {
                            Ok((send, recv)) if alpn == LOAD_ALPN => {
                                // As in `serve`: a no-op reset over the real
                                // QUIC halves, which this echo never resets.
                                tokio::spawn(echo_bytes(Box::new(PlainMeshStream::new(
                                    tokio::io::join(recv, send),
                                ))));
                            }
                            Ok((send, recv)) => {
                                tokio::spawn(echo_frames(IpcConnection::from_iroh_stream(
                                    tokio::io::join(recv, send),
                                    peer,
                                )));
                            }
                            Err(_) => break,
                        }
                    }
                });
            }
        }));
        r.note(format!("inline echo peer b={b_hex}"));
    }

    let peer_id = match flags.get("peer-id") {
        Some(hex) => hex_decode32(hex).ok_or_else(|| anyhow::anyhow!("bad --peer-id"))?,
        None => {
            let path = dir.endpoint_id_path("b");
            let text = std::fs::read_to_string(&path)
                .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
            hex_decode32(text.trim())
                .ok_or_else(|| anyhow::anyhow!("{}: bad endpoint id", path.display()))?
        }
    };

    // --- 1. the relay-forced proxd-frame round-trip ------------------------
    let a_conn = dial_raw(&a.endpoint(), peer_id, &relay_url, GATE_ALPN, DIAL_TIMEOUT).await;
    let mut a_framed = match &a_conn {
        Ok(conn) => Some(frame_stream(conn).await?),
        Err(e) => {
            r.note(format!("A dial failed: {e}"));
            None
        }
    };
    let mut request_id = 1u64;
    let roundtrip = match a_framed.as_mut() {
        Some(f) => echo_roundtrip(f, request_id, ECHO_TIMEOUT).await,
        None => false,
    };
    r.assert_true("M1.1.relay_forced_roundtrip", roundtrip);
    if let Ok(conn) = &a_conn {
        let (selected_is_relay, ip_paths, relay_paths) = path_report(conn);
        r.assert_true("M1.1.selected_path_is_relay", selected_is_relay);
        r.record("M1.1.open_ip_paths", ip_paths as u64);
        r.record("M1.1.open_relay_paths", relay_paths as u64);
    }

    // --- 2. unauthorized endpoint refused at the relay ---------------------
    let denied = dial_raw(
        &c.endpoint(),
        peer_id,
        &relay_url,
        GATE_ALPN,
        Duration::from_secs(15),
    )
    .await;
    r.assert_true("M1.1.unauthorized_dial_failed", denied.is_err());

    // --- 3. revocation: swap → live disconnect → traffic stops -------------
    let d_conn = dial_raw(&d.endpoint(), peer_id, &relay_url, GATE_ALPN, DIAL_TIMEOUT).await?;
    let mut d_framed = frame_stream(&d_conn).await?;
    request_id += 1;
    r.assert_true(
        "M1.1.revoked_peer_roundtrip_before_revocation",
        echo_roundtrip(&mut d_framed, request_id, ECHO_TIMEOUT).await,
    );

    run_cmd(swap_cmd)?;
    r.note(format!("snapshot-2 swapped in via {swap_cmd:?}"));

    // Poll: D's relay-forced traffic must stop once the relay disconnects it
    // (the relay polls the snapshot every poll_secs; allow generous margin).
    let mut d_stopped = false;
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        request_id += 1;
        if !echo_roundtrip(&mut d_framed, request_id, Duration::from_secs(5)).await {
            d_stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    r.assert_true("M1.1.revoked_traffic_stops", d_stopped);

    // Precision: the unrevoked peer keeps flowing through the same relay.
    request_id += 1;
    let a_still = match a_framed.as_mut() {
        Some(f) => echo_roundtrip(f, request_id, ECHO_TIMEOUT).await,
        None => false,
    };
    r.assert_true("M1.1.unrevoked_peer_unaffected", a_still);

    // A fresh dial from the revoked endpoint is refused (relay reconnect
    // denied at on_connect → no path to B).
    let redial = dial_raw(
        &d.endpoint(),
        peer_id,
        &relay_url,
        GATE_ALPN,
        Duration::from_secs(15),
    )
    .await;
    r.assert_true("M1.1.revoked_redial_refused", redial.is_err());

    // --- 4. relay-side evidence (events JSONL) -----------------------------
    match flags.get("events-cmd") {
        Some(cmd) => {
            let events = RelayEvents::parse(&run_cmd(cmd)?);
            r.assert_true(
                "M1.1.relay_logged_unauthorized_deny",
                events.has("deny", &c_hex, None),
            );
            r.assert_true(
                "M1.1.relay_disconnected_revoked_live_conn",
                events.has(
                    "revocation_disconnect",
                    &d_hex,
                    Some("found_live_conn=true"),
                ),
            );
            // D was allowed pre-swap, so any deny for D is post-revocation.
            r.assert_true(
                "M1.1.relay_refused_revoked_reconnect",
                events.has("deny", &d_hex, None),
            );
        }
        None => {
            r.defer("M1.1.relay_logged_unauthorized_deny", "relay-events-access");
            r.defer(
                "M1.1.relay_disconnected_revoked_live_conn",
                "relay-events-access",
            );
            r.defer(
                "M1.1.relay_refused_revoked_reconnect",
                "relay-events-access",
            );
        }
    }

    // --- 5. negative control: the relay is load-bearing --------------------
    match flags.get("relay-stop-cmd") {
        Some(cmd) => {
            run_cmd(cmd)?;
            tokio::time::sleep(Duration::from_secs(2)).await;
            request_id += 1;
            let still = match a_framed.as_mut() {
                Some(f) => echo_roundtrip(f, request_id, ECHO_TIMEOUT).await,
                None => false,
            };
            r.assert("M1.1.traffic_stops_when_relay_stops", true, !still);
        }
        None => r.defer("M1.1.traffic_stops_when_relay_stops", "relay-stop-control"),
    }

    // --- 6. zero-n0 pcap ----------------------------------------------------
    let mut pcap_clean = None;
    match flags.get("pcap-text") {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|e| anyhow::anyhow!("read pcap text {path}: {e}"))?;
            let n0_hit = ["iroh.network", "iroh.link", "n0.computer"]
                .iter()
                .find(|needle| text.contains(**needle));
            r.assert("M1.1.zero_n0_pcap", true, n0_hit.is_none());
            if let Some(hit) = n0_hit {
                r.note(format!("pcap contains n0 token {hit:?}"));
            }
            r.note(
                "pcap analysis is name-based (DNS queries + TLS SNI appear by name in the \
                 tcpdump text; the endpoints are configured with no discovery, so n0 contact \
                 would have to resolve an n0 name first)",
            );
            pcap_clean = Some(n0_hit.is_none());
        }
        None => r.defer("M1.1.zero_n0_pcap", "pcap-capture"),
    }

    // --- 7. stage bookkeeping ----------------------------------------------
    r.note(
        "peer b's own AdmissionHook still holds the PRE-revocation set for the whole run: \
         the observed D cutoff is attributable to the RELAY's enforcement alone \
         (daemon-side live-connection teardown is byzantion/1.3)",
    );
    match force {
        Force::PathSelector => {
            r.defer("M1.1.relay_forced_roundtrip_real_internet", "hetzner-box");
            r.defer("M1.1.h3c_cost_model", "hetzner-box");
            r.note(
                "Stage A (LAN de-risk): app data pinned to the relay by a relay-only \
                 PathSelector; the DISCHARGING run is Stage B — real internet, UDP firewall \
                 on the peer box",
            );
        }
        Force::UdpFirewall => {
            // The udp-firewall run IS the real-internet run: the peer box's
            // physical UDP drop only demonstrates relay traversal when the
            // relay is a real TLS deploy, so an https RelayUrl is part of the
            // criterion (a plain-http relay would mean a LAN rerun).
            let https_relay = relay_url.to_string().starts_with("https://");
            r.assert_true(
                "M1.1.relay_forced_roundtrip_real_internet",
                roundtrip && https_relay,
            );
            if !https_relay {
                r.note("relay URL is not https — a udp-firewall run must target the TLS deploy");
            }
            // The H3c cost model is captured by a separate `m11-load` run;
            // `--h3c-jsonl` points at its recorded evidence so the gate record
            // composes it (still runtime-computed — from the recorded JSONL,
            // never asserted by hand).
            match flags.get("h3c-jsonl") {
                Some(path) => match latest_h3c_with_relay_sample(path) {
                    Ok(Some(summary)) => {
                        r.assert_true("M1.1.h3c_cost_model", true);
                        r.note(format!("H3c composed record: {summary}"));
                    }
                    Ok(None) => {
                        r.assert_true("M1.1.h3c_cost_model", false);
                        r.note(
                            "no H3c record with an evaluated relay-side sample found in \
                             the given JSONL",
                        );
                    }
                    Err(e) => {
                        r.assert_true("M1.1.h3c_cost_model", false);
                        r.note(format!("could not read --h3c-jsonl: {e}"));
                    }
                },
                None => r.defer("M1.1.h3c_cost_model", "h3c-load-run"),
            }
        }
    }

    // The Stage-B pcap-verified run discharges the spike's deferred H3a
    // criterion (results/H3a.jsonl: gate "graduation-relay-process").
    if force == Force::UdpFirewall
        && let Some(clean) = pcap_clean
    {
        let mut h3a = Results::new("H3a");
        h3a.assert("H3a.self_hosted_iroh_relay_custom_pcap", true, clean);
        h3a.note(
            "discharged by the M1.1 Stage-B run (byzantion/1.1) — full criteria in \
             results/M1.1.jsonl",
        );
        h3a.finish();
    }

    Ok(r.finish())
}

// ---------------------------------------------------------------------------
// m11-load — H3c synthetic load (client side).
// ---------------------------------------------------------------------------

/// `m11-load --dir <artifacts> --device a --relay-url <url> --force <mech>
/// [--peer-id <hex>] [--streams K] [--frames N] [--frame-bytes S]
/// [--relay-sample <csv>]` — drives K concurrent relay-forced echo streams
/// and records client-side throughput/RTT; `--relay-sample` ingests the
/// on-box sampler CSV (`epoch_s,cpu_pct,rss_kb,rx_bytes,tx_bytes`) so the
/// H3c record composes both sides.
pub async fn load(flags: &Flags) -> anyhow::Result<bool> {
    let dir = ArtifactsDir(flags.require("dir")?.into());
    let device = flags.get("device").unwrap_or("a");
    let relay_url: RelayUrl = flags.require("relay-url")?.parse()?;
    let force = Force::parse(flags.get("force").unwrap_or("udp-firewall"))?;
    let streams: usize = flags.get("streams").unwrap_or("8").parse()?;
    let frames: u64 = flags.get("frames").unwrap_or("64").parse()?;
    let frame_bytes: usize = flags.get("frame-bytes").unwrap_or("65536").parse()?;

    let peer_id = match flags.get("peer-id") {
        Some(hex) => hex_decode32(hex).ok_or_else(|| anyhow::anyhow!("bad --peer-id"))?,
        None => {
            let text = std::fs::read_to_string(dir.endpoint_id_path("b"))?;
            hex_decode32(text.trim()).ok_or_else(|| anyhow::anyhow!("bad b.endpoint-id"))?
        }
    };

    let root_pub = dir.root_pub()?;
    let set = set_from_snapshot_file(&dir.snapshot_path(1), &root_pub)?;
    let hook = AdmissionHook::new(Arc::new(RwLock::new(set)));
    let bound = bind_member(dir.secret(device)?, Some(hook), &relay_url, force).await?;

    let mut r = Results::new("H3c");
    r.record("H3c.force_mechanism", force.label());
    r.record("H3c.streams", streams as u64);
    r.record("H3c.frames_per_stream", frames);
    r.record("H3c.frame_bytes", frame_bytes as u64);

    let conn = dial_raw(
        &bound.endpoint(),
        peer_id,
        &relay_url,
        LOAD_ALPN,
        DIAL_TIMEOUT,
    )
    .await?;
    let started = Instant::now();
    let mut tasks = Vec::new();
    for s in 0..streams {
        let (send, recv) = conn.open_bi().await?;
        tasks.push(tokio::spawn(async move {
            let mut framed = Framed::new(tokio::io::join(recv, send), build_codec());
            let payload = vec![0xa5u8; frame_bytes];
            let mut rtt_total = Duration::ZERO;
            for seq in 0..frames {
                let frame = EchoFrame {
                    kind: 3,
                    seq,
                    payload: payload.clone(),
                };
                let mut buf = Vec::with_capacity(frame_bytes + 16);
                prost::Message::encode(&frame, &mut buf).expect("encode");
                let t0 = Instant::now();
                if framed.send(bytes::Bytes::from(buf)).await.is_err() {
                    return Err(seq);
                }
                match framed.next().await {
                    Some(Ok(_)) => rtt_total += t0.elapsed(),
                    _ => return Err(seq),
                }
            }
            Ok((s, rtt_total / frames as u32))
        }));
    }
    let mut mean_rtts = Vec::new();
    let mut failed = 0usize;
    for t in tasks {
        match t.await {
            Ok(Ok((_, rtt))) => mean_rtts.push(rtt),
            _ => failed += 1,
        }
    }
    let wall = started.elapsed();
    let total_payload_bytes = (streams - failed) as u64 * frames * frame_bytes as u64 * 2; // echoed
    r.assert("H3c.failed_streams", 0u64, failed as u64);
    r.record("H3c.wall_secs", format!("{:.2}", wall.as_secs_f64()));
    r.record(
        "H3c.aggregate_mbytes_per_sec",
        format!(
            "{:.2}",
            total_payload_bytes as f64 / 1e6 / wall.as_secs_f64()
        ),
    );
    if !mean_rtts.is_empty() {
        let mean_ms =
            mean_rtts.iter().map(|d| d.as_secs_f64()).sum::<f64>() / mean_rtts.len() as f64 * 1e3;
        r.record("H3c.mean_stream_rtt_ms_under_load", format!("{mean_ms:.1}"));
    }

    if let Some(csv) = flags.get("relay-sample") {
        let text = std::fs::read_to_string(csv)?;
        let rows: Vec<Vec<f64>> = text
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let cols: Vec<f64> = l.split(',').filter_map(|c| c.trim().parse().ok()).collect();
                (cols.len() == 5).then_some(cols)
            })
            .collect();
        if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
            let max_cpu = rows.iter().map(|r| r[1]).fold(0.0f64, f64::max);
            let max_rss_mb = rows.iter().map(|r| r[2]).fold(0.0f64, f64::max) / 1024.0;
            let egress_mb = (last[4] - first[4]).max(0.0) / 1e6;
            r.record("H3c.relay_max_cpu_pct", format!("{max_cpu:.1}"));
            r.record("H3c.relay_max_rss_mb", format!("{max_rss_mb:.1}"));
            r.record("H3c.relay_egress_mbytes", format!("{egress_mb:.1}"));
            r.note(
                "one-box model inputs: relay cpu%/rss/egress above at the recorded stream count \
                 — scale streams-per-box by 100/max_cpu_pct; egress budget = the provider's \
                 traffic allowance over the billing period",
            );
        } else {
            r.note("relay-sample CSV had no parsable rows");
        }
    } else {
        r.defer("H3c.relay_side_resource_sample", "relay-sample-csv");
    }

    Ok(r.finish())
}

#[cfg(test)]
mod tests {
    use super::latest_h3c_with_relay_sample;

    /// The gate's `h3c_cost_model` composition: only an H3c record whose
    /// relay-side sample was EVALUATED (and whose verdict isn't FAIL)
    /// qualifies, and the latest qualifying record wins.
    #[test]
    fn latest_h3c_requires_an_evaluated_relay_sample() {
        let path = std::env::temp_dir().join(format!("m11-h3c-{}.jsonl", std::process::id()));

        // Client-side-only record (relay sample deferred) — must not qualify.
        let deferred = r#"{"hypothesis":"H3c","run_id":"1","host":"dev-mac","criteria":[{"id":"H3c.streams","expected":"(recorded)","actual":8,"pass":true,"status":"evaluated"},{"id":"H3c.relay_side_resource_sample","expected":null,"actual":null,"pass":null,"status":"deferred","gate":"relay-sample-csv"}],"verdict":"PARTIAL","notes":[]}"#;
        // FAILed record with a sample — must not qualify.
        let failed = r#"{"hypothesis":"H3c","run_id":"2","host":"peer","criteria":[{"id":"H3c.relay_max_cpu_pct","expected":"(recorded)","actual":"55.0","pass":true,"status":"evaluated"}],"verdict":"FAIL","notes":[]}"#;
        // Qualifying record.
        let good = r#"{"hypothesis":"H3c","run_id":"3","host":"peer","criteria":[{"id":"H3c.streams","expected":"(recorded)","actual":32,"pass":true,"status":"evaluated"},{"id":"H3c.aggregate_mbytes_per_sec","expected":"(recorded)","actual":"41.20","pass":true,"status":"evaluated"},{"id":"H3c.relay_max_cpu_pct","expected":"(recorded)","actual":"72.5","pass":true,"status":"evaluated"},{"id":"H3c.relay_max_rss_mb","expected":"(recorded)","actual":"38.1","pass":true,"status":"evaluated"},{"id":"H3c.relay_egress_mbytes","expected":"(recorded)","actual":"512.3","pass":true,"status":"evaluated"}],"verdict":"PASS","notes":[]}"#;

        std::fs::write(&path, format!("{deferred}\n{failed}\n")).unwrap();
        assert_eq!(
            latest_h3c_with_relay_sample(path.to_str().unwrap()).unwrap(),
            None,
            "neither a deferred-sample nor a FAILed record may compose"
        );

        std::fs::write(&path, format!("{deferred}\n{failed}\n{good}\n")).unwrap();
        let summary = latest_h3c_with_relay_sample(path.to_str().unwrap())
            .unwrap()
            .expect("the qualifying record composes");
        assert!(
            summary.contains("run_id=\"3\""),
            "latest qualifying wins: {summary}"
        );
        assert!(summary.contains("relay_max_cpu_pct=\"72.5\""), "{summary}");

        std::fs::remove_file(&path).ok();
    }
}
