//! Command-line argument parsing for `solenoid-daemon`.

use clap::{Parser, ValueEnum};
use std::path::PathBuf;

/// Storage backend for credential secret material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BackendChoice {
    /// OS keychain (macOS Keychain, Linux/WSL Secret Service via D-Bus).
    /// Production default.
    Keyring,
    /// In-process map. Test-only — secrets do not persist across daemon
    /// restarts. Available only when the daemon is built with the
    /// `solenoid-credentials/test-memory-backend` feature; otherwise
    /// the daemon refuses to start with this choice.
    Memory,
}

#[derive(Debug, Parser)]
#[command(
    name = "solenoid-daemon",
    version,
    about = "Solenoid daemon — local IPC entry point"
)]
pub struct Args {
    /// State directory. Defaults to `solenoid_store::default_state_dir()`
    /// (XDG on Linux, `Library/Application Support` on macOS).
    #[arg(long)]
    pub state_dir: Option<PathBuf>,

    /// `tracing_subscriber::EnvFilter` directive — e.g. `info`,
    /// `solenoid_kernel=debug,info`. Falls back to `info` if the value
    /// fails to parse as a filter directive.
    #[arg(long, default_value = "info")]
    pub log_level: String,

    /// Verify only the last 1000 audit entries on startup instead of
    /// the full chain. Cuts boot time on large logs at the cost of
    /// weaker tamper detection at startup.
    #[arg(long)]
    pub fast_start: bool,

    /// Credential storage backend. Production: `keyring`. Tests:
    /// `memory` (requires the `test-memory-backend` feature).
    #[arg(long, value_enum, default_value_t = BackendChoice::Keyring)]
    pub backend: BackendChoice,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parse_happy_path() {
        let args = Args::try_parse_from([
            "solenoid-daemon",
            "--state-dir",
            "/tmp/sol",
            "--log-level",
            "debug",
            "--fast-start",
        ])
        .unwrap();
        assert_eq!(
            args.state_dir.as_deref(),
            Some(std::path::Path::new("/tmp/sol"))
        );
        assert_eq!(args.log_level, "debug");
        assert!(args.fast_start);
    }

    #[test]
    fn parse_defaults() {
        let args = Args::try_parse_from(["solenoid-daemon"]).unwrap();
        assert!(args.state_dir.is_none());
        assert_eq!(args.log_level, "info");
        assert!(!args.fast_start);
        assert_eq!(args.backend, BackendChoice::Keyring);
    }

    #[test]
    fn parse_backend_memory() {
        let args = Args::try_parse_from(["solenoid-daemon", "--backend", "memory"]).unwrap();
        assert_eq!(args.backend, BackendChoice::Memory);
    }

    #[test]
    fn parse_rejects_unknown_flag() {
        let result = Args::try_parse_from(["solenoid-daemon", "--nope"]);
        assert!(result.is_err());
    }
}
