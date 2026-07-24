// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Endpoint binding over the transport seam — shared by the daemon
//! supervisor and agora's coordinator half (byzantion/2.1), so the iroh
//! `SecretKey` never leaves this crate ([`TransportKey`]'s custody
//! discipline: no secret accessor outside the crate).

use std::sync::{Arc, RwLock};

use proxenos_ipc::{AdmissionHook, IrohTransport, MembershipView};
use proxenos_mesh_cert::AuthorizedSet;

use crate::keyfile::TransportKey;
use crate::supervisor::MeshStartError;

/// Bind an iroh endpoint on `alpns` with the mandatory [`AdmissionHook`]
/// over `authorized` (symmetric admission is structural — freeze item ④).
/// Empty `relay_urls` → `RelayMode::Disabled`; never the n0 default. The
/// caller chooses the posture source (byzantion/5.3): the supervisor passes
/// the installed effective ceiling — config `relay_urls` is bootstrap-only,
/// honored at installed epoch 0 — while agora's coordinator half still
/// passes its own config list.
/// `lan_discovery = true` adds mDNS address lookup under
/// [`LAN_DISCOVERY_SERVICE_NAME`](crate::LAN_DISCOVERY_SERVICE_NAME) — the
/// ONE production service name (addressing only; admission unchanged).
pub async fn bind_endpoint(
    key: &TransportKey,
    alpns: Vec<Vec<u8>>,
    relay_urls: &[String],
    authorized: Arc<RwLock<AuthorizedSet>>,
    loopback_only: bool,
    lan_discovery: bool,
) -> Result<IrohTransport, MeshStartError> {
    let relay = relay_mode(relay_urls)?;
    Ok(IrohTransport::bind(
        key.secret(),
        alpns,
        relay,
        AdmissionHook::new(authorized),
        loopback_only,
        lan_discovery.then_some(crate::LAN_DISCOVERY_SERVICE_NAME),
    )
    .await?)
}

/// Bind an iroh endpoint gated by an arbitrary [`MembershipView`] rather than a
/// single [`AuthorizedSet`] — the hosted multi-slot relay's coordinator
/// endpoint (byzantion/10.2), whose admission widens to "member of any
/// registered slot ∪ any endpoint while a slot warms" (ADR 0028 decision 7).
/// Identical to [`bind_endpoint`] in every other respect; the single-mesh path
/// (seats, supervisor, non-hosted agora) stays on [`bind_endpoint`].
pub async fn bind_endpoint_view(
    key: &TransportKey,
    alpns: Vec<Vec<u8>>,
    relay_urls: &[String],
    view: Arc<dyn MembershipView>,
    loopback_only: bool,
    lan_discovery: bool,
) -> Result<IrohTransport, MeshStartError> {
    let relay = relay_mode(relay_urls)?;
    Ok(IrohTransport::bind(
        key.secret(),
        alpns,
        relay,
        AdmissionHook::with_view(view),
        loopback_only,
        lan_discovery.then_some(crate::LAN_DISCOVERY_SERVICE_NAME),
    )
    .await?)
}

/// Bind loopback-only with explicit-hints dialing (the hermetic-test
/// posture; relays disabled).
pub async fn bind_endpoint_local(
    key: &TransportKey,
    alpns: Vec<Vec<u8>>,
    authorized: Arc<RwLock<AuthorizedSet>>,
) -> Result<IrohTransport, MeshStartError> {
    Ok(IrohTransport::bind_local(key.secret(), alpns, AdmissionHook::new(authorized)).await?)
}

/// Parse configured relay URLs into the iroh relay posture. Relay names are
/// configuration, never compiled in.
pub(crate) fn relay_mode(relay_urls: &[String]) -> Result<iroh::RelayMode, MeshStartError> {
    if relay_urls.is_empty() {
        Ok(iroh::RelayMode::Disabled)
    } else {
        let map = iroh::RelayMap::try_from_iter(relay_urls.iter().map(String::as_str))
            .map_err(|e| MeshStartError::RelayUrl(e.to_string()))?;
        Ok(iroh::RelayMode::Custom(map))
    }
}
