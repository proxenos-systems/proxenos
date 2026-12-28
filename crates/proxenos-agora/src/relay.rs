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
//!   real deploy. With it, the relay also serves QUIC address discovery (QAD)
//!   on UDP 7842 at `https_bind`'s IP, under the same certificate: seats ask
//!   every relay in their map for it, and it is how a seat learns its public
//!   address to offer peers for a direct path (owed release-readiness/t8/09).
//!   QAD sits outside [`MeshAccessControl`]: it answers any prober with that
//!   prober's own address, and iroh-relay offers no access hook or connection
//!   limit on it (owed release-readiness/t8/10). The spike relay left it off
//!   to stay TCP-only, so a peer box that blocks all UDP is forced onto the
//!   relay (`spikes/iroh-mesh/scripts/relay-config.toml.tmpl`).

use std::net::SocketAddr;
use std::sync::Arc;

use iroh_relay::defaults::DEFAULT_RELAY_QUIC_PORT;
use iroh_relay::server as relay;

use crate::access::MeshAccessControl;
use crate::config::RelaySection;

/// Assemble and spawn the embedded relay server. Access control is ON from
/// the first accept.
pub async fn spawn(
    section: &RelaySection,
    gate: Arc<MeshAccessControl>,
) -> anyhow::Result<relay::Server> {
    match &section.tls {
        Some(tls) => tracing::info!(
            domain = %tls.domain,
            prod_acme = tls.prod_acme,
            "TLS via built-in ACME (TLS-ALPN-01); staging certs will NOT verify in iroh clients"
        ),
        None => tracing::warn!("plain-HTTP relay (no TLS) — a LAN de-risk posture ONLY"),
    }
    Ok(relay::Server::spawn(server_config(section, gate)).await?)
}

/// Shuts down the relay of a start-up that failed after it, then hands back
/// `error`, the reason: nothing else would end the clients it admitted. The
/// library's shutdown is not a drain, so a client still registering as it runs
/// can outlive it, in a caller that keeps its runtime (owed t9/108).
pub(crate) async fn stopped_by(
    server: Option<relay::Server>,
    error: anyhow::Error,
) -> anyhow::Error {
    if let Some(server) = server {
        let _ = server.shutdown().await;
    }
    error
}

/// The "agora relay up" journal line, for both relay modes; `tail` finishes
/// the message with the admission the mode applies. Its `qad` field is the
/// operator's journal evidence that QAD bound, so both sites share this one
/// emitter and the logging test pins it. The target is the one both sites
/// logged under before, so the old text prints unchanged, plus `qad` and,
/// when QAD is bound, a suffix saying it answers any prober.
pub(crate) fn log_relay_up(
    http: Option<SocketAddr>,
    https: Option<SocketAddr>,
    qad: Option<SocketAddr>,
    tail: &str,
) {
    // `tail`'s admission gates the relay protocol only. A bound QAD listener
    // answers any prober, so the line says so rather than read as all-gated.
    let qad_note = if qad.is_some() {
        "; QUIC address discovery answers any prober"
    } else {
        ""
    };
    tracing::info!(
        target: "proxenos_agora::run_loop",
        http = ?http,
        https = ?https,
        qad = ?qad,
        "agora relay up{tail}{qad_note}"
    );
}

/// The crypto provider the relay's TLS (HTTPS, and QAD, which inherits it) is
/// built on: iroh-relay's, not bare ring. It offers X25519MLKEM768 first, so
/// the seat-to-relay leg takes the same post-quantum key exchange as
/// seat-to-seat QUIC, and X25519 with an older client. The test that pins
/// that key exchange builds its relay on this same function.
pub(crate) fn relay_tls_provider() -> Arc<rustls::crypto::CryptoProvider> {
    iroh_relay::tls::default_provider()
}

/// How many keys the relay server's key cache holds. A choice, made here so
/// that the size is this crate's decision and not a library default.
const RELAY_KEY_CACHE_KEYS: usize = 131_072;

/// The relay server's configuration, built without touching the network:
/// the relay listener behind `gate`, plus the QAD listener exactly when
/// `[relay.tls]` is set. QAD inherits the relay's TLS config (iroh-relay
/// takes `RelayConfig::tls` when `QuicConfig::server_config` is unset); with
/// plain HTTP there is no TLS for it, so it stays off.
fn server_config(section: &RelaySection, gate: Arc<MeshAccessControl>) -> relay::ServerConfig {
    let mut relay_config = relay::RelayConfig::new(section.http_bind);
    relay_config.access = gate;
    relay_config.key_cache_capacity = Some(RELAY_KEY_CACHE_KEYS);
    let mut quic = None;
    if let Some(tls) = &section.tls {
        let server_config = rustls::ServerConfig::builder_with_provider(relay_tls_provider())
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
        quic = Some(relay::QuicConfig::new(SocketAddr::new(
            tls.https_bind.ip(),
            DEFAULT_RELAY_QUIC_PORT,
        )));
    }

    let mut server_config = relay::ServerConfig::default();
    server_config.relay = Some(relay_config);
    server_config.quic = quic;
    server_config
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::RwLock;
    use std::time::Duration;

    use iroh::Watcher as _;
    use iroh::endpoint::RelayMode;
    use iroh_relay::tls::CaTlsConfig;
    use iroh_relay::{RelayConfig, RelayMap, RelayQuicConfig};
    use proxenos_mesh_cert::AuthorizedSet;

    use super::*;
    use crate::config::TlsSection;

    fn gate() -> Arc<MeshAccessControl> {
        Arc::new(MeshAccessControl::new(
            Arc::new(RwLock::new(AuthorizedSet::default())),
            None,
        ))
    }

    fn section(https_bind: Option<&str>) -> RelaySection {
        RelaySection {
            http_bind: "127.0.0.1:3340".parse().expect("http bind"),
            tls: https_bind.map(|bind| TlsSection {
                https_bind: bind.parse().expect("https bind"),
                domain: "relay.example.org".to_string(),
                contact: "ops@example.org".to_string(),
                prod_acme: false,
                cache_dir: PathBuf::from("/nonexistent/acme"),
            }),
            entitlement: None,
        }
    }

    /// QAD is configured exactly when `[relay.tls]` is, on `https_bind`'s IP
    /// at port 7842. This reads the assembled configuration; whether
    /// `Server::spawn` then binds it is the round trip's to show.
    #[test]
    fn qad_is_configured_exactly_with_tls_on_the_https_ip() {
        let cases: [(Option<&str>, Option<&str>); 4] = [
            (None, None),
            (Some("0.0.0.0:443"), Some("0.0.0.0:7842")),
            (Some("192.0.2.10:8443"), Some("192.0.2.10:7842")),
            (Some("[::]:443"), Some("[::]:7842")),
        ];
        for (https_bind, want) in cases {
            let config = server_config(&section(https_bind), gate());
            let got = config.quic.as_ref().map(|q| q.bind_addr);
            let want = want.map(|w| w.parse::<SocketAddr>().expect("want"));
            assert_eq!(got, want, "https_bind {https_bind:?}");
            // QAD sets no TLS config of its own, so iroh-relay gives it the
            // relay's Let's Encrypt config; the round trip below cannot
            // show that, since it supplies a self-signed one.
            assert!(
                config
                    .quic
                    .as_ref()
                    .is_none_or(|q| q.server_config.is_none()),
                "https_bind {https_bind:?}: QAD must inherit the relay's TLS"
            );
            assert_eq!(
                config.relay.as_ref().expect("relay").tls.is_some(),
                https_bind.is_some()
            );
        }
    }

    /// The relay's key cache has the size this crate names, with TLS and
    /// without: `server_config` is the one place both modes build the relay
    /// from.
    #[test]
    fn the_relay_key_cache_has_the_named_size() {
        for https_bind in [None, Some("0.0.0.0:443")] {
            let config = server_config(&section(https_bind), gate());
            assert_eq!(
                config.relay.as_ref().expect("relay").key_cache_capacity,
                Some(RELAY_KEY_CACHE_KEYS),
                "https_bind {https_bind:?}"
            );
        }
        assert_eq!(RELAY_KEY_CACHE_KEYS, 131_072);
    }

    /// Owed t9/108: a start-up that fails after the relay serves ends the
    /// relay's clients and keeps its error. `run`'s one call of it goes
    /// unobserved here.
    #[tokio::test]
    async fn a_failed_start_ends_the_relays_clients() {
        use futures_util::StreamExt as _;

        const PATIENCE: Duration = Duration::from_secs(15);
        let mut config = relay::ServerConfig::default();
        config.relay = Some(relay::RelayConfig::new(SocketAddr::from((
            [127, 0, 0, 1],
            0,
        ))));
        let server = relay::Server::spawn(config).await.expect("relay spawns");
        let url: iroh::RelayUrl = format!("http://{}", server.http_addr().expect("listener"))
            .parse()
            .expect("relay url");
        let tls = CaTlsConfig::insecure_skip_verify()
            .client_config(Arc::new(rustls::crypto::ring::default_provider()))
            .expect("client config");
        let mut client = iroh_relay::client::ClientBuilder::new(
            url,
            iroh::SecretKey::from_bytes(&[0x51; 32]),
            iroh::dns::DnsResolver::new(),
        )
        .tls_client_config(tls)
        .connect()
        .await
        .expect("the relay admits the client");

        let error = stopped_by(Some(server), anyhow::anyhow!("the bind failed")).await;
        assert_eq!(error.to_string(), "the bind failed");
        tokio::time::timeout(PATIENCE, async {
            while let Some(Ok(_)) = client.next().await {}
        })
        .await
        .expect("the client's connection was left open");
    }

    /// The in-process QAD round trip: the QUIC listener the helper configures
    /// spawns and answers an iroh client with the client's own address.
    ///
    /// The test-only seam: the helper's output for a TLS section is spawned
    /// with its Let's Encrypt relay listener removed (ACME cannot run
    /// offline), its listeners moved to ephemeral loopback ports, and a
    /// self-signed certificate given to QAD directly. The client skips cert
    /// verification (iroh-relay's `test-utils`) and reads its net report
    /// (iroh's `unstable-net-report`); both are dev-dependency features.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_qad_listener_returns_the_probers_own_address() {
        let mut config = server_config(&section(Some("0.0.0.0:443")), gate());
        let relay_config = config.relay.as_mut().expect("relay");
        relay_config.tls = None;
        relay_config.http_bind_addr = "127.0.0.1:0".parse().expect("loopback");
        let quic = config.quic.as_mut().expect("the helper configured QAD");
        quic.bind_addr = "127.0.0.1:0".parse().expect("loopback");
        quic.server_config = Some(relay::testing::self_signed_tls_certs_and_config().1);
        let server = relay::Server::spawn(config).await.expect("relay spawns");
        let quic_addr = server.quic_addr().expect("QAD listener bound");
        let http_addr = server.http_addr().expect("relay listener bound");

        let url: iroh::RelayUrl = format!("http://{http_addr}").parse().expect("relay url");
        let mut client_relay = RelayConfig::from(url);
        client_relay.quic = Some(RelayQuicConfig::new(quic_addr.port()));
        let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .relay_mode(RelayMode::Custom(RelayMap::from_iter([client_relay])))
            .ca_tls_config(CaTlsConfig::insecure_skip_verify())
            .bind_addr(SocketAddr::from(([127, 0, 0, 1], 0)))
            .expect("bind addr")
            .bind()
            .await
            .expect("client binds");
        let bound = client
            .bound_sockets()
            .into_iter()
            .find(SocketAddr::is_ipv4)
            .expect("an IPv4 socket");

        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        let mut reports = client.net_report();
        let observed = tokio::time::timeout_at(deadline, async {
            loop {
                if let Some(v4) = reports.get().and_then(|r| r.global_v4) {
                    return SocketAddr::V4(v4);
                }
                reports.updated().await.expect("net report watcher");
            }
        })
        .await
        .expect("a QAD report in time");
        assert_eq!(observed, bound, "QAD returns the prober's own address");
        // The relay counts a connection in that connection's own task, which can
        // wake after the client has its report (owed t8/22).
        tokio::time::timeout_at(deadline, async {
            while server.metrics().server.qad_connections.get() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the relay counts the QAD connection in time");

        client.close().await;
        server.shutdown().await.expect("relay stops");
    }
}
