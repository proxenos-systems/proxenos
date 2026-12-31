// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-hcs-helper` — the narrow privileged HCS-lifecycle helper binary.
//!
//! Slice B shipped the console entrypoint (run elevated; serve the scoped helper
//! pipe until Ctrl-C). Slice D (this) adds the Windows SCM service mode + install
//! tooling, so the helper can run as an auto-start privileged service instead of
//! an interactive elevated console. The CLI is now subcommand-based:
//!
//! - `console --allow-sid <sid> [--pipe <p>]` — slice-B behavior: serve in the
//!   foreground until Ctrl-C (handy for dev / elevated shells).
//! - `run-service [--allow-sid <sid>] [--pipe <p>]` — entered by the SCM (the
//!   installed service's ImagePath); connects to the service control manager and
//!   serves under the service account. Not meant to be run by hand.
//! - `install-service --allow-sid <sid> [--account <acct>] [--pipe <p>]` — copy
//!   this exe to `Program Files\Proxenos` and register the copy as an auto-start
//!   service (needs elevation). It refuses if that folder is already there, if
//!   another account can change this exe, its folder or a folder above it, or if
//!   anybody, the caller's own account included, could change the new folder
//!   without administrator rights. To update: `uninstall-service`, delete the
//!   folder by hand, then this again from the new build.
//! - `uninstall-service` — stop + remove the service (needs elevation); the copy
//!   stays.
//! - `install-daemon-task [--proxd <path>]` / `uninstall-daemon-task` — register /
//!   remove the per-user daemon (`proxd`) logon scheduled task (LIMITED run level).
//!
//! All modes reuse [`proxenos_hcs_helper::run_helper`] for the actual accept loop;
//! the service plumbing lives in [`proxenos_hcs_helper::service`].

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use clap::{Parser, Subcommand};

    /// The narrow privileged HCS-lifecycle helper.
    #[derive(Parser, Debug)]
    #[command(version, about = "Proxenos HCS-lifecycle helper (privileged)")]
    struct Cli {
        #[command(subcommand)]
        command: Command,
    }

    #[derive(Subcommand, Debug)]
    enum Command {
        /// Run in the foreground (elevated console): serve the helper pipe until
        /// Ctrl-C. This is slice B's original behavior.
        Console {
            /// The named pipe to serve (default: `\\.\pipe\proxenos-hcs-helper`).
            #[arg(long)]
            pipe: Option<String>,
            /// The per-user daemon's SID — the only non-system principal permitted
            /// to connect (the helper pipe's scoped ACL). Required.
            #[arg(long)]
            allow_sid: String,
        },
        /// Internal: entered by the Windows SCM via the installed service's
        /// ImagePath. Connects to the service control manager and serves the pipe
        /// under the service account. Not meant to be run by hand.
        RunService {
            /// The named pipe to serve (default: `\\.\pipe\proxenos-hcs-helper`).
            #[arg(long)]
            pipe: Option<String>,
            /// The per-user daemon's SID — the helper pipe's scoped ACL principal.
            #[arg(long)]
            allow_sid: String,
        },
        /// Install the helper as an auto-start Windows service (needs elevation).
        /// Refused if another account can change this exe, its folder or a folder
        /// above it, if a link leads to it, or if it is on a share. Also refused if
        /// anybody, your own account included, could change the new folder without
        /// administrator rights: use the Command Prompt or PowerShell, not Git Bash,
        /// MSYS2 or Cygwin.
        InstallService {
            /// The per-user daemon's SID — baked into the service ImagePath as the
            /// pipe's scoped ACL principal. Required.
            #[arg(long)]
            allow_sid: String,
            /// The service account. Default `LocalSystem`; M12.5 narrows the
            /// privilege floor empirically (see `service::install_service`).
            #[arg(long, default_value = "LocalSystem")]
            account: String,
            /// Override the served pipe name (default: the well-known helper pipe).
            #[arg(long)]
            pipe: Option<String>,
        },
        /// Stop and remove the helper Windows service (needs elevation).
        UninstallService,
        /// Register the per-user daemon (`proxd`) as a logon scheduled task at the
        /// LIMITED (medium-integrity) run level.
        InstallDaemonTask {
            /// Path to `proxd`; defaults to a sibling `proxd.exe` next to this exe.
            /// The installed copy in Program Files has none beside it, so from
            /// there this is needed. Refused if another account can change that
            /// file, its folder or a folder above it, if a link leads to it, or if
            /// it is on a share.
            #[arg(long)]
            proxd: Option<String>,
        },
        /// Remove the per-user daemon logon scheduled task.
        UninstallDaemonTask,
    }

    // First: every mode runs as an administrator or LocalSystem, or may (owed
    // release-readiness/t9/156).
    proxenos_ipc::load_dlls_from_system_dir_only()
        .context("limit DLL loading to the Windows system folder")?;

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Command::Console { pipe, allow_sid } => run_console(resolve_pipe(pipe), allow_sid),
        Command::RunService { pipe, allow_sid } => {
            proxenos_hcs_helper::service::run_as_service(resolve_pipe(pipe), allow_sid)
        }
        Command::InstallService {
            allow_sid,
            account,
            pipe,
        } => proxenos_hcs_helper::service::install_service(&allow_sid, &account, pipe.as_deref()),
        Command::UninstallService => proxenos_hcs_helper::service::uninstall_service(),
        Command::InstallDaemonTask { proxd } => {
            proxenos_hcs_helper::service::install_daemon_task(proxd.as_deref())
        }
        Command::UninstallDaemonTask => proxenos_hcs_helper::service::uninstall_daemon_task(),
    }
}

/// Resolve the `--pipe` override to the well-known helper pipe default.
#[cfg(windows)]
fn resolve_pipe(pipe: Option<String>) -> std::ffi::OsString {
    pipe.map(std::ffi::OsString::from)
        .unwrap_or_else(proxenos_ipc::default_helper_pipe_name)
}

/// Console mode (slice B): build a tokio runtime, wire Ctrl-C to a cancellation
/// token, and run the shared accept loop until cancelled. Separate from the SCM
/// `run-service` path, which builds its own runtime inside `service_main`.
#[cfg(windows)]
fn run_console(pipe: std::ffi::OsString, allow_sid: String) -> anyhow::Result<()> {
    use tokio_util::sync::CancellationToken;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let shutdown = CancellationToken::new();
        let trigger = shutdown.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                tracing::info!("Ctrl-C received; shutting down helper");
                trigger.cancel();
            }
        });
        proxenos_hcs_helper::run_helper(pipe, &allow_sid, shutdown).await
    })
}

#[cfg(not(windows))]
fn main() {
    eprintln!("proxenos-hcs-helper is Windows-only");
    std::process::exit(1);
}
