// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-agora` — the base-coordinator binary (a thin shell over the
//! library's `run`; see the crate docs for the component's contract).

use std::path::PathBuf;

use tracing_subscriber::util::SubscriberInitExt as _;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let rust_log = std::env::var("RUST_LOG").ok();
    // `try_init` rather than `set_global_default`: it also bridges `log`
    // records, as the `fmt().init()` this replaced did.
    proxenos_agora::logging::subscriber(rust_log.as_deref(), std::io::stdout).try_init()?;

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
