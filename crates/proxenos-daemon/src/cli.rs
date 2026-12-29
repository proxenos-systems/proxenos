// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Command-line argument parsing for `proxd`.

use clap::{CommandFactory as _, Parser, Subcommand, ValueEnum};
use serde::Deserialize;
use std::io::Write as _;
use std::path::PathBuf;

/// Storage backend for credential secret material.
///
/// `Deserialize` (lowercase: `keyring` | `memory`) lets this also be set
/// from the `<state_dir>/config.toml` launch-defaults file (v1.0/8.6);
/// see [`crate::config`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendChoice {
    /// OS keychain (macOS Keychain, Linux/WSL Secret Service via D-Bus).
    /// Production default.
    Keyring,
    /// In-process map. Test-only — secrets do not persist across daemon
    /// restarts. Available only when the daemon is built with the
    /// `proxenos-credentials/test-memory-backend` feature; otherwise
    /// the daemon refuses to start with this choice.
    Memory,
}

/// What the command line and the environment say. Where clap answers itself
/// (the help, the version, an error), that answer and the exit. It repeats
/// values, and one that would show a key of the local model port is left out.
pub fn matches_or_exit() -> clap::ArgMatches {
    let parsed = Args::command().try_get_matches();
    parsed.unwrap_or_else(|answer| {
        if proxenos_ipc::shows_a_key(&answer.to_string()) {
            let _ = writeln!(std::io::stderr(), "error: {}", crate::http_key::LEFT_OUT);
            std::process::exit(2);
        }
        answer.exit()
    })
}

/// `proxd` command-line arguments.
///
/// Launch settings (`http_listen`, `pool_probe_interval_secs`,
/// `route_policy`, `log_level`, `backend`) also read from a
/// `<state_dir>/config.toml` file (v1.0/8.6) with precedence
/// **flag ▸ env ▸ file ▸ default** — see [`crate::config`]. The bundled
/// launchd helper uses the file so its signed plist can run a bare
/// `proxd`.
#[derive(Debug, Parser)]
#[command(
    name = "proxd",
    version,
    about = "Proxenos daemon — local IPC entry point"
)]
pub struct Args {
    /// State directory. Defaults to `proxenos_store::default_state_dir()`
    /// (XDG on Linux, `Library/Application Support` on macOS).
    #[arg(long, global = true)]
    pub state_dir: Option<PathBuf>,

    /// A join-ceremony step instead of running the daemon. None starts the
    /// daemon or opens its store.
    #[command(subcommand)]
    pub command: Option<Command>,

    /// `tracing_subscriber::EnvFilter` directive — e.g. `info`,
    /// `proxenos_kernel=debug,info`. Falls back to `info` if the value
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

    /// Logical node name (a DNS label). Pinned to `<state_dir>/node-name`
    /// on first run; thereafter the pin file is authoritative and a
    /// differing value here is a startup error. Defaults to the sanitized
    /// OS hostname, or `local`.
    #[arg(long, env = "PROXENOS_NODE_NAME")]
    pub node_name: Option<String>,

    /// Seconds between pool-registry probe passes (the v1.0/phase-2 reconcile).
    /// The first pass runs immediately at startup. `0` is treated as `1`.
    #[arg(long, env = "PROXENOS_POOL_PROBE_INTERVAL", default_value_t = 30)]
    pub pool_probe_interval_secs: u64,

    /// The daemon's default routing preset (v1.0/phase-6) — the fallback the
    /// engine uses when neither a `route_dry_run` request nor the resolved
    /// alias names one. One of the policy-preset discriminants:
    /// `prefer_local` (default), `prefer_fastest`, `prefer_cheapest`,
    /// `prefer_largest_model`. An unrecognized value is a startup error.
    #[arg(long, env = "PROXENOS_ROUTE_POLICY", default_value = "prefer_local")]
    pub route_policy: String,

    /// Enable the inference-endpoint host listener on this address (v1.0/phase-7).
    /// Default: **off** (unset). **Loopback-only** — a non-loopback address is a
    /// startup error; the endpoint never listens off-box in v1.0 (no TLS, no
    /// remote exposure). Format `IP:port`, e.g. `127.0.0.1:8645`. The per-sandbox
    /// inference channel (v1.0/7.4) is unaffected either way.
    #[arg(long, env = "PROXENOS_HTTP_LISTEN")]
    pub http_listen: Option<String>,

    /// Whether the host listener asks every caller for the key in
    /// `<state_dir>/http-listen.key` (`proxd http-key` shows it). Default:
    /// `true`. With `false`, every account on this machine can use it.
    #[arg(
        long,
        env = "PROXENOS_HTTP_LISTEN_REQUIRE_KEY",
        hide_env_values = true,
        value_name = "true|false",
        value_parser = TrueOrFalse
    )]
    pub http_listen_require_key: Option<bool>,

    /// Operator's upstream SSH-agent socket. Falls back to config.toml, then
    /// this daemon's SSH_AUTH_SOCK. Applied at startup; never mounted directly
    /// into a sandbox.
    #[arg(long, env = "PROXENOS_SSH_AGENT_SOCKET")]
    pub ssh_agent_socket: Option<PathBuf>,

    /// The mesh seat this daemon's HOST-side ssh-agent door forwards to
    /// (gortyn/4.4, P4-48) — a canonical device uuid. Falls back to
    /// config.toml. Unset means no door at all, and a leftover socket from an
    /// earlier run is removed at startup.
    #[arg(long, env = "PROXENOS_SSH_AGENT_FORWARD_SEAT")]
    pub ssh_agent_forward_seat: Option<String>,

    /// Keep the daemon's log in this file instead of writing it to stdout. At
    /// most 25 MiB, and 25 MiB of older lines beside it in `<FILE>.1`; the
    /// error that last stopped the daemon, or kept this file from opening, is
    /// beside them in `<name>.last-error.log`. A longer file that is already
    /// there is moved aside whole. On Windows, not inside a state directory
    /// that does not exist yet or is still empty: proxd would then refuse that
    /// directory and not start. The macOS app's LaunchAgent sets it. Not a
    /// config.toml key: the log must be known before that file is read.
    #[arg(long, env = "PROXENOS_LOG_FILE", value_name = "FILE")]
    pub log_file: Option<PathBuf>,
}

/// `true` or `false`, as `bool`'s own parser, but a refusal does not repeat the
/// value: a key pasted here by mistake must not reach a terminal or a log.
#[derive(Clone)]
struct TrueOrFalse;

impl clap::builder::TypedValueParser for TrueOrFalse {
    type Value = bool;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        _arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<bool, clap::Error> {
        let value = value.to_str().and_then(|text| text.parse().ok());
        value.ok_or_else(|| {
            let text = "--http-listen-require-key / PROXENOS_HTTP_LISTEN_REQUIRE_KEY must be \
                        true or false (the value given is not shown)\n";
            clap::Error::raw(clap::error::ErrorKind::InvalidValue, text).with_cmd(cmd)
        })
    }
}

/// What proxd does instead of running the daemon (`proxd <step>`). The output
/// and flags of the join ceremony's steps (`identity`, `join`, `leave`) are not
/// a scripting contract yet: they may change in any release.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Make this machine's mesh keys if they are absent, and show its
    /// identity for the phone: one line of text, a file, and the eight
    /// key-binding words. Needs no root and no running daemon; the daemon
    /// must be stopped only when something has to be written (a key, or the
    /// identity file). Output and flags may
    /// change; the identity file's `.proxid` extension is PROVISIONAL.
    Identity,
    /// Join the mesh the phone added this machine to: verify the root key and
    /// snapshot from the phone, confirm the root (type the 16 characters the
    /// phone shows), install them, write this mesh's settings to join.toml, and
    /// print the join code. The daemon must be stopped. Output and flags may
    /// change.
    Join {
        /// The files from the phone (the root key and the snapshot, in any
        /// order, or a file holding the join block), or `-` to paste the join
        /// block on standard input.
        #[arg(required = true, value_name = "FILE")]
        inputs: Vec<PathBuf>,
        /// The 16 characters the phone shows under the mesh's root key, for
        /// an unattended join. Without it, the join asks on the terminal.
        #[arg(long, value_name = "CHARACTERS")]
        root_fingerprint: Option<String>,
        /// Only for a relay of your own with its own entitlement service: that
        /// service's address (https://, a host and, if needed, a port). It
        /// receives this mesh's root public key. With --managed-suffix.
        #[arg(long, value_name = "ADDRESS")]
        entitlement_url: Option<String>,
        /// The host name that your own relays' names end in, such as
        /// relay.example.org. With --entitlement-url.
        #[arg(long, value_name = "HOST")]
        managed_suffix: Option<String>,
        /// The host of --entitlement-url once more, for an unattended join.
        /// Without it, the join asks on the terminal.
        #[arg(long, value_name = "HOST")]
        confirm_entitlement_host: Option<String>,
    },
    /// Remove what `proxd join` installed on this machine (the settings file,
    /// the root key, the snapshot and the join's record) and proxd's own copies
    /// of the member list and of the grant set, and nothing else: the keys and
    /// config.toml stay. The daemon must be stopped. Output may change.
    Leave,
    /// Show the key that the local model port (`http_listen`) asks for, alone
    /// on one line. The daemon makes it at its first start with the port on.
    HttpKey(HttpKey),
}

/// `proxd http-key`.
#[derive(Debug, clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct HttpKey {
    /// Show the whole header line instead, `Authorization: Bearer <key>`, for
    /// `curl -H @<(proxd http-key --header)`.
    #[arg(long)]
    pub header: bool,
    #[command(subcommand)]
    pub action: Option<HttpKeyAction>,
}

/// What `proxd http-key` does but show the key.
#[derive(Debug, Subcommand)]
pub enum HttpKeyAction {
    /// Make a new key in place of the old one, or of a file that proxd
    /// refuses. It applies at the daemon's next start.
    Renew,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parse_happy_path() {
        let args = Args::try_parse_from([
            "proxd",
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

    /// `--state-dir` is global: accepted after the subcommand as well as
    /// before it.
    #[test]
    fn parse_identity_with_the_state_dir_after_it() {
        let args = Args::try_parse_from(["proxd", "identity", "--state-dir", "/tmp/j"]).unwrap();
        assert!(matches!(args.command, Some(Command::Identity)));
        assert_eq!(
            args.state_dir.as_deref(),
            Some(std::path::Path::new("/tmp/j"))
        );
        let args = Args::try_parse_from(["proxd", "--state-dir", "/tmp/j", "identity"]).unwrap();
        assert!(matches!(args.command, Some(Command::Identity)));
        assert!(Args::try_parse_from(["proxd"]).unwrap().command.is_none());
    }

    /// `join` takes files or `-`, at least one; `--root-fingerprint` is
    /// optional; `leave` takes nothing.
    #[test]
    fn parse_join_and_leave() {
        let args = Args::try_parse_from(["proxd", "join", "a", "-", "--root-fingerprint", "ab12"])
            .unwrap();
        let Some(Command::Join {
            inputs,
            root_fingerprint,
            entitlement_url,
            managed_suffix,
            confirm_entitlement_host,
        }) = args.command
        else {
            panic!("not a join");
        };
        assert_eq!(inputs, vec![PathBuf::from("a"), PathBuf::from("-")]);
        assert_eq!(root_fingerprint.as_deref(), Some("ab12"));
        let own = (entitlement_url, managed_suffix, confirm_entitlement_host);
        assert_eq!(own, (None, None, None));
        assert!(Args::try_parse_from(["proxd", "join"]).is_err(), "no input");
        let args = Args::try_parse_from(["proxd", "leave", "--state-dir", "/tmp/j"]).unwrap();
        assert!(matches!(args.command, Some(Command::Leave)));
        assert!(Args::try_parse_from(["proxd", "leave", "x"]).is_err());
    }

    #[test]
    fn parse_defaults() {
        let args = Args::try_parse_from(["proxd"]).unwrap();
        assert!(args.state_dir.is_none());
        assert_eq!(args.log_level, "info");
        assert!(!args.fast_start);
        assert_eq!(args.backend, BackendChoice::Keyring);
    }

    #[test]
    fn parse_backend_memory() {
        let args = Args::try_parse_from(["proxd", "--backend", "memory"]).unwrap();
        assert_eq!(args.backend, BackendChoice::Memory);
    }

    #[test]
    fn parse_node_name() {
        let args = Args::try_parse_from(["proxd", "--node-name", "node-7"]).unwrap();
        assert_eq!(args.node_name.as_deref(), Some("node-7"));
    }

    #[test]
    fn parse_pool_probe_interval() {
        let args = Args::try_parse_from(["proxd", "--pool-probe-interval-secs", "5"]).unwrap();
        assert_eq!(args.pool_probe_interval_secs, 5);
        // Default.
        let dflt = Args::try_parse_from(["proxd"]).unwrap();
        assert_eq!(dflt.pool_probe_interval_secs, 30);
    }

    #[test]
    fn parse_rejects_unknown_flag() {
        let result = Args::try_parse_from(["proxd", "--nope"]);
        assert!(result.is_err());
    }

    /// The switch takes `true` and `false` only, and never repeats what else
    /// it was given.
    #[test]
    fn parse_http_listen_require_key() {
        let parse = |value: &str| {
            Args::try_parse_from(["proxd", "--http-listen-require-key", value])
                .map(|args| args.http_listen_require_key)
        };
        let absent = Args::try_parse_from(["proxd"]).unwrap();
        assert_eq!(absent.http_listen_require_key, None);
        assert_eq!(parse("true").unwrap(), Some(true));
        assert_eq!(parse("false").unwrap(), Some(false));
        for wrong in ["pxk_0123", "", "off", "0", "False", " false"] {
            let error = parse(wrong).unwrap_err().to_string();
            assert!(error.contains("must be true or false"), "{error}");
            assert!(!error.contains("pxk_"), "{error}");
        }
    }

    #[test]
    fn parse_http_key() {
        let parse = |args: &[&str]| {
            let args = ["proxd", "http-key"].iter().chain(args);
            Args::try_parse_from(args).map(|args| match args.command {
                Some(Command::HttpKey(key)) => (key.header, key.action.is_some()),
                other => panic!("{other:?}"),
            })
        };
        assert_eq!(parse(&[]).unwrap(), (false, false));
        assert_eq!(parse(&["--header"]).unwrap(), (true, false));
        assert_eq!(parse(&["renew"]).unwrap(), (false, true));
        assert_eq!(
            parse(&["renew", "--state-dir", "/s"]).unwrap(),
            (false, true)
        );
        assert!(parse(&["--header", "renew"]).is_err());
        assert!(parse(&["show"]).is_err());
    }

    #[test]
    fn parse_http_listen() {
        // Default: off.
        let dflt = Args::try_parse_from(["proxd"]).unwrap();
        assert!(dflt.http_listen.is_none());
        // Set via flag.
        let args = Args::try_parse_from(["proxd", "--http-listen", "127.0.0.1:8645"]).unwrap();
        assert_eq!(args.http_listen.as_deref(), Some("127.0.0.1:8645"));
    }
}
