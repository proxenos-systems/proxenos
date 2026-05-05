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
    /// Capability operations (list / get / issue / attenuate / revoke).
    #[command(subcommand)]
    Cap(CapCommand),
    /// Credential operations (enroll / list / get / rotate / revoke).
    #[command(subcommand)]
    Cred(CredCommand),
    /// Credential-handle operations (issue / revoke).
    #[command(subcommand)]
    Handle(HandleCommand),
}

#[derive(Debug, Subcommand)]
pub enum CapCommand {
    /// List capabilities visible to the calling session.
    List {
        /// Listing scope: "session" | "user" | "task:UUID".
        #[arg(long, default_value = "session")]
        scope: String,
    },
    /// Fetch a single capability by id.
    Get { capability_id: String },
    /// Issue a new capability. The grant payload is the base64-encoded
    /// prost CapabilityGrantProto bytes.
    Issue {
        /// Base64 of the prost-encoded `CapabilityGrantProto`.
        #[arg(long)]
        grant_base64: String,
        /// Binding: "session" | "user" | "task:UUID".
        #[arg(long, default_value = "session")]
        binding: String,
        /// Optional RFC 3339 expiry; empty means no expiry.
        #[arg(long, default_value = "")]
        expires_at: String,
        /// Human-readable label stored alongside the row.
        #[arg(long)]
        label: String,
    },
    /// Attenuate an existing capability into a strictly weaker child.
    Attenuate {
        /// Parent capability id.
        parent_id: String,
        /// Base64 of the prost-encoded child `CapabilityGrantProto`.
        #[arg(long)]
        grant_base64: String,
        /// Child binding.
        #[arg(long, default_value = "session")]
        binding: String,
        /// Optional RFC 3339 expiry; empty means no expiry.
        #[arg(long, default_value = "")]
        expires_at: String,
        /// Human-readable label.
        #[arg(long)]
        label: String,
    },
    /// Revoke a capability and cascade through `parent_id`.
    Revoke {
        capability_id: String,
        /// Reason recorded on the row + emitted in the audit payload.
        #[arg(long, default_value = "client_requested")]
        reason: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum CredCommand {
    /// Enroll a new credential. Reads the secret from stdin via
    /// rpassword (terminal password prompt) — never as a CLI
    /// argument. The captured `String` is wrapped in
    /// `Zeroizing<String>` immediately at use-site.
    Enroll {
        /// Provider tag, free-form ("github", "gitlab", "npm", ...).
        #[arg(long)]
        provider: String,
        /// Credential kind discriminant. One of: api_key |
        /// oauth_token | ssh_private_key | username_password |
        /// generic.
        #[arg(long)]
        kind: String,
        /// Human-readable label, unique per (owner, provider).
        #[arg(long)]
        label: String,
        /// Provider-specific scope strings; pass repeatedly for
        /// multiple scopes.
        #[arg(long)]
        scope: Vec<String>,
        /// Optional RFC 3339 expiry; empty means no expiry.
        #[arg(long, default_value = "")]
        expires_at: String,
        /// CapabilityId of the `CredentialManage` cap authorizing
        /// this enrollment.
        #[arg(long)]
        manage_cap: String,
    },
    /// List active credentials owned by the calling session's user.
    List,
    /// Fetch a single credential's metadata by id.
    Get { credential_id: String },
    /// Rotate the secret for an existing credential. Prompts for
    /// the new secret on stdin via rpassword.
    Rotate {
        credential_id: String,
        /// CapabilityId of the `CredentialManage` cap.
        #[arg(long)]
        manage_cap: String,
    },
    /// Revoke a credential.
    Revoke {
        credential_id: String,
        #[arg(long, default_value = "client_requested")]
        reason: String,
        /// CapabilityId of the `CredentialManage` cap.
        #[arg(long)]
        manage_cap: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum HandleCommand {
    /// Issue a new credential handle.
    Issue {
        /// Credential the handle authorizes use of.
        #[arg(long)]
        credential: String,
        /// Optional task UUID this handle is bound to. Empty =
        /// session-bound.
        #[arg(long, default_value = "")]
        task: String,
        /// Allowed operation strings (operation_str discriminants).
        /// Pass repeatedly for multiple operations.
        #[arg(long)]
        operation: Vec<String>,
        /// TTL in seconds.
        #[arg(long, default_value_t = 3600)]
        ttl_seconds: u64,
        /// Optional cap on number of uses; 0 = unlimited.
        #[arg(long, default_value_t = 0)]
        use_limit: u32,
        /// CapabilityId of the `CredentialUse` cap.
        #[arg(long)]
        use_cap: String,
    },
    /// Revoke a credential handle.
    Revoke {
        handle_id: String,
        #[arg(long, default_value = "client_requested")]
        reason: String,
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
    fn parses_cap_list_default_scope() {
        let args = Args::try_parse_from(["solenoid-test-client", "cap", "list"]).unwrap();
        match args.command {
            Command::Cap(CapCommand::List { scope }) => assert_eq!(scope, "session"),
            other => panic!("expected Cap List, got {other:?}"),
        }
    }

    #[test]
    fn parses_cap_revoke_with_reason() {
        let args = Args::try_parse_from([
            "solenoid-test-client",
            "cap",
            "revoke",
            "00000000-0000-0000-0000-000000000001",
            "--reason",
            "rotated",
        ])
        .unwrap();
        match args.command {
            Command::Cap(CapCommand::Revoke {
                capability_id,
                reason,
            }) => {
                assert_eq!(capability_id, "00000000-0000-0000-0000-000000000001");
                assert_eq!(reason, "rotated");
            }
            other => panic!("expected Cap Revoke, got {other:?}"),
        }
    }

    #[test]
    fn parses_cred_enroll() {
        let args = Args::try_parse_from([
            "solenoid-test-client",
            "cred",
            "enroll",
            "--provider",
            "github",
            "--kind",
            "api_key",
            "--label",
            "personal",
            "--scope",
            "repo",
            "--scope",
            "read:user",
            "--manage-cap",
            "00000000-0000-0000-0000-000000000001",
        ])
        .unwrap();
        match args.command {
            Command::Cred(CredCommand::Enroll {
                provider,
                kind,
                label,
                scope,
                manage_cap,
                expires_at,
            }) => {
                assert_eq!(provider, "github");
                assert_eq!(kind, "api_key");
                assert_eq!(label, "personal");
                assert_eq!(scope, vec!["repo".to_string(), "read:user".to_string()]);
                assert_eq!(manage_cap, "00000000-0000-0000-0000-000000000001");
                assert_eq!(expires_at, "");
            }
            other => panic!("expected Cred Enroll, got {other:?}"),
        }
    }

    #[test]
    fn parses_handle_issue() {
        let args = Args::try_parse_from([
            "solenoid-test-client",
            "handle",
            "issue",
            "--credential",
            "00000000-0000-0000-0000-000000000001",
            "--operation",
            "http_auth_bearer",
            "--ttl-seconds",
            "60",
            "--use-limit",
            "5",
            "--use-cap",
            "00000000-0000-0000-0000-000000000002",
        ])
        .unwrap();
        match args.command {
            Command::Handle(HandleCommand::Issue {
                credential,
                task,
                operation,
                ttl_seconds,
                use_limit,
                use_cap,
            }) => {
                assert_eq!(credential, "00000000-0000-0000-0000-000000000001");
                assert_eq!(task, "");
                assert_eq!(operation, vec!["http_auth_bearer".to_string()]);
                assert_eq!(ttl_seconds, 60);
                assert_eq!(use_limit, 5);
                assert_eq!(use_cap, "00000000-0000-0000-0000-000000000002");
            }
            other => panic!("expected Handle Issue, got {other:?}"),
        }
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
