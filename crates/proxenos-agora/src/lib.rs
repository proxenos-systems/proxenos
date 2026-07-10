// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! **agora** — the Proxenos base coordinator (byzantion/2.1, ADR 0010): the
//! embedded mesh relay, membership distribution over the frozen
//! `SignedSnapshot` format, and the advisory NodeAddr directory, ONE
//! component with roles config-toggled.
//!
//! Distribution + naming, NEVER enforcement and NEVER a signer: agora holds
//! no root key and no device keys (only its own deployment-injected
//! transport key), verifies ingest against its pinned anchor as hygiene —
//! consumers ALWAYS re-verify against their own pinned root under their own
//! explicit policy (H9). The relay half and the coordinator half share ONE
//! verified `Arc<RwLock<AuthorizedSet>>` install gate
//! (`store::AgoraState::install`), in lockstep by construction.
//!
//! **Zero-Data-Retention**: received membership/directory state is RAM-only —
//! this crate has NO persistence API. Boot state is the read-only,
//! deployment-authored snapshot file, a SIGHUP-only intake (the service
//! never authors it, never polls it); steady-state freshness rides the
//! coordination channels (publish, push-notify, member polls, bidirectional
//! reconciliation). Restart ⇒ deny-all until the deploy channel re-feeds.
//!
//! Since byzantion/5.4 (ADR 0020) the coordinator serving half is the
//! SHARED `proxenos_mesh::coord_server` implementation — composed here by
//! the standalone binary AND by the daemon supervisor (`serve_coordinator`,
//! the embedded coordinator). The RELAY half stays here permanently
//! (minimal blast radius: the public box runs a component with no
//! credentials, no sandboxes, no capability engine). Coordinator-only mode
//! (`[relay]` absent, `[coordinator]` present) is the formalized LAN-only
//! membership-distribution answer.
//!
//! EMPTY under default features — everything is behind the `mesh` feature
//! (the proxenos-mesh idiom), so the default `--workspace` gate grows no
//! iroh/iroh-relay dependency.
// (Crate docs are unconditional while every item is mesh-gated: keep item
// mentions plain backticks, never intra-doc links — the default-gate `cargo
// doc -D warnings` documents the EMPTY crate and a link would break it.)

#[cfg(feature = "mesh")]
pub mod access;
#[cfg(feature = "mesh")]
pub mod boot;
#[cfg(feature = "mesh")]
pub mod config;
#[cfg(feature = "mesh")]
pub mod coord;
#[cfg(feature = "mesh")]
pub mod relay;
#[cfg(feature = "mesh")]
pub mod store;

#[cfg(feature = "mesh")]
pub use access::MeshAccessControl;
#[cfg(feature = "mesh")]
pub use config::Config;
#[cfg(feature = "mesh")]
pub use store::{AgoraState, FetchOutcome, IngestSource, InstallOutcome};

#[cfg(feature = "mesh")]
mod run_loop {
    use std::sync::{Arc, RwLock};
    use std::time::Duration;

    use proxenos_mesh::COORD_ALPN;
    use proxenos_mesh_cert::{AuthorizedSet, VerifierPolicy};
    use tokio_util::sync::CancellationToken;

    use crate::access::MeshAccessControl;
    use crate::config::Config;
    use crate::store::{AgoraState, IngestSource, InstallOutcome};

    /// Bring agora up from a parsed config and serve until ctrl-c.
    ///
    /// Startup is the hard verification gate: the pinned root key and a
    /// VERIFYING boot snapshot are required before anything binds (never an
    /// open relay/coordinator; there is no installed state to fall back on
    /// yet). The run loop: SIGHUP re-reads the boot file through the ONE
    /// install gate; every install sweeps both halves; the periodic tick
    /// ALWAYS re-sweeps (the race-closing property — the byzantion/1.1
    /// relay lesson).
    pub async fn run(config: Config) -> anyhow::Result<()> {
        let policy = config.policy();
        if policy == VerifierPolicy::AllowDevSoftware {
            tracing::warn!(
                "agora verifier policy is allow-dev-software: software-custody issuer \
                 chains are accepted (a dev/evidence posture, never production)"
            );
        }
        let root_pub = std::fs::read(&config.root_pub)
            .map_err(|e| anyhow::anyhow!("read root_pub {}: {e}", config.root_pub.display()))?;

        // The ONE shared set both halves gate on, fed only by the ONE
        // install gate in `state`.
        let shared = Arc::new(RwLock::new(AuthorizedSet::default()));
        let state = Arc::new(AgoraState::new(root_pub, policy, shared.clone()));

        // Boot intake (deploy channel): must verify AND install, or refuse
        // to start.
        let boot_bytes = std::fs::read(&config.boot_snapshot).map_err(|e| {
            anyhow::anyhow!("read boot snapshot {}: {e}", config.boot_snapshot.display())
        })?;
        match state.install(&boot_bytes, IngestSource::Boot) {
            InstallOutcome::Installed { epoch, members, .. } => {
                if members == 0 {
                    // Safe (admits nobody) but almost certainly misconfigured
                    // — or a Production policy over a software-provenance
                    // boot file. Say so.
                    tracing::warn!(
                        boot_snapshot = %config.boot_snapshot.display(),
                        "boot snapshot yields ZERO authorized endpoints — every connection will be refused"
                    );
                }
                tracing::info!(members, epoch, policy = ?policy, "membership boot state loaded");
            }
            InstallOutcome::Invalid { reason } => anyhow::bail!(
                "boot snapshot {} failed verification: {reason}",
                config.boot_snapshot.display()
            ),
            other => anyhow::bail!(
                "boot snapshot {} did not install cleanly: {other:?}",
                config.boot_snapshot.display()
            ),
        }

        if config.relay.is_none() && config.coordinator.is_none() {
            anyhow::bail!("config enables no role: add a [relay] and/or [coordinator] section");
        }

        // The relay half.
        let gate = Arc::new(MeshAccessControl::new(
            shared.clone(),
            config.events_jsonl.clone(),
        ));
        let mut server = match &config.relay {
            Some(section) => {
                let server = crate::relay::spawn(section, gate.clone()).await?;
                tracing::info!(
                    http = ?server.http_addr(),
                    https = ?server.https_addr(),
                    "agora relay up; access control ON from first accept"
                );
                Some(server)
            }
            None => None,
        };
        let relay_service = server.as_ref().map(|s| {
            s.relay_service()
                .expect("relay service was configured")
                .clone()
        });

        // The coordinator half.
        let shutdown = CancellationToken::new();
        let sweep_interval = Duration::from_secs(config.sweep_secs.max(1));
        let mut coord_task = None;
        if let Some(section) = &config.coordinator {
            let key = proxenos_mesh::load_transport_key(&section.transport_key)?;
            let endpoint_id = key.endpoint_id();
            let transport = Arc::new(
                proxenos_mesh::endpoint::bind_endpoint(
                    &key,
                    vec![COORD_ALPN.to_vec()],
                    &section.relay_urls,
                    shared.clone(),
                    false,
                    section.lan_discovery.unwrap_or(true),
                )
                .await?,
            );
            tracing::info!(
                endpoint_id = %hex(&endpoint_id),
                epoch = state.epoch(),
                policy = ?policy,
                "agora coordinator up (proxenos/coord/1, ordinary-member admission)"
            );
            coord_task = Some(tokio::spawn(crate::coord::serve(
                state.clone(),
                transport,
                shutdown.child_token(),
            )));
        }

        #[cfg(unix)]
        let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;
        let mut epoch_rx = state.subscribe();
        let _ = *epoch_rx.borrow_and_update();
        let mut tick = tokio::time::interval(sweep_interval);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            #[cfg(unix)]
            let hup = hangup.recv();
            #[cfg(not(unix))]
            let hup = std::future::pending::<Option<()>>();
            tokio::select! {
                biased;
                _ = tokio::signal::ctrl_c() => break,
                res = async { server.as_mut().expect("guarded by is_some").join().await },
                    if server.is_some() =>
                {
                    tracing::error!(?res, "relay server task ended");
                    break;
                }
                _ = hup => {
                    // The deploy channel: re-read the read-only boot file
                    // through the ONE install gate. Byte-identical re-reads
                    // are the idempotent AlreadyCurrent arm; failures keep
                    // the installed state (fail closed).
                    match std::fs::read(&config.boot_snapshot) {
                        Ok(bytes) => {
                            // Installed/refused outcomes are logged by the
                            // gate; only the idempotent arm needs a voice.
                            if let InstallOutcome::AlreadyCurrent { epoch } =
                                state.install(&bytes, IngestSource::Boot)
                            {
                                tracing::info!(epoch, "SIGHUP: boot snapshot already current");
                            }
                        }
                        Err(e) => tracing::warn!(
                            error = %e,
                            "boot snapshot re-read failed; keeping installed state"
                        ),
                    }
                }
                res = epoch_rx.changed() => {
                    if res.is_err() { break; }
                    let _ = *epoch_rx.borrow_and_update();
                    // Relay lockstep: sweep immediately on every install
                    // (each coord connection's serve task closes/notifies
                    // on the same watch signal — byzantion/5.4).
                    if let Some(service) = &relay_service {
                        let swept = gate.sweep(service.clients());
                        if swept.iter().any(|(_, found)| *found) {
                            tracing::info!(?swept, "install sweep disconnected revoked-live connection(s)");
                        }
                    }
                }
                _ = tick.tick() => {
                    // Periodic re-sweep against the installed set — every
                    // tick, never only on change (the admit-vs-register race).
                    if let Some(service) = &relay_service {
                        let swept = gate.sweep(service.clients());
                        if swept.iter().any(|(_, found)| *found) {
                            tracing::info!(?swept, "periodic re-sweep disconnected revoked-live connection(s)");
                        }
                    }
                }
            }
        }

        shutdown.cancel();
        if let Some(task) = coord_task {
            let _ = task.await;
        }
        if let Some(server) = server.take() {
            server.shutdown().await?;
        }
        Ok(())
    }

    fn hex(bytes: &[u8; 32]) -> String {
        use std::fmt::Write as _;
        bytes.iter().fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    }
}

#[cfg(feature = "mesh")]
pub use run_loop::run;
