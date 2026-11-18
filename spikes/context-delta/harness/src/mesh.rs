// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Spike mesh plumbing (milestone 3): endpoint bind/dial on the spike ALPN
//! with software-root admission, and the provision-artifacts loader.
//!
//! The endpoint is built on the RAW iroh builder (the m11 Stage-A
//! precedent), NOT `proxenos_ipc::IrohTransport::bind`, because the spike's
//! quinn-window posture (PRD "Quinn tuning note") is only settable there —
//! the graduated seam deliberately doesn't expose `transport_config`, and a
//! quarantined spike never modifies `crates/`. Admission stays the
//! graduated [`AdmissionHook`] (bound to the endpoint's own id with
//! `for_endpoint`, it implements iroh's `EndpointHooks`), installed on BOTH bins — enforcement is symmetric, the
//! standing mesh rule.
//!
//! [`RelayOnlySelector`] is the milestone-0-deferred COMPILE-PIN of the
//! iroh 1.x `PathSelector` surface (`unstable-custom-transports`,
//! spike-only): compiled always, engaged only via `--force path-selector`.
//! The M5 gate-discharging mechanism remains the dual-stack UDP block (the
//! recorded M1.1 lesson), exactly as in the iroh spike.

use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use iroh::endpoint::transports::{FourTuple, PathSelection, PathSelectionContext, PathSelector};
use iroh::endpoint::{Connection, IdleTimeout, QuicTransportConfig, VarInt, presets};
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode, RelayUrl, SecretKey};
use prost::Message;
use proxenos_ipc::AdmissionHook;
use proxenos_mesh_cert::{AuthorizedSet, SignedSnapshot, VerifierPolicy};

use crate::render::hex_decode32;

/// The spike ALPN (delegated pick D3): dash-form, deliberately OUTSIDE the
/// production `proxenos/<service>/<version>` namespace (which is append-only
/// and wire-visible forever). Never a production ALPN.
pub const SPIKE_ALPN: &[u8] = b"proxenos-spike-context-delta/0";

/// The spike's verifier posture: software roots, dev_software provenance —
/// the M1.1 stage pattern. Never the production fleet's policy or membership.
pub const POLICY: VerifierPolicy = VerifierPolicy::AllowDevSoftware;

/// The PRD's spike-established flow-control posture (recorded in every
/// evidence header): stream receive window in the tens of KB, connection
/// window in the low hundreds of KB.
pub const STREAM_RX: u64 = 64 * 1024;
pub const CONN_RX: u64 = 256 * 1024;
/// Default max-idle: LOW (fault trials would otherwise stall ~15–30 s per
/// killed peer under iroh's default keep-alive/path-idle constants).
pub const IDLE_MS: u64 = 5_000;

pub const DIAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Relay-only path selection (Stage-A shape, copied from the iroh spike's
/// m11): pins app data to the relay path; direct paths may still OPEN
/// (hole-punch not suppressed) — recorded honestly, never hidden.
#[derive(Debug)]
pub struct RelayOnlySelector;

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

/// Endpoint knobs, all header-recorded.
pub struct EndpointConfig {
    pub stream_rx: u64,
    pub conn_rx: u64,
    pub idle_ms: u64,
    /// `Some` from milestone 5 (the disposable spike relay); `None` =
    /// RelayMode::Disabled (the M3/M4 local direct path).
    pub relay_url: Option<RelayUrl>,
    /// Engage [`RelayOnlySelector`] (Stage-A pinning; M5 comparison runs).
    pub path_selector: bool,
}

impl Default for EndpointConfig {
    fn default() -> Self {
        Self {
            stream_rx: STREAM_RX,
            conn_rx: CONN_RX,
            idle_ms: IDLE_MS,
            relay_url: None,
            path_selector: false,
        }
    }
}

/// Bind the spike endpoint: raw builder + graduated admission hook +
/// the spike quinn windows.
pub async fn bind_spike_endpoint(
    secret: SecretKey,
    authorized: Arc<RwLock<AuthorizedSet>>,
    cfg: &EndpointConfig,
) -> anyhow::Result<Endpoint> {
    let transport = QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u64(cfg.stream_rx)?)
        .receive_window(VarInt::from_u64(cfg.conn_rx)?)
        .max_idle_timeout(Some(IdleTimeout::try_from(Duration::from_millis(
            cfg.idle_ms,
        ))?))
        // A custom transport config does NOT inherit iroh's default
        // keep-alive — without one, an LLM's long prefill silence
        // idle-kills the connection mid-turn (found by the M5 32K
        // rehearsal). 2 s is safely under every idle_ms this spike uses.
        .keep_alive_interval(Duration::from_secs(2))
        .build();

    let relay_mode = match &cfg.relay_url {
        Some(url) => RelayMode::Custom(
            RelayMap::try_from_iter([url.to_string().as_str()])
                .map_err(|e| anyhow::anyhow!("relay map from {url}: {e}"))?,
        ),
        None => RelayMode::Disabled,
    };

    let local = *secret.public().as_bytes();
    let mut builder = Endpoint::builder(presets::Minimal)
        .secret_key(secret)
        .alpns(vec![SPIKE_ALPN.to_vec()])
        .relay_mode(relay_mode)
        .transport_config(transport)
        .hooks(AdmissionHook::new(authorized).for_endpoint(local));
    if cfg.path_selector {
        builder = builder.path_selector(Arc::new(RelayOnlySelector));
    }
    Ok(builder.bind().await?)
}

/// Dial the node. Direct addr hints for the M3/M4 local path; the relay URL
/// (no IP hints) when relay-forced (M5).
pub async fn dial(
    endpoint: &Endpoint,
    peer: [u8; 32],
    addrs: &[SocketAddr],
    relay_url: Option<&RelayUrl>,
) -> anyhow::Result<Connection> {
    let id = iroh::PublicKey::from_bytes(&peer)?;
    let mut addr = EndpointAddr::new(id);
    match relay_url {
        Some(url) => addr = addr.with_relay_url(url.clone()),
        None => {
            for a in addrs {
                addr = addr.with_ip_addr(*a);
            }
        }
    }
    let conn = tokio::time::timeout(DIAL_TIMEOUT, endpoint.connect(addr, SPIKE_ALPN))
        .await
        .map_err(|_| anyhow::anyhow!("dial timed out"))??;
    Ok(conn)
}

// ---------------------------------------------------------------------------
// Provision artifacts (the mesh-root shape from the iroh spike).
// ---------------------------------------------------------------------------

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Load a device's transport secret from `<dir>/<device>.secret` (hex seed).
pub fn load_secret(dir: &std::path::Path, device: &str) -> anyhow::Result<SecretKey> {
    let path = dir.join(format!("{device}.secret"));
    let hex = std::fs::read_to_string(&path)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", path.display()))?;
    let bytes = hex_decode32(hex.trim())
        .ok_or_else(|| anyhow::anyhow!("{}: not 32 hex bytes", path.display()))?;
    Ok(SecretKey::from_bytes(&bytes))
}

/// Load + verify the membership set from `<dir>/snapshot-1.bin` against
/// `<dir>/root-pub.sec1`, under the spike's stated posture.
pub fn load_authorized(dir: &std::path::Path) -> anyhow::Result<Arc<RwLock<AuthorizedSet>>> {
    let root_pub = std::fs::read(dir.join("root-pub.sec1"))
        .map_err(|e| anyhow::anyhow!("read root-pub.sec1: {e}"))?;
    let snap_path = dir.join("snapshot-1.bin");
    let bytes = std::fs::read(&snap_path)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", snap_path.display()))?;
    let snapshot = SignedSnapshot::decode(bytes.as_slice())
        .map_err(|e| anyhow::anyhow!("decode snapshot: {e}"))?;
    let set = AuthorizedSet::from_snapshot(&snapshot, &root_pub, now_unix(), POLICY)?;
    Ok(Arc::new(RwLock::new(set)))
}

// ---------------------------------------------------------------------------
// The node address file (loopback binds use port 0 — the initiator/replay
// re-read this after node restarts).
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NodeAddr {
    pub endpoint_id: String,
    pub addrs: Vec<SocketAddr>,
}

/// Write the node's dialable identity. `advertise_ip` replaces wildcard
/// bind addresses (0.0.0.0 / ::) with a routable one — 127.0.0.1 for the
/// local milestones, the LAN IP at M5.
pub fn write_node_addr(
    path: &std::path::Path,
    endpoint: &Endpoint,
    advertise_ip: std::net::IpAddr,
) -> anyhow::Result<()> {
    let addrs: Vec<SocketAddr> = endpoint
        .bound_sockets()
        .iter()
        .map(|a| {
            if a.ip().is_unspecified() {
                SocketAddr::new(advertise_ip, a.port())
            } else {
                *a
            }
        })
        .collect();
    let na = NodeAddr {
        endpoint_id: proxenos_context_canon::hex(endpoint.id().as_bytes()),
        addrs,
    };
    std::fs::write(path, serde_json::to_vec_pretty(&na)?)?;
    Ok(())
}

pub fn read_node_addr(path: &std::path::Path) -> anyhow::Result<([u8; 32], Vec<SocketAddr>)> {
    let na: NodeAddr = serde_json::from_slice(&std::fs::read(path)?)?;
    let id = hex_decode32(&na.endpoint_id)
        .ok_or_else(|| anyhow::anyhow!("bad endpoint_id in {}", path.display()))?;
    Ok((id, na.addrs))
}
