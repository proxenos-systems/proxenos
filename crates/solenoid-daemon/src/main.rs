//! Solenoid daemon binary.
//!
//! Boots the store, audit log, and identity store; binds the IPC
//! listener; and drives the per-connection accept loop. SIGINT or
//! SIGTERM trigger a graceful shutdown: cancel the per-task
//! cancellation token, drop the listener (which unlinks the socket
//! and discovery file), drain in-flight handlers (with a 30 s
//! timeout), then close the store pool to flush WAL.

mod cli;

use anyhow::Context;
use clap::Parser;
use solenoid_audit::{AuditLog, SqliteAuditLog};
use solenoid_capabilities::{CapabilityEngine, CapabilityEngineImpl, default_templates};
use solenoid_identity::{IdentityStore, SqliteIdentityStore};
use solenoid_ipc::{Listener, default_socket_path};
use solenoid_kernel::{Kernel, handle_connection};
use solenoid_store::Store;
use std::sync::Arc;
use std::time::Duration;
use tokio::signal::unix::{SignalKind, signal};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[tokio::main(flavor = "multi_thread")]
async fn main() -> anyhow::Result<()> {
    let args = cli::Args::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_new(&args.log_level).unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let state_dir = match args.state_dir {
        Some(p) => p,
        None => solenoid_store::default_state_dir().context("resolve default state dir")?,
    };

    let store = Store::open(&state_dir)
        .await
        .with_context(|| format!("open store at {}", state_dir.display()))?;

    let audit: Arc<dyn AuditLog> = Arc::new(
        SqliteAuditLog::open(store.pool().clone())
            .await
            .context("open audit log")?,
    );
    let chain = audit
        .verify_chain(args.fast_start)
        .await
        .context("verify audit chain on startup")?;
    if !chain.valid {
        anyhow::bail!(
            "audit chain invalid at sequence {:?}",
            chain.first_invalid_sequence
        );
    }
    tracing::info!(
        entries_checked = chain.entries_checked,
        fast_start = args.fast_start,
        "audit chain verified"
    );

    let identity: Arc<dyn IdentityStore> = Arc::new(SqliteIdentityStore::new(
        store.pool().clone(),
        audit.clone(),
    ));

    // Construct the concrete engine first so we can call the inherent
    // seeder (idempotent — re-runs are no-ops); then erase to a trait
    // object for the kernel.
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit.clone());
    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .context("seed default capability templates")?;
    tracing::info!(templates_inserted = inserted, "capability templates seeded");
    let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);

    let kernel = Arc::new(Kernel::new(
        identity,
        audit,
        capabilities,
        env!("CARGO_PKG_VERSION"),
    ));

    let uid = rustix::process::getuid().as_raw();
    let socket_path = default_socket_path(uid);
    let discovery_path = state_dir.join("socket-path");
    let listener = Listener::bind(socket_path, discovery_path)
        .await
        .context("bind IPC listener")?;

    let shutdown = CancellationToken::new();
    let mut tasks: JoinSet<()> = JoinSet::new();

    let mut sigint = signal(SignalKind::interrupt()).context("install SIGINT handler")?;
    let mut sigterm = signal(SignalKind::terminate()).context("install SIGTERM handler")?;

    tracing::info!(
        state_dir = %state_dir.display(),
        socket = %listener.socket_path().display(),
        version = env!("CARGO_PKG_VERSION"),
        "ready"
    );

    loop {
        tokio::select! {
            biased;
            _ = sigint.recv() => {
                tracing::info!("SIGINT received");
                break;
            }
            _ = sigterm.recv() => {
                tracing::info!("SIGTERM received");
                break;
            }
            res = listener.accept() => {
                match res {
                    Ok((peer, conn)) => {
                        let k = kernel.clone();
                        let s = shutdown.clone();
                        tracing::debug!(peer_uid = peer.uid, peer_pid = ?peer.pid, "accepted");
                        tasks.spawn(async move {
                            if let Err(e) = handle_connection(k, conn, s).await {
                                tracing::warn!(error = %e, "connection handler error");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "accept failed; continuing");
                    }
                }
            }
        }
    }

    tracing::info!("shutdown requested");
    shutdown.cancel();
    drop(listener);

    let drained = tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(res) = tasks.join_next().await {
            if let Err(e) = res {
                tracing::warn!(error = %e, "task panicked or was cancelled");
            }
        }
    })
    .await;
    if drained.is_err() {
        tracing::warn!("drain timeout; aborting remaining tasks");
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }

    drop(kernel);
    store.close().await;
    tracing::info!("shutdown complete");
    Ok(())
}
