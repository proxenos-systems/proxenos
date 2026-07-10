// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The relay role: `iroh-relay` embedded as a library (the stock binary's
//! access modes are all connect-time-only and cannot proactively disconnect a
//! revoked live connection, which ADR 0015's Consequences require), gated by
//! [`MeshAccessControl`] over the process-wide shared set.
//!
//! Two listener modes (the spike relay's shape, migrated):
//! - plain HTTP (`[relay.tls]` absent) — the LAN de-risk posture only;
//! - HTTPS with built-in ACME/Let's Encrypt (TLS-ALPN-01, no certbot) — the
//!   real deploy. QUIC address discovery stays deliberately NOT enabled.

use std::sync::Arc;

use iroh_relay::server as relay;

use crate::access::MeshAccessControl;
use crate::config::RelaySection;

/// Assemble and spawn the embedded relay server. Access control is ON from
/// the first accept.
pub async fn spawn(
    section: &RelaySection,
    gate: Arc<MeshAccessControl>,
) -> anyhow::Result<relay::Server> {
    let mut relay_config = relay::RelayConfig::new(section.http_bind);
    relay_config.access = gate;
    if let Some(tls) = &section.tls {
        let server_config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("protocols supported by ring")
        .with_no_client_auth();
        let acme = relay::AcmeConfig::letsencrypt(tls.prod_acme)
            .domains(vec![tls.domain.clone()])
            .contact(vec![format!("mailto:{}", tls.contact)])
            .cache_path(tls.cache_dir.clone());
        relay_config.tls = Some(relay::TlsConfig::new(
            tls.https_bind,
            relay::CertConfig::LetsEncrypt {
                acme_config: acme,
                server_config_builder: server_config,
            },
        ));
        tracing::info!(
            domain = %tls.domain,
            prod_acme = tls.prod_acme,
            "TLS via built-in ACME (TLS-ALPN-01); staging certs will NOT verify in iroh clients"
        );
    } else {
        tracing::warn!("plain-HTTP relay (no TLS) — a LAN de-risk posture ONLY");
    }

    let mut server_config = relay::ServerConfig::default();
    server_config.relay = Some(relay_config);
    Ok(relay::Server::spawn(server_config).await?)
}
