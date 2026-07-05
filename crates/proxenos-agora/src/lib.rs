// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! **agora** — the Proxenos base coordinator (byzantion/2.1, ADR 0010): the
//! embedded mesh relay, membership distribution over the frozen
//! `SignedSnapshot` format, and the advisory NodeAddr directory, ONE
//! component with roles config-toggled.
//!
//! Distribution + naming, NEVER enforcement and NEVER a signer: agora holds
//! no root key and no device keys (only its own transport key), verifies
//! ingest against its pinned anchor as hygiene — consumers ALWAYS re-verify
//! against their own pinned root under their own explicit policy (H9). The
//! relay half and the coordinator half share ONE verified
//! `Arc<RwLock<AuthorizedSet>>` install gate, in lockstep by construction.
//!
//! **Zero-Data-Retention**: received membership/directory state is RAM-only —
//! this crate has NO persistence API. Boot state is the read-only,
//! deployment-authored snapshot file (re-read on SIGHUP; the service never
//! authors it); the operational event stream's destination is
//! deployment-configurable. Restart ⇒ deny-all until re-fed by the deploy
//! channel.
//!
//! Library-first: the `proxenos-agora` binary is a thin shell over the
//! library's `run` entry point, so a proxd-embedded coordinator host stays
//! possible later (recorded trigger: demonstrated prosumer demand).
// (Crate docs are unconditional while every item is mesh-gated: keep item
// mentions plain backticks, never intra-doc links — the default-gate `cargo
// doc -D warnings` documents the EMPTY crate and a link would break it.)
//!
//! EMPTY under default features — everything is behind the `mesh` feature
//! (the proxenos-mesh idiom), so the default `--workspace` gate grows no
//! iroh/iroh-relay dependency.

#[cfg(feature = "mesh")]
pub mod access;
#[cfg(feature = "mesh")]
pub mod boot;
#[cfg(feature = "mesh")]
pub mod config;
#[cfg(feature = "mesh")]
pub mod relay;

#[cfg(feature = "mesh")]
pub use access::{MeshAccessControl, SweepOutcome};
#[cfg(feature = "mesh")]
pub use config::Config;

#[cfg(feature = "mesh")]
mod run_loop {
    use std::sync::{Arc, RwLock};
    use std::time::Duration;

    use proxenos_mesh_cert::VerifierPolicy;

    use crate::access::MeshAccessControl;
    use crate::config::Config;

    /// Bring agora up from a parsed config and serve until ctrl-c.
    ///
    /// Startup is the hard verification gate: the pinned root key and a
    /// VERIFYING boot snapshot are required before anything binds (never an
    /// open relay; there is no installed set to fall back on yet). The run
    /// loop: SIGHUP re-reads the boot file through the install-iff-greater
    /// door; the periodic tick ALWAYS re-sweeps (the race-closing property —
    /// the byzantion/1.1 relay lesson).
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
        let (initial, mut last_boot_bytes) =
            crate::boot::load_boot_set(&root_pub, &config.boot_snapshot, policy)?;
        if initial.is_empty() {
            // Safe (admits nobody) but almost certainly misconfigured — or a
            // Production policy over a software-provenance boot file. Say so.
            tracing::warn!(
                boot_snapshot = %config.boot_snapshot.display(),
                "boot snapshot yields ZERO authorized endpoints — every connection will be refused"
            );
        }
        tracing::info!(
            members = initial.len(),
            epoch = initial.epoch(),
            policy = ?policy,
            "membership boot state loaded"
        );

        // The ONE shared set both halves gate on (the coordinator half joins
        // it when proxenos/coord/1 lands).
        let shared = Arc::new(RwLock::new(initial));
        let gate = Arc::new(MeshAccessControl::new(
            shared.clone(),
            config.events_jsonl.clone(),
        ));

        let Some(relay_section) = &config.relay else {
            anyhow::bail!("config enables no role: add a [relay] section");
        };
        let mut server = crate::relay::spawn(relay_section, gate.clone()).await?;
        tracing::info!(
            http = ?server.http_addr(),
            https = ?server.https_addr(),
            "agora relay up; access control ON from first accept"
        );
        let service = server
            .relay_service()
            .expect("relay service was configured")
            .clone();

        #[cfg(unix)]
        let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;
        let mut tick = tokio::time::interval(Duration::from_secs(config.sweep_secs.max(1)));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            #[cfg(unix)]
            let hup = hangup.recv();
            #[cfg(not(unix))]
            let hup = std::future::pending::<Option<()>>();
            tokio::select! {
                biased;
                _ = tokio::signal::ctrl_c() => break,
                res = server.join() => {
                    tracing::error!(?res, "relay server task ended");
                    break;
                }
                _ = hup => {
                    // The deploy channel: re-read the read-only boot file.
                    // Unchanged bytes are a no-op (an operator SIGHUP with the
                    // same file must not log a rollback refusal); a changed
                    // file goes through verify + the install-iff-greater door,
                    // which itself sweeps. Errors keep the installed set.
                    match std::fs::read(&config.boot_snapshot) {
                        Ok(bytes) if bytes != last_boot_bytes => {
                            last_boot_bytes = bytes;
                            match crate::boot::verify_snapshot_bytes(
                                &root_pub,
                                &last_boot_bytes,
                                policy,
                            ) {
                                Ok(candidate) => {
                                    let outcome =
                                        gate.install_and_sweep(candidate, service.clients());
                                    tracing::info!(?outcome, "boot snapshot re-read applied");
                                }
                                Err(e) => tracing::warn!(
                                    error = %e,
                                    "boot snapshot rejected; keeping installed set"
                                ),
                            }
                        }
                        Ok(_) => tracing::info!("SIGHUP: boot snapshot unchanged"),
                        Err(e) => tracing::warn!(
                            error = %e,
                            "boot snapshot re-read failed; keeping installed set"
                        ),
                    }
                }
                _ = tick.tick() => {
                    // Periodic re-sweep against the installed set — runs every
                    // tick, never only on change (the admit-vs-register race).
                    let swept = gate.sweep(service.clients());
                    if swept.iter().any(|(_, found)| *found) {
                        tracing::info!(
                            ?swept,
                            "periodic re-sweep disconnected revoked-live connection(s)"
                        );
                    }
                }
            }
        }

        server.shutdown().await?;
        Ok(())
    }
}

#[cfg(feature = "mesh")]
pub use run_loop::run;
