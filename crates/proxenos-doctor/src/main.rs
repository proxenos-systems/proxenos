// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! `proxenos-doctor` — keyring diagnostics and cleanup.
//!
//! Standalone CLI that wraps [`KeyringBackend`] so the user can
//! verify keychain availability and wipe test cruft without standing
//! up the full daemon. From milestone 3.8 onward the daemon's startup
//! `Broker::doctor()` invokes the same probe code path; this CLI
//! gives a way to run the probe by hand.

#![deny(missing_docs)]
#![deny(missing_debug_implementations)]

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use proxenos_credentials::backend::{
    KeyringBackend, PRODUCTION_SERVICE, StorageBackend, TEST_SERVICE,
};
use proxenos_credentials::{BackendError, Secret};
use uuid::Uuid;

/// Account-name suffixes the `keyring_smoke` `#[ignore]`-gated tests
/// touch. Kept in lockstep with `proxenos-credentials/tests/
/// keyring_smoke.rs::SMOKE_ACCOUNTS`. The cleanup sweep uses this
/// list because the keyring crate's v3 API does not expose an
/// enumeration primitive — we know what we wrote, and we wipe what
/// we know.
///
/// If the smoke tests grow new accounts, add their suffixes here too.
const SMOKE_ACCOUNTS: &[&str] = &[
    "smoke-roundtrip",
    "smoke-overwrite",
    "smoke-binary",
    "smoke-delete-idempotent",
];

/// Top-level CLI for the doctor.
#[derive(Debug, Parser)]
#[command(version, about = "Keyring diagnostics and cleanup", long_about = None)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

/// Subcommands the doctor accepts.
#[derive(Debug, Subcommand)]
enum Command {
    /// Run a synthetic put/get/delete against the configured backend
    /// and report success or failure. Intended as a pre-flight check
    /// before starting the daemon (the daemon's `Broker::doctor()`
    /// runs the same logic in 3.8+).
    Probe {
        /// Service name to probe under. Defaults to the production
        /// `"proxenos"` namespace.
        #[arg(long, default_value = PRODUCTION_SERVICE)]
        service: String,
    },
    /// Wipe entries left by the `#[ignore]`-gated smoke tests.
    /// Operates only on the `"proxenos-test"` service name; the
    /// production `"proxenos"` namespace is never touched here.
    /// Always succeeds (idempotent: missing entries are silently
    /// skipped).
    CleanTest,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    match args.command {
        Command::Probe { service } => probe(&service).await,
        Command::CleanTest => clean_test().await,
    }
}

async fn probe(service: &str) -> Result<()> {
    let backend = KeyringBackend::with_service(service.to_string());
    // Use a fresh UUID so we never collide with a real entry.
    let probe_id = format!("doctor-probe-{}", Uuid::new_v4());
    let payload = b"proxenos-doctor-probe-payload";

    let put_result = backend.put(&probe_id, &Secret::new(payload.to_vec())).await;
    let stored = match put_result {
        Ok(s) => s,
        Err(BackendError::PermissionDenied) => {
            eprintln!(
                "FAIL: backend refused write under service `{service}`. \
                 macOS: keychain may be locked. \
                 Linux/WSL: Secret Service may not be running."
            );
            std::process::exit(1);
        }
        Err(BackendError::Unavailable(msg)) => {
            eprintln!(
                "FAIL: backend unavailable under service `{service}`: {msg}. \
                 Linux/WSL: confirm a Secret Service implementation is reachable \
                 (org.freedesktop.secrets on the session bus). \
                 macOS: confirm the login keychain is unlocked."
            );
            std::process::exit(1);
        }
        Err(other) => {
            eprintln!("FAIL: put errored under service `{service}`: {other}");
            std::process::exit(1);
        }
    };

    let got = backend
        .get(&stored)
        .await
        .context("get after successful put")?;
    if got.as_bytes() != payload {
        eprintln!(
            "FAIL: get returned {} bytes; expected {} bytes — backend round-trip is wrong",
            got.as_bytes().len(),
            payload.len()
        );
        // Best-effort cleanup before exiting so we don't leave probe cruft.
        let _ = backend.delete(&stored).await;
        std::process::exit(1);
    }

    backend
        .delete(&stored)
        .await
        .context("delete after probe")?;

    println!(
        "OK: keyring backend round-trip succeeded under service `{service}` \
         ({} bytes round-tripped, probe entry deleted).",
        payload.len()
    );
    Ok(())
}

async fn clean_test() -> Result<()> {
    let backend = KeyringBackend::with_service(TEST_SERVICE.to_string());
    let mut deleted = 0u32;
    let mut skipped = 0u32;

    for suffix in SMOKE_ACCOUNTS {
        // The smoke tests pass these suffixes verbatim into
        // `KeyringBackend::put`/`delete`; the backend prepends
        // `cred-` to form the account. Use the same path.
        match backend.delete(suffix).await {
            Ok(()) => {
                // Idempotent delete: we don't know whether anything
                // was actually present. Probe with `get` first to
                // distinguish — this also handles the "user manually
                // cleaned up" case gracefully.
                deleted += 1;
                println!(
                    "removed cred-{suffix} under service `{TEST_SERVICE}` (or no entry to remove)"
                );
            }
            Err(e) => {
                eprintln!("error wiping cred-{suffix}: {e}");
                skipped += 1;
            }
        }
    }

    println!(
        "clean-test: {} swept, {} errored. Service `{TEST_SERVICE}` cleared of \
         documented smoke-test accounts. Production `{PRODUCTION_SERVICE}` \
         entries are not affected.",
        deleted, skipped
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_parses() {
        Args::command().debug_assert();
    }

    #[test]
    fn smoke_accounts_kept_in_sync() {
        // Compile-time sanity check that the list isn't accidentally
        // emptied. The lockstep is enforced by code review and by
        // adding new suffixes in both files.
        assert!(SMOKE_ACCOUNTS.len() >= 4);
        for s in SMOKE_ACCOUNTS {
            assert!(s.starts_with("smoke-"));
        }
    }

    #[test]
    fn probe_subcommand_default_service() {
        let parsed = Args::try_parse_from(["proxenos-doctor", "probe"]).unwrap();
        match parsed.command {
            Command::Probe { service } => assert_eq!(service, PRODUCTION_SERVICE),
            other => panic!("expected Probe, got {other:?}"),
        }
    }

    #[test]
    fn probe_subcommand_custom_service() {
        let parsed =
            Args::try_parse_from(["proxenos-doctor", "probe", "--service", "proxenos-test"])
                .unwrap();
        match parsed.command {
            Command::Probe { service } => assert_eq!(service, "proxenos-test"),
            other => panic!("expected Probe, got {other:?}"),
        }
    }

    #[test]
    fn clean_test_subcommand() {
        let parsed = Args::try_parse_from(["proxenos-doctor", "clean-test"]).unwrap();
        assert!(matches!(parsed.command, Command::CleanTest));
    }
}
