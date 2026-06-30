// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! `proxenos-hcs-helper` — the narrow privileged HCS-lifecycle helper binary.
//!
//! Slice B ships the console entrypoint (run elevated; serves the scoped helper
//! pipe until Ctrl-C). Slice D wraps the same [`proxenos_hcs_helper::run_helper`]
//! run-loop in a Windows SCM `ServiceMain` + install tooling, where the privileged
//! service account replaces the console's elevated token.

#[cfg(windows)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use clap::Parser;
    use tokio_util::sync::CancellationToken;

    /// The narrow privileged HCS-lifecycle helper (console mode).
    #[derive(Parser, Debug)]
    #[command(version, about = "Proxenos HCS-lifecycle helper (privileged)")]
    struct Args {
        /// The named pipe to serve (default: `\\.\pipe\proxenos-hcs-helper`).
        #[arg(long)]
        pipe: Option<String>,
        /// The per-user daemon's SID — the only non-system principal permitted to
        /// connect (the helper pipe's scoped ACL). Required.
        #[arg(long)]
        allow_sid: String,
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args = Args::parse();
    let pipe = args
        .pipe
        .map(std::ffi::OsString::from)
        .unwrap_or_else(proxenos_ipc::default_helper_pipe_name);

    let shutdown = CancellationToken::new();
    let trigger = shutdown.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::info!("Ctrl-C received; shutting down helper");
            trigger.cancel();
        }
    });

    proxenos_hcs_helper::run_helper(pipe, &args.allow_sid, shutdown).await
}

#[cfg(not(windows))]
fn main() {
    eprintln!("proxenos-hcs-helper is Windows-only");
    std::process::exit(1);
}
