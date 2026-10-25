// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! CLI parser for `proxenos-ssh`. The globals are `global = true` because
//! the generated include invokes `proxenos-ssh [globals] dial %h` — an
//! operator who points a second config at a second daemon writes the
//! socket flag before OR after the subcommand.

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "proxenos-ssh",
    version,
    about = "OpenSSH ProxyCommand / KnownHostsCommand client for the Proxenos fleet-SSH bridge"
)]
pub struct Args {
    /// State directory used to discover the daemon socket (reads
    /// `<state_dir>/socket-path`). Defaults to
    /// `proxenos_store::default_state_dir()`.
    #[arg(long, global = true)]
    pub state_dir: Option<PathBuf>,

    /// Connect to this socket path directly, skipping discovery (Unix).
    #[arg(long, global = true, conflicts_with = "state_dir")]
    pub socket: Option<PathBuf>,

    /// Windows: the daemon named-pipe name. Defaults to
    /// `proxenos_ipc::default_pipe_name()` (`\\.\pipe\proxenos`). A local
    /// pipe path, or the `//./pipe/<name>` spelling the hooks `enable` writes
    /// carry; anything else is refused. Ignored on Unix.
    #[arg(long, global = true)]
    pub pipe: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// ProxyCommand: dial one seat through the local proxd and relay ssh's
    /// own transport bytes over stdin/stdout until the target closes.
    Dial {
        /// The `%h` token: `<device-uuid>.mesh` or a bare device uuid. A
        /// token that is not a plain hostname refuses (exit 255).
        host: String,
    },
    /// KnownHostsCommand: print the seat's pinned host keys as invocation-local
    /// wildcard known_hosts lines.
    #[command(name = "known-hosts")]
    KnownHosts {
        /// The `%h` token: `<device-uuid>.mesh` or a bare uuid. The direct CLI
        /// also accepts `%H`'s `[host]:port` form. A token that is not a
        /// plain hostname refuses (exit 255).
        host: String,
    },
    /// Write `~/.ssh/config.d/proxenos` and make sure `~/.ssh/config`
    /// includes it globally; its final-pass match sees aliases declared later.
    Enable {
        /// Overwrite an existing `config.d/proxenos` whose content differs.
        /// Never touches `config` beyond the Include line.
        #[arg(long)]
        force: bool,
        /// Also write a LIVE `IdentityAgent` line pointing OpenSSH at this
        /// seat's host agent door, for hosts named `*.mesh`: your own
        /// ssh-agent no longer serves those hosts, and only the keys the
        /// key-holding seat's grant covers are offered. Refuses unless the
        /// door exists (proxd running with `ssh_agent_forward_seat` set): a
        /// socket beside proxd's IPC socket, or on Windows the `-agent` twin
        /// of proxd's pipe, checked by name and never opened. `enable` cannot
        /// check that the door is ARMED. Switching an existing include between
        /// the two variants needs `--force`.
        #[arg(long)]
        identity_agent: bool,
    },
}
