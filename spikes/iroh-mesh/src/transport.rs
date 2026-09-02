// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! The `MeshTransport` seam (built in the spike, exercised on both sides) with
//! `IrohTransport` behind it. The reversibility proof is the composition: a
//! `MeshStream` is exactly `wire::AsyncReadWriteUnpin`, so `FramedConn::from_stream`
//! rides ANY `MeshTransport` impl — the frame model depends on the trait, not iroh.
//! The production home (a `crates/proxenos-ipc/src/transport.rs` formalizing the
//! existing `from_*`/`bind_*` menu) is recorded in docs/spikes, not built here.

use std::net::{Ipv4Addr, SocketAddr};

use async_trait::async_trait;
use iroh::endpoint::{Connection, RelayMode};
use iroh::{Endpoint, EndpointAddr, SecretKey};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::admission::AdmissionHook;
use crate::metrics::PathMetrics;

/// Stable mesh identity = the 32-byte Ed25519 `EndpointId`.
pub type MeshId = [u8; 32];

/// A bi-stream. THIS bound is identical to `wire::AsyncReadWriteUnpin`, so any
/// `MeshStream` boxes straight into `FramedConn` (the H5 seam).
pub trait MeshStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> MeshStream for T {}

#[async_trait]
pub trait MeshTransport: Send + Sync {
    fn local_id(&self) -> MeshId;
    /// Dial a peer (identity + optional direct-address hints in `EndpointAddr`).
    /// ALPN selects the protocol. Discovery/hole-punch/relay are the transport's
    /// concern; the spike passes explicit hints to stay offline-deterministic.
    async fn dial(&self, peer: EndpointAddr, alpn: &[u8]) -> anyhow::Result<Box<dyn MeshConn>>;
}

#[async_trait]
pub trait MeshConn: Send + Sync {
    fn peer_id(&self) -> MeshId;
    fn alpn(&self) -> Vec<u8>;
    fn path(&self) -> PathMetrics;
    async fn open_stream(&self) -> anyhow::Result<Box<dyn MeshStream>>;
    async fn accept_stream(&self) -> anyhow::Result<Box<dyn MeshStream>>;
    fn close(&self, code: u32, reason: &[u8]);
    /// Resolves when the connection closes; returns the close cause string.
    async fn closed(&self) -> String;
}

/// iroh implementation of the seam.
pub struct IrohTransport {
    endpoint: Endpoint,
}

impl IrohTransport {
    /// Bind an offline, direct-only endpoint (loopback, `RelayMode::Disabled`, no
    /// discovery) — deterministic for the local H1/H5/H8/H9 scenarios, and it
    /// contacts no n0 infrastructure.
    pub async fn bind_local(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        hook: Option<AdmissionHook>,
    ) -> anyhow::Result<Self> {
        Self::bind(secret, alpns, RelayMode::Disabled, hook, true).await
    }

    /// Bind with the full n0 preset (n0 relays + n0 DNS discovery) — the H3b
    /// wiring. Binding returns promptly; relay/discovery run in the background.
    pub async fn bind_n0(secret: SecretKey, alpns: Vec<Vec<u8>>) -> anyhow::Result<Self> {
        let endpoint = Endpoint::builder(iroh::endpoint::presets::N0)
            .secret_key(secret)
            .alpns(alpns)
            .bind()
            .await
            .map_err(|e| anyhow::anyhow!("bind n0: {e}"))?;
        Ok(Self { endpoint })
    }

    /// General bind. `loopback_only` binds `127.0.0.1:0` (no LAN exposure).
    pub async fn bind(
        secret: SecretKey,
        alpns: Vec<Vec<u8>>,
        relay: RelayMode,
        hook: Option<AdmissionHook>,
        loopback_only: bool,
    ) -> anyhow::Result<Self> {
        let mut builder = Endpoint::builder(iroh::endpoint::presets::Minimal)
            .secret_key(secret)
            .alpns(alpns)
            .relay_mode(relay);
        if loopback_only {
            builder = builder
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .map_err(|e| anyhow::anyhow!("bind_addr: {e}"))?;
        }
        if let Some(h) = hook {
            builder = builder.hooks(h);
        }
        let endpoint = builder
            .bind()
            .await
            .map_err(|e| anyhow::anyhow!("bind: {e}"))?;
        Ok(Self { endpoint })
    }

    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    pub fn id(&self) -> MeshId {
        *self.endpoint.id().as_bytes()
    }

    /// A directly-dialable address for peers in the same process/host: the
    /// endpoint's `EndpointId` plus its first bound loopback socket.
    pub fn dialable_addr(&self) -> anyhow::Result<EndpointAddr> {
        let sock: SocketAddr = self
            .endpoint
            .bound_sockets()
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("no bound socket"))?;
        Ok(EndpointAddr::new(self.endpoint.id()).with_ip_addr(sock))
    }
}

#[async_trait]
impl MeshTransport for IrohTransport {
    fn local_id(&self) -> MeshId {
        self.id()
    }

    async fn dial(&self, peer: EndpointAddr, alpn: &[u8]) -> anyhow::Result<Box<dyn MeshConn>> {
        let conn = self
            .endpoint
            .connect(peer, alpn)
            .await
            .map_err(|e| anyhow::anyhow!("connect: {e}"))?;
        Ok(Box::new(IrohConn::new(conn)))
    }
}

/// A per-peer QUIC connection carrying N streams — the concept today's
/// `Connection` (one byte-stream) has no analog for; recorded as a design note.
pub struct IrohConn {
    conn: Connection,
}

impl IrohConn {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl MeshConn for IrohConn {
    fn peer_id(&self) -> MeshId {
        *self.conn.remote_id().as_bytes()
    }

    fn alpn(&self) -> Vec<u8> {
        self.conn.alpn().to_vec()
    }

    fn path(&self) -> PathMetrics {
        // Local/offline: direct by construction. The measured latency/relay
        // fields are populated by the connectivity scenarios (H4 plumbing) and
        // by the fleet milestone (H4 measured).
        PathMetrics {
            path_kind: "direct".to_string(),
            ..Default::default()
        }
    }

    async fn open_stream(&self) -> anyhow::Result<Box<dyn MeshStream>> {
        let (send, recv) = self
            .conn
            .open_bi()
            .await
            .map_err(|e| anyhow::anyhow!("open_bi: {e}"))?;
        Ok(Box::new(tokio::io::join(recv, send)))
    }

    async fn accept_stream(&self) -> anyhow::Result<Box<dyn MeshStream>> {
        let (send, recv) = self
            .conn
            .accept_bi()
            .await
            .map_err(|e| anyhow::anyhow!("accept_bi: {e}"))?;
        Ok(Box::new(tokio::io::join(recv, send)))
    }

    fn close(&self, code: u32, reason: &[u8]) {
        self.conn.close(code.into(), reason);
    }

    async fn closed(&self) -> String {
        self.conn.closed().await.to_string()
    }
}
