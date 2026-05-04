//! CLI parser for `solenoid-test-client`.

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "solenoid-test-client",
    version,
    about = "Manual / scripted client for the Solenoid daemon"
)]
pub struct Args {
    /// State directory used to discover the socket path
    /// (reads `<state_dir>/socket-path`). Defaults to
    /// `solenoid_store::default_state_dir()`.
    #[arg(long)]
    pub state_dir: Option<PathBuf>,

    /// Override the socket path directly, skipping discovery.
    #[arg(long, conflicts_with = "state_dir")]
    pub socket: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Open a session and print the `OpenSessionResponse` as JSON.
    OpenSession,
    /// Open a session, call `GetIdentity`, print the response, then close.
    GetIdentity,
    /// Open a session, query the audit log, print the entries, then close.
    QueryAudit {
        /// Return entries with `sequence > since`.
        #[arg(long, default_value_t = 0)]
        since: u64,
        /// Cap the number of entries returned (server also caps at 10_000).
        #[arg(long, default_value_t = 100)]
        limit: u32,
        /// Filter by `event_kind`. Empty string means no filter.
        #[arg(long, default_value = "")]
        kind: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_session() {
        let args = Args::try_parse_from(["solenoid-test-client", "open-session"]).unwrap();
        assert!(matches!(args.command, Command::OpenSession));
        assert!(args.state_dir.is_none());
        assert!(args.socket.is_none());
    }

    #[test]
    fn parses_query_audit_with_filters() {
        let args = Args::try_parse_from([
            "solenoid-test-client",
            "query-audit",
            "--since",
            "5",
            "--limit",
            "10",
            "--kind",
            "session.opened",
        ])
        .unwrap();
        match args.command {
            Command::QueryAudit { since, limit, kind } => {
                assert_eq!(since, 5);
                assert_eq!(limit, 10);
                assert_eq!(kind, "session.opened");
            }
            other => panic!("expected QueryAudit, got {other:?}"),
        }
    }

    #[test]
    fn query_audit_defaults() {
        let args = Args::try_parse_from(["solenoid-test-client", "query-audit"]).unwrap();
        match args.command {
            Command::QueryAudit { since, limit, kind } => {
                assert_eq!(since, 0);
                assert_eq!(limit, 100);
                assert_eq!(kind, "");
            }
            other => panic!("expected QueryAudit, got {other:?}"),
        }
    }

    #[test]
    fn state_dir_and_socket_conflict() {
        let err = Args::try_parse_from([
            "solenoid-test-client",
            "--state-dir",
            "/x",
            "--socket",
            "/y",
            "open-session",
        ])
        .unwrap_err();
        assert!(
            err.kind() == clap::error::ErrorKind::ArgumentConflict,
            "expected ArgumentConflict, got {:?}",
            err.kind()
        );
    }

    #[test]
    fn rejects_unknown_subcommand() {
        let err = Args::try_parse_from(["solenoid-test-client", "frobnicate"]).unwrap_err();
        assert!(
            matches!(
                err.kind(),
                clap::error::ErrorKind::InvalidSubcommand | clap::error::ErrorKind::UnknownArgument
            ),
            "expected InvalidSubcommand or UnknownArgument, got {:?}",
            err.kind()
        );
    }
}
