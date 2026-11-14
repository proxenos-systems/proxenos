// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A hosted (entitlement-gated, multi-slot) relay and its coordinator, built
//! in-process from agora's own public parts the way `run_hosted` wires them
//! (`crates/proxenos-agora/src/lib.rs` :359-470), but on loopback: the relay's
//! plain-HTTP listener on `127.0.0.1:0`, the coordinator endpoint bound
//! `loopback_only = true` with LAN discovery off, a throwaway voucher issuer.
//! Two deliberate departures from `run_hosted`, both stated: no operator
//! boot-seeded slot (every slot here is voucher-created, the tenant path), and
//! no SIGHUP/tick loop (the install wake drives the sweep, as there).

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use iroh_relay::server::Server;
use proxenos_agora::access::MeshAccessControl;
use proxenos_agora::config::RelaySection;
use proxenos_agora::events::EventLog;
use proxenos_agora::slots::SlotRegistry;
use proxenos_ipc::{IrohTransport, MembershipView, MeshConn};
use proxenos_mesh::coord::{
    CoordRequest, CoordResponse, PublishRequest, coord_request, read_frame, write_frame,
};
use proxenos_mesh::endpoint::{RelayAuth, bind_endpoint, bind_endpoint_view};
use proxenos_mesh::{COORD_ALPN, PRESENCE_ALPN, load_or_create_transport_key};
use proxenos_mesh_cert::{
    AuthorizedSet, MeshRoot, RelayVoucherPayload, VOUCHER_TIER_PREMIUM, VerifierPolicy,
    VoucherIssuerKey, encode_token, mint_voucher,
};
use tokio_util::sync::CancellationToken;

use super::{PATIENCE, now_unix};

pub const WARMING_SECS: u64 = 120;

/// The suffix a seat is configured with: the loopback relay's host, matched
/// by `host_under_suffix`'s equality arm (the local twin's idiom).
pub fn managed_suffixes() -> Vec<String> {
    vec!["127.0.0.1".to_string()]
}

pub struct Hosted {
    pub server: Server,
    pub registry: Arc<SlotRegistry>,
    pub issuer: VoucherIssuerKey,
    pub url: String,
    pub coord_id: [u8; 32],
    pub coord_transport: Arc<IrohTransport>,
    pub events_path: PathBuf,
    shutdown: CancellationToken,
}

impl Hosted {
    pub async fn start(dir: &Path) -> Self {
        let issuer = VoucherIssuerKey::from_seed(&[0x5a; 32]).expect("issuer");
        let events_path = dir.join("relay-events.jsonl");
        let events = Arc::new(EventLog::new(Some(events_path.clone())));
        let registry = Arc::new(SlotRegistry::new(
            VerifierPolicy::AllowDevSoftware,
            WARMING_SECS,
            86_400,
            events.clone(),
        ));
        let key = load_or_create_transport_key(&dir.join("coord/transport.key")).expect("key");
        let coord_id = key.endpoint_id();
        let gate = Arc::new(MeshAccessControl::with_entitlement(
            events,
            registry.clone(),
            vec![issuer.public_sec1()],
            WARMING_SECS,
            coord_id,
        ));
        let section = RelaySection {
            http_bind: "127.0.0.1:0".parse().expect("loopback"),
            tls: None,
            entitlement: None,
        };
        let server = proxenos_agora::relay::spawn(&section, gate)
            .await
            .expect("relay spawns");
        let url = format!("http://{}", server.http_addr().expect("http listener"));

        let view: Arc<dyn MembershipView> = registry.clone();
        let coord_transport = Arc::new(
            bind_endpoint_view(
                &key,
                vec![COORD_ALPN.to_vec()],
                std::slice::from_ref(&url),
                view,
                true,
                false,
            )
            .await
            .expect("coordinator binds"),
        );
        let shutdown = CancellationToken::new();
        tokio::spawn(proxenos_agora::coord::serve_hosted(
            registry.clone(),
            coord_transport.clone(),
            shutdown.child_token(),
        ));
        // The install wake drives the sweep, as in `run_hosted`.
        {
            let registry = registry.clone();
            let clients = server
                .relay_service()
                .expect("relay service")
                .clients()
                .clone();
            let wake = registry.wake_handle();
            let token = shutdown.child_token();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = token.cancelled() => break,
                        _ = wake.notified() => { let _ = registry.sweep(&clients, now_unix()); }
                    }
                }
            });
        }
        Self {
            server,
            registry,
            issuer,
            url,
            coord_id,
            coord_transport,
            events_path,
            shutdown,
        }
    }

    pub fn stop(self) {
        self.shutdown.cancel();
    }

    /// A `tier=paid` voucher for `root`, valid for a day.
    pub fn token(&self, root: &MeshRoot) -> String {
        let now = now_unix();
        let voucher = mint_voucher(
            &self.issuer,
            RelayVoucherPayload {
                format_version: 0,
                root_pub_sec1: root.root_public_sec1(),
                tier: VOUCHER_TIER_PREMIUM,
                issued_at_unix: now - 60,
                expires_at_unix: now + 86_400,
                issuer_key_id: vec![],
            },
        )
        .expect("mint voucher");
        encode_token(&voucher)
    }

    /// Bind a seat endpoint homed on this relay, with `token`, holding `set`.
    pub async fn seat(
        &self,
        key_dir: &Path,
        token: Option<&str>,
        set: AuthorizedSet,
    ) -> IrohTransport {
        let key = load_or_create_transport_key(&key_dir.join("mesh/transport.key")).expect("key");
        let suffixes = managed_suffixes();
        bind_endpoint(
            &key,
            vec![PRESENCE_ALPN.to_vec(), COORD_ALPN.to_vec()],
            std::slice::from_ref(&self.url),
            Arc::new(RwLock::new(set)),
            true,
            false,
            RelayAuth {
                token,
                managed_suffixes: &suffixes,
            },
        )
        .await
        .expect("seat binds")
    }

    pub fn events(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(&self.events_path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    pub fn events_for(&self, id: &[u8; 32]) -> Vec<serde_json::Value> {
        let h = super::hex(id);
        self.events()
            .into_iter()
            .filter(|e| e.to_string().contains(&h))
            .collect()
    }
}

/// Poll until the seat reports a live relay connection; `false` on PATIENCE.
pub async fn relay_connected(t: &IrohTransport) -> bool {
    tokio::time::timeout(PATIENCE, async {
        loop {
            if t.home_relay_status().iter().any(|(_, c, _)| *c) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .is_ok()
}

/// Poll until a relay sample carries an error, and return it.
pub async fn relay_error(t: &IrohTransport) -> Option<String> {
    tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some((_, _, Some(e))) = t
                .home_relay_status()
                .into_iter()
                .find(|(_, _, e)| e.is_some())
            {
                return e;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .ok()
}

/// One coord request on a fresh stream.
pub async fn request(conn: &dyn MeshConn, req: CoordRequest) -> anyhow::Result<CoordResponse> {
    tokio::time::timeout(PATIENCE, async {
        let mut stream = conn.open_stream().await?;
        write_frame(&mut stream, &req).await?;
        Ok::<_, anyhow::Error>(read_frame(&mut stream).await?)
    })
    .await
    .map_err(|_| anyhow::anyhow!("coord round-trip timed out"))?
}

/// The fetch that binds a coordinator session to the slot of `authority`
/// (`coord_server.rs` :700-717: a publish before it is refused).
pub fn fetch(authority: &[u8], installed_epoch: u64) -> CoordRequest {
    CoordRequest {
        body: Some(coord_request::Body::Fetch(
            proxenos_mesh::coord::FetchRequest {
                authority_key_sec1: authority.to_vec(),
                installed_epoch,
            },
        )),
    }
}

pub fn publish(snapshot: &[u8]) -> CoordRequest {
    CoordRequest {
        body: Some(coord_request::Body::Publish(PublishRequest {
            snapshot: snapshot.to_vec(),
        })),
    }
}

/// Dial the hosted coordinator through the relay.
pub async fn dial_coord_via_relay(
    t: &IrohTransport,
    hosted: &Hosted,
) -> anyhow::Result<Box<dyn MeshConn>> {
    Ok(tokio::time::timeout(
        PATIENCE,
        t.dial_with_relay(hosted.coord_id, &hosted.url, &[], COORD_ALPN),
    )
    .await
    .map_err(|_| anyhow::anyhow!("dial timed out"))??)
}
