// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `proxenos-ssh` — the OpenSSH `ProxyCommand` / `KnownHostsCommand`
//! client for the Proxenos fleet-SSH bridge (gortyn/2.2 P2-10).
//!
//! Three subcommands, one per hook: `dial <host>` (the ProxyCommand: dial
//! one seat through the local proxd and relay ssh's OWN transport bytes
//! over stdio — proxd never terminates SSH), `known-hosts <host>` (the
//! KnownHostsCommand: the seat's pinned host keys), and `enable` (write
//! the `~/.ssh/config.d/proxenos` include and make sure `~/.ssh/config`
//! reaches it). No `unsafe`, no raw mode, no signal handling: ssh owns
//! the terminal.
//!
//! Exit codes: `0` · `255` for anything ssh should read as "the proxy
//! failed" (a refused or failed dial, an unreachable daemon) · `2` for
//! clap usage · `1` for a refused `enable`. Every failure but a clap usage
//! error is ONE stderr line prefixed `proxenos-ssh:` (after `dial`'s
//! stale-include warning, if any) — ssh inherits the ProxyCommand's stderr,
//! so that line is what the operator reads (future/0096).

mod cli;
mod dial;
mod enable;
mod host_token;

use anyhow::Context as _;
use clap::Parser as _;
use proxenos_ipc::Connection;

/// Not `#[tokio::main]` itself: that builds the runtime before `main`'s first line.
fn main() {
    // First: before anything loads a DLL by its name (owed release-readiness/t9/168).
    #[cfg(windows)]
    if let Err(e) = proxenos_ipc::load_dlls_from_system_dir_only()
        .context("limit DLL loading to the Windows system folder")
    {
        eprintln!("proxenos-ssh: {}", render_chain(&e));
        std::process::exit(dial::EXIT_FAILURE);
    }
    run_and_exit();
}

#[tokio::main(flavor = "current_thread")]
async fn run_and_exit() {
    let args = cli::Args::parse();
    let code = match run(args).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("proxenos-ssh: {}", render_chain(&e));
            dial::EXIT_FAILURE
        }
    };
    std::process::exit(code);
}

/// `{e:#}` minus the echo: `IpcError`'s Display already embeds its
/// source, and the alternate form would print that cause a second time.
/// A cause whose text its parent already contains is skipped.
fn render_chain(e: &anyhow::Error) -> String {
    let mut out = String::new();
    let mut parent: Option<String> = None;
    for cause in e.chain() {
        let text = cause.to_string();
        if parent.as_deref().is_some_and(|p| p.contains(&text)) {
            continue;
        }
        if !out.is_empty() {
            out.push_str(": ");
        }
        out.push_str(&text);
        parent = Some(text);
    }
    out
}

async fn run(args: cli::Args) -> anyhow::Result<i32> {
    match &args.command {
        cli::Command::Enable {
            force,
            identity_agent,
        } => Ok(run_enable(&args, *force, *identity_agent)),
        cli::Command::Dial { host } => {
            // An include an earlier proxenos-ssh wrote stays on disk until
            // `enable` runs again, and `dial` runs on every new connection:
            // say so here, with the command to run. Best effort — never a
            // failure, never an exit-code change — and `known-hosts` stays
            // silent, or ssh would print it twice. The include's frozen
            // `IdentityAgent` door is held against the door this daemon's
            // socket path derives now, one line per cause.
            #[cfg(unix)]
            let door = resolve_socket_path(&args)
                .ok()
                .and_then(|socket| proxenos_ipc::agent_door_socket_path(&socket));
            #[cfg(windows)]
            let door: Option<std::path::PathBuf> = None;
            if let Ok(dir) = enable::ssh_dir() {
                let include = enable::include_path(&dir);
                let stale = enable::stale_include_warning(
                    &include,
                    enable::client_exe().ok().as_deref(),
                    door.as_deref(),
                    cfg!(windows),
                );
                let moved = enable::moved_door_warning(&include, door.as_deref());
                for warning in stale.into_iter().chain(moved) {
                    eprintln!("{warning}");
                }
            }
            // Both refusals are a failed dial (255).
            let uuid = host_token::parse_host_token(host)?;
            let (endpoint, connect) = connector(&args)?;
            dial::dial(&endpoint, connect, &uuid).await
        }
        cli::Command::KnownHosts { host } => {
            let uuid = match host_token::parse_host_token(host) {
                Ok(uuid) => uuid,
                // LOUD (255), never "not ours", for every token that is not a
                // plain hostname (`HostRefusal::NotPlain`): it names no seat,
                // and failing ends the connection. Under an operator's broader
                // Match, such a name of theirs gets 255 too — by decision.
                Err(refusal @ host_token::HostRefusal::NotPlain(_)) => return Err(refusal.into()),
                Err(host_token::HostRefusal::NotOurs(why)) => {
                    // OpenSSH may ask for names this hook does not own (a
                    // broader Match, or `%I` pre-KEX forms). A non-zero
                    // exit TERMINATES the connection, so "not ours" is an
                    // honest empty answer, not a failure.
                    eprintln!(
                        "proxenos-ssh: known-hosts: no pins from proxenos for {host:?}: {why}"
                    );
                    return Ok(dial::EXIT_OK);
                }
            };
            // An unreachable daemon is deliberately LOUD (255): a silent
            // empty answer would let ssh fall back to its own policy and
            // degrade the pin to trust-on-first-use.
            let (endpoint, connect) = connector(&args)?;
            dial::known_hosts(&endpoint, connect, &uuid).await
        }
    }
}

/// `enable` never connects: it is filesystem work on `~/.ssh` — plus, under
/// `--identity-agent`, a read of the daemon's discovery file and an `lstat`
/// each of the host agent door's socket and of its directory (on Windows, a
/// listing of the pipe namespace for the door's pipe: never an open). The
/// daemon globals it was invoked with are written into the hooks, so the hooks
/// discover the daemon `enable` was pointed at (a selfhost seat).
fn run_enable(args: &cli::Args, force: bool, identity_agent: bool) -> i32 {
    let flags = enable::DaemonFlags {
        state_dir: args.state_dir.clone(),
        socket: args.socket.clone(),
        pipe: args.pipe.clone(),
    };
    // Every `--identity-agent` refusal comes BEFORE `enable` touches `~/.ssh`.
    let door = if identity_agent {
        match identity_agent_door(args) {
            Ok(door) => Some(door),
            Err(e) => {
                eprintln!("proxenos-ssh: enable: {}", render_chain(&e));
                return 1;
            }
        }
    } else {
        None
    };
    let written = enable::ssh_dir()
        .and_then(|dir| enable::client_exe().map(|exe| (dir, exe)))
        .and_then(|(dir, exe)| enable::enable(&dir, &exe, &flags, door.as_deref(), force));
    match written {
        Ok(written) => {
            for w in written {
                println!("{w}");
            }
            if let Some(door) = &door {
                eprintln!("{}", enable::identity_agent_notice(door, cfg!(windows)));
            }
            dial::EXIT_OK
        }
        Err(e) => {
            eprintln!("proxenos-ssh: enable: {}", render_chain(&e));
            1
        }
    }
}

// Socket discovery is the test-client's: `--socket` ▸ `--state-dir` ▸
// `default_state_dir()`, then `<state_dir>/socket-path` (Unix); `--pipe` ▸
// `default_pipe_name()` (Windows). The endpoint is resolved HERE, before the
// door starts its pre-switch budget, so the timeout refusal can name it; the
// connect itself is the returned closure, which the door invokes INSIDE the
// budget. Residual: the blocking `read_to_string` of `socket-path` runs on
// the current-thread runtime and could not be preempted by a tokio timeout
// wherever it sat — instantaneous on a real filesystem; a hung mount is out
// of scope.
#[cfg(unix)]
fn resolve_socket_path(args: &cli::Args) -> anyhow::Result<std::path::PathBuf> {
    match &args.socket {
        Some(p) => Ok(p.clone()),
        None => {
            let state_dir = match &args.state_dir {
                Some(p) => p.clone(),
                None => proxenos_store::default_state_dir().context("resolve the state dir")?,
            };
            let discovery = state_dir.join("socket-path");
            let raw = std::fs::read_to_string(&discovery).with_context(|| {
                format!(
                    "read {} (is proxd running with this state dir?)",
                    discovery.display()
                )
            })?;
            Ok(std::path::PathBuf::from(raw.trim()))
        }
    }
}

/// The door `enable --identity-agent` writes, or why it refuses: on Unix the
/// IPC socket's sibling, held to the daemon's own standard; on Windows
/// (gortyn/8.3) the `-agent` twin of the daemon's pipe — `--pipe`, else the
/// default — checked by name, written in the measured form.
fn identity_agent_door(args: &cli::Args) -> anyhow::Result<std::path::PathBuf> {
    #[cfg(unix)]
    {
        enable::identity_agent_door(&resolve_socket_path(args)?)
    }
    #[cfg(windows)]
    {
        enable::identity_agent_door_pipe(std::path::Path::new(&resolve_pipe_name(args)?))
    }
}

#[cfg(unix)]
fn connector(
    args: &cli::Args,
) -> anyhow::Result<(String, impl AsyncFnOnce() -> anyhow::Result<Connection>)> {
    let socket_path = resolve_socket_path(args)?;
    let endpoint = socket_path.display().to_string();
    let connect = async move || {
        Connection::connect(&socket_path)
            .await
            .with_context(|| format!("connect to proxd at {}", socket_path.display()))
    };
    Ok((endpoint, connect))
}

/// The daemon's pipe: `--pipe`, else `default_pipe_name()` — the one
/// resolution `connector` and `enable --identity-agent`'s door both read.
/// `--pipe` is read by `enable::pipe_from_flag` (gortyn/phase-8 code security
/// review, W38): the hooks carry it as `//./pipe/<name>`, mapped back to the
/// pipe here, and a value that is not a local pipe path, or names one
/// Win32's open rewrites, refuses, so a drive path or a pipe outside `pipe\`
/// is never opened as the daemon.
#[cfg(windows)]
fn resolve_pipe_name(args: &cli::Args) -> anyhow::Result<String> {
    match &args.pipe {
        Some(value) => enable::pipe_from_flag(value).with_context(|| {
            format!(
                "--pipe {value:?} is not a local pipe path whose name Windows opens as \
                 written (`\\\\.\\pipe\\<name>`, or `//./pipe/<name>` as the hooks write it; \
                 no `/` in the name, no trailing dot or space); refusing to open it as proxd's \
                 pipe. If it came from ~/.ssh/config.d/proxenos, regenerate it with `proxenos-ssh \
                 enable --force` and the pipe's own name"
            )
        }),
        None => Ok(proxenos_ipc::default_pipe_name()
            .to_string_lossy()
            .into_owned()),
    }
}

#[cfg(windows)]
fn connector(
    args: &cli::Args,
) -> anyhow::Result<(String, impl AsyncFnOnce() -> anyhow::Result<Connection>)> {
    let pipe_name = resolve_pipe_name(args)?;
    let endpoint = pipe_name.clone();
    let connect = async move || {
        Connection::connect_pipe(&pipe_name)
            .await
            .with_context(|| format!("connect to proxd pipe {pipe_name}"))
    };
    Ok((endpoint, connect))
}
