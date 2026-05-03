//! Command-line argument parsing for `solenoid-daemon`.

use clap::Parser;
use std::path::PathBuf;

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
    }

    #[test]
    fn parse_rejects_unknown_flag() {
        let result = Args::try_parse_from(["solenoid-daemon", "--nope"]);
        assert!(result.is_err());
    }
}
