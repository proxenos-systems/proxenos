// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-agora` — the base-coordinator binary (a thin shell over the
//! library's `run`; see the crate docs for the component's contract).

use std::path::PathBuf;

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
            eprintln!("usage: proxenos-agora --config <agora.toml>");
            std::process::exit(2);
        }
    };
    let config = proxenos_agora::Config::load(&config_path)?;
    proxenos_agora::run(config).await
}
