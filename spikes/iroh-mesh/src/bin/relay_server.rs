//! relay-server — the self-hosted, access-controlled iroh relay (byzantion/1.1).
//!
//! EMBEDS `iroh-relay` as a library (the stock binary's access modes are all
//! connect-time-only and cannot proactively disconnect a revoked live
//! connection, which ADR 0015's Consequences require). Admission is the
//! phone-rooted membership set ([`MeshAccessControl`]): **never an open
//! relay** — the binary refuses to start without a pinned root public key and
//! a membership snapshot, and there is no allow-all code path.
//!
//! The snapshot file is re-read on a poll interval (and on SIGHUP); a changed
//! byzantion/1.2 `SignedSnapshot` is rebuilt into an `AuthorizedSet` under
//! the config's REQUIRED `verifier_policy` (rollback refused by the
//! install-iff-greater epoch check; an outer-signature/authority/version
//! failure keeps the installed set — fail closed) and swept against the live
//! connection registry — every connection whose endpoint left the set is
//! disconnected via `Clients::disconnect`, the relay-side complement of H9's
//! daemon-side teardown.
//!
//! Two listener modes (see `scripts/relay-config.toml.tmpl`):
//! - plain HTTP (`[tls]` absent) — the Stage-A LAN de-risk posture only;
//! - HTTPS with built-in ACME/Let's Encrypt (TLS-ALPN-01, no certbot) — the
//!   real deploy. QUIC address discovery is deliberately NOT enabled: the
//!   round-trip doesn't need it, and a TCP-only relay keeps the Stage-B
//!   "block all UDP on the peer" forcing argument airtight.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use iroh_mesh_spike::relay_access::MeshAccessControl;
use iroh_mesh_spike::snapshot::load_signed_snapshot;
use iroh_relay::server as relay;
use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
use serde::Deserialize;
use tokio::signal::unix::{SignalKind, signal};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    /// Plain-HTTP bind. With `[tls]` set this serves only the non-relay HTTP
    /// services (probe endpoint); without it, the relay itself (LAN mode).
    http_bind: SocketAddr,
    /// The pinned SEC1 P-256 root public key (from `mesh-root provision`).
    root_pub: PathBuf,
    /// The membership snapshot to gate on; re-read every `poll_secs`.
    snapshot: PathBuf,
    /// REQUIRED, no default (mirroring the crate's no-`Default` policy —
    /// the operator states the posture): `"production"` rejects
    /// dev_software-provenance chains; `"allow-dev-software"` is the
    /// pre-hardware evidence posture (M1.2–M1.4 run software roots; the
    /// first Production-policy live evidence is M1.5).
    verifier_policy: PolicyChoice,
    #[serde(default = "default_poll_secs")]
    poll_secs: u64,
    /// Relay-side evidence log (allow/deny/disconnect events), JSONL.
    events_jsonl: Option<PathBuf>,
    tls: Option<TlsSection>,
}

/// The config spelling of [`VerifierPolicy`].
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum PolicyChoice {
    Production,
    AllowDevSoftware,
}

impl From<PolicyChoice> for VerifierPolicy {
    fn from(choice: PolicyChoice) -> Self {
        match choice {
            PolicyChoice::Production => VerifierPolicy::Production,
            PolicyChoice::AllowDevSoftware => VerifierPolicy::AllowDevSoftware,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TlsSection {
    https_bind: SocketAddr,
    /// The relay's public DNS name (what peers put in their RelayUrl).
    domain: String,
    /// ACME contact email.
    contact: String,
    /// Let's Encrypt production directory (staging certs won't verify in iroh
    /// clients — production is what a real deploy wants).
    #[serde(default)]
    prod_acme: bool,
    /// Where ACME account + certs are cached across restarts.
    cache_dir: PathBuf,
}

fn default_poll_secs() -> u64 {
    2
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let mut args = std::env::args().skip(1);
    let config_path = match (args.next().as_deref(), args.next()) {
        (Some("--config"), Some(path)) => PathBuf::from(path),
        _ => {
            eprintln!("usage: relay-server --config <relay-config.toml>");
            std::process::exit(2);
        }
    };
    let config: Config = toml::from_str(&std::fs::read_to_string(&config_path)?)
        .map_err(|e| anyhow::anyhow!("parse {}: {e}", config_path.display()))?;

    // Never an open relay: a valid root key and a VERIFYING snapshot are hard
    // startup requirements, checked before anything binds (a snapshot that
    // fails outer-signature/authority/version validation refuses startup —
    // there is no installed set to fall back on yet).
    let policy: VerifierPolicy = config.verifier_policy.into();
    let root_pub = std::fs::read(&config.root_pub)
        .map_err(|e| anyhow::anyhow!("read root_pub {}: {e}", config.root_pub.display()))?;
    p256::ecdsa::VerifyingKey::from_sec1_bytes(&root_pub).map_err(|e| {
        anyhow::anyhow!("{} is not a SEC1 P-256 key: {e}", config.root_pub.display())
    })?;
    let snapshot_bytes = std::fs::read(&config.snapshot)
        .map_err(|e| anyhow::anyhow!("read snapshot {}: {e}", config.snapshot.display()))?;
    let initial = AuthorizedSet::from_snapshot(
        &load_signed_snapshot(&config.snapshot)?,
        &root_pub,
        now_unix(),
        policy,
    )
    .map_err(|e| {
        anyhow::anyhow!(
            "snapshot {} failed verification: {e}",
            config.snapshot.display()
        )
    })?;
    if initial.is_empty() {
        // Safe (admits nobody) but almost certainly misconfigured — say so.
        tracing::warn!(
            snapshot = %config.snapshot.display(),
            "membership snapshot yields ZERO authorized endpoints — every relay connection will be refused"
        );
    }
    tracing::info!(
        members = initial.len(),
        epoch = initial.epoch(),
        policy = ?policy,
        "membership snapshot loaded"
    );

    let gate = Arc::new(MeshAccessControl::new(initial, config.events_jsonl.clone()));

    let mut relay_config = relay::RelayConfig::new(config.http_bind);
    relay_config.access = gate.clone();
    if let Some(tls) = &config.tls {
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
        tracing::warn!("plain-HTTP relay (no TLS) — the Stage-A LAN de-risk posture ONLY");
    }

    let mut server_config = relay::ServerConfig::default();
    server_config.relay = Some(relay_config);
    let mut server = relay::Server::spawn(server_config).await?;
    tracing::info!(
        http = ?server.http_addr(),
        https = ?server.https_addr(),
        "relay-server up; access control ON from first accept"
    );
    let service = server
        .relay_service()
        .expect("relay service was configured")
        .clone();

    // Snapshot watcher: on every tick (or SIGHUP) install a CHANGED snapshot,
    // then ALWAYS re-sweep. The periodic re-sweep — not just the change path —
    // is what closes the admit-vs-register race (a peer admitted against the
    // old set in the instant a revoking snapshot lands is torn down within one
    // poll_secs even though the file did not change again). See
    // `MeshAccessControl::sweep`.
    let mut hangup = signal(SignalKind::hangup())?;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(config.poll_secs.max(1)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_bytes = snapshot_bytes;
    loop {
        tokio::select! {
            biased;
            _ = tokio::signal::ctrl_c() => break,
            res = server.join() => {
                tracing::error!(?res, "relay server task ended");
                break;
            }
            _ = hangup.recv() => {}
            _ = tick.tick() => {}
        }
        match std::fs::read(&config.snapshot) {
            // A genuinely new snapshot: install it (which itself sweeps) and
            // record these exact bytes so an unchanged — or an identically
            // broken — file is not reprocessed next tick.
            Ok(bytes) if bytes != last_bytes => {
                last_bytes = bytes;
                let candidate = load_signed_snapshot(&config.snapshot).and_then(|snap| {
                    AuthorizedSet::from_snapshot(&snap, &root_pub, now_unix(), policy)
                        .map_err(anyhow::Error::from)
                });
                match candidate {
                    Ok(candidate) => {
                        let outcome = gate.install_and_sweep(candidate, service.clients());
                        tracing::info!(?outcome, "snapshot change applied");
                        // install_and_sweep already swept against the new set.
                        continue;
                    }
                    // Keep gating on the last good set; do not fail open —
                    // a tampered/foreign/alien-version snapshot is a hard
                    // verification Err, exactly like a decode failure. The
                    // warn fires once (last_bytes advanced above), not every
                    // tick, then falls through to the periodic re-sweep.
                    Err(e) => {
                        tracing::warn!(error = %e, "snapshot rejected; keeping installed set")
                    }
                }
            }
            Ok(_) => {} // unchanged — fall through to the periodic re-sweep
            Err(e) => {
                tracing::warn!(error = %e, "snapshot re-read failed; keeping installed set")
            }
        }
        // Periodic re-sweep against the installed set (race-closing).
        let swept = gate.sweep(service.clients());
        if !swept.iter().any(|(_, found)| *found) {
            continue;
        }
        tracing::info!(
            ?swept,
            "periodic re-sweep disconnected revoked-live connection(s)"
        );
    }

    server.shutdown().await?;
    Ok(())
}
