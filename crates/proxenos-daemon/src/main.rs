// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos daemon binary.
//!
//! Boots the store, audit log, and identity store; binds the IPC
//! listener; and drives the per-connection accept loop. SIGINT or
//! SIGTERM trigger a graceful shutdown: cancel the per-task
//! cancellation token, drop the listener (which unlinks the socket
//! and discovery file), drain in-flight handlers (with a 30 s
//! timeout), then close the store pool to flush WAL; the runtime then
//! waits at most `RUNTIME_SHUTDOWN_BOUND` for its blocking jobs.

// byzantion/3.2: the mesh-ingress halves — the kernel-wrapping StoaHandler
// (the serving gate) + the PeerAuditDialer impl (the outbound seam).
#[cfg(feature = "mesh")]
mod stoa;
// gortyn/phase-6: the runtime-approval factor's daemon half — the `[approval]`
// settings, the enrollment read and the `proxenos-approval` runner.
// Unconditional: the settings validate on every platform (review F12), and the
// non-Mac stub answers "no factor" rather than being structurally absent.
mod approval;
// gortyn/3.2: the SSH-agent doors. Constructed on every Unix host (gortyn/3.3):
// the AVF and Firecracker backends take it from their deps. gortyn/8.1 (P8-6): COMPILED on every
// platform — the upstream client, the one capability site, the row writer and
// the forwarding door's driver; only the Unix listeners and the per-sandbox
// door's ask-driving half are gated inside it. On Windows gortyn/8.2's serve
// site and gortyn/8.3's host pipe door construct it (the broker, the doors and
// the forwarding driver); the HCS SANDBOX tier still has no agent door (it
// refuses the directive typed — the successor phase's).
mod agent;
mod cli;
mod config;
// gortyn/4.2: the `proxenos/ssh-agent/1` key-holding seat. `feature = "mesh"`
// because the whole module — handler, session and tests — speaks
// `proxenos_mesh`'s seam types, which the `--no-default-features` opt-out does
// not link. Every platform since gortyn/8.2 (P8-13): it was Unix-only while a
// Windows seat could not reach its agent (gortyn/phase-4 decision 13); its one
// upstream dial is 8.1's `agent::upstream`, a Unix socket or the OpenSSH
// agent's pipe.
#[cfg(feature = "mesh")]
mod mesh_ssh_agent;
// gortyn/1.1 (ADR 0029): the factor-grant plane's daemon half. Unconditional —
// the plane exists on every seat, mesh or not, and answers honestly on a
// mesh-less one rather than being structurally absent.
mod grants;
mod host_clock;
// future/0179: the key of the local model port, at the start and `proxd http-key`.
mod http_key;
// byzantion/10.5a: the seat's relay-entitlement half — voucher fetch, cache,
// and the dormancy gate. The `MeshEntitlementConfig` TYPE stays unconditional
// in `config` beside its siblings, for the same reason.
#[cfg(feature = "mesh")]
mod entitlement;
#[cfg(feature = "mesh")]
mod fleet;
// byzantion/4.3: the fleet inference data plane's daemon halves — the
// serve-core-wrapping InferenceHandler (the serving gate) + the
// MeshInferenceDialer impl over the supervisor (the outbound divert).
#[cfg(feature = "mesh")]
mod inference;
#[cfg(feature = "mesh")]
mod join;
mod join_file;
// release-readiness t13/215: the writer of the seat's own kept member list.
#[cfg(feature = "mesh")]
mod kept_list;
// future/0102: the judge of another seat's proof, and what this seat says it has.
#[cfg(feature = "mesh")]
mod keryx;
#[cfg(feature = "mesh")]
mod keryx_task;
mod log_file;
// byzantion/1.3: the `[mesh]` table → supervisor-config conversion. Wiring
// only; the supervisor itself lives in proxenos-mesh (behind its `mesh`
// feature). The `MeshFileConfig` TYPES stay unconditional in `config` so a
// mesh-less build parses (and loudly refuses) a mesh-enabled config.
#[cfg(feature = "mesh")]
mod mesh;
mod node;
mod proxy_env;
// gortyn/1.1 (ADR 0029): the fleet-SSH enforcement points. Mesh-gated — the
// `SshHandler` seam lives in proxenos-mesh, which is an optional dep.
#[cfg(feature = "mesh")]
mod ssh;
// future/0284: who holds the loopback port that the bridge connects to.
#[cfg(feature = "mesh")]
#[cfg_attr(
    not(any(test, windows)),
    expect(dead_code, reason = "only Windows has the service to ask")
)]
mod ssh_listener;
// future/0102: when to warn that another machine has not confirmed the list or the set.
#[cfg(feature = "mesh")]
mod seat_warnings;
// release-readiness F3: the startup WARN for a stored wildcard egress row.
mod wildcard_egress;

use anyhow::Context;
use clap::FromArgMatches;
use cli::BackendChoice;
use proxenos_audit::{AuditLog, AuditLogExt as _, SqliteAuditLog};
use proxenos_backends::{
    AnthropicAdapter, BackendAdapter, LlamaCppAdapter, LmStudioAdapter, MlxAdapter,
    OpenAiCompatibleAdapter, VllmAdapter, reconcile_pools,
};
use proxenos_capabilities::{CapabilityEngine, CapabilityEngineImpl, default_templates};
use proxenos_credentials::backend::{KeyringBackend, StorageBackend};
use proxenos_credentials::{BackendError, Broker, BrokerImpl, CredentialResolver};
use proxenos_identity::{IdentityStore, SqliteIdentityStore};
#[cfg(windows)]
use proxenos_ipc::Listener;
#[cfg(unix)]
use proxenos_ipc::{Listener, default_socket_path};
use proxenos_kernel::{Kernel, handle_connection};
use proxenos_pools::{PoolRegistry, SqlitePoolRegistry};
use proxenos_routing::{
    RouteAliasRegistry, RouterState, SqliteRouteAliasRegistry, policy_preset_from_str,
};
use proxenos_store::Store;
use std::sync::Arc;
use std::time::Duration;
#[cfg(unix)]
use tokio::signal::unix::{SignalKind, signal};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

/// The runtime `#[tokio::main(flavor = "multi_thread")]` built, built by hand
/// so that its shutdown is bounded (Astra review A8-04). Every platform.
fn main() -> anyhow::Result<()> {
    // First: before anything loads a DLL by its name (owed release-readiness/t9/168).
    #[cfg(windows)]
    proxenos_ipc::load_dlls_from_system_dir_only()
        .context("limit DLL loading to the Windows system folder")?;
    // Second: `advapi32.dll`, which waits for its first use (`build.rs`), hands a
    // function on to this one. Whether that load obeys the rule above is not known;
    // a DLL that is loaded already is not looked for again. And a missing one is an
    // error here, not in the middle of a run.
    #[cfg(windows)]
    proxenos_ipc::load_system_dll("cryptbase.dll")
        .context("load cryptbase.dll from the Windows system folder")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed building the Runtime");
    let ended = run_then_shut_down(runtime, daemon_main()).map_err(http_key::without_keys);
    ended.inspect_err(log_file::keep_last_error)
}

/// How long the process waits at exit for the runtime's blocking jobs, once
/// [`daemon_main`] has drained and closed the store (Astra review A8-04).
/// It bounds only that post-drain wait: the drain (up to 30 s) and the store
/// close come before it, so it does not bound the exit as a whole.
///
/// Dropping the runtime waits for them FOREVER (tokio's `Runtime`, §Shutdown:
/// "The `Drop` implementation waits forever for this"), and an upstream open
/// or owner read that `agent::upstream::open_checked`'s timer abandoned
/// (gortyn/phase-8 review W52's residual) can stall for as long as the OS
/// call does. One such job would hold proxd after "shutdown complete", so the
/// fail-stop's non-zero exit (W14) and the seat wrapper's restart behind it
/// would never come.
///
/// By the time this applies the drain has run, the store is closed, and the
/// shutdown drops every task still pending, so nothing reads what a blocking
/// job still running returns. Every blocking job `proxenos-daemon`'s own code
/// starts is a read (the agent pipe's open and owner, the pin store, the
/// enrollment, the sheet's `known_hosts`, the grant-set poll, the look at who
/// holds the SSH port), but two: the writes of the kept member list and of the
/// kept grant set. The library
/// crates proxd links run blocking WRITES on the same pool too — the keyring's
/// put and delete, Firecracker's
/// cgroup create, remove and sweep on Linux. Each write is awaited by its
/// caller, so one is still running here only if the drain's 30 s timeout
/// aborted that caller, and it then gets at most this bound.
/// The worst a cut one leaves is an orphaned keychain item (no worse than
/// before: its aborted caller writes no metadata row either), a stray staged
/// notice file, a kept file's temporary file, which the next write
/// replaces, or an empty cgroup that the next start sweeps.
///
/// The bound is the dial's own, [`agent::upstream::UPSTREAM_DIAL_BOUND`]
/// (2.025 s), the deadline W52 set on the blocking job known to stall: an
/// open started at the last instant before the drain still gets its whole
/// budget before it is left behind. It is under launchd's default 5 s exit
/// grace (measured, `docs/prds/gortyn/results/M6.5-real-fleet.md`; pinned by
/// `the_bound_is_under_launchds_default_exit_grace`).
const RUNTIME_SHUTDOWN_BOUND: Duration = agent::upstream::UPSTREAM_DIAL_BOUND;

/// Run `body` to completion on `runtime`, then shut the runtime down waiting
/// at most [`RUNTIME_SHUTDOWN_BOUND`] for its blocking jobs; a job still
/// running then is left to the process's exit. `body`'s output is returned
/// unchanged, so `main`'s exit status is [`daemon_main`]'s: `Ok` exits 0, the
/// fail-stop's `bail!` non-zero. A panic out of `body` stays a panic, and the
/// shutdown is bounded on that path too ([`BoundedShutdown`]).
fn run_then_shut_down<T>(runtime: tokio::runtime::Runtime, body: impl Future<Output = T>) -> T {
    let shutdown = BoundedShutdown(Some(runtime));
    let runtime = shutdown.0.as_ref().expect("held until the guard drops");
    runtime.block_on(body)
}

/// Shuts its runtime down with [`RUNTIME_SHUTDOWN_BOUND`] when dropped: after
/// `block_on` returns, and also while a panic out of `block_on` unwinds, where
/// a plain `Runtime` drop would wait forever on a stuck blocking job — the
/// A8-04 hang again (Astra review A8-04, the local pre-check).
struct BoundedShutdown(Option<tokio::runtime::Runtime>);

impl Drop for BoundedShutdown {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_timeout(RUNTIME_SHUTDOWN_BOUND);
        }
    }
}

/// Run one `proxd <step>` (the join ceremony's machine side, or `http-key`) to
/// completion.
/// `node_name` is the `--node-name` / `PROXENOS_NODE_NAME` override, which
/// `identity` proposes as the daemon's first start would pin it.
#[cfg(feature = "mesh")]
fn run_ceremony_step(
    command: &cli::Command,
    state_dir: &std::path::Path,
    node_name: Option<&str>,
) -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    match command {
        cli::Command::Identity => join::identity(state_dir, node_name, &mut out),
        cli::Command::Join {
            inputs,
            root_fingerprint,
            entitlement_url,
            managed_suffix,
            confirm_entitlement_host,
        } => {
            let inputs: Vec<join::Input<'_>> = inputs
                .iter()
                .map(|path| {
                    if path.as_os_str() == "-" {
                        join::Input::Stdin
                    } else {
                        join::Input::File(path)
                    }
                })
                .collect();
            join::join(
                state_dir,
                &inputs,
                &join::Given {
                    root_fingerprint: root_fingerprint.as_deref(),
                    entitlement_url: entitlement_url.as_deref(),
                    managed_suffix: managed_suffix.as_deref(),
                    confirm_entitlement_host: confirm_entitlement_host.as_deref(),
                },
                &mut join::stdin(),
                &mut join::terminal_prompt,
                &mut out,
            )
        }
        cli::Command::Leave => join::leave(state_dir, &mut out),
        cli::Command::HttpKey(command) => http_key::run(command, state_dir, &mut out),
    }
}

/// A build without the mesh has no join ceremony: refuse the step by name.
#[cfg(not(feature = "mesh"))]
fn run_ceremony_step(
    command: &cli::Command,
    state_dir: &std::path::Path,
    _node_name: Option<&str>,
) -> anyhow::Result<()> {
    // The step as the CLI spells it, never its Debug form.
    let step = match command {
        cli::Command::Identity => "identity",
        cli::Command::Join { .. } => "join",
        cli::Command::Leave => "leave",
        cli::Command::HttpKey(command) => {
            return http_key::run(command, state_dir, &mut std::io::stdout().lock());
        }
    };
    anyhow::bail!("`proxd {step}` needs the mesh, which this build was compiled without")
}

/// The context for a failed [`proxenos_store::EarlyLock::acquire`]: who may
/// hold it, what to do, and the older-daemon caveat (a proxd built before the
/// lock does not take it).
fn busy_or_lock_failure(state_dir: &std::path::Path) -> String {
    // The lock file's own path, so a parent the account cannot write (the
    // one new way a start can fail, rr-join-j2-plan-1) names where it looked.
    let lock = proxenos_store::early_lock_path(state_dir)
        .map(|p| format!(" ({})", p.display()))
        .unwrap_or_default();
    format!(
        "could not take the state directory's lock{lock} for {}: if it is busy, another \
         proxd, `proxd join` or `proxd leave` is using this state directory; stop it first. A \
         proxd built before this lock does not take it: stop such a daemon before running a \
         newer one, a join or a leave, and keep it stopped. If the cause below is a permission \
         error, the account must be able to create that file beside the state directory",
        state_dir.display()
    )
}

/// Why the daemon's socket was not taken (`docs/future/0020`), in words that say
/// what to do. Used by the early look and by the bind.
#[cfg_attr(not(unix), allow(dead_code))]
fn socket_refusal(error: proxenos_ipc::IpcError, state_dir: &std::path::Path) -> anyhow::Error {
    match error {
        proxenos_ipc::IpcError::SocketInUse { path } => anyhow::anyhow!(
            "another program listens on the daemon's socket {}. Most likely it is a Proxenos \
             daemon with another state directory; this one uses {}. This daemon does not start, \
             because the other one would lose its clients. Stop the other one first.",
            path.display(),
            state_dir.display()
        ),
        proxenos_ipc::IpcError::SocketChanged { path } => anyhow::anyhow!(
            "the daemon's socket {} changed while this daemon looked at it, so another daemon \
             is probably starting or stopping there. This daemon does not start. Try again in a \
             moment.",
            path.display()
        ),
        proxenos_ipc::IpcError::NotASocket { path } => anyhow::anyhow!(
            "{} exists and is not a socket, so the daemon cannot listen there. proxd does not \
             delete it. Remove it, then start proxd again.",
            path.display()
        ),
        error => anyhow::Error::new(error).context("bind IPC listener"),
    }
}

async fn daemon_main() -> anyhow::Result<()> {
    // Parse to `ArgMatches` first (not the `Args::parse()` shortcut) so the
    // config layer can see each value's *source* — a flag/env value wins
    // over the file, a clap default does not (v1.0/8.6, `config`).
    let matches = cli::matches_or_exit();
    let args = cli::Args::from_arg_matches(&matches)
        .expect("from_arg_matches after a successful parse cannot fail");

    // Resolve the state dir before anything else: the launch-defaults
    // config file lives at `<state_dir>/config.toml`, so we need the dir
    // before we can read it — and before tracing init, since `log_level`
    // may come from the file (precedence flag ▸ env ▸ file ▸ default).
    let state_dir = match &args.state_dir {
        Some(p) => p.clone(),
        None => proxenos_store::default_state_dir().context("resolve default state dir")?,
    };

    // A join-ceremony step runs INSTEAD of the daemon: it takes its own
    // exclusion (or, for `identity` with nothing to change, and for `http-key`,
    // none) and never
    // reaches the config layer, the store or a listener below.
    if let Some(command) = &args.command {
        return run_ceremony_step(command, &state_dir, args.node_name.as_deref());
    }

    // From here on it is the daemon. With a log file, an error that ends it is
    // kept beside that file: the ones below come before the log is up, and
    // under launchd nobody sees stderr.
    // A path that can't be made absolute (no working directory) is used as it
    // is: the log never stops the daemon.
    let log_path = args
        .log_file
        .as_deref()
        .map(|path| std::path::absolute(path).unwrap_or_else(|_| path.to_owned()));
    if let Some(path) = &log_path {
        log_file::keep_errors(path);
    }

    // The join ceremony's base contract (choice E1; its form "P",
    // rr-join-j2-plan-1): daemon startup, `proxd join` and `proxd leave`
    // share ONE exclusion over the state directory, and startup takes it
    // HERE — before its first config or trust read and before anything in the
    // state directory is created, chmodded or (Windows) adopted. It is held for
    // the daemon's life inside the store (`Store::open_prepared` below), so
    // there is no gap at store open. Busy refuses with nothing changed.
    // Everything after it is as before (rr-join-j2-startorder-1): the
    // config layer and its refusals run under the held lock, and the state
    // directory's preparation stays inside the store open.
    let early_lock = proxenos_store::EarlyLock::acquire(&state_dir)
        .map_err(|e| anyhow::Error::new(e).context(busy_or_lock_failure(&state_dir)))?;

    // future/0020: a daemon with another state directory holds another lock, but
    // its socket has this same path. The look comes before the log is up and
    // before the store opens: launchd or systemd starts a refused daemon again
    // every few seconds, so a refusal here writes its own words only and touches
    // no sandbox. The bind, after both, looks again and decides.
    //
    // The daemon's listen path is computed ONCE, here: the host agent door is its
    // sibling, so the door's early refusal below and the listener's bind much
    // later must name the same path.
    #[cfg(unix)]
    let uid = rustix::process::getuid().as_raw();
    #[cfg(unix)]
    let socket_path = default_socket_path(uid);
    #[cfg(unix)]
    proxenos_ipc::refuse_socket_in_use(&socket_path)
        .await
        .map_err(|error| socket_refusal(error, &state_dir))?;

    // Layer the config file under the parsed flag/env values. A malformed
    // (or unknown-key) file fails startup here, before tracing is up, so
    // the anyhow error surfaces on stderr — fail loud, never silently drop
    // operator config.
    let launch = config::resolve(&matches, &args, config::load(&state_dir)?);
    // The join's own settings file, read here on the same terms.
    let join_file = join_file::load(&state_dir)?;
    // gortyn/8.1 (P8-11): an absolute socket path on Unix, a named pipe on
    // Windows — refused here, before tracing, like the rest of the file layer.
    config::refuse_agent_socket_if_unusable(
        launch.ssh_agent_socket.as_deref(),
        launch.ssh_agent_socket_source,
        cfg!(target_os = "windows"),
    )?;

    let log = tracing_subscriber::fmt().with_env_filter(
        EnvFilter::try_new(&launch.log_level).unwrap_or_else(|_| EnvFilter::new("info")),
    );
    // Opened under the early lock: a second daemon on this state directory
    // never writes to it.
    match log_path.map(|path| log_file::LogFile::open(&path, log_file::LIMIT)) {
        None => log.init(),
        Some(Ok(file)) => log.with_ansi(false).with_writer(Arc::new(file)).init(),
        Some(Err(error)) => {
            // A line that stdout can't take is dropped, as in the file. The
            // default prints that to stderr, and panics if stderr fails too:
            // `keep_errors`'s hook would log that panic, and panic again.
            log.log_internal_errors(false).init();
            let error = anyhow::Error::from(error)
                .context("the log file can't be opened: the log goes to stdout");
            tracing::warn!("{error:#}");
            // Under launchd nobody sees stdout either.
            log_file::keep_last_error(&error);
        }
    }

    // gortyn/4.6 review F-20: a launchd-started proxd inherits a soft
    // RLIMIT_NOFILE of 256, and a serving seat alone may hold 128 upstream
    // agent sockets. Raised here, before the store opens and before any
    // listener binds, so no descriptor-holding subsystem ever runs under 256.
    // Linux raises its own limit beside the Firecracker tier.
    #[cfg(target_os = "macos")]
    raise_nofile_soft_limit_macos();

    // byzantion/1.3: a `[mesh]` table, or the join's settings file under it =
    // mesh on (file-only keys — no flag, no env). A mesh-less
    // (--no-default-features) build refuses either LOUDLY: silently ignoring it
    // would betray operator intent.
    #[cfg(not(feature = "mesh"))]
    {
        config::refuse_mesh_config_if_unbuilt(&launch.mesh)?;
        join_file::refuse_if_unbuilt(&state_dir, join_file.as_ref())?;
    }
    #[cfg(feature = "mesh")]
    let root_sha256 = join_file
        .as_ref()
        .and_then(join_file::JoinFile::root_sha256);
    let merged = join_file::merge(launch.mesh, join_file);
    if merged.mesh.is_some() {
        tracing::info!(
            target: "mesh",
            coordinators_from = merged.coordinators_from.as_str(),
            entitlement_from = merged.entitlement_from.as_str(),
            "where the mesh settings come from"
        );
    }
    // Every later reader of the mesh table reads this one.
    let mesh_file = merged.mesh;

    // gortyn/4.2 P4-28: the same doctrine, one key later. `serve_ssh_agent` names
    // a SECOND prerequisite (a resolvable upstream agent), refused here —
    // before the store opens, and before anything can bind an ALPN this seat
    // could not serve. Windows refused too until gortyn/8.2 (P8-12).
    config::refuse_serve_ssh_agent_if_unsatisfiable(
        &mesh_file,
        launch.ssh_agent_socket.as_deref(),
        cfg!(target_os = "windows"),
    )?;
    // gortyn/phase-8 review W3: and on a Windows NETWORK logon, where the
    // OpenSSH agent lists keys but signs nothing — refused here, naming the
    // cause, rather than spending every peer's uses on `upstream_refused`.
    #[cfg(windows)]
    config::refuse_serve_ssh_agent_on_network_logon(&mesh_file, || {
        proxenos_ipc::current_token_has_enabled_group(proxenos_ipc::NETWORK_LOGON_SID)
    })?;

    // gortyn/4.4 P4-48: the same doctrine one key later, for the DIALING half.
    // `ssh_agent_forward_seat` names the seat this daemon's host-side agent door
    // forwards to; it refuses here — before the store opens — on a
    // non-canonical uuid or with the mesh off. Windows refused too until
    // gortyn/8.3 (P8-19): its door is the daemon pipe's `-agent` twin.
    // Whether the seat is THIS seat cannot be judged yet: the local uuid exists
    // only after the boot snapshot installs inside `MeshSupervisor::start`, so
    // that check is the door's, not startup's.
    config::refuse_forward_seat_if_unsatisfiable(
        launch.ssh_agent_forward_seat.as_ref(),
        mesh_file.is_some(),
    )?;
    // On Windows the daemon listens on a named pipe — no uid, no on-disk socket
    // path — and the host agent door is that pipe's `-agent` twin, from the same
    // one name.
    #[cfg(windows)]
    let pipe_name = proxenos_ipc::host_pipe_name().context("resolve the daemon's pipe name")?;
    // gortyn/phase-8 review W30: the HOST pipe's held name refuses here,
    // phrased, before the store opens and reconcile runs — not only at the
    // bind ~1,200 lines on, as an unphrased "Access is denied". The twin's
    // early check below is the model; the bind stays the authority.
    #[cfg(windows)]
    {
        let pipe = std::path::Path::new(&pipe_name);
        classify_host_pipe(pipe, proxenos_ipc::pipe_exists(pipe))?;
    }
    // gortyn/8.3 (P8-18, P8-19): the Windows door's early refusals, before the
    // store opens — the Unix block's below, for a pipe. Its NAME derives from
    // the pipe this daemon will serve; an upstream that names it refuses; and a
    // twin another process already holds refuses here, not after reconcile
    // (the listing opens no instance; the bind stays the authority).
    #[cfg(windows)]
    if launch.ssh_agent_forward_seat.is_some() {
        let door = agent::host_door::door_pipe_beside(std::path::Path::new(&pipe_name))?;
        config::refuse_upstream_if_door(
            launch.ssh_agent_socket.as_deref(),
            launch.ssh_agent_socket_source,
            &door,
        )?;
        agent::host_door::classify_door_pipe(&door, proxenos_ipc::pipe_exists(&door))?;
    }
    #[cfg(unix)]
    if launch.ssh_agent_forward_seat.is_some() {
        // A path over `sun_path` would otherwise surface at bind time as a bare
        // `InvalidInput` naming neither the length nor the remedy.
        let door = agent::host_door::door_path_beside(&socket_path)?;
        config::refuse_door_path_if_too_long(&door, config::SUN_PATH_LEN)?;
        config::refuse_upstream_if_door(
            launch.ssh_agent_socket.as_deref(),
            launch.ssh_agent_socket_source,
            &door,
        )?;
        // Fail FAST on a runtime directory the door will refuse to bind in.
        // The bind's own check is ~1,700 lines away, after
        // `reconcile_at_startup` has orphaned every live sandbox — and with
        // neither XDG_RUNTIME_DIR nor TMPDIR set (a systemd SYSTEM unit, sudo,
        // cron) the `/tmp` fallback refuses every time, so under a restart
        // loop that would be orphan-and-die forever.
        if let Some(runtime_dir) = door.parent() {
            agent::host_door::verify_parent(runtime_dir, uid)?;
            config::refuse_runtime_dir_if_in_state_dir(runtime_dir, &state_dir)?;
        }
        // And on the PATH itself, for the same reason: a file or a symlink
        // there refuses at the bind, which is too late. A socket, stale or
        // live, is the bind's to probe and replace.
        agent::host_door::classify_door_path(&door)?;
    }

    // gortyn/1.1: resolved BEFORE the store opens so a config the seat cannot
    // honour — arming without enrollment, an unparseable posture, a zero
    // staleness ceiling — fails startup before any state is touched. The
    // mesh-on check is the enrollment precondition (ADR 0029 D3), and it covers
    // the mesh-less BUILD for free: that has refused both files above, so
    // `mesh_present` is false and the same guard fires.
    let grant_settings =
        grants::Settings::resolve(launch.grants.as_ref(), &state_dir, mesh_file.is_some())?;

    // gortyn/phase-6 (P6-5): the `[approval]` table, validated on EVERY platform
    // before any state is touched, like `[grants]` above — an out-of-set
    // timeout refuses startup naming the key and the set. The door asks since
    // gortyn/6.4c; the startup line states what the resolved posture does with
    // an ask, and records the helper and the factor for the operator.
    let approval_settings = approval::Settings::resolve(launch.approval.as_ref())?;
    // gortyn/6.4c: the helpers the local agent door runs, by factor kind
    // (gortyn/7.1), resolved ONCE here — re-resolving later could follow a
    // swapped selfhost `current` link to another build's helpers
    // (`approval::runner::resolve_helpers`).
    #[cfg(unix)]
    let approval_helpers = approval::runner::resolve_helpers();
    #[cfg(not(unix))]
    let approval_helpers = approval::Helpers::default();

    let store = Store::open_prepared(early_lock)
        .await
        .with_context(|| format!("open store at {}", state_dir.display()))?;

    // owed/gortyn/phase-7/01: the factors directory, made in the state
    // directory `Store::open` just made, so the startup line's read below
    // already sees it on a fresh seat.
    #[cfg(target_os = "linux")]
    approval::enrollment::ensure_factors_dir(&state_dir);
    approval::log_startup(
        &approval_settings,
        &state_dir,
        &approval_helpers,
        grant_settings.posture,
    );

    // Astra review A8-02 and the pre-check: a grant set that is there but
    // cannot be read (on Windows, one out of custody) refuses startup HERE —
    // once the store holds the state directory in custody, and before any
    // task is spawned or any sandbox reconciled, so the refusal leaves nothing
    // to drain. Absent is the poller's to retry. Mesh seats only, like the
    // poller that reads it.
    //
    // The set this seat kept of its own is read beside it, for the poller's
    // first offer: one that cannot be read, or is damaged, refuses startup
    // here too.
    #[cfg(feature = "mesh")]
    let mut kept_grant_set = None;
    #[cfg(feature = "mesh")]
    if mesh_file.is_some() {
        grants::refuse_grant_set_out_of_custody(&grant_settings.set_path).await?;
        kept_grant_set =
            grants::read_kept_grant_set(&state_dir.join("mesh"), &grant_settings.set_path).await?;
    }

    // v1.0/1.5: resolve and pin this daemon's node identity (flag/env ->
    // pin file -> sanitized hostname -> `local`). Written to
    // `<state_dir>/node-name`; a later conflicting --node-name fails closed.
    let node = node::resolve_and_pin_node_name(&state_dir, args.node_name.as_deref())
        .context("resolve node identity")?;
    tracing::info!(node = %node, "resolved node identity");

    // Phase 4 / milestone 4.5d: unpack the bundled macOS AVF guest
    // image (kernel + initrd + rootdisk) if the embedded archive's
    // hash differs from the on-disk `.hash`. The macOS AVF backend
    // (4.5+) wires the resulting three files into every VM it
    // spawns. On non-macOS daemons this is a no-op.
    let macos_unpack = proxenos_sandbox::macos_guest_image::unpack_if_needed(&state_dir)
        .context("unpack bundled macOS guest image")?;
    match &macos_unpack {
        proxenos_sandbox::UnpackOutcome::Unpacked { hash } => {
            tracing::info!(hash = %hash, "macOS guest image unpacked");
        }
        proxenos_sandbox::UnpackOutcome::AlreadyCurrent => {
            tracing::info!("macOS guest image up-to-date");
        }
        proxenos_sandbox::UnpackOutcome::NotApplicable => {
            tracing::debug!("macOS guest image: skipped on non-macOS target");
        }
    }

    // v1.0/phase-12 M12.5a: unpack the bundled Windows HCS guest image
    // (bzImage + rootdisk.vhdx) if the embedded archive's hash differs from the
    // on-disk `.hash`. The Windows HCS backend wires the two files into every
    // UVM it spawns; unpack also grants the per-UVM worker virtual account
    // read+execute on them (icacls). On non-Windows daemons this is a no-op.
    let windows_unpack = proxenos_sandbox::windows_guest_image::unpack_if_needed(&state_dir)
        .context("unpack bundled Windows guest image")?;
    match &windows_unpack {
        proxenos_sandbox::UnpackOutcome::Unpacked { hash } => {
            tracing::info!(hash = %hash, "Windows guest image unpacked");
        }
        proxenos_sandbox::UnpackOutcome::AlreadyCurrent => {
            tracing::info!("Windows guest image up-to-date");
        }
        proxenos_sandbox::UnpackOutcome::NotApplicable => {
            tracing::debug!("Windows guest image: skipped on non-Windows target");
        }
    }

    let audit: Arc<dyn AuditLog> = Arc::new(
        SqliteAuditLog::open(store.pool().clone())
            .await
            .context("open audit log")?,
    );
    // The full walk re-hashes every entry, so on a long-lived seat it is most
    // of the boot (16 s for 1,248,095 entries, 2026-10-05) and nothing else
    // logs meanwhile; say what the daemon is doing before that silence.
    if !args.fast_start {
        tracing::info!(
            "verifying the full audit chain at startup; every entry is re-hashed, \
             so this takes longer as the log grows"
        );
    }
    let chain = audit
        .verify_chain(args.fast_start)
        .await
        .context("verify audit chain on startup")?;
    if !chain.valid {
        anyhow::bail!(
            "audit chain invalid at sequence {:?}",
            chain.first_invalid_sequence
        );
    }
    tracing::info!(
        entries_checked = chain.entries_checked,
        fast_start = args.fast_start,
        "audit chain verified"
    );

    let identity: Arc<dyn IdentityStore> = Arc::new(SqliteIdentityStore::new(
        store.pool().clone(),
        audit.clone(),
    ));

    // Construct the concrete engine first so we can call the inherent
    // seeder (idempotent — re-runs are no-ops); then erase to a trait
    // object for the kernel.
    let engine = CapabilityEngineImpl::new(store.pool().clone(), audit.clone());
    let inserted = engine
        .seed_default_templates(default_templates())
        .await
        .context("seed default capability templates")?;
    tracing::info!(templates_inserted = inserted, "capability templates seeded");
    let capabilities: Arc<dyn CapabilityEngine> = Arc::new(engine);

    // Credential broker (Phase 3 / workspace 0.0.2).
    //
    // Backend selection follows --backend. `--backend memory` is
    // intended for tests and is always available at our current
    // pre-release maturity (the daemon links proxenos-credentials
    // with `test-memory-backend` enabled). Production deployments
    // should always use `--backend keyring` (the default).
    //
    // TODO(post-release): gate the memory backend out of release
    // builds. See the comment in this crate's Cargo.toml for the
    // concrete plan; tracked in CLAUDE.md's Phase 3 close-out
    // items.
    let backend: Box<dyn StorageBackend> = match launch.backend {
        BackendChoice::Keyring => Box::new(KeyringBackend::new()),
        BackendChoice::Memory => {
            tracing::warn!(
                "starting daemon with --backend memory: secrets will not \
                 persist across restart, intended for tests only"
            );
            Box::new(proxenos_credentials::backend::MemoryBackend::new())
        }
    };
    let broker_impl = BrokerImpl::new(
        store.pool().clone(),
        backend,
        Arc::clone(&capabilities),
        audit.clone(),
    );

    // Doctor: synthetic put/get/delete probe. Refuses to start the
    // daemon if the configured backend is not reachable. The probe
    // uses a UUID-suffixed account so it can never collide with a
    // real entry. Honors PROXENOS_SKIP_BACKEND_DOCTOR=1 for headless
    // CI without a Secret Service implementation.
    if std::env::var("PROXENOS_SKIP_BACKEND_DOCTOR").is_err() {
        run_backend_doctor(&broker_impl).await.context(
            "backend doctor probe failed; \
             check that the keychain (macOS), Secret Service \
             (Linux/WSL), or Credential Manager (Windows; needs a \
             DPAPI-capable session, not a key-based SSH logon) is \
             reachable, or set \
             PROXENOS_SKIP_BACKEND_DOCTOR=1 if intentional",
        )?;
    } else {
        tracing::warn!("PROXENOS_SKIP_BACKEND_DOCTOR set; skipping backend probe");
    }

    // Reconcile: walk active credentials, mark any orphans (metadata
    // present, backend missing) as revoked. Logs the result.
    let reconcile_report = broker_impl
        .reconcile()
        .await
        .context("reconcile credential backend on startup")?;
    tracing::info!(
        probed = reconcile_report.probed,
        orphaned_revoked = reconcile_report.orphaned_revoked,
        "credential reconcile complete"
    );

    let broker: Arc<dyn Broker> = Arc::new(broker_impl);

    // macOS code-sign awareness (v1.0/8.6 — the release-engineering
    // follow-up). A real `codesign` self-probe replaces the Phase-3.8
    // unconditional advisory: a Developer ID-signed build has a stable,
    // Apple-anchored designated requirement, so the keychain ACL grant
    // persists across rebuilds and there's nothing to warn about. Only an
    // unsigned or ad-hoc build (cdhash churns each build → macOS
    // re-authorizes keychain reads) gets the advisory.
    #[cfg(target_os = "macos")]
    if !is_release_signed() {
        tracing::info!(
            "unsigned or ad-hoc build: keychain access prompts may appear on first reads \
             of items written by other binaries (Always-Allow once per build). A Developer \
             ID-signed build suppresses this advisory."
        );
    }

    // ---- Endpoint composition (v1.0/phase-7) ----
    // Built BEFORE the sandbox backends: the per-sandbox inference channel
    // (7.4) hands accepted connections to the daemon's endpoint, so the
    // backends take the sink — and the sink needs the EndpointState — at
    // construction. (Until 7.4 these registries were built further down,
    // next to the kernel; they are unchanged, just earlier.)

    // The pool registry is always present (SQLite is always open). Built as a
    // concrete `Arc<dyn PoolRegistry>` so a clone can drive the periodic probe
    // task before the original moves into the kernel (the kernel takes an
    // `Option` for parity with `sandbox_registry` + kernel-level tests).
    let pool_registry: Arc<dyn PoolRegistry> =
        Arc::new(SqlitePoolRegistry::new(store.pool().clone(), audit.clone()));

    // The route-alias registry (v1.0/phase-6) is likewise always present. Seed
    // the default proxenos/{small,mid,large,frontier} class aliases on FIRST
    // start only, behind a state-dir sentinel (the recipe-seed precedent): a
    // "seed if absent by name" would re-add an alias the operator deleted, so
    // the sentinel — which persists past the row — makes removal stick. A
    // failed seed or sentinel write is non-fatal and self-heals next start (the
    // insert is conflict-idempotent), so neither aborts startup.
    let route_alias_registry_concrete =
        SqliteRouteAliasRegistry::new(store.pool().clone(), audit.clone());
    let alias_seed_sentinel = state_dir.join("default-route-aliases.seeded");
    if !alias_seed_sentinel.exists() {
        match route_alias_registry_concrete.seed_default_aliases().await {
            Ok(n) => {
                if let Err(e) = std::fs::write(
                    &alias_seed_sentinel,
                    "proxenos/{small,mid,large,frontier}\n",
                ) {
                    tracing::warn!(
                        error = %e,
                        "failed to write the default-route-aliases seed sentinel; the seed will \
                         be re-attempted next start (the insert is conflict-idempotent)"
                    );
                } else {
                    tracing::info!(aliases_seeded = n, "seeded default route aliases");
                }
            }
            Err(e) => tracing::warn!(
                error = %e,
                "default route-alias seed failed; will retry on next start"
            ),
        }
    }
    // v1.0/7.4: the fifth alias, `proxenos/default` (`AliasTarget::Any` — the
    // fresh-install routing default the seeded `claude-code` recipe points
    // at), behind its OWN generation sentinel (the recipe-seed precedent):
    // phase-6-era state dirs get it exactly once, while an operator's removal
    // of any alias from either generation keeps surviving restarts.
    let alias_seed_v2_sentinel = state_dir.join("default-route-aliases-v2.seeded");
    if !alias_seed_v2_sentinel.exists() {
        match route_alias_registry_concrete
            .seed_aliases(&[proxenos_routing::default_any_alias()])
            .await
        {
            Ok(n) => {
                if let Err(e) = std::fs::write(&alias_seed_v2_sentinel, "proxenos/default\n") {
                    tracing::warn!(
                        error = %e,
                        "failed to write the v2 route-alias seed sentinel; the seed will be \
                         re-attempted next start (the insert is absent-only)"
                    );
                } else {
                    tracing::info!(aliases_seeded = n, "seeded v2 default route aliases");
                }
            }
            Err(e) => tracing::warn!(
                error = %e,
                "v2 route-alias seed failed; will retry on next start"
            ),
        }
    }
    let route_alias_registry: Arc<dyn RouteAliasRegistry> = Arc::new(route_alias_registry_concrete);

    // The per-backend in-flight counters the routing scorer weighs headroom
    // against. Fed by live request dispatch since v1.0/7.2.
    let router_state = Arc::new(RouterState::new());

    // The daemon's default routing preset (the fallback decide() uses absent a
    // request/alias override). An unrecognized PROXENOS_ROUTE_POLICY is a
    // startup error — fail fast over silently routing under the wrong policy.
    let default_route_preset = policy_preset_from_str(&launch.route_policy).with_context(|| {
        format!(
            "invalid --route-policy / PROXENOS_ROUTE_POLICY / config.toml route_policy: {:?} \
             (expected prefer_local | prefer_fastest | prefer_cheapest | prefer_largest_model)",
            launch.route_policy
        )
    })?;

    // The daemon-internal credential resolver (v1.0/5.2): hosted probes resolve
    // their key through this resolve-and-cache layer over the broker, and the
    // v1.0/6.4 calibrate handler resolves a keyed backend's credential through
    // the SAME instance — so a rotation invalidated by the reconcile's 401 path
    // is visible to a subsequent calibrate, and vice versa.
    let credential_resolver = Arc::new(CredentialResolver::new(broker.clone()));

    // The shutdown token, created here (rather than next to the task JoinSet
    // below) because the inference sink's per-sandbox serve tasks take child
    // tokens of it at sandbox-create time.
    let shutdown = CancellationToken::new();

    // The dispatch clients, built by the endpoint's ONE constructor (short
    // connect timeout, no overall timeout, no redirect following — see
    // `proxenos_endpoint::dispatch_clients`). Shared between the host listener
    // and every per-sandbox channel server.
    let dispatch_http = proxenos_endpoint::dispatch_clients()
        .context("build the inference-dispatch HTTP clients")?;
    if let Some(line) = proxy_env::notice(|name| std::env::var_os(name)) {
        tracing::info!("{line}");
    }
    // The backend adapters, built once and shared (the same `Arc`) between the
    // kernel's `calibrate_pool` handler (v1.0/6.4, kind-dispatched), the periodic
    // reconcile task, AND the inference endpoint's `ensure_loaded` (v1.0/0.10.5
    // Item 3 — load a paged-out target before dispatch). Dispatch is by kind, so a
    // slice suffices: the local engines (oMLX, LM Studio, vLLM, llama.cpp) + the v1.0/phase-5
    // hosted adapters (Anthropic + the OpenAI-compatible catch-all, e.g.
    // OpenRouter). Built here (ahead of the endpoint state) so the endpoint shares
    // the same `Arc`.
    let backend_adapters: Arc<[Box<dyn BackendAdapter>]> = {
        let v: Vec<Box<dyn BackendAdapter>> = vec![
            Box::new(MlxAdapter::new().context("init oMLX backend adapter")?),
            Box::new(LmStudioAdapter::new().context("init LM Studio backend adapter")?),
            Box::new(VllmAdapter::new().context("init vLLM backend adapter")?),
            Box::new(LlamaCppAdapter::new().context("init llama.cpp backend adapter")?),
            Box::new(AnthropicAdapter::new().context("init Anthropic backend adapter")?),
            Box::new(
                OpenAiCompatibleAdapter::new().context("init OpenAI-compatible backend adapter")?,
            ),
        ];
        Arc::from(v)
    };

    // byzantion/4.2: the RAM-only fleet view exists on EVERY seat (mesh-free,
    // cheap, empty until the puller feeds it) so the tag-97 read always
    // answers; only the puller and the snapshot merges are config-gated
    // (`use_fleet_inference` — both defaults false ⇒ byte-identical behavior).
    let use_fleet_inference = mesh_file
        .as_ref()
        .and_then(|m| m.use_fleet_inference)
        .unwrap_or(false);
    let fleet_poll = std::time::Duration::from_secs(
        mesh_file
            .as_ref()
            .and_then(|m| m.fleet_view_poll_secs)
            .unwrap_or(30)
            .max(1), // the snapshot_poll_secs clamp twin — never busy-loop
    );
    let fleet_view = Arc::new(proxenos_pools::FleetView::new(fleet_poll));

    // gortyn/1.1 (ADR 0029): the factor-grant plane, built on every seat.
    //
    // The membership handle is allocated HERE rather than inside the mesh
    // supervisor because two consumers need it and only one of them is the
    // supervisor: `cfg.authorized` below hands it a clone, and the plane reads
    // the same live set. That costs no mesh edge — `AuthorizedSet` is a
    // `proxenos-mesh-cert` type — and it is what lets the plane exist before
    // `MeshSupervisor::start`, and on a seat that has no supervisor at all.
    //
    // The subject may legitimately be absent: a seat that has never accepted a
    // client has an empty `users` table, and the owner row is created by the
    // first connection. The dispatch handshake latches it there
    // (`observe_subject`, right after peer-credential resolution). Resolving it
    // with `get_or_create_local_user` HERE instead would be a trap — on a
    // root-run daemon that call would claim the single-user slot for root and
    // permanently AutoCreateRefuse the real operator.
    let grant_membership = Arc::new(std::sync::RwLock::new(
        proxenos_mesh_cert::AuthorizedSet::default(),
    ));
    // The daemon keeps its OWN handle beside the plane's: `prune_expired` is an
    // inherent method, deliberately not on the `GrantLedger` trait, because that
    // trait is the verify seam and verify never prunes.
    let grant_ledger = Arc::new(proxenos_kernel::SqliteGrantLedger::new(
        store.pool().clone(),
    ));
    let grant_plane = Arc::new(proxenos_kernel::GrantPlane::new(
        grant_ledger.clone(),
        grant_membership.clone(),
        grants::local_endpoint_id(&state_dir, mesh_file.is_some())?,
        identity
            .seat_user()
            .await
            .context("resolve the seat's owner user")?
            .map(|u| u.id),
        grant_settings.max_set_staleness_secs,
        grant_settings.posture,
    ));
    tracing::info!(
        target: "grants",
        posture = grant_settings.posture.as_str(),
        seat = grant_plane.seat_device_uuid().unwrap_or_default(),
        subject = grant_plane.subject_user().unwrap_or_default(),
        staleness_ceiling_secs = grant_settings.max_set_staleness_secs,
        set_path = %grant_settings.set_path.display(),
        "grant plane resolved"
    );
    // gortyn/1.1: the same fact on the TAMPER-EVIDENT log, not just in a
    // rotating text file. This is what buys back the off switch's quietness —
    // a local root can disarm enforcement exactly as it can reset the ledger
    // (ADR 0029 decision 9), and at that privilege it already holds strictly
    // larger levers; what disarming would otherwise add is silence. Posture is
    // startup-only, so one row per boot is the complete history.
    //
    // `set_path` is deliberately NOT on the row: it is the INFO line's job, and
    // the chain records state transitions rather than config text.
    audit
        .append_or_log(proxenos_audit::build_event(
            proxenos_proto::audit::GrantPostureResolvedPayload {
                posture: grant_settings.posture.as_str().to_owned(),
                max_set_staleness_secs: grant_settings.max_set_staleness_secs,
                // "" here means "this seat had no SOLE owner at this instant",
                // which covers two different situations: an empty users table
                // (the usual one — a seat that has never accepted a client, and
                // the dispatch handshake latches the subject when the first one
                // connects), and an AMBIGUOUS table of two or more, which never
                // latches at all and under an armed posture denies every
                // request. Only the first is transient.
                subject_user: grant_plane.subject_user().unwrap_or_default(),
            },
            None,
            None,
            None,
            None,
        ))
        .await;

    // gortyn/1.1: the grant plane is constructed HERE — ahead of
    // `EndpointState` rather than beside `Kernel::new` where the rest of its
    // wiring lives — because the egress authorizer must be installed on the
    // state BEFORE it is cloned. One of those clones is the per-sandbox
    // inference sink a few lines below, and that channel dispatches under
    // `ServeConsumer::EndpointDispatch` like the host listener does: a plane
    // built after it would leave every sandbox's hosted egress ungated on an
    // armed seat. Everything it reads (`store`, `identity`, `audit`,
    // `grant_settings`, `state_dir`) is already resolved above.
    // byzantion/4.3: the outbound mesh-inference dialer — constructed EARLY
    // (the EndpointState clones below must carry it) with an empty inner
    // client; the supervisor handle lands post-start (the Kernel.peer_audit
    // OnceLock precedent, one layer down). `Some` iff the same condition
    // that lets remote candidates into the snapshot, so the divert arm is
    // structurally dead everywhere else.
    #[cfg(feature = "mesh")]
    let mesh_inference_dialer = (mesh_file.is_some() && use_fleet_inference)
        .then(|| std::sync::Arc::new(inference::SupervisorInferenceDialer::new()));

    let endpoint_state = proxenos_endpoint::EndpointState::new(
        pool_registry.clone(),
        route_alias_registry.clone(),
        router_state.clone(),
        credential_resolver.clone(),
        audit.clone(),
        default_route_preset,
        dispatch_http,
        backend_adapters.clone(),
        use_fleet_inference.then(|| fleet_view.clone()),
    );
    #[cfg(feature = "mesh")]
    let endpoint_state = match &mesh_inference_dialer {
        Some(dialer) => endpoint_state.with_mesh_dialer(
            dialer.clone() as std::sync::Arc<dyn proxenos_endpoint::MeshInferenceDialer>
        ),
        None => endpoint_state,
    };
    // gortyn/1.1 (ADR 0029): the hosted-egress enforcement point, installed IFF
    // the resolved posture evaluates. `off` (the default, and the meaning of an
    // absent `[grants]` table) leaves the seam `None`, which makes the gate in
    // `serve_resolved` structurally dead and hosted dispatch byte-identical to a
    // daemon built before the plane existed — the acceptance line the review
    // question "can this deny something it shouldn't" starts from.
    let endpoint_state = if grant_settings.posture.evaluates() {
        endpoint_state.with_egress_authorizer(Arc::new(grants::GrantEgressAuthorizer::new(
            grant_plane.clone(),
            audit.clone(),
        ))
            as Arc<dyn proxenos_endpoint::EgressAuthorizer>)
    } else {
        endpoint_state
    };

    // The inference-channel sink (v1.0/7.4): injected into both sandbox
    // backends (the EgressProxy-injection pattern). `open()` spawns one
    // endpoint server per sandbox with structural `sandbox:<id>` attribution;
    // the server drains when the backend's accept loop drops the handle (or on
    // daemon shutdown via the child token).
    let inference_sink: Arc<dyn proxenos_sandbox::inference::InferenceConnectionSink> =
        Arc::new(EndpointInferenceSink {
            state: endpoint_state.clone(),
            shutdown: shutdown.clone(),
        });

    let ssh_pins = Arc::new(proxenos_kernel::ssh::SshPinStore::new(&state_dir));
    // gortyn/5.3 P5-2c: the egress proxy's `.mesh` dial seam, late-bound like
    // `kernel.ssh_dialer` — every proxy is built below with this slot, and the
    // mesh block fills it beside the dialer. Until then (and forever on a
    // seat whose mesh never comes up) a `.mesh` CONNECT answers
    // `mesh_unavailable`.
    let mesh_dial_slot = proxenos_sandbox::egress::MeshDialSlot::default();

    // gortyn/3.2 + 3.3: the sandbox SSH-agent door, ONE broker handed to
    // every Unix sandbox backend (Firecracker, AVF)
    // — the inference-sink injection pattern. Each backend's per-sandbox
    // listener attributes a connection by itself and pushes it here; the
    // broker re-checks the presence capability per request. `upstream`
    // unset ⇒ `available()` is false ⇒ a requested channel refuses
    // `unavailable` at create on every tier.
    // gortyn/3.4 P3-10: say where the upstream came from and whether it
    // answers, ONCE at startup. The door itself never probes — an
    // unreachable upstream is a per-request refusal — but a launcher-side
    // fault (a stale `SSH_AUTH_SOCK`, a macOS privacy denial that returns
    // with every re-signed build) would otherwise show up only as an
    // undetailed `upstream_unavailable` on the first sandbox sign, long
    // after the operator has walked away from the restart. gortyn/8.1: on
    // Windows too, through the same pipe dial the doors will use (P8-9).
    agent::report_upstream_probe(
        launch.ssh_agent_socket.as_deref(),
        launch.ssh_agent_socket_source.describe(),
    )
    .await;
    // gortyn/4.3: the forwarding door's view of the mesh, late-bound like
    // `kernel.ssh_dialer` — the doors are built here and the supervisor starts
    // far below. Until it lands (and forever, on a seat whose mesh never
    // comes up) a forwarded request is refused `peer_unreachable`. Every
    // platform since gortyn/8.3: the Windows host pipe door dials through it.
    let agent_forwarder = agent::forward::ForwarderSlot::default();
    // Every platform since gortyn/8.2: the serving handler (Windows too)
    // counts its detached row writers here, and the shutdown drain below
    // waits on them before the pool closes.
    let agent_work = tokio_util::task::TaskTracker::new();
    // Every platform's egress proxy counts its connections here, and the stop
    // below waits for their closing records before the pool closes.
    let egress_work = tokio_util::task::TaskTracker::new();
    // gortyn/4.4: the HOST door serves through this same value, so it is built
    // concretely and then erased into the sink. `AgentDoors` gains no field for
    // it — the host door is an ASKER the caller supplies per connection, not a
    // second sink (P4-31: the three `AgentDoors` literals stay byte-unchanged).
    // Built on every platform since gortyn/8.3 (the Windows host pipe door);
    // the sink it is erased into, and the broker's two approval fields, stay
    // Unix-only with the per-sandbox local door they serve.
    let agent_doors = agent::forward::AgentDoors {
        broker: agent::AgentBroker {
            upstream: launch.ssh_agent_socket.clone(),
            // gortyn/4.3: the merged table's presence IS mesh-on (byzantion/1.3),
            // and a mesh-less build has already refused both of its files
            // above, so this cannot be true on
            // a build that could not dial — no feature conjunct needed.
            mesh_configured: mesh_file.is_some(),
            plane: grant_plane.clone(),
            audit: audit.clone(),
            capabilities: capabilities.clone(),
            shutdown: shutdown.clone(),
            work: agent_work.clone(),
            pins: ssh_pins.clone(),
            // gortyn/6.4c: runtime approval at the local door — ONE approval
            // state per daemon (THE sheet permit, the helper, the enrolled
            // factors, the effective timeout) and the sheet's sources: the
            // daemon's own records, and the operator's trust stores for a
            // destination's name (P6-24).
            #[cfg(unix)]
            approvals: Arc::new(grants::signing::ask::Approvals::new(
                &approval_settings,
                approval_helpers.clone(),
                &state_dir,
                rustix::process::geteuid().as_raw(),
            )),
            #[cfg(unix)]
            sheets: Arc::new(approval::sheet::SheetSources::new(
                proxenos_sandbox::SandboxStore::new(store.pool().clone()),
                Arc::new(proxenos_recipes::SqliteRecipeRegistry::new(
                    store.pool().clone(),
                    audit.clone(),
                )),
                ssh_pins.clone(),
                operator_known_hosts_sources(),
            )),
        },
        forwarder: agent_forwarder.clone(),
    };
    #[cfg(unix)]
    let agent_sink: Arc<dyn proxenos_sandbox::agent::AgentConnectionSink> =
        Arc::new(agent_doors.clone());

    // Why the backend below offers no micro-VM, for the kernel.
    #[cfg(target_os = "linux")]
    let mut sandbox_unavailable_reason: Option<String> = None;

    // The Linux backend: Firecracker micro-VMs (byzantion/8.1, ADR 0023),
    // composed behind `Kernel::sandbox_registry` (4.7) for the 4.8
    // sandbox-management RPCs. Each VM's control-channel handshake is served
    // by a listener the backend owns (ADR 0007), not via the shared host
    // socket. The startup probe decides whether the tier is OFFERED; either
    // way the daemon logs its availability (the ADR-0008 observability
    // contract). A `NativeVm` request on a tier-less host refuses
    // `unavailable` naming the probe finding.
    #[cfg(target_os = "linux")]
    let sandbox_registry: Option<Arc<dyn proxenos_sandbox::SandboxRegistry>> = {
        use proxenos_sandbox::backend::firecracker::{
            FirecrackerBackend, FirecrackerBackendDeps, TierDecision, probe_binary_version,
            probe_kvm, probe_pidfd, probe_socket_path, tier_decision,
        };
        use proxenos_sandbox::egress::EgressProxy;
        use proxenos_sandbox::{Attribution, SandboxRegistryImpl, SandboxStore};

        let sandbox_store = Arc::new(SandboxStore::new(store.pool().clone()));
        let attribution = Arc::new(Attribution::new());
        // Egress proxy (v1.0/3.4), over the shared capability engine and audit
        // log. Each VM's own mux listener hands it that VM's connections.
        let egress = Arc::new(
            EgressProxy::new(capabilities.clone(), audit.clone(), sandbox_store.clone())
                .with_mesh_dial(
                    mesh_dial_slot.clone(),
                    shutdown.clone(),
                    egress_work.clone(),
                ),
        );
        // 4.7: the registry shares the backend's attribution. The
        // sandbox-management IPC RPCs (4.8) are its only consumer.
        let mut registry =
            SandboxRegistryImpl::new(SandboxStore::new(store.pool().clone()), attribution.clone());

        // R3: an opened 9p fid can own two host fds. Admission derives a
        // daemon-wide share capacity from the ACTUAL post-raise soft
        // RLIMIT_NOFILE while preserving non-share headroom; a create that
        // cannot reserve all of its shares refuses `unavailable`. Raise the
        // soft limit toward that budget before constructing the tier.
        proxenos_sandbox::backend::raise_nofile_soft_limit();
        // env ▸ config.toml ▸ the VMM a Linux bundle ships beside this
        // binary ▸ PATH (ADR 0023 decision 7, as built 2026-10-01).
        let fc_binary = config::resolve_firecracker_binary(
            std::env::var_os("PROXENOS_FIRECRACKER_BINARY"),
            launch.firecracker_binary.as_deref(),
            config::firecracker_beside_exe(),
        );
        // Guest artifacts come from the embedded, digest-pinned image
        // (byzantion/8.2), unpacked below; the backend takes only their
        // paths. There is no runtime path override: the embedded image is
        // the only source, so a real sandbox always runs the guest that
        // this build carries (an env override would run another).
        let paths = proxenos_sandbox::firecracker_guest_image::guest_image_paths(&state_dir);
        let fc = Arc::new(FirecrackerBackend::new(FirecrackerBackendDeps {
            state_dir: state_dir.clone(),
            store: sandbox_store,
            audit: audit.clone(),
            attribution,
            broker: broker.clone(),
            firecracker_binary: fc_binary.clone(),
            guest_kernel: paths.kernel,
            guest_rootdisk: paths.rootdisk,
            // byzantion/8.4: the egress + inference data
            // planes; the per-VM muxes feed them.
            egress: Some(egress),
            inference: Some(inference_sink.clone()),
            // gortyn/3.3: the agent door, fed by the `_52007` mux; the
            // operator's trust stores, delivered over the control channel.
            agent: Some(agent_sink.clone()),
            operator_known_hosts: operator_known_hosts_sources(),
            seat_pins: Some(seat_pin_lookup(&ssh_pins)),
        }));
        // Before the tier decision, and whatever it says: proxd ends no
        // VMM when it stops, so one can outlive the run that started it,
        // and a start without the tier would leave it running and its row
        // ACTIVE. The pass needs neither `/dev/kvm` nor the Firecracker
        // program (owed/release-readiness/t11/16).
        let fc_report = fc
            .reconcile_at_startup()
            .await
            .context("reconcile firecracker sandbox backend on startup")?;
        tracing::info!(
            probed = fc_report.probed,
            orphaned_terminated = fc_report.orphaned_terminated,
            "firecracker sandbox backend reconcile complete"
        );
        // byzantion/8.2: unpack the bundled guest image (vmlinux +
        // rootdisk.ext4) if the embedded archive's hash differs from the
        // on-disk `.hash`. After the pass above, since a failure here ends
        // the start, and then nothing would end the micro-VMs of the run
        // before. A build without the image is `NotApplicable`, and the
        // tier stays absent.
        let unpack = proxenos_sandbox::firecracker_guest_image::unpack_if_needed(&state_dir)
            .context("unpack bundled Firecracker guest image")?;
        match &unpack {
            proxenos_sandbox::UnpackOutcome::Unpacked { hash } => {
                tracing::info!(hash = %hash, "Firecracker guest image unpacked");
            }
            proxenos_sandbox::UnpackOutcome::AlreadyCurrent => {
                tracing::info!("Firecracker guest image up-to-date");
            }
            proxenos_sandbox::UnpackOutcome::NotApplicable => {
                tracing::debug!(
                    "Firecracker guest image: empty embedded archive (built without \
                     PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE)"
                );
            }
        }
        // What the placement of a VMM asks too (`fc_cgroup::no_placement`).
        if rustix::process::geteuid().is_root() {
            tracing::warn!(
                "proxd runs as root, which is not supported: only root could use it, and \
                 its micro-VMs would run without a memory limit on the host. Run it as your \
                 own user (the systemd --user unit that ships with it)."
            );
        }
        // The tier is OFFERED iff the probe passes AND the image unpacked;
        // every check runs, so an ABSENT reason names each missing
        // prerequisite (`future/0185`).
        let image_ready = !matches!(unpack, proxenos_sandbox::UnpackOutcome::NotApplicable);
        match tier_decision(
            cfg!(target_arch = "x86_64"),
            probe_kvm(),
            probe_binary_version(&fc_binary),
            probe_pidfd(),
            probe_socket_path(&state_dir),
            image_ready,
        ) {
            TierDecision::Offered => {
                tracing::info!("firecracker (micro-VM) tier OFFERED");
                registry = registry.with_firecracker(fc);
            }
            // WARN on every arm: an operator reads this line to learn why
            // a `NativeVm` create refuses; the reason itself says whether
            // the host has `/dev/kvm` at all.
            TierDecision::Absent(reason) => {
                tracing::warn!("firecracker (micro-VM) tier ABSENT: {reason}");
                sandbox_unavailable_reason = Some(reason.clone());
                registry = registry.with_vm_tier_absent_reason(reason);
            }
        }

        Some(Arc::new(registry))
    };

    // Phase 4 / milestone 4.5a-d: native macOS AVF backend. Composed
    // behind `Kernel::sandbox_registry` (4.7). Each VM's control
    // handshake is served by a per-VM vsock listener the backend owns
    // (4.5b/4.5c) — the structural analogue of the Linux per-sandbox
    // listener (ADR 0007). 4.5d swapped the dev-only `--macos-guest-*`
    // CLI flags for the embedded guest image (`macos_guest_image`).
    //
    // If the embedded guest image is empty (placeholder ahead of the
    // build pipeline being wired, or build host without Colima/
    // Docker Desktop), `unpack_if_needed` returns `NotApplicable`.
    // The daemon still starts — the macOS AVF backend just refuses
    // to handle `SandboxControlHello` until a real image lands.
    //
    // `avf_backend` keeps a handle for the shutdown path's harness-image
    // flush (D9): AVF VMs die with this process.
    #[cfg(target_os = "macos")]
    let mut avf_backend: Option<Arc<proxenos_sandbox::backend::NativeMacOsVmBackend>> = None;
    #[cfg(target_os = "macos")]
    let sandbox_registry: Option<Arc<dyn proxenos_sandbox::SandboxRegistry>> = match macos_unpack {
        proxenos_sandbox::UnpackOutcome::NotApplicable => {
            tracing::warn!(
                "macOS AVF backend disabled: embedded guest image is empty (no \
                 vmlinuz/initrd/rootdisk in OUT_DIR). Sandbox create() calls will \
                 return 'unavailable' until the image build pipeline produces a \
                 non-empty proxenos-macos-guest.tar.zst — see \
                 assets/macos-guest/build.sh."
            );
            None
        }
        proxenos_sandbox::UnpackOutcome::Unpacked { .. }
        | proxenos_sandbox::UnpackOutcome::AlreadyCurrent => {
            use proxenos_sandbox::backend::NativeMacOsVmBackend;
            use proxenos_sandbox::backend::native_macos_vm::NativeMacOsVmBackendDeps;
            use proxenos_sandbox::egress::EgressProxy;
            use proxenos_sandbox::macos_guest_image::guest_image_paths;
            use proxenos_sandbox::{
                Attribution, SandboxRegistry, SandboxRegistryImpl, SandboxStore,
            };

            let sandbox_store = Arc::new(SandboxStore::new(store.pool().clone()));
            let attribution = Arc::new(Attribution::new());
            let paths = guest_image_paths(&state_dir);
            // Egress proxy (v1.0/3.5). Constructed over the shared
            // capability engine + audit log. macOS egress is vsock-only (ADR-0007):
            // `create()` installs a per-VM listener on EGRESS_VSOCK_PORT
            // for each `DnsAllowList` sandbox and routes connections here.
            let egress = Arc::new(
                EgressProxy::new(capabilities.clone(), audit.clone(), sandbox_store.clone())
                    .with_mesh_dial(
                        mesh_dial_slot.clone(),
                        shutdown.clone(),
                        egress_work.clone(),
                    ),
            );
            let backend = Arc::new(NativeMacOsVmBackend::new(NativeMacOsVmBackendDeps {
                state_dir: state_dir.clone(),
                store: sandbox_store,
                audit: audit.clone(),
                attribution: attribution.clone(),
                broker: broker.clone(),
                guest_kernel: paths.kernel,
                guest_initrd: paths.initrd,
                guest_rootdisk: paths.rootdisk,
                egress: Some(egress),
                inference: Some(inference_sink.clone()),
                // gortyn/3.3: the same door the Linux backends get, fed by
                // the fourth per-VM vsock listener; the same trust stores,
                // delivered over the control channel.
                agent: Some(agent_sink.clone()),
                operator_known_hosts: operator_known_hosts_sources(),
                seat_pins: Some(seat_pin_lookup(&ssh_pins)),
            }));
            let report = backend
                .reconcile_at_startup()
                .await
                .context("reconcile macOS sandbox backend on startup")?;
            tracing::info!(
                probed = report.probed,
                orphaned_terminated = report.orphaned_terminated,
                "macOS sandbox backend reconcile complete"
            );
            avf_backend = Some(Arc::clone(&backend));
            // 4.7: compose the registry over the same backend + shared
            // attribution (consumed by the 4.8 sandbox-management RPCs).
            let registry: Arc<dyn SandboxRegistry> = Arc::new(SandboxRegistryImpl::new(
                backend,
                SandboxStore::new(store.pool().clone()),
                attribution,
            ));
            Some(registry)
        }
    };

    // v1.0/phase-12 M12.5a: native Windows HCS backend. Composed behind
    // `Kernel::sandbox_registry` (4.7) — the structural twin of the macOS AVF
    // arm above. Each UVM's control handshake is served by a per-UVM HvSocket
    // listener the backend owns (ADR 0007 / 0013); the egress (52001) +
    // inference (52002) data-planes are per-UVM HvSocket listeners installed in
    // create(), and hand their connections to the EgressProxy. proxd
    // runs elevated for HcsCreateComputeSystem; the scoped control-service SDDL
    // adds "BA" (Builtin Admins) only under PROXENOS_WINDOWS_ALLOW_ADMIN_BIND=1
    // (the M12.5a/5b seam — 5b finalizes a dedicated service account).
    #[cfg(target_os = "windows")]
    let sandbox_registry: Option<Arc<dyn proxenos_sandbox::SandboxRegistry>> = match windows_unpack
    {
        proxenos_sandbox::UnpackOutcome::NotApplicable => {
            tracing::warn!(
                "Windows HCS backend disabled: embedded guest image is empty (no \
                 bzImage + rootdisk.vhdx in OUT_DIR). Sandbox create() \
                 calls will return 'unavailable' until a build supplies a non-empty \
                 proxenos-windows-guest.tar.zst via \
                 PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE — see assets/windows-guest/build.sh."
            );
            None
        }
        proxenos_sandbox::UnpackOutcome::Unpacked { .. }
        | proxenos_sandbox::UnpackOutcome::AlreadyCurrent => {
            use proxenos_hcs_helper::HelperClient;
            use proxenos_sandbox::backend::NativeWindowsVmBackend;
            use proxenos_sandbox::backend::native_windows_vm::NativeWindowsVmBackendDeps;
            use proxenos_sandbox::egress::EgressProxy;
            use proxenos_sandbox::windows_guest_image::guest_image_paths;
            use proxenos_sandbox::{
                Attribution, SandboxRegistry, SandboxRegistryImpl, SandboxStore,
            };

            let sandbox_store = Arc::new(SandboxStore::new(store.pool().clone()));
            let attribution = Arc::new(Attribution::new());
            let paths = guest_image_paths(&state_dir);
            // Windows egress is HvSocket-only (the per-UVM
            // 52001 listener installed in create()), the macOS pattern. The
            // `.mesh` slot is shared for uniformity only: HCS refuses a `.mesh`
            // destination at create (gortyn/5.1 P5-9), so no Windows sandbox
            // registers a policy that reaches the branch.
            let egress = Arc::new(
                EgressProxy::new(capabilities.clone(), audit.clone(), sandbox_store.clone())
                    .with_mesh_dial(
                        mesh_dial_slot.clone(),
                        shutdown.clone(),
                        egress_work.clone(),
                    ),
            );
            // M12.5b: the control-service bind SDDL is finalized. The backend
            // appends the daemon's OWN user SID at create() time (the slice-A E1
            // finding: the user SID is enabled in the token elevated OR per-user,
            // so it covers both postures), retiring the elevated-admin `BA` env
            // seam — the shipped principals stay scoped to LocalSystem + the per-VM
            // worker virtual account.
            let control_service_principals =
                NativeWindowsVmBackendDeps::DEFAULT_CONTROL_SERVICE_PRINCIPALS.to_vec();
            // The per-user daemon delegates the elevated HCS lifecycle to the
            // privileged helper over its scoped pipe (M12.5b); it never holds the
            // elevated token or an HCS handle.
            let helper = HelperClient::new(proxenos_ipc::default_helper_pipe_name());
            let backend = Arc::new(NativeWindowsVmBackend::new(NativeWindowsVmBackendDeps {
                state_dir: state_dir.clone(),
                store: sandbox_store,
                audit: audit.clone(),
                attribution: attribution.clone(),
                broker: broker.clone(),
                guest_kernel: paths.kernel,
                guest_rootdisk: paths.rootdisk,
                control_service_principals,
                egress: Some(egress),
                inference: Some(inference_sink.clone()),
                helper,
                // release-readiness harness image: the reconcile's ACE sweep
                // reads the collection the kernel launches from (the same
                // derivation as `kernel.harness_collection` below, from
                // `LOCALAPPDATA`) and the image name inside each recipe folder.
                harness_images: proxenos_recipes::harness_folder::collection_dir(
                    true,
                    None,
                    std::env::var_os("LOCALAPPDATA")
                        .map(std::path::PathBuf::from)
                        .as_deref(),
                )
                .ok()
                .map(|collection| {
                    (
                        collection,
                        proxenos_recipes::harness_folder::IMAGE_FILE_VHDX,
                    )
                }),
            }));
            let report = backend
                .reconcile_at_startup()
                .await
                .context("reconcile Windows sandbox backend on startup")?;
            tracing::info!(
                probed = report.probed,
                orphaned_terminated = report.orphaned_terminated,
                "Windows sandbox backend reconcile complete"
            );
            let registry: Arc<dyn SandboxRegistry> = Arc::new(SandboxRegistryImpl::new(
                backend,
                SandboxStore::new(store.pool().clone()),
                attribution,
            ));
            Some(registry)
        }
    };

    // Fallback for hypothetical future ports (e.g., FreeBSD jail
    // backend). Unsupported platforms get a `None` registry; sandboxes
    // — and thus any control handshake — cannot be created there.
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let sandbox_registry: Option<Arc<dyn proxenos_sandbox::SandboxRegistry>> = None;

    // The recipe registry is likewise always present (v1.0/phase-4). No
    // periodic task — recipes are admin-driven, not ambient state.
    let recipe_registry_concrete =
        proxenos_recipes::SqliteRecipeRegistry::new(store.pool().clone(), audit.clone());
    // Seed the default recipes (`seeded_recipes`) on FIRST start only. A
    // state-dir sentinel (the node-name-pin precedent) makes the seed
    // idempotent AND operator-removable: a "seed if absent by name" would
    // re-add a recipe the operator deleted on the next boot; the sentinel
    // persists even after the row is gone, so removal sticks. A failed seed or
    // sentinel write is non-fatal and self-heals (the next boot retries; the
    // insert is conflict-idempotent), so neither aborts startup.
    for seed in proxenos_recipes::seeded_recipes() {
        let sentinel_name = seed.sentinel;
        let sentinel = state_dir.join(sentinel_name);
        if sentinel.exists() {
            continue;
        }
        match recipe_registry_concrete
            .seed_recipes(std::slice::from_ref(&seed.recipe))
            .await
        {
            Ok(n) => {
                if let Err(e) = std::fs::write(&sentinel, format!("{}\n", seed.recipe.name)) {
                    tracing::warn!(
                        error = %e,
                        sentinel = sentinel_name,
                        "failed to write a default-recipes seed sentinel; the seed will be \
                         re-attempted next start (the insert is conflict-idempotent)"
                    );
                } else {
                    tracing::info!(
                        recipes_seeded = n,
                        sentinel = sentinel_name,
                        "seeded default recipes"
                    );
                }
            }
            Err(e) => tracing::warn!(
                error = %e,
                sentinel = sentinel_name,
                "default recipe seed failed; will retry on next start"
            ),
        }
    }

    // Seeding is insert-only and sentinel-gated: a builder change reaches fresh
    // installs and new registrations, never a stored row. There is no reseed
    // generation on purpose: one flipped stock rows to TODAY'S builder, so any
    // later widening of the default would reach upgrading installs silently.
    // So a stored wildcard row stays until someone narrows it: name it on
    // every start (allowed, never refused).
    // Disabled recipes too: one can be re-enabled without registering again.
    let all = proxenos_recipes::RecipeRegistry::list_recipes(&recipe_registry_concrete, true).await;
    let enabled =
        proxenos_recipes::RecipeRegistry::list_recipes(&recipe_registry_concrete, false).await;
    match all.and_then(|all| Ok((all, enabled?))) {
        Ok((all, enabled)) => {
            let enabled: std::collections::HashSet<_> = enabled.iter().map(|r| r.id).collect();
            wildcard_egress::warn_wildcard_egress(&all, &enabled);
        }
        Err(e) => tracing::warn!(
            error = %e,
            "could not read the stored recipes to check them for wildcard egress hosts; \
             startup continues"
        ),
    }

    let recipe_registry: Arc<dyn proxenos_recipes::RecipeRegistry> =
        Arc::new(recipe_registry_concrete);

    let kernel = Arc::new(Kernel::new(
        identity,
        // Cloned (like the registries below) so the variables stay live for the
        // v1.0/7.x inference-endpoint host listener spawned further down — its
        // dispatch path emits route.decided (audit) and feeds the router_state.
        audit.clone(),
        capabilities,
        broker.clone(),
        sandbox_registry,
        Some(pool_registry.clone()),
        Some(recipe_registry),
        Some(route_alias_registry.clone()),
        router_state.clone(),
        backend_adapters.clone(),
        credential_resolver.clone(),
        default_route_preset,
        node,
        env!("CARGO_PKG_VERSION"),
        Some(grant_plane.clone()),
    ));
    // byzantion/4.2: install the fleet view unconditionally (the peer_audit
    // OnceLock idiom) — tag 97 always answers; the dry-run merge is gated
    // on the operator's opt-in.
    let _ = kernel
        .fleet_view
        .set(proxenos_kernel::stoa::FleetViewHandle {
            view: fleet_view.clone(),
            route_merge: use_fleet_inference,
        });
    // gortyn/2.2 P2-11: the ssh host-key pin store, on every daemon (mesh
    // or not — the fleet_view idiom); the ssh doors refuse `unavailable`
    // when it is unset, so this set is load-bearing.
    let _ = kernel.ssh_pins.set(ssh_pins.clone());
    // gortyn/3.2 S9: the state dir, the N12 hook-path warn's third hook. Any
    // bind over it, read-only included, exposes every sandbox's control
    // sockets; a writable bind also exposes the daemon's store to changes.
    // Advisory: unset only silences that one hook.
    //
    // ABSOLUTE, because N12's overlap rule is lexical and a bind path is
    // absolute: a relative `--state-dir` would never overlap one, and the warn
    // would silently never fire (review F-53). `..` is left for N12's own
    // normalizer; this fails only on an unreadable working directory, where
    // the hook keeps the spelling as given.
    let n12_state_dir = std::path::absolute(&state_dir).unwrap_or_else(|_| state_dir.clone());
    let _ = kernel.state_dir.set(n12_state_dir);
    // The app's Setup shows it (release-readiness t7/18).
    #[cfg(target_os = "linux")]
    if let Some(reason) = sandbox_unavailable_reason {
        let _ = kernel.sandbox_unavailable_reason.set(reason);
    }
    // release-readiness future/0141 B-lite: the managed harness folder
    // collection, from this daemon's environment (`HOME`; `LOCALAPPDATA` on
    // Windows, never the roaming profile). An unavailable location is kept as
    // the reason, which a launch that needs the folder reports.
    let collection = proxenos_recipes::harness_folder::collection_dir(
        cfg!(windows),
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .as_deref(),
        std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .as_deref(),
    );
    // release-readiness T13 (Q5): its other spellings too, once, so the
    // launch's collection refusal catches a collection-side alias (`/home` ->
    // `/var/home`) — the runtime-dir precedent below.
    proxenos_kernel::harness_folder::record_collection(&kernel, collection);

    // On Unix the UDS listener also writes a discovery file; on Windows the
    // named-pipe name is well-known (`proxenos_ipc::host_pipe_name()`, the fixed
    // default outside a test build), so there is no on-disk discovery artifact
    // — clients connect by name.
    #[cfg(unix)]
    let listener = {
        let discovery_path = state_dir.join("socket-path");
        Listener::bind(socket_path, discovery_path)
            .await
            .map_err(|error| socket_refusal(error, &state_dir))?
    };
    #[cfg(windows)]
    let listener = Listener::bind_pipe(pipe_name).context("bind IPC named-pipe listener")?;

    // gortyn/4.4: the runtime directory, the N12 hook-path warn's fourth hook —
    // where this daemon's owner-authority listeners live (this socket, and the
    // host agent door beside it). Taken from the listener's ACTUAL path, never
    // re-derived from the environment. Advisory: unset (Windows — a named pipe
    // has no directory) only silences that one hook.
    //
    // BOTH spellings, because the overlap rule is lexical: the daemon's string
    // on macOS is `/var/folders/…/T` and `/var` is a symlink, so an operator's
    // bind of `/private/var/folders/…/T` would otherwise reach the door with
    // no WARN. One `canonicalize` at startup, never a probe per create. An
    // exported-but-empty XDG_RUNTIME_DIR makes the parent the EMPTY path,
    // which lexically overlaps everything — not a hook, so not set.
    #[cfg(unix)]
    if let Some(runtime_dir) = listener.socket_path().parent()
        && runtime_dir.is_absolute()
    {
        let mut spellings = vec![runtime_dir.to_path_buf()];
        if let Ok(canonical) = std::fs::canonicalize(runtime_dir)
            && canonical != runtime_dir
        {
            spellings.push(canonical);
        }
        let _ = kernel.runtime_dir.set(spellings);
        // With the directory, the hook names the two listeners in it exactly
        // (the door is derived from this name): a bind BELOW the directory
        // that names neither reaches neither, and is not warned about.
        if let Some(name) = listener.socket_path().file_name() {
            let _ = kernel.ipc_socket_name.set(name.to_owned());
        }
    }

    // gortyn/4.4 P4-48: an unset seat means no door, so a socket an earlier run
    // left behind is removed. AFTER the IPC bind, and named from the listener's
    // ACTUAL path: a daemon that fails before owning the runtime directory's
    // name never unlinks a neighbour's door. A leftover is exactly the shape
    // that makes a still-installed `IdentityAgent` line hide the operator's own
    // keys instead of failing loudly. Never fails startup.
    #[cfg(unix)]
    //
    // Only in a directory whose SHAPE the door's bind would accept
    // (`verify_parent`: a real directory, this uid's, private). The set-key
    // path's other early refusal, PLACEMENT (the runtime directory at or under
    // --state-dir), is not applied here: this clear judges the directory, not
    // where it sits.
    if launch.ssh_agent_forward_seat.is_none()
        && let Some(door) = proxenos_ipc::agent_door_socket_path(listener.socket_path())
        && let Some(runtime_dir) = door.parent()
        && agent::host_door::verify_parent(runtime_dir, uid).is_ok()
    {
        config::clear_leftover_door_socket(&door);
    }
    // gortyn/phase-8 code security review, W37: the same moment on Windows,
    // where a pipe leaves nothing to clear but its NAME is world-creatable —
    // a twin listed while the key is unset is another process's, and a
    // leftover `IdentityAgent` line hands it the owner's agent requests.
    // WARN only (no door is configured); after the IPC bind, as on Unix, and
    // named from the pipe this daemon actually bound.
    #[cfg(windows)]
    if launch.ssh_agent_forward_seat.is_none()
        && let Some(door) = proxenos_ipc::agent_door_pipe_name(listener.socket_path())
        && let Some(warning) =
            agent::host_door::unset_door_pipe_warning(&door, proxenos_ipc::pipe_exists(&door))
    {
        tracing::warn!(target: "agent", pipe = %door.display(), "{warning}");
    }

    // Phase 4 / milestone 4.5b: a daemon-startup vsock listener is
    // the correct pattern on Linux (where vsock is a generic kernel
    // socket type and a host process can pre-bind CID=2:port=52000
    // for future guests to dial in). On macOS the same pattern
    // structurally cannot work: vsock is not a generic AF_VSOCK
    // socket — it is per-VM, mediated by the Virtualization framework
    // (AVF). The host-side endpoint exists only as a
    // `VZVirtioSocketListener` installed on a specific running VM's
    // `VZVirtioSocketDevice`; no entitlement or codesign config
    // changes that. So the bind below returns ENODEV every time on
    // macOS, regardless of build profile. We keep the attempt + the
    // explanatory WARN for forensic clarity; the real listeners are
    // installed per-VM in `NativeMacOsVmBackend::create()` (4.5c).
    //
    // On Linux this stays None: a Firecracker guest's vsock dial
    // arrives on that VM's own mux socket, which the backend binds
    // in `create()`.
    #[cfg(target_os = "macos")]
    let vsock_listener = match Listener::bind_vsock(2, 52000).await {
        Ok(l) => {
            tracing::info!(
                cid = 2,
                port = 52000,
                "vsock listener bound (unexpected on macOS — see main.rs comment; per-VM listeners still install in create())"
            );
            Some(l)
        }
        Err(e) => {
            tracing::warn!(
                error = %e,
                "macOS vsock generic-bind unavailable as expected; \
                 per-VM VZVirtioSocketListener installs at VM start time. \
                 This WARN is informational, not an operational failure."
            );
            None
        }
    };
    #[cfg(not(target_os = "macos"))]
    let vsock_listener: Option<Listener> = None;

    // gortyn/2.1: close-flow rows originate in synchronous stream drop
    // guards. Keep their append pump separate from `tasks`: shutdown first
    // drains every producer-owning connection task, then drops the kernel's
    // dialer producer and awaits this pump before closing the shared DB pool.
    #[cfg(feature = "mesh")]
    let (ssh_flow_audit, ssh_flow_audit_task) = ssh::start_flow_audit(audit.clone());

    let mut tasks: JoinSet<()> = JoinSet::new();

    // Graceful-shutdown trigger: SIGINT/SIGTERM on Unix, Ctrl-C on Windows
    // (Windows has no SIGTERM; the SCM-service stop path is M12.5b).
    #[cfg(unix)]
    let mut sigint = signal(SignalKind::interrupt()).context("install SIGINT handler")?;
    #[cfg(unix)]
    let mut sigterm = signal(SignalKind::terminate()).context("install SIGTERM handler")?;
    #[cfg(windows)]
    let mut ctrl_c = std::pin::pin!(tokio::signal::ctrl_c());

    // gortyn/1.1 (ADR 0029): the grant use-ledger's prune sweep. Spawned on
    // every seat, mesh or not — the ledger is seat-local durable state, and a
    // seat that leaves the fleet still holds whatever rows it accumulated while
    // it was in it.
    tasks.spawn(grants::prune_task(
        grant_ledger,
        grants::GRANT_PRUNE_INTERVAL,
        shutdown.clone(),
    ));

    // Logs `host_resumed` when the host was asleep, so the relay and peer
    // resets every wake produces are attributable. On every seat, mesh or not.
    let host_resume = host_clock::HostResumeSlot::default();
    // On a mesh seat each wake is also reported to the supervisor (forwarded
    // below once it exists), which retires the cached ssh connections a long
    // sleep killed (owed/release-readiness/t13/12).
    #[cfg(feature = "mesh")]
    let (resume_tx, resume_rx) = tokio::sync::mpsc::channel::<Duration>(4);
    // Taken by the mesh block when the supervisor starts; dropped after it
    // otherwise, so the clock task's report fails Closed instead of filling a
    // queue nothing reads.
    #[cfg(feature = "mesh")]
    let mut resume_rx = Some(resume_rx);
    #[cfg(feature = "mesh")]
    let resume_tx = Some(resume_tx);
    #[cfg(not(feature = "mesh"))]
    let resume_tx = None;
    tasks.spawn(host_clock::resume_watch_task(
        host_resume.clone(),
        resume_tx,
        shutdown.clone(),
    ));

    // v1.0/phase-2 (2.4): the periodic pool-registry reconcile — the daemon's
    // first background task (cross-platform; plain HTTP, not a sandbox backend).
    // A tokio interval's first tick fires immediately, so this doubles as the
    // startup probe; `reconcile_pools` is failure-isolated per backend, so a
    // slow/down backend never blocks startup or starves the others.
    {
        let registry = pool_registry.clone();
        let shutdown = shutdown.clone();
        let interval = Duration::from_secs(launch.pool_probe_interval_secs.max(1));
        // The same adapter set + resolver the kernel holds (shared Arc); the
        // reconcile passes them by slice/ref.
        let adapters = backend_adapters.clone();
        let resolver = credential_resolver.clone();
        tasks.spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            // Don't burst missed ticks after a slow pass — wait `interval`
            // between passes.
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => break,
                    _ = ticker.tick() => {
                        match reconcile_pools(&registry, &adapters, &resolver).await {
                            // (adapters: Arc<[…]> derefs to the &[…] slice;
                            // resolver: Arc<CredentialResolver> to &CredentialResolver.)
                            Ok(r) => tracing::debug!(
                                backends = r.backends_probed,
                                reachable = r.backends_reachable,
                                upserted = r.pools_upserted,
                                removed = r.pools_removed,
                                "pool reconcile pass complete"
                            ),
                            Err(e) => tracing::warn!(error = %e, "pool reconcile pass failed"),
                        }
                    }
                }
            }
            tracing::debug!("pool probe loop stopped");
        });
    }

    // v1.0/phase-7: the opt-in inference-endpoint host listener — a second
    // background task (the pool-probe block above is the first). Off unless
    // PROXENOS_HTTP_LISTEN is set; loopback-only, validated HERE so a bad value
    // fails startup (the task's own guard is defense-in-depth, but a task error
    // only warns). Serves the same axum router the per-sandbox channel feeds in
    // 7.4; 7.2 wired live non-streaming dispatch behind these surfaces.
    if let Some(listen) = &launch.http_listen {
        let addr: std::net::SocketAddr = listen.parse().with_context(|| {
            let value = if proxenos_ipc::shows_a_key(listen) {
                "the value is left out, it would show a key".to_string()
            } else {
                format!("{listen:?}")
            };
            format!(
                "parse --http-listen / PROXENOS_HTTP_LISTEN / config.toml http_listen \
                 ({value}) as an IP:port socket address"
            )
        })?;
        if !addr.ip().is_loopback() {
            anyhow::bail!(
                "PROXENOS_HTTP_LISTEN must be a loopback address (got {addr}); \
                 the inference endpoint never listens off-box in v1"
            );
        }
        // future/0179: without a usable key the listener does not start.
        if let Some(access) = http_key::access_at_start(&state_dir, launch.http_listen_require_key)
        {
            let state = endpoint_state.clone().with_host_access(access);
            let shutdown = shutdown.clone();
            tasks.spawn(async move {
                if let Err(e) = proxenos_endpoint::serve_host_listener(addr, state, shutdown).await
                {
                    tracing::warn!(error = %e, "inference endpoint host listener stopped with error");
                }
                tracing::debug!("inference endpoint host listener stopped");
            });
            tracing::info!(%addr, "inference endpoint host listener enabled");
        }
    }

    // byzantion/1.3: the mesh connection supervisor — teardown-on-revocation
    // + presence/keepalive over the iroh endpoint. `start` is a HARD startup
    // gate (transport-key custody, the REQUIRED pinned root, the bind): the
    // operator asked for mesh, so a half-working mesh fails proxd startup
    // rather than limping. The supervisor logs `mesh_started` naming the
    // resolved verifier policy; everything after start rides the task loop.
    #[cfg(feature = "mesh")]
    if let Some(mesh_file) = mesh_file {
        // byzantion/10.5a: resolved before the table is consumed; the seat's
        // relay-entitlement posture. Defaults alone are DORMANT — nothing here
        // makes a call until a managed relay is actually in the seat's
        // posture.
        let entitlement_settings = entitlement::Settings::resolve(mesh_file.entitlement.as_ref());
        // gortyn/1.1: read BEFORE the move — the handler is wired further down,
        // once the resolved config exists. gortyn/2.1 adds the handler's two
        // bridge knobs, defaulted here (the wiring-time-default convention).
        let serve_ssh = mesh_file.serve_ssh.unwrap_or(false);
        // gortyn/4.2: read before the move, like its `serve_ssh` sibling. Its
        // two prerequisites were already refused at startup, so `true` here
        // means the handler can be built.
        let serve_ssh_agent = mesh_file.serve_ssh_agent.unwrap_or(false);
        // future/0102: on unless it says false, so that a revocation spreads by itself.
        let serve_signed_state = mesh_file.serve_signed_state.unwrap_or(true);
        let ssh_host_keys_dir = mesh_file
            .ssh_host_keys_dir
            .clone()
            .unwrap_or_else(|| default_ssh_host_keys_dir(cfg!(windows)));
        let ssh_target_port = mesh_file
            .ssh_target_port
            .map(std::num::NonZeroU16::get)
            .unwrap_or(22);
        let mut cfg = mesh::config_from_file(mesh_file, &state_dir)
            .context("resolve the [mesh] config table")?;
        cfg.root_sha256 = root_sha256;
        // H7's wake channel: capacity 1, so a full channel already means "a
        // refetch is pending" and a second deny needs no queue slot.
        let (forced_tx, forced_rx) = tokio::sync::mpsc::channel(1);
        cfg.entitlement_refresh = Some(forced_tx);
        // byzantion/2.1: the audit pump — the supervisor surfaces
        // consequential lifecycle facts (snapshot installed/rejected, peer
        // removed) and the DAEMON appends the three mesh.* kinds,
        // kernel-initiated, onto the seat's chain.
        let (events_tx, events_rx) = tokio::sync::mpsc::unbounded_channel();
        cfg.events = Some(events_tx);
        tasks.spawn(mesh::audit_pump(audit.clone(), events_rx));
        // release-readiness t13/215: the list this seat installs is there
        // again after a restart.
        let (saved_list, list_writer) =
            kept_list::keep_member_list(&mut cfg, &state_dir.join("mesh"));
        tasks.spawn(list_writer);
        // gortyn/1.1: hand the supervisor the SAME membership handle the grant
        // plane holds, so the seat the plane resolves and the set the mesh
        // serves against can never be two different things. The supervisor
        // stays the one writer; the plane only reads.
        cfg.authorized = Some(grant_membership.clone());
        // byzantion/3.2: the serving-side stoa handler — the stoa ALPN binds
        // IFF this is Some (fail-closed). The handler needs the seat's own
        // endpoint id for the clause-4 audience resolution; the transport
        // key is created here on first start and re-read by start() (the
        // load is idempotent, same custody checks).
        let local_id = proxenos_mesh::load_or_create_transport_key(&cfg.transport_key_path)
            .context("load the mesh transport key")?
            .endpoint_id();
        // byzantion/4.2: `[mesh].serve_inference` gates the query_pools op
        // arm AND the `inference` directory flag — one resolved value
        // (`cfg.advertise_inference`) feeds both, so the handler and the
        // published flag can never disagree.
        cfg.stoa_handler = Some(std::sync::Arc::new(stoa::KernelStoaHandler::new(
            kernel.clone(),
            local_id,
            cfg.advertise_inference,
        )));
        // byzantion/4.3: the serving-side inference handler — the inference
        // ALPN binds IFF this is Some (fail-closed). Wired from the SAME
        // resolved value as the query_pools arm and the directory flag
        // (`cfg.advertise_inference` = `[mesh].serve_inference`), so the
        // bind, the flag, and both serving arms can never disagree.
        if cfg.advertise_inference {
            cfg.inference_handler = Some(std::sync::Arc::new(
                inference::KernelInferenceHandler::new(endpoint_state.clone(), local_id),
            ));
        }
        // gortyn/1.1 (ADR 0029): the serving-side ssh admission handler — the
        // ssh ALPN binds IFF this is Some (fail-closed), and the grant sweep's
        // retention clause is gated on the SAME object, so admission and
        // retention cannot be configured apart. Absent = SERVING OFF: a seat
        // that does not set `serve_ssh` offers no ssh ALPN and accepts no
        // inbound `ConnKind::Ssh` connection. The independently installed
        // outbound dial seam remains live: a dialer-only seat may hold
        // `WeDialed` ssh connections, but those register as `Serving::Nothing`
        // and give it no serving authority.
        //
        // Deliberately NOT gated on the grant posture. Arming ssh on an `off`
        // seat is inert-by-REFUSAL rather than inert-by-absence: the plane
        // answers `no_grant_set` and every admission is refused. Gating the
        // bind on the posture instead would make an operator's `serve_ssh =
        // true` silently do nothing, which is the failure mode
        // `Settings::resolve` already refuses startup over in the other
        // direction.
        if serve_ssh {
            let port_owner = ssh_listener::for_this_platform();
            if let Some(owner) = &port_owner {
                // A task of its own: the start does not wait for Windows' answer.
                tasks.spawn(ssh_listener::warn_at_start(owner.clone(), ssh_target_port));
            }
            cfg.ssh_handler = Some(std::sync::Arc::new(ssh::KernelSshHandler::new(
                grant_plane.clone(),
                audit.clone(),
                ssh_flow_audit.clone(),
                ssh_host_keys_dir,
                ssh_target_port,
                port_owner,
            )));
        }
        // gortyn/4.2: the key-holding seat, on the same fail-closed binding —
        // the ALPN is offered IFF this handler is configured, so an
        // unconfigured seat is UNREACHABLE on this plane rather than merely
        // refusing on it. Like `ssh_handler` it is deliberately NOT gated on
        // the grant posture: the tenant is inert by REFUSAL, not by absence,
        // and for a peer requester that refusal is enforced at every posture.
        //
        // Windows too since gortyn/8.2 (P8-14): the handler dials the same
        // upstream the local door names, a pipe there (8.1).
        if serve_ssh_agent {
            let upstream = launch
                .ssh_agent_socket
                .clone()
                .expect("serve_ssh_agent without an upstream refuses at startup");
            cfg.ssh_agent_handler = Some(std::sync::Arc::new(
                mesh_ssh_agent::KernelSshAgentHandler::new(
                    grant_plane.clone(),
                    audit.clone(),
                    ssh_pins.clone(),
                    upstream,
                    local_id,
                    agent_work.clone(),
                ),
            ));
            mesh_ssh_agent::warn_live_requester_rows(&grant_plane);
        }
        let (grant_set_keeper, grant_set_writer) = grants::keep_grant_set(&state_dir.join("mesh"));
        let seat_states = std::sync::Arc::<proxenos_kernel::seat_states::SeatStates>::default();
        let _ = kernel.seat_states.set(seat_states.clone());
        let keryx_asked = std::sync::Arc::new(keryx_task::Asked::new(seat_states));
        // Sets that other machines hand over, to the one task that installs them. One at
        // a time is under way.
        let (peer_sets_tx, peer_sets_rx) = tokio::sync::mpsc::channel(1);
        // future/0102: on every mesh seat. The protocol is offered only if the seat
        // has a capability key too.
        cfg.keryx_handler = Some(std::sync::Arc::new(keryx::KernelKeryxHandler::new(
            grant_plane.clone(),
            grant_set_keeper.record().clone(),
            saved_list,
            keryx_asked.clone(),
            audit.clone(),
            local_id,
            keryx::Serves {
                ssh: serve_ssh,
                ssh_agent: serve_ssh_agent,
                signed_state: serve_signed_state,
            },
            peer_sets_tx,
        )));
        let capability_key_path = cfg.capability_key_path.clone();
        // byzantion/10.5a: `start` consumes the config — so capture the
        // refresh task's inputs first. `relay_urls` is the bootstrap half of
        // the dormancy gate (contract resolution 1). The root it POSTs comes
        // from the started supervisor instead (R4b, below).
        let entitlement_inputs = (cfg.relay_urls.clone(), state_dir.join("mesh"));
        // gortyn/1.1: the grant-set poller's cadence, captured for the same
        // reason — `start` consumes the config. `poll_interval` is ONE knob for
        // the snapshot and the grant set alike: a seat's two signed artifacts
        // arrive by the same courier and there is no reason for an operator to
        // tune two cadences. Its root anchor is NOT captured: it is the
        // supervisor's own (#676 round 1, below).
        let grant_poll_interval = cfg.poll_interval;
        let supervisor = proxenos_mesh::MeshSupervisor::start(cfg)
            .await
            .map_err(|e| match e {
                proxenos_mesh::MeshStartError::OtherRoot { .. } => {
                    anyhow::Error::new(e).context(join_file::unusable(&state_dir))
                }
                e => e.into(),
            })
            .context("start the mesh supervisor")?;
        // byzantion/4.3: land the outbound handle into the dialer the
        // endpoint state already carries (the divert seam goes live here).
        if let Some(dialer) = &mesh_inference_dialer {
            dialer.install(supervisor.inference_client());
        }
        // byzantion/3.2: the outbound dialer into the kernel's OnceLock seam
        // (the kernel was built first; the handler wraps it; the dialer
        // closes the loop). Capability-key presence is static per daemon run.
        let dialer = stoa::MeshPeerAuditDialer::new(
            supervisor.stoa_client(),
            supervisor.capability_key().is_some(),
            capability_key_path,
        );
        let _ = kernel.peer_audit.set(std::sync::Arc::new(dialer));
        // byzantion/6.1: the mesh-status read's source — wired whenever mesh
        // is on (the dialer's discipline, NOT the puller's opt-in gate): the
        // tag-98 read answers on every mesh seat.
        let _ = kernel
            .mesh_status
            .set(std::sync::Arc::new(stoa::MeshStatusAdapter::new(
                supervisor.mesh_status_client(),
                // gortyn/2.2: the bound sockets ride tag 98 (field 10) so a
                // same-host peer can discover this seat's port without
                // scraping logs.
                supervisor.bound_sockets(),
                // The last host wake rides tag 98 (field 11), so the app can
                // show why this seat's peers all went `gone` at once.
                host_resume.clone(),
            )));
        // gortyn/2.1 P2-2: the outbound ssh dial seam — wired whenever mesh
        // is on (the mesh_status discipline, NOT gated on serve_ssh: a
        // dialer-only seat is legal; the ALPN offer gates only the SERVING
        // side).
        let ssh_dialer: std::sync::Arc<dyn proxenos_kernel::ssh::SshDialer> = std::sync::Arc::new(
            ssh::MeshSshDialer::new(supervisor.ssh_client(), ssh_flow_audit.clone()),
        );
        // gortyn/5.3 P5-2c: the egress branch dials through the SAME dialer
        // and pin store as the host door — two doors, one dialer — so it goes
        // live exactly where the host door does. The adapter holds the dialer
        // weakly: the kernel stays its one owner, so dropping the kernel at
        // shutdown still releases the flow-audit producer the drain waits on.
        let _ = mesh_dial_slot.set(std::sync::Arc::new(
            proxenos_kernel::ssh_egress::EgressMeshAdapter::new(
                &ssh_dialer,
                ssh_pins.clone(),
                Some(grant_plane.clone()),
            ),
        ));
        let _ = kernel.ssh_dialer.set(ssh_dialer);
        // gortyn/4.3: the forwarding door's dial seam — wired whenever mesh
        // is on, like the ssh one and for its reason: a dialer-only seat is
        // legal, and `serve_ssh_agent` gates only the SERVING side. Every
        // platform since gortyn/8.3 (the Windows host pipe door).
        #[cfg(feature = "mesh")]
        let _ = agent_forwarder.set(std::sync::Arc::new(
            agent::mesh_forward::MeshAgentForwarder::new(supervisor.agent_client()),
        ));
        // byzantion/10.5a: the voucher refresh task. Spawned on every mesh
        // seat, like the status wiring and for the same reason — the gate that
        // decides whether it does anything is the seat's relay POSTURE, not a
        // config opt-in, so a ceremony that adds a managed relay starts the
        // fetches without a config edit.
        //
        // R4b (`docs/future/0215`): the task POSTs the FULL SEC1 root key the
        // supervisor pinned (the hash preimage is the endpoint's auth bar) and
        // settles the cache from the supervisor's judgment — one value, never
        // a second read of `root_pub_path`, so a root file swapped during boot
        // cannot make the voucher fetched and the voucher judged name
        // different roots.
        {
            let (bootstrap_urls, mesh_dir) = entitlement_inputs;
            let status = supervisor.mesh_status_client();
            let relay_auth = supervisor.relay_auth_client();
            let token = shutdown.clone();
            tasks.spawn(entitlement::refresh_task(
                entitlement_settings,
                mesh_dir,
                supervisor.voucher_judgment(),
                relay_auth,
                move || {
                    let status = status.clone();
                    let bootstrap_urls = bootstrap_urls.clone();
                    async move {
                        let relays = status.status().await.ok()?.relays?;
                        Some(entitlement::Posture {
                            bootstrap_active: relays.bootstrap_active,
                            effective: relays.effective.into_iter().map(|r| r.url).collect(),
                            bootstrap_urls,
                        })
                    }
                },
                forced_rx,
                token,
            ));
        }
        // future/0102: ask every member what it has, whatever this seat serves.
        {
            let status = supervisor.peer_status_client();
            let client = supervisor.keryx_client();
            let list_len = supervisor.installed_list_len();
            let sets = grant_set_keeper.record().clone();
            let (plane, record) = (grant_plane.clone(), sets.clone());
            let polled_after = supervisor.list_was_polled_after();
            tasks.spawn(keryx_task::ask_members(
                grant_plane.clone(),
                keryx_asked.clone(),
                supervisor.capability_key().is_some(),
                move || {
                    let status = status.clone();
                    async move {
                        let peers = status.peers().await.unwrap_or_default();
                        let present = peers.into_iter().filter(|peer| peer.present);
                        present.map(|peer| peer.endpoint_id).collect()
                    }
                },
                move || {
                    let set = sets.in_force().map_or(0, |set| set.bytes.len());
                    [list_len(), set].map(|len| len > proxenos_mesh::keryx::MAX_GIFT_LEN)
                },
                move || keryx_task::set_waits(&plane, &record, &polled_after),
                move |peer| {
                    let client = client.clone();
                    async move { client.exchange(peer).await }
                },
                shutdown.clone(),
            ));
        }
        // byzantion/4.2: the fleet-view puller — a kernel periodic task on
        // the reconcile_pools idiom (immediate first tick), gated on the
        // operator's `use_fleet_inference` opt-in.
        if use_fleet_inference {
            let mut puller = fleet::FleetPuller::new(
                supervisor.peer_status_client(),
                supervisor.stoa_client(),
                fleet_view.clone(),
                audit.clone(),
            );
            let token = shutdown.clone();
            tasks.spawn(async move {
                let mut ticker = tokio::time::interval(fleet_poll);
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        biased;
                        _ = token.cancelled() => break,
                        _ = ticker.tick() => puller.pass().await,
                    }
                }
                tracing::debug!(target: "mesh", "fleet puller stopped");
            });
        }
        // gortyn/1.1 (ADR 0029): the grant-set file poller.
        //
        // Spawned HERE rather than beside the plane itself because the
        // INSTALLER needs two things the plane does not: the pinned root anchor
        // to verify against, and a snapshot-bound seat identity to
        // scope-verify with. A mesh-off seat has neither, so it keeps a plane
        // that honestly answers "nothing installed" instead of a task that
        // could only ever park. Install still runs in every ENFORCEMENT posture,
        // `off` included — posture is not the gate, enrollment is.
        //
        // Its root anchor is the supervisor's own copy (#676 round 1): the bytes
        // `start` read in custody, after the sharing retry, and anchored the
        // install gate on, refusing startup had that read failed. ONE root: no
        // second read that could disagree with it, or fail into a seat that
        // runs with no poller and so denies every grant under `on`.
        //
        // future/0102: the sets that other machines hand over, through the same
        // gate with the same sweep.
        let peer_sets = grants::PeerSets::new(
            grant_plane.clone(),
            audit.clone(),
            supervisor.root_pub_sec1(),
            Some(supervisor.grant_sweep_client()),
            serve_ssh_agent,
            grant_set_keeper.clone(),
            keryx_asked,
        );
        tasks.spawn(peer_sets.run(peer_sets_rx, shutdown.clone()));
        // The set it installs is there again after a restart: the writer of
        // the seat's own kept set ends when the poller and the task above,
        // which hold a keeper each, have ended.
        tasks.spawn(grant_set_writer);
        tasks.spawn(grants::grant_set_file_task(
            grant_plane.clone(),
            audit.clone(),
            supervisor.root_pub_sec1(),
            grant_settings.set_path.clone(),
            grant_poll_interval,
            // gortyn/1.1 Chunk D (ADR 0029 decision 4): the install-triggered
            // sweep — a strictly-newer install wakes the supervisor's sweep so
            // a revocation-by-omission never waits out a poll tick.
            Some(supervisor.grant_sweep_client()),
            serve_ssh_agent,
            kept_grant_set,
            grant_set_keeper,
            shutdown.clone(),
        ));
        // owed/release-readiness/t13/12: forward proxd's wakes to the loop.
        // Ends when the clock task (the sender) ends at shutdown.
        let resumes = supervisor.host_resume_client();
        if let Some(mut resume_rx) = resume_rx.take() {
            tasks.spawn(async move {
                while let Some(slept) = resume_rx.recv().await {
                    resumes.host_resumed(slept).await;
                }
            });
        }
        let token = shutdown.clone();
        tasks.spawn(supervisor.run(token));
    }

    // No supervisor took the wake channel: close it (see its creation).
    #[cfg(feature = "mesh")]
    drop(resume_rx);

    // gortyn/4.4 (P4-48, P4-51): the HOST agent door. Deliberately AFTER the
    // mesh block and BEFORE "ready".
    //
    // After, because "equal to the local seat" can only be judged once the
    // boot snapshot has installed — that happens synchronously inside
    // `MeshSupervisor::start`, so `seat_device_uuid()` is `None` until it
    // returns. Before "ready", because a line that says the daemon is up must
    // not precede a door that is about to refuse startup.
    //
    // `refuse_forward_seat_if_local` runs FIRST. Nothing in the types enforces
    // that — the bind takes neither the check's output nor the seat — so the
    // order is pinned by `the_local_seat_check_precedes_the_bind_in_main`, a
    // scrape of this file. The door is bound
    // even when the forwarder slot is still empty: a request then refuses
    // `peer_unreachable`, exactly as a sandbox door's would.
    #[cfg(unix)]
    if let Some(seat) = launch.ssh_agent_forward_seat.as_ref() {
        config::refuse_forward_seat_if_local(seat, grant_plane.seat_device_uuid().as_deref())?;
        // The LISTENER's path, not a second derivation from the environment:
        // the door is the sibling of the socket this daemon actually bound.
        let path = agent::host_door::door_path_beside(listener.socket_path())?;
        let socket = agent::host_door::bind_door_socket(&path, uid).await?;
        let door = std::sync::Arc::new(agent::host_door::HostDoor::new(seat.device_uuid.clone()));
        let doors = agent_doors.clone();
        let arm = door.clone();
        let handle = agent::open_door(&shutdown, &agent_work, move |stream, stop| {
            let doors = doors.clone();
            let arm = arm.clone();
            async move { doors.serve_host(&arm, stream, stop).await }
        });
        tracing::warn!(
            target: "agent",
            seat = %seat.device_uuid,
            source = seat.source.describe(),
            path = %path.display(),
            "the host agent door is OPEN: every process at this uid can ask the \
             named seat to sign, under the owner's capabilities, and its requests \
             are indistinguishable from the operator's own"
        );
        let reader = std::sync::Arc::new(agent::host_door::real_peer_uid);
        // IN `tasks`, like every other long-lived loop: the shutdown drain
        // then waits for it, so `DoorSocket`'s identity-checked unlink runs
        // BEFORE `store.close()` rather than racing a successor daemon, and
        // a panic in the loop is WARNed instead of vanishing.
        let stop = shutdown.clone();
        tasks.spawn(async move {
            agent::host_door::run_door_accept_loop(socket, handle, reader, stop).await;
        });
    }
    // gortyn/8.3 (P8-17, P8-18): the Windows door — the SAME block for a pipe,
    // in the same order and for the same reasons: the local-seat check first,
    // then the bind, then the accept loop in `tasks`, all before "ready". The
    // door is the twin of the pipe this daemon actually bound, bound by the
    // host pipe's own call (owner + `LocalSystem` DACL); a name another
    // process holds refuses startup at the bind, as the early listing would
    // have. A pipe has no file to clean up: the name goes with the listener.
    #[cfg(windows)]
    if let Some(seat) = launch.ssh_agent_forward_seat.as_ref() {
        config::refuse_forward_seat_if_local(seat, grant_plane.seat_device_uuid().as_deref())?;
        let door_pipe = agent::host_door::door_pipe_beside(listener.socket_path())?;
        let door_listener = agent::host_door::bind_door_pipe(&door_pipe)?;
        let identity = agent::host_door::DoorPipeIdentity::this_process()?;
        let door = std::sync::Arc::new(agent::host_door::HostDoor::new(seat.device_uuid.clone()));
        let doors = agent_doors.clone();
        let arm = door.clone();
        let handle = agent::open_door(&shutdown, &agent_work, move |stream, stop| {
            let doors = doors.clone();
            let arm = arm.clone();
            async move { doors.serve_host(&arm, stream, stop).await }
        });
        tracing::warn!(
            target: "agent",
            seat = %seat.device_uuid,
            source = seat.source.describe(),
            pipe = %door_pipe.display(),
            "the host agent door is OPEN: every process of this account, in any \
             session, can ask the named seat to sign, under the owner's \
             capabilities, and its requests are indistinguishable from the \
             operator's own"
        );
        // The loop ends only on `stop`; a panic ending it early would free
        // the door's name while proxd keeps serving, so the guard shuts proxd
        // down instead (gortyn/phase-8 review W14).
        let stop = shutdown.clone();
        let fail_stop = agent::host_door::DoorFailStop::arm(shutdown.clone());
        tasks.spawn(async move {
            let _fail_stop = fail_stop;
            agent::host_door::run_door_pipe_accept_loop(door_listener, handle, identity, stop)
                .await;
        });
    }

    tracing::info!(
        state_dir = %state_dir.display(),
        socket = %listener.socket_path().display(),
        version = env!("CARGO_PKG_VERSION"),
        "ready"
    );

    // Set when a task cancelled `shutdown` itself (a fail-stop guard,
    // `agent::host_door::DoorFailStop`), so proxd exits non-zero after the
    // ordinary drain.
    let mut fail_stopped = false;
    loop {
        tokio::select! {
            biased;
            // tokio's select! does not accept #[cfg] on its branches, so the
            // platform shutdown trigger is unified into one arm with the cfg
            // inside this async block: SIGINT/SIGTERM on Unix, Ctrl-C on Windows.
            _ = async {
                #[cfg(unix)]
                tokio::select! {
                    _ = sigint.recv() => {}
                    _ = sigterm.recv() => {}
                }
                #[cfg(windows)]
                {
                    let _ = ctrl_c.as_mut().await;
                }
            } => {
                tracing::info!("shutdown signal received");
                break;
            }
            // Nothing cancels `shutdown` before this loop ends except a
            // fail-stop guard, which has logged its ERROR (review W14).
            () = shutdown.cancelled() => {
                fail_stopped = true;
                break;
            }
            // Reap before accepting more work. With a biased select, placing
            // this after always-ready listeners lets an accept backlog starve
            // it indefinitely. The `Some` pattern disables the arm while the
            // set is empty, so this ordering cannot spin.
            Some(res) = tasks.join_next() => {
                if let Err(e) = res {
                    tracing::warn!(error = %e, "connection task panicked or was cancelled");
                }
            }
            res = listener.accept() => {
                spawn_accept(res, &kernel, &shutdown, &mut tasks);
            }
            // Vsock listener arm: when `vsock_listener` is None
            // (Linux daemons), this future is never-ready
            // (`pending()`), so the select! biases away from it
            // and the arm is effectively absent. On macOS it
            // accepts AVF guest connections.
            res = async {
                match &vsock_listener {
                    Some(l) => l.accept().await,
                    None => std::future::pending().await,
                }
            } => {
                spawn_accept(res, &kernel, &shutdown, &mut tasks);
            }
        }
    }

    // D9 (the AVF build of the release-readiness harness image): AVF VMs die
    // with this process, and launchd SIGKILLs it 50 s after its SIGTERM
    // (`ExitTimeOut` in both plists), or 5 s after it on an install registered
    // before that, until it is registered again. So the harness images are
    // flushed FIRST, bounded, while every control channel is still up. A no-op
    // when no VM carries an image. Ahead of the shutdown segment below, which
    // takes no platform gate
    // (`main_drains_agent_producers_and_writers_before_closing_the_store_on_every_platform`).
    #[cfg(target_os = "macos")]
    if let Some(backend) = &avf_backend {
        backend.flush_harness_images_before_exit().await;
    }

    tracing::info!("shutdown requested");
    shutdown.cancel();
    drop(listener);
    drop(vsock_listener);

    let drained = tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(res) = tasks.join_next().await {
            if let Err(e) = res {
                tracing::warn!(error = %e, "task panicked or was cancelled");
            }
        }
    })
    .await;
    if drained.is_err() {
        tracing::warn!("drain timeout; aborting remaining tasks");
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }

    drop(kernel);
    // The cancel above ended every egress tunnel, each on a task of its own
    // that `tasks` does not hold. Bounded, and so ahead of the wait below,
    // which is not.
    proxenos_sandbox::egress::wait_for_closing_records(
        &egress_work,
        proxenos_sandbox::egress::CLOSING_RECORDS_WAIT,
    )
    .await;
    // A cancelled agent request may leave a spent verdict or judged row in
    // a detached worker. Door tasks and the serving handler's lifetime guard
    // also count here, so a producer cannot spawn a writer after this drain.
    // Do not close the pool merely because the connection drain completed.
    agent_work.close();
    agent_work.wait().await;
    #[cfg(feature = "mesh")]
    ssh::drain_flow_audit(ssh_flow_audit, ssh_flow_audit_task).await;
    store.close().await;
    tracing::info!("shutdown complete");
    if fail_stopped {
        anyhow::bail!(
            "proxd shut itself down: a task it must not serve without ended early (the \
             ERROR above names it)"
        );
    }
    Ok(())
}

/// The daemon's [`InferenceConnectionSink`] implementation (v1.0/7.4): one
/// endpoint server task per sandbox, serving connections the sandbox backend's
/// accept loop pushes through the returned handle. Attribution is structural —
/// the per-sandbox channel IS the identity, so the server is constructed with
/// `Attribution::Sandbox(id)` and every request it dispatches audits
/// `sandbox:<id>` in `route.decided`.
///
/// Lifecycle: the server's `ChannelListener` cancels the child token and
/// drains when every sender clone drops (the backend's accept loop ending at
/// destroy / VM death); daemon shutdown cancels via the parent token.
///
/// [`InferenceConnectionSink`]: proxenos_sandbox::inference::InferenceConnectionSink
struct EndpointInferenceSink {
    state: proxenos_endpoint::EndpointState,
    shutdown: CancellationToken,
}

impl proxenos_sandbox::inference::InferenceConnectionSink for EndpointInferenceSink {
    fn open(
        &self,
        sandbox_id: proxenos_types::SandboxId,
    ) -> proxenos_sandbox::inference::InferenceChannelHandle {
        let (tx, rx) =
            tokio::sync::mpsc::channel(proxenos_sandbox::inference::INFERENCE_QUEUE_DEPTH);
        let token = self.shutdown.child_token();
        let listener = proxenos_endpoint::ChannelListener::new(rx, token.clone());
        let state = self.state.clone();
        tokio::spawn(async move {
            if let Err(e) = proxenos_endpoint::serve_connections(
                listener,
                proxenos_endpoint::Attribution::Sandbox(sandbox_id),
                state,
                token,
            )
            .await
            {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %e,
                    "per-sandbox inference endpoint server stopped with error"
                );
            }
            tracing::debug!(
                sandbox_id = %sandbox_id,
                "per-sandbox inference endpoint server stopped"
            );
        });
        proxenos_sandbox::inference::InferenceChannelHandle::new(tx)
    }
}

/// Spawn a connection-handler task for a freshly-accepted
/// peer. Extracted from the daemon's accept loop so the same
/// path serves both UDS (Linux + macOS) and vsock (macOS only)
/// listeners — see 4.5b.
fn spawn_accept(
    res: Result<(proxenos_ipc::PeerInfo, proxenos_ipc::Connection), proxenos_ipc::IpcError>,
    kernel: &Arc<Kernel>,
    shutdown: &CancellationToken,
    tasks: &mut JoinSet<()>,
) {
    match res {
        Ok((peer, conn)) => {
            let k = kernel.clone();
            let s = shutdown.clone();
            tracing::debug!(
                peer_uid = peer.uid,
                peer_pid = ?peer.pid,
                peer_cid = ?peer.cid,
                "accepted"
            );
            tasks.spawn(async move {
                if let Err(e) = handle_connection(k, conn, s).await {
                    tracing::warn!(error = %e, "connection handler error");
                }
            });
        }
        Err(e) => {
            tracing::warn!(error = %e, "accept failed; continuing");
        }
    }
}

/// macOS code-sign self-probe (v1.0/8.6): is this binary signed with an
/// Apple-anchored identity (Developer ID / Mac App Store), as opposed to
/// ad-hoc or unsigned? Used only to decide whether to emit the keychain
/// advisory at startup — startup-logging, no RPC, no audit kind.
///
/// Shells out to `/usr/bin/codesign` rather than the `Security.framework`
/// `SecCode*` API: the daemon forbids `unsafe` (a raw FFI requirement),
/// and a once-at-startup process spawn is negligible. `anchor apple
/// generic` is satisfied by Developer ID and MAS signatures but not by
/// ad-hoc (no anchor) or unsigned binaries. Fails safe to `false` (emit
/// the advisory) on any error.
#[cfg(target_os = "macos")]
fn is_release_signed() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "-R=anchor apple generic"])
        .arg(&exe)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// XNU's `OPEN_MAX` (`<sys/syslimits.h>`), and the soft `RLIMIT_NOFILE` the
/// macOS daemon asks for at startup.
///
/// Not "the hard limit": launchd's hard limit is `RLIM_INFINITY`, and the
/// POSIX-conformant `setrlimit` refuses a soft limit above
/// `kern.maxfilesperproc` with `EINVAL` rather than clamping it. `OPEN_MAX` is
/// the documented ceiling a portable caller may ask for; reading
/// `kern.maxfilesperproc` would need `sysctlbyname`, which is `unsafe` FFI this
/// crate does not carry. It is 40x launchd's default of 256, far above the
/// 128 upstream sockets a serving seat may hold (`mesh_ssh_agent`) plus egress's
/// ~512.
#[cfg(target_os = "macos")]
const MACOS_NOFILE_TARGET: u64 = 10_240;

/// The WHOLE `RLIMIT_NOFILE` the macOS daemon should set, given the one it
/// has: `None` leaves it alone. A `None` limit means "unlimited" (rustix's
/// representation). The soft limit rises toward `target`, bounded by the
/// hard limit; nothing is ever lowered; and the hard limit is passed through
/// UNCHANGED. Lowering it is irreversible for an unprivileged process. Pure,
/// and it returns the exact struct handed to `setrlimit`, so the table judges
/// every field the syscall receives.
// `rustix::process` does not exist on Windows, so the test lanes that
// table this are the Unix ones.
#[cfg(any(all(test, unix), target_os = "macos"))]
fn macos_nofile_rlimit_to_set(
    before: rustix::process::Rlimit,
    target: u64,
) -> Option<rustix::process::Rlimit> {
    let want = before.maximum.map_or(target, |hard| hard.min(target));
    match before.current {
        Some(soft) if soft < want => Some(rustix::process::Rlimit {
            current: Some(want),
            maximum: before.maximum,
        }),
        _ => None,
    }
}

/// Raise this process's soft `RLIMIT_NOFILE` toward [`MACOS_NOFILE_TARGET`]:
/// the macOS twin of `proxenos_sandbox::backend::raise_nofile_soft_limit`
/// (gortyn/4.6 review F-20). Best effort: a refusal is a WARN naming the
/// numbers, never a refusal to start.
#[cfg(target_os = "macos")]
fn raise_nofile_soft_limit_macos() {
    use rustix::process::{Resource, getrlimit, setrlimit};

    let before = getrlimit(Resource::Nofile);
    let Some(new) = macos_nofile_rlimit_to_set(before, MACOS_NOFILE_TARGET) else {
        return;
    };
    match setrlimit(Resource::Nofile, new) {
        Ok(()) => tracing::info!(
            soft_before = ?before.current,
            soft_after = ?new.current,
            hard = ?before.maximum,
            "raised RLIMIT_NOFILE"
        ),
        Err(error) => tracing::warn!(
            %error,
            soft = ?before.current,
            hard = ?before.maximum,
            wanted = ?new.current,
            "could not raise RLIMIT_NOFILE; under load this daemon may fail with \
             EMFILE (too many open files). Set NumberOfFiles in the launchd plist."
        ),
    }
}

/// How long the boot probe waits for a password store that is not there yet.
/// On Linux the service manager can start proxd at a login before the program
/// that answers for the Secret Service is up (owed release-readiness t9/178).
/// Zero elsewhere: the macOS and Windows stores belong to the login itself, and
/// there the same error means something else.
const STORE_WAIT: Duration = if cfg!(target_os = "linux") {
    Duration::from_secs(10)
} else {
    Duration::ZERO
};

/// The pause between two tries within [`STORE_WAIT`].
const STORE_RETRY: Duration = Duration::from_millis(500);

/// The first answer of `attempt`, tried again while it is `Unavailable` and
/// `wait` has not passed; with it, how long that took if there was a second try.
/// Any other error is an answer and ends it at once. `wait` does not cut an
/// attempt short.
async fn first_store_answer<T, F>(
    wait: Duration,
    mut attempt: impl FnMut() -> F,
) -> (Result<T, BackendError>, Option<Duration>)
where
    F: Future<Output = Result<T, BackendError>>,
{
    let start = tokio::time::Instant::now();
    let mut waiting = false;
    loop {
        let answer = attempt().await;
        let waited = start.elapsed();
        match &answer {
            Err(BackendError::Unavailable(reason)) if waited < wait => {
                if !waiting {
                    waiting = true;
                    tracing::warn!(
                        %reason,
                        wait_secs = wait.as_secs(),
                        "the password store does not answer yet; waiting for it"
                    );
                }
                tokio::time::sleep(STORE_RETRY.min(wait - waited)).await;
            }
            _ => return (answer, waiting.then_some(waited)),
        }
    }
}

/// Writes the probe's entry ONCE, after a wait of up to `wait` for a store that
/// is not there yet; with it, how long the wait took if there was one.
///
/// The wait asks with a read of the entry, which does not exist: `keyring` asks
/// to unlock only an entry that it finds. Its write begins with the same search, so
/// an error of the read is the write's too and ends the probe. The write is never
/// tried again, because it can open the password prompt, and a closed prompt does
/// not come back as `PermissionDenied` there: `keyring` drops that error, tries to
/// write into the store that is still locked, and that failure arrives as
/// `Unavailable`, like a store that is not there.
async fn put_when_store_is_there(
    wait: Duration,
    backend: &dyn StorageBackend,
    probe_id: &str,
    secret: &proxenos_credentials::Secret,
) -> (Result<String, BackendError>, Option<Duration>) {
    let mut waited = None;
    if !wait.is_zero() {
        let (answer, took) = first_store_answer(wait, || backend.get(probe_id)).await;
        waited = took;
        match answer {
            Ok(_) | Err(BackendError::NotFound) => {}
            Err(refused) => return (Err(refused), waited),
        }
        if let Some(waited) = waited {
            tracing::info!(
                waited_ms = waited.as_millis() as u64,
                "the password store answers now"
            );
        }
    }
    (backend.put(probe_id, secret).await, waited)
}

/// Synthetic probe of the configured storage backend: write a fresh
/// UUID-suffixed entry, read it back, delete it. Used at daemon
/// boot to refuse-to-start when the backend is unreachable, after
/// [`STORE_WAIT`]. The `proxenos-doctor` CLI runs the same logic
/// against the user's keychain, without a wait.
async fn run_backend_doctor(broker: &BrokerImpl) -> anyhow::Result<()> {
    use proxenos_credentials::Secret;

    let probe_id = format!("doctor-probe-{}", uuid::Uuid::new_v4());
    let payload = b"proxd-startup-probe";

    let backend = broker.backend_for_doctor();
    let secret = Secret::new(payload.to_vec());
    let (stored, waited) = put_when_store_is_there(STORE_WAIT, backend, &probe_id, &secret).await;
    let stored = stored.with_context(|| {
        let after = waited.map_or(String::new(), |waited| {
            format!(" after {:.1} s of waiting for it", waited.as_secs_f64())
        });
        format!(
            "backend doctor put failed (backend kind: {}){after}",
            broker.backend_kind()
        )
    })?;
    let got = backend.get(&stored).await.with_context(|| {
        format!(
            "backend doctor get failed (backend kind: {})",
            broker.backend_kind()
        )
    })?;
    if got.as_bytes() != payload {
        // Best-effort cleanup before bailing.
        let _ = backend.delete(&stored).await;
        anyhow::bail!(
            "backend doctor read returned mismatched bytes (backend kind: {})",
            broker.backend_kind()
        );
    }
    backend.delete(&stored).await.with_context(|| {
        format!(
            "backend doctor delete failed (backend kind: {})",
            broker.backend_kind()
        )
    })?;
    tracing::info!(
        backend_kind = broker.backend_kind(),
        "backend doctor probe ok"
    );
    Ok(())
}

/// `[mesh].ssh_host_keys_dir` when absent: where the platform's OpenSSH
/// server keeps its host keys — `/etc/ssh`, and on Windows the inbox
/// OpenSSH's `C:\ProgramData\ssh` (gortyn/8.4 P8-23). `windows` is
/// `cfg!(windows)` at the one caller, a parameter so both arms are tabled
/// on every lane.
#[cfg(feature = "mesh")]
fn default_ssh_host_keys_dir(windows: bool) -> std::path::PathBuf {
    std::path::PathBuf::from(if windows {
        "C:\\ProgramData\\ssh"
    } else {
        "/etc/ssh"
    })
}

/// The operator's SSH trust stores every Unix backend derives a sandbox's
/// `known_hosts` from (gortyn/3.2, ADR 0037 D3; the VM tiers at
/// gortyn/3.3): OpenSSH's own defaults — the daemon user's
/// `~/.ssh/known_hosts` then `/etc/ssh/ssh_known_hosts`; on Windows
/// (gortyn/8.4 P8-23) `%USERPROFILE%\.ssh\known_hosts` then
/// `C:\ProgramData\ssh\ssh_known_hosts`. No config key until one is asked
/// for; `HOME` is the same resolution the kernel's `.ssh`-bind warn uses.
#[cfg_attr(
    windows,
    allow(
        dead_code,
        reason = "no Windows reader yet: the HCS tier's client files and a \
                  Windows approval sheet (the gortyn/phase-8 successor) consume it"
    )
)]
fn operator_known_hosts_sources() -> Vec<std::path::PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    operator_known_hosts_sources_for(cfg!(windows), home)
}

/// [`operator_known_hosts_sources`] with the platform and the home value
/// passed in. The Windows arm appends with explicit `\` rather than `join`
/// so the table reads the same on every lane's separator.
#[cfg_attr(
    windows,
    allow(
        dead_code,
        reason = "no Windows reader yet: the HCS tier's client files and a \
                  Windows approval sheet (the gortyn/phase-8 successor) consume it"
    )
)]
fn operator_known_hosts_sources_for(
    windows: bool,
    home: Option<std::ffi::OsString>,
) -> Vec<std::path::PathBuf> {
    let mut sources = Vec::new();
    if windows {
        if let Some(mut profile) = home.filter(|h| !h.is_empty()) {
            // One separator: a profile value that already ends in one keeps
            // it. Read on the encoded bytes, so a non-UTF-8 value is judged
            // the same way (both separators are ASCII in either encoding).
            let has_sep = matches!(profile.as_encoded_bytes().last(), Some(b'\\' | b'/'));
            profile.push(if has_sep {
                ".ssh\\known_hosts"
            } else {
                "\\.ssh\\known_hosts"
            });
            sources.push(std::path::PathBuf::from(profile));
        }
        sources.push(std::path::PathBuf::from(
            "C:\\ProgramData\\ssh\\ssh_known_hosts",
        ));
    } else {
        // An empty value is no home: joined, it would name a path relative
        // to the daemon's working directory.
        if let Some(home) = home.filter(|h| !h.is_empty()) {
            sources.push(
                std::path::PathBuf::from(home)
                    .join(".ssh")
                    .join("known_hosts"),
            );
        }
        sources.push(std::path::PathBuf::from("/etc/ssh/ssh_known_hosts"));
    }
    sources
}

#[cfg(test)]
mod windows_defaults_tests {
    use std::path::PathBuf;

    /// gortyn/8.4 P8-23: both arms of both defaults, on every lane.
    #[test]
    fn the_known_hosts_sources_per_platform_table() {
        let rows: [(bool, Option<&str>, &[&str]); 8] = [
            (
                false,
                Some("/home/op"),
                &["/home/op/.ssh/known_hosts", "/etc/ssh/ssh_known_hosts"],
            ),
            (false, None, &["/etc/ssh/ssh_known_hosts"]),
            (
                true,
                Some("C:\\Users\\op"),
                &[
                    "C:\\Users\\op\\.ssh\\known_hosts",
                    "C:\\ProgramData\\ssh\\ssh_known_hosts",
                ],
            ),
            (true, None, &["C:\\ProgramData\\ssh\\ssh_known_hosts"]),
            (false, Some(""), &["/etc/ssh/ssh_known_hosts"]),
            (true, Some(""), &["C:\\ProgramData\\ssh\\ssh_known_hosts"]),
            (
                true,
                Some("C:\\Users\\op\\"),
                &[
                    "C:\\Users\\op\\.ssh\\known_hosts",
                    "C:\\ProgramData\\ssh\\ssh_known_hosts",
                ],
            ),
            (
                true,
                Some("C:\\Users\\op/"),
                &[
                    "C:\\Users\\op/.ssh\\known_hosts",
                    "C:\\ProgramData\\ssh\\ssh_known_hosts",
                ],
            ),
        ];
        for (windows, home, want) in rows {
            let got = super::operator_known_hosts_sources_for(windows, home.map(Into::into));
            let want: Vec<PathBuf> = want.iter().map(PathBuf::from).collect();
            assert_eq!(got, want, "windows={windows} home={home:?}");
        }
    }

    /// A non-UTF-8 profile ending in a separator gets no second one: the check
    /// reads bytes, not `to_str`. Built with Unix's byte constructor, the one
    /// lane where an arbitrary non-UTF-8 value is constructible directly.
    #[cfg(unix)]
    #[test]
    fn a_non_utf8_profile_ending_in_a_separator_gets_no_second_one() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let profile = std::ffi::OsString::from_vec(b"C:\\Users\\op\xff\\".to_vec());
        let got = super::operator_known_hosts_sources_for(true, Some(profile));
        assert_eq!(
            got[0].as_os_str().as_bytes(),
            b"C:\\Users\\op\xff\\.ssh\\known_hosts"
        );
    }

    #[cfg(feature = "mesh")]
    #[test]
    fn the_ssh_host_keys_dir_default_per_platform_table() {
        for (windows, want) in [(false, "/etc/ssh"), (true, "C:\\ProgramData\\ssh")] {
            assert_eq!(
                super::default_ssh_host_keys_dir(windows),
                PathBuf::from(want),
                "windows={windows}"
            );
        }
    }

    /// `main` is not callable from a test: a scrape pins that the absent
    /// `ssh_host_keys_dir` resolves through the build's OWN platform, the
    /// one call site, so a constant `false` (or `true`) there is red on
    /// every lane rather than only on the lane it breaks.
    #[cfg(feature = "mesh")]
    #[test]
    fn the_host_keys_default_is_wired_with_this_builds_platform() {
        let code = super::main_rs_code();
        // Spelled in two halves so this test's own text is not a match; the
        // definition and this module's `super::` table calls are not sites.
        let call = concat!("default_ssh_host_keys_dir", "(");
        let sites: Vec<&str> = code
            .lines()
            .filter(|l| {
                l.contains(call)
                    && !l.trim_start().starts_with("fn ")
                    && !l.contains(concat!("super::", "default_ssh"))
            })
            .collect();
        assert_eq!(
            sites,
            [concat!(
                "            .unwrap_or_else(|| default_ssh_host_keys_dir",
                "(cfg!(windows)));"
            )],
            "one call site, passing cfg!(windows)"
        );
    }

    /// The wiring passes the build's own platform: this lane's answer is
    /// its own arm (the Windows lane asserts the Windows pair).
    #[test]
    fn the_live_known_hosts_sources_are_this_platforms_arm() {
        let got = super::operator_known_hosts_sources();
        let tail = if cfg!(windows) {
            "C:\\ProgramData\\ssh\\ssh_known_hosts"
        } else {
            "/etc/ssh/ssh_known_hosts"
        };
        assert_eq!(got.last(), Some(&PathBuf::from(tail)));
    }
}

/// The host-key pin store as every Unix backend's per-seat `known_hosts`
/// source (gortyn/5.2 P5-3b): the guest's ONLY positive trust for a declared
/// fleet seat, read per seat at create and never merged into the operator's
/// text. The store's own read, so the derivation's unpinned/fault state is
/// exactly what the egress branch's pin rung will see.
#[cfg(unix)]
fn seat_pin_lookup(
    pins: &Arc<proxenos_kernel::ssh::SshPinStore>,
) -> proxenos_sandbox::SeatPinLookup {
    let pins = pins.clone();
    Arc::new(move |seat: &str| pins.pinned_keys(seat).map_err(|e| e.to_string()))
}

/// The early look at the daemon's HOST pipe name, before the store opens
/// (gortyn/phase-8 code security review, W30) — `classify_door_pipe`'s
/// (`agent::host_door`) twin, for the host pipe and for the same reason: the
/// first-instance bind refuses a held name only after the store opened, the
/// backend doctor ran and `reconcile_at_startup` orphaned every live sandbox,
/// and its error ("failed to bind socket at …: Access is denied") reads as a
/// permission fault, naming no other daemon. Under a seat task's restart loop
/// that is a reconcile-and-die cycle.
///
/// A listed name REFUSES (a pipe lives only while a server handle is open: a
/// listed name has a live holder — a proxd of this account still exiting, a
/// second proxd, perhaps another user's, since the pipe name is not
/// per-user, or another process). A listing that FAILED does not refuse: the
/// bind is the authority and refuses a held name on its own. Pure over
/// `proxenos_ipc::pipe_exists`'s answer, so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
fn classify_host_pipe(pipe: &std::path::Path, listed: std::io::Result<bool>) -> anyhow::Result<()> {
    match listed {
        Ok(false) => Ok(()),
        Ok(true) => anyhow::bail!(
            "the daemon's pipe {} is already held: by a proxd of this account that has not \
             finished exiting (if proxd was just restarted, start it again once the old one \
             is gone), by another daemon — perhaps another user's proxd, since the pipe \
             name is not per-user — or by another process holding the name. Refusing to \
             start before the store opens.",
            pipe.display()
        ),
        Err(error) => {
            tracing::warn!(
                pipe = %pipe.display(),
                %error,
                "could not list the pipe namespace to check the daemon's pipe name early; \
                 the bind will still refuse a name another process holds"
            );
            Ok(())
        }
    }
}

/// `main.rs` with every `//` comment removed, for the source scrapes that pin
/// main's startup order (gortyn/4.6 review round 2). A scrape matches CODE,
/// so a commented-out call can never satisfy one. A `//` inside a string
/// literal is kept (the literal state carries across `\`-continued lines);
/// a line that held only a comment is dropped, and trailing whitespace is
/// trimmed. main.rs has no raw strings and no quote char literal; the
/// self-test below fails if the scan desynchronizes.
#[cfg(test)]
fn main_rs_code() -> String {
    // Spelled as numbers: a quote or backslash literal here would be read by
    // this very scanner when it scans its own file.
    const QUOTE: u8 = 0x22;
    const BACKSLASH: u8 = 0x5c;
    const SLASH: u8 = 0x2f;
    let mut code = String::new();
    let mut in_string = false;
    let mut escaped = false;
    for line in include_str!("main.rs").lines() {
        let bytes = line.as_bytes();
        let mut cut = bytes.len();
        for (i, &byte) in bytes.iter().enumerate() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == BACKSLASH {
                    escaped = true;
                } else if byte == QUOTE {
                    in_string = false;
                }
            } else if byte == QUOTE {
                in_string = true;
            } else if byte == SLASH && bytes.get(i + 1) == Some(&SLASH) {
                cut = i;
                break;
            }
        }
        // A `\` at the end of a line inside a string escapes the newline.
        escaped = false;
        let kept = line[..cut].trim_end();
        if kept.is_empty() && cut < bytes.len() {
            continue;
        }
        code.push_str(kept);
        code.push('\n');
    }
    code
}

/// Take a rig's seat directory into the daemon's custody on Windows (Astra
/// review A8-02): the mesh root, snapshot and grant-set reads refuse a file,
/// or a directory holding one, that grants anyone but this account and
/// SYSTEM, and a bare temporary directory carries the profile's entries (the
/// CI lane's grant `BUILTIN\Administrators`, review record §Corrections).
/// Children that exist already take the new inheritable entries; ones written
/// later inherit them. Nothing elsewhere. Mesh builds only, like every caller.
#[cfg(all(test, feature = "mesh"))]
pub(crate) fn custody_dir(dir: &std::path::Path) {
    #[cfg(windows)]
    proxenos_ipc::adopt_owner_only_dir(dir, &proxenos_ipc::current_process_user_sid().unwrap())
        .unwrap();
    #[cfg(not(windows))]
    let _ = dir;
}

/// The scrape helper itself (gortyn/4.6 review round 2): comments go,
/// code and string literals stay.
#[cfg(test)]
mod main_rs_code_tests {
    #[test]
    fn main_rs_code_strips_comments_and_keeps_code() {
        let code = super::main_rs_code();
        assert!(
            code.lines()
                .all(|line| !line.trim_start().starts_with("//")),
            "a comment line survived"
        );
        for kept in [
            "async fn daemon_main() -> anyhow::Result<()> {",
            "        \"ready\"",
            "fn main_rs_code_strips_comments_and_keeps_code() {",
        ] {
            assert!(code.contains(kept), "code lost: {kept}");
        }
        assert!(
            !code.contains(concat!("the macOS descriptor", " raise")),
            "a doc comment survived"
        );
    }

    /// The join ceremony's base contract (E1, form "P", rr-join-j2-plan-1):
    /// daemon startup takes the early lock FIRST — before `config.toml` or
    /// `join.toml` is read and before anything that reads or changes state (the
    /// store and its preparation, the node-name pin) — and the store is opened ON that
    /// lock, so it is held for the daemon's life with no release at store
    /// open (rr-join-j2-startorder-1: the rest of the order is unchanged). A
    /// ceremony step returns before the daemon's lock: it takes its own.
    #[test]
    fn main_takes_the_early_lock_before_any_state_read_or_change() {
        let main = super::main_rs_code();
        let body = &main[main.find("async fn daemon_main()").expect("main")..];
        // daemon_main's own body only (it ends at the first column-0 brace),
        // so this test's needles further down the file do not count.
        let body = &body[..body.find("\n}\n").expect("daemon_main closes")];
        let at = |needle: &str| {
            body.find(needle)
                .unwrap_or_else(|| panic!("daemon_main lacks `{needle}`"))
        };
        let step = at("return run_ceremony_step(command, &state_dir, args.node_name.as_deref());");
        let lock = at("let early_lock = proxenos_store::EarlyLock::acquire(&state_dir)");
        assert!(
            step < lock,
            "a ceremony step leaves before the daemon's lock"
        );
        let config = at("config::load(&state_dir)");
        let join_file = at("join_file::load(&state_dir)");
        let store = at("let store = Store::open_prepared(early_lock)");
        let pin = at("node::resolve_and_pin_node_name(");
        assert!(lock < config && config < store);
        assert!(lock < join_file && join_file < store);
        assert!(
            !body.contains("prepare_state_dir"),
            "the state dir is prepared inside the store open, not before the config read"
        );
        assert!(store < pin);
        assert_eq!(
            body.matches("EarlyLock::acquire(").count(),
            1,
            "one early lock"
        );
        assert!(
            !body.contains(concat!("Store::open", "(&")),
            "the store opens only on the early lock"
        );
        // Nothing reads or writes under the state dir before the lock but
        // the state dir's own resolution: no path joined onto it.
        assert!(
            !body[..lock].contains("state_dir.join("),
            "a state-dir path is used before the early lock"
        );
    }

    /// future/0020: the look at the daemon's socket comes under the early lock,
    /// before the log is up (a refused start is repeated every few seconds) and
    /// before the store opens and the sandboxes are reconciled.
    #[test]
    fn main_looks_at_the_socket_before_the_log_and_the_store() {
        let main = super::main_rs_code();
        let body = &main[main.find("async fn daemon_main()").expect("main")..];
        let body = &body[..body.find("\n}\n").expect("daemon_main closes")];
        let at = |needle: &str| {
            body.find(needle)
                .unwrap_or_else(|| panic!("daemon_main lacks `{needle}`"))
        };
        let look = at("proxenos_ipc::refuse_socket_in_use(&socket_path)");
        assert!(at("EarlyLock::acquire(&state_dir)") < look);
        assert!(look < at("config::load(&state_dir)"));
        assert!(look < at("tracing_subscriber::fmt()"));
        assert!(look < at("Store::open_prepared(early_lock)"));
        assert!(look < at(".reconcile_at_startup()"));
        assert!(look < at("Listener::bind(socket_path, discovery_path)"));
    }

    /// The refusal names the socket and this daemon's state directory, and says
    /// what to do; any other error keeps its cause.
    #[test]
    fn a_socket_refusal_says_what_to_do() {
        use proxenos_ipc::IpcError;
        let words = |error| {
            let state_dir = std::path::Path::new("/state");
            format!("{:#}", super::socket_refusal(error, state_dir))
        };
        let path = std::path::PathBuf::from("/run/proxenos-1.sock");
        let in_use = words(IpcError::SocketInUse { path: path.clone() });
        for part in [
            "/run/proxenos-1.sock",
            "/state",
            "Stop the other one first.",
        ] {
            assert!(in_use.contains(part), "{part}: {in_use}");
        }
        // On Linux two daemons with a runtime directory each hold two locks for the
        // one slice their micro-VMs share, so that is no way out.
        assert!(!in_use.contains("XDG_RUNTIME_DIR"), "{in_use}");
        let changed = words(IpcError::SocketChanged { path: path.clone() });
        assert!(
            changed.contains("/run/proxenos-1.sock changed while this daemon looked at it")
                && changed.contains("Try again in a moment"),
            "{changed}"
        );
        let not_a_socket = words(IpcError::NotASocket { path: path.clone() });
        assert!(
            not_a_socket.contains("/run/proxenos-1.sock exists and is not a socket")
                && not_a_socket.contains("Remove it"),
            "{not_a_socket}"
        );
        let other = words(IpcError::Bind {
            path,
            source: std::io::Error::other("the cause"),
        });
        assert!(
            other.contains("bind IPC listener") && other.contains("the cause"),
            "{other}"
        );
    }

    /// Astra review A8-02, the pre-check and #676 round 1, on every lane:
    /// main checks the grant set's custody once, after the store opens and
    /// BEFORE the first task is spawned (a refusal leaves nothing to drain),
    /// gated on the mesh table. Main reads the pinned root NOWHERE: the
    /// grant-set poller takes the supervisor's own copy
    /// (`supervisor.root_pub_sec1()`), the bytes `start` read in custody and
    /// refused startup on failing, so no second read can fail into a seat
    /// that runs but denies every grant.
    #[test]
    fn main_takes_the_supervisors_root_and_reads_the_grant_set_in_custody_before_the_poller() {
        let code = super::main_rs_code();
        let at = |needle: &str, from: usize| {
            code[from..]
                .find(needle)
                .map(|i| from + i)
                .unwrap_or_else(|| panic!("main.rs lacks `{needle}` after byte {from}"))
        };
        let check_call = concat!(
            "grants::refuse_grant_set_out_of_custody",
            "(&grant_settings.set_path).await?;"
        );
        assert_eq!(code.matches(check_call).count(), 1, "checked once");
        let opened = at("let store = Store::open_prepared(early_lock)", 0);
        let gated = at("if mesh_file.is_some() {", opened);
        let check = at(check_call, gated);
        assert!(opened < gated && gated < check, "after the store opens");
        // The seat's own kept set is read in the same gated block, next.
        let kept_read = at("grants::read_kept_grant_set(", check);
        assert!(
            !code[check..kept_read].contains('}'),
            "the kept set is read under the mesh table's gate too"
        );
        // Before anything that leaves work to drain or state changed: the
        // first task, the first detached spawn, the first blocking spawn
        // (none today), and the sandbox reconcile.
        for (what, needle, required) in [
            ("the first task", "tasks.spawn(", true),
            ("the first detached spawn", "tokio::spawn(", true),
            ("a blocking spawn", "spawn_blocking(", false),
            ("the sandbox reconcile", ".reconcile_at_startup()", true),
        ] {
            match code[opened..].find(needle).map(|i| opened + i) {
                Some(found) => assert!(
                    check < found && kept_read < found,
                    "the check and the kept set's read precede {what}"
                ),
                None => assert!(!required, "main.rs lost {what} (`{needle}`)"),
            }
        }
        // One root, whatever a binding is called: the ONLY `root_pub` main's
        // production code names is the supervisor's getter. A second read of
        // the root written IN main.rs has to name it (`cfg.root_pub_path`, a
        // `MeshConfig { root_pub_path, .. }` pattern, a main.rs helper reading
        // `cfg.root_pub_path`) or spell its file name, and turns this red.
        // Residual: the guard reads main.rs only. A helper defined in ANOTHER
        // daemon module that reads the root (say `mesh::load_anchor(&cfg)`)
        // is invisible to it; today the only other production code naming
        // the root's path is `config.rs` (the field) and `mesh.rs`
        // (`config_from_file`, which builds it), and neither reads it.
        // Comments are already stripped; no log field names the root.
        let production = code
            .split_once(concat!("#[cfg(test)]\n", "fn main_rs_code()"))
            .expect("main's production half")
            .0;
        // Every whitespace dropped, so a rustfmt wrap or chain split
        // (`supervisor\n    .root_pub_sec1()`) reads the same as one line.
        let bare: String = production.split_whitespace().collect();
        let getter = concat!("supervisor.root_pub", "_sec1()");
        assert_eq!(
            bare.matches("root_pub").count(),
            2,
            "main names the root beyond `{getter}`: the poller, and the task for sets from \
             other machines, must take the supervisor's"
        );
        assert_eq!(
            bare.matches(getter).count(),
            2,
            "both mentions are the getter"
        );
        assert!(
            !bare.contains(concat!("root-pub", ".sec1")),
            "main spells the root's file name"
        );
        let task = bare
            .split_once(concat!("tasks.spawn(grants::", "grant_set_file_task("))
            .expect("the poller is spawned")
            .1
            .split_once("));")
            .expect("the spawn is unclosed")
            .0;
        assert!(
            task.contains("audit.clone(),supervisor.root_pub_sec1(),grant_settings.set_path"),
            "the poller verifies against the supervisor's root: {task}"
        );
        // The poller holds what the start read from the kept set, and the
        // keeper; the keeper's writer is spawned with it, under the same gate.
        assert!(
            task.contains("kept_grant_set,grant_set_keeper,shutdown.clone()"),
            "the poller takes the kept set and the keeper: {task}"
        );
        assert!(
            bare.contains(concat!(
                "tasks.spawn(grant_set_writer);tasks.spawn(grants::",
                "grant_set_file_task("
            )),
            "the kept set's writer is spawned beside the poller"
        );
        // One folder: a keeper that wrote elsewhere than the start reads
        // would keep a set that no start finds.
        assert!(
            bare.contains("grants::read_kept_grant_set(&state_dir.join(\"mesh\"),")
                && bare.contains("grants::keep_grant_set(&state_dir.join(\"mesh\"))"),
            "the keeper writes the kept set where the start reads it"
        );
    }

    /// Main drains the agent tracker before `Store::close`, UNGATED (moved
    /// here from `agent/tests.rs`, a `cfg(unix)` module, by gortyn/8.2). The
    /// async pins exercise the tracker, cancellation and SQLite persistence;
    /// this pins the one wiring obligation: main runs that drain before the
    /// store closes, in order, every statement at the shutdown segment's BASE
    /// brace depth (so no block — `#[cfg(..)] { .. }`, `if cfg!(..) { .. }` —
    /// holds the drain, even one that also holds the store close); the drain
    /// and close statements with no attribute anywhere since the previous
    /// statement ended (so a rustfmt-split `#[cfg(any(..))]` counts); and no
    /// early exit or `cfg!` before the store closes (so
    /// `if cfg!(windows) { return Ok(()); }` cannot skip both). The checks read
    /// the segment with its string literals blanked, so a log message can
    /// neither add a brace nor spell a banned word. Since 8.2 the serving
    /// handler's detached row writers exist on Windows too, and a gated drain
    /// would compile clean on every lane while a Windows seat closed the pool
    /// under them. Runs on every default-feature lane (macOS, Linux, Windows);
    /// the scrape reads the same source under any feature set.
    #[test]
    fn main_drains_agent_producers_and_writers_before_closing_the_store_on_every_platform() {
        let code = super::main_rs_code();
        // Split literals: this test lives in main.rs, so a whole anchor
        // spelled here would be found in its own source.
        let start = concat!("tracing::info!(", "\"shutdown requested\");");
        let end = concat!("tracing::info!(", "\"shutdown complete\");");
        assert_eq!(code.matches(start).count(), 1);
        assert_eq!(code.matches(end).count(), 1);
        let shutdown = code.split_once(start).unwrap().1.split_once(end).unwrap().0;
        // String literals blanked: contents become spaces, quotes and line
        // breaks stay; a char literal (`'x'`, `'\x'`, `'\u{..}'`) becomes
        // `'_'`, so its quote opens no string and its brace counts no depth. A
        // raw string is refused outright: this scan cannot read one. Spelled
        // as escapes: a quote or backslash literal here would desynchronise
        // `main_rs_code`'s own scan of this file.
        const QUOTE: char = '\u{22}';
        const BACKSLASH: char = '\u{5c}';
        const APOSTROPHE: char = '\u{27}';
        let chars = shutdown.chars().collect::<Vec<_>>();
        let mut blanked = String::with_capacity(shutdown.len());
        let (mut in_string, mut escaped, mut i) = (false, false, 0);
        while i < chars.len() {
            let c = chars[i];
            i += 1;
            if !in_string {
                if c == APOSTROPHE {
                    // `'\..'` runs to its closing apostrophe; `'x'` is three
                    // chars; anything else is a lifetime and stays.
                    let close = if chars.get(i) == Some(&BACKSLASH) {
                        // Past the backslash and the char it escapes, so
                        // `'\''` closes at its second apostrophe.
                        chars.get(i + 2..).and_then(|rest| {
                            rest.iter()
                                .position(|&n| n == APOSTROPHE || n == '\n')
                                .map(|o| o + 2)
                        })
                    } else if chars.get(i + 1) == Some(&APOSTROPHE) {
                        Some(1)
                    } else {
                        None
                    };
                    if let Some(offset) = close.filter(|&o| chars[i + o] == APOSTROPHE) {
                        blanked.push_str("'_'");
                        i += offset + 1;
                        continue;
                    }
                }
                if c == QUOTE {
                    // A raw-string opener — `r`/`br`, any `#`s, then this
                    // quote, at an identifier boundary — is refused: this
                    // scan cannot read a raw string's end.
                    let mut j = i - 1;
                    while j > 0 && chars[j - 1] == '#' {
                        j -= 1;
                    }
                    if j > 0 && chars[j - 1] == 'r' {
                        let mut k = j - 1;
                        if k > 0 && chars[k - 1] == 'b' {
                            k -= 1;
                        }
                        let boundary =
                            k == 0 || !(chars[k - 1].is_alphanumeric() || chars[k - 1] == '_');
                        assert!(
                            !boundary,
                            "a raw string in the shutdown segment: this pin cannot read it"
                        );
                    }
                }
                in_string = c == QUOTE;
                blanked.push(c);
            } else if c == '\n' {
                // A `\` ending a line continues the string and escapes
                // nothing on the next one (`main_rs_code`'s rule too).
                escaped = false;
                blanked.push(c);
            } else if escaped {
                escaped = false;
                blanked.push(' ');
            } else if c == BACKSLASH {
                escaped = true;
                blanked.push(' ');
            } else if c == QUOTE {
                in_string = false;
                blanked.push(c);
            } else {
                blanked.push(' ');
            }
        }
        let raw = shutdown.lines().map(str::trim).collect::<Vec<_>>();
        let lines = blanked.lines().map(str::trim).collect::<Vec<_>>();
        assert_eq!(raw.len(), lines.len());
        let order = [
            concat!("shutdown", ".cancel();"),
            concat!("drop", "(kernel);"),
            concat!("agent_work", ".close();"),
            concat!("agent_work", ".wait().await;"),
            concat!("store", ".close().await;"),
        ];
        let depth_at = |position: usize| -> i64 {
            lines[..position]
                .iter()
                .flat_map(|line| line.chars())
                .map(|c| match c {
                    '{' => 1,
                    '}' => -1,
                    _ => 0,
                })
                .sum()
        };
        let mut previous = None;
        let mut positions = Vec::new();
        for statement in order {
            assert_eq!(
                lines.iter().filter(|line| **line == statement).count(),
                1,
                "{statement}"
            );
            let position = lines.iter().position(|line| *line == statement).unwrap();
            assert!(
                previous.is_none_or(|earlier| earlier < position),
                "shutdown is reordered: {statement}"
            );
            previous = Some(position);
            positions.push(position);
        }
        for &position in &positions {
            assert_eq!(
                depth_at(position),
                0,
                "a shutdown statement sits inside a block: {}",
                lines[position]
            );
        }
        // The lines since the previous statement ended: an attribute on the
        // statement may span several of them.
        for &position in &positions[2..] {
            let attribute = lines[..position]
                .iter()
                .rev()
                .take_while(|line| !line.ends_with([';', '{', '}']))
                .find(|line| line.starts_with("#["));
            assert!(
                attribute.is_none(),
                "{} carries an attribute: {attribute:?}",
                lines[position]
            );
        }
        // No path out of the segment before the store closes, and no gate
        // but the one the flow-audit drain carries.
        for (line, raw) in lines[..positions[4]].iter().zip(&raw) {
            assert!(
                !line.contains("return") && !line.contains("cfg!(") && !line.contains("?;"),
                "an early exit or a cfg! before the store closes: {raw}"
            );
            assert!(
                !line.starts_with("#[") || *raw == "#[cfg(feature = \"mesh\")]",
                "a gate in the shutdown segment: {raw}"
            );
        }
    }
}

/// Astra review A8-04: the process's exit is not held by a blocking job.
#[cfg(test)]
mod runtime_shutdown_tests {
    use super::{RUNTIME_SHUTDOWN_BOUND, run_then_shut_down};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// launchd's default grace between SIGTERM and SIGKILL, measured: the
    /// live dogfood service reports `exit timeout = 5`, and a TERM-ignoring
    /// probe unloaded 5.044 s after a bootout
    /// (`docs/prds/gortyn/results/M6.5-real-fleet.md`, "The default grace is
    /// 5 s").
    const LAUNCHD_DEFAULT_EXIT_GRACE: Duration = Duration::from_secs(5);

    /// The post-drain wait alone stays under launchd's default grace: the
    /// stuck-job test below accepts any wait up to three bounds, so it cannot
    /// see a bound past it. Every lane.
    #[test]
    fn the_bound_is_under_launchds_default_exit_grace() {
        assert!(
            RUNTIME_SHUTDOWN_BOUND < LAUNCHD_DEFAULT_EXIT_GRACE,
            "{RUNTIME_SHUTDOWN_BOUND:?} is not under launchd's {LAUNCHD_DEFAULT_EXIT_GRACE:?}"
        );
    }

    /// A blocking job that never returns — an upstream open the dial's timer
    /// abandoned — does not hold `main` past [`RUNTIME_SHUTDOWN_BOUND`]: the
    /// shutdown gives it the whole bound, then returns the body's output
    /// unchanged (`main`'s exit status). The run is on a plain thread watched
    /// with a deadline, so a splice back to dropping the runtime (which waits
    /// forever) turns this red at the deadline rather than hanging the run;
    /// the job is released either way. Every lane.
    #[test]
    fn a_stuck_blocking_job_does_not_hold_the_exit_past_the_bound() {
        let (release, stuck) = mpsc::channel::<()>();
        let (report, finished) = mpsc::channel();
        let runner = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap();
            let started = Instant::now();
            let output = run_then_shut_down(runtime, async move {
                let (running, job_started) = tokio::sync::oneshot::channel();
                // Detached, as an abandoned open's job is: nothing awaits it.
                drop(tokio::task::spawn_blocking(move || {
                    let _ = running.send(());
                    let _ = stuck.recv();
                }));
                // RUNNING, not merely queued: a queued job is dropped at
                // shutdown without being waited for.
                job_started.await.expect("the blocking job starts");
                "the body's output"
            });
            let _ = report.send((output, started.elapsed()));
        });
        let outcome = finished.recv_timeout(RUNTIME_SHUTDOWN_BOUND * 3);
        let _ = release.send(());
        runner.join().unwrap();
        let (output, waited) =
            outcome.expect("the runtime's shutdown waited on the stuck job past its bound");
        assert_eq!(output, "the body's output");
        assert!(
            waited >= RUNTIME_SHUTDOWN_BOUND,
            "the job is given the whole bound before it is left behind: {waited:?}"
        );
    }

    /// The panic path (the local pre-check): a body that panics with a stuck
    /// blocking job still unwinds within the bound, where a plain `Runtime`
    /// drop during the unwind would wait forever; and the panic stays a panic
    /// (caught here, so the test can judge it). Same watch as the test above:
    /// a splice that drops the guard turns this red at the deadline. Every
    /// lane.
    #[test]
    fn a_panic_with_a_stuck_blocking_job_still_unwinds_within_the_bound() {
        let (release, stuck) = mpsc::channel::<()>();
        let (report, finished) = mpsc::channel();
        let runner = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap();
            let started = Instant::now();
            let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_then_shut_down::<()>(runtime, async move {
                    let (running, job_started) = tokio::sync::oneshot::channel();
                    drop(tokio::task::spawn_blocking(move || {
                        let _ = running.send(());
                        let _ = stuck.recv();
                    }));
                    job_started.await.expect("the blocking job starts");
                    panic!("the daemon's body panics with a stuck blocking job");
                })
            }));
            let _ = report.send((unwound.is_err(), started.elapsed()));
        });
        let outcome = finished.recv_timeout(RUNTIME_SHUTDOWN_BOUND * 3);
        let _ = release.send(());
        runner.join().unwrap();
        let (panicked, waited) =
            outcome.expect("the unwind waited on the stuck job past the bound");
        assert!(panicked, "a panic out of the body stays a panic");
        assert!(
            waited < RUNTIME_SHUTDOWN_BOUND * 3,
            "the unwind is bounded: {waited:?}"
        );
    }

    /// The wiring: `main` builds the runtime by hand and ends in the bounded
    /// run, its result `main`'s — no `#[tokio::main]`, whose runtime drop
    /// waits forever, and no other `block_on` to bypass the bound. Every lane:
    /// a scrape of `main.rs`'s code.
    #[test]
    fn main_runs_the_daemon_through_the_bounded_shutdown() {
        let code = super::main_rs_code();
        // Split literals: this test lives in main.rs, so a whole anchor
        // spelled here would be found in its own source.
        assert!(
            !code.contains(concat!("#[tokio", "::main")),
            "main is built by the attribute again"
        );
        let start = concat!("\nfn main()", " -> anyhow::Result<()> {\n");
        assert_eq!(code.matches(start).count(), 1, "one synchronous main");
        let body = code.split_once(start).unwrap().1;
        let body = body.split_once("\n}\n").expect("main is unclosed").0;
        let lines: Vec<&str> = body.lines().map(str::trim).collect();
        assert!(
            lines.ends_with(&[
                concat!(
                    "let ended = run_then_shut_down(",
                    "runtime, daemon_main()).map_err(http_key::without_keys);"
                ),
                "ended.inspect_err(log_file::keep_last_error)",
            ]),
            "main ends in the bounded run, takes a key out of its error, keeps the error and \
             returns its result: {body}"
        );
        assert_eq!(
            code.matches(concat!(".block_on", "(")).count(),
            1,
            "the bounded run's block_on is the only one"
        );
    }
}

/// Owed release-readiness t9/178: the boot probe's wait for the password store.
#[cfg(test)]
mod store_wait_tests {
    use super::{
        BackendError, Duration, StorageBackend, first_store_answer, put_when_store_is_there,
    };
    use proxenos_credentials::Secret;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// `BackendError` is not `Clone`, so a row holds the function that makes it.
    type MakeError = fn() -> BackendError;

    /// Answers `answers` in order, then the last one for good.
    async fn run(
        wait: Duration,
        answers: &[Result<(), MakeError>],
    ) -> (Result<(), BackendError>, Option<Duration>, usize) {
        let mut tries = 0;
        let (answer, waited) = first_store_answer(wait, || {
            let answer = answers[tries.min(answers.len() - 1)];
            tries += 1;
            async move { answer.map_err(|make| make()) }
        })
        .await;
        (answer, waited, tries)
    }

    const WAIT: Duration = Duration::from_secs(10);

    fn absent() -> BackendError {
        BackendError::Unavailable("The name is not activatable".into())
    }

    #[tokio::test(start_paused = true)]
    async fn a_store_that_is_there_is_asked_once() {
        let (answer, waited, tries) = run(WAIT, &[Ok(())]).await;
        assert!(answer.is_ok());
        assert_eq!((waited, tries), (None, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_store_that_comes_late_is_waited_for() {
        let (answer, waited, tries) = run(WAIT, &[Err(absent), Err(absent), Ok(())]).await;
        assert!(answer.is_ok());
        assert_eq!((waited, tries), (Some(Duration::from_secs(1)), 3));
    }

    #[tokio::test(start_paused = true)]
    async fn a_store_that_never_comes_refuses_after_the_wait_and_not_before() {
        let (answer, waited, tries) = run(WAIT, &[Err(absent)]).await;
        assert!(matches!(answer, Err(BackendError::Unavailable(_))));
        assert_eq!((waited, tries), (Some(WAIT), 21));
    }

    /// A locked store whose prompt a person closes at every write. No program
    /// answers for it before `absent` reads have failed; `read` is the answer after
    /// them.
    #[derive(Debug)]
    struct PromptClosed {
        absent: usize,
        read: MakeError,
        reads: AtomicUsize,
        writes: AtomicUsize,
    }

    impl PromptClosed {
        fn new(absent: usize, read: MakeError) -> Self {
            Self {
                absent,
                read,
                reads: AtomicUsize::new(0),
                writes: AtomicUsize::new(0),
            }
        }

        fn asked(&self) -> (usize, usize) {
            (
                self.reads.load(Ordering::Relaxed),
                self.writes.load(Ordering::Relaxed),
            )
        }
    }

    #[async_trait::async_trait]
    impl StorageBackend for PromptClosed {
        /// What the keyring backend makes of a closed prompt on Linux.
        async fn put(&self, _ref_hint: &str, _secret: &Secret) -> Result<String, BackendError> {
            self.writes.fetch_add(1, Ordering::Relaxed);
            Err(BackendError::Unavailable("the collection is locked".into()))
        }

        async fn get(&self, _reference: &str) -> Result<Secret, BackendError> {
            if self.reads.fetch_add(1, Ordering::Relaxed) < self.absent {
                Err(absent())
            } else {
                Err((self.read)())
            }
        }

        async fn delete(&self, _reference: &str) -> Result<(), BackendError> {
            Ok(())
        }

        fn kind(&self) -> &'static str {
            "prompt-closed"
        }
    }

    /// A second write would open the prompt again.
    #[tokio::test(start_paused = true)]
    async fn a_closed_prompt_is_not_opened_again() {
        let secret = Secret::new(b"probe".to_vec());
        let no_entry: MakeError = || BackendError::NotFound;

        let store = PromptClosed::new(2, no_entry);
        let (answer, waited) = put_when_store_is_there(WAIT, &store, "probe", &secret).await;
        assert!(matches!(answer, Err(BackendError::Unavailable(_))));
        assert_eq!(waited, Some(Duration::from_secs(1)));
        assert_eq!(store.asked(), (3, 1));

        // A store that never comes is not written to.
        let store = PromptClosed::new(usize::MAX, no_entry);
        let (answer, waited) = put_when_store_is_there(WAIT, &store, "probe", &secret).await;
        assert!(matches!(answer, Err(BackendError::Unavailable(_))));
        assert_eq!(waited, Some(WAIT));
        assert_eq!(store.asked(), (21, 0));

        // Nor one that refuses the read.
        let store = PromptClosed::new(0, || BackendError::PermissionDenied);
        let (answer, waited) = put_when_store_is_there(WAIT, &store, "probe", &secret).await;
        assert!(matches!(answer, Err(BackendError::PermissionDenied)));
        assert_eq!(waited, None);
        assert_eq!(store.asked(), (1, 0));

        // macOS and Windows: the one write, and no read before it.
        let store = PromptClosed::new(0, no_entry);
        let (_, waited) = put_when_store_is_there(Duration::ZERO, &store, "probe", &secret).await;
        assert_eq!(waited, None);
        assert_eq!(store.asked(), (0, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_ends_the_wait_at_once() {
        let locked: MakeError = || BackendError::PermissionDenied;
        let (answer, waited, tries) = run(WAIT, &[Err(locked), Ok(())]).await;
        assert!(matches!(answer, Err(BackendError::PermissionDenied)));
        assert_eq!((waited, tries), (None, 1));

        // Also when the store came late.
        let (answer, _, tries) = run(WAIT, &[Err(absent), Err(locked), Ok(())]).await;
        assert!(matches!(answer, Err(BackendError::PermissionDenied)));
        assert_eq!(tries, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn any_other_error_refuses_at_once() {
        let other: MakeError = || BackendError::Other("broken".into());
        let (answer, waited, tries) = run(WAIT, &[Err(other), Ok(())]).await;
        assert!(matches!(answer, Err(BackendError::Other(_))));
        assert_eq!((waited, tries), (None, 1));
    }

    /// macOS and Windows: no wait, one try, as before.
    #[tokio::test(start_paused = true)]
    async fn without_a_wait_an_absent_store_refuses_at_once() {
        let (answer, waited, tries) = run(Duration::ZERO, &[Err(absent), Ok(())]).await;
        assert!(matches!(answer, Err(BackendError::Unavailable(_))));
        assert_eq!((waited, tries), (None, 1));
        assert_eq!(super::STORE_WAIT.is_zero(), !cfg!(target_os = "linux"));
    }
}

/// gortyn/4.6 review F-20: the macOS descriptor raise.
#[cfg(test)]
mod nofile_tests {
    #[cfg(unix)]
    use super::macos_nofile_rlimit_to_set;
    #[cfg(unix)]
    use rustix::process::Rlimit;

    /// Every arm of the pure policy, on every Unix lane: raise toward the target,
    /// bounded by the hard limit, and never lower or touch an unlimited soft.
    /// The struct compared is the one `setrlimit` receives, so a swapped field,
    /// an unraised soft limit or a changed HARD limit reds here.
    #[cfg(unix)]
    #[test]
    fn the_macos_nofile_target_raises_bounded_by_the_hard_limit_and_never_lowers() {
        const TARGET: u64 = 10_240;
        // (case, soft, hard, the soft limit to set)
        type Row = (&'static str, Option<u64>, Option<u64>, Option<u64>);
        let rows: &[Row] = &[
            (
                "launchd's default: 256, unlimited hard",
                Some(256),
                None,
                Some(TARGET),
            ),
            (
                "a hard limit above the target",
                Some(256),
                Some(1 << 20),
                Some(TARGET),
            ),
            (
                "a hard limit below the target",
                Some(256),
                Some(4096),
                Some(4096),
            ),
            ("already at the target", Some(TARGET), None, None),
            (
                "already above the target (a shell ulimit)",
                Some(1 << 20),
                None,
                None,
            ),
            ("already at a low hard limit", Some(4096), Some(4096), None),
            ("an unlimited soft limit", None, None, None),
        ];
        for (case, soft, hard, expected) in rows {
            let before = Rlimit {
                current: *soft,
                maximum: *hard,
            };
            let set = macos_nofile_rlimit_to_set(before, TARGET);
            if let Some(set) = set {
                // Irreversible if wrong: an unprivileged process cannot raise a
                // hard limit back up.
                assert_eq!(
                    set.maximum, *hard,
                    "{case}: the hard limit is never changed"
                );
            }
            assert_eq!(set.map(|set| set.current), expected.map(Some), "{case}");
        }
    }

    /// The raise runs before the store opens and before the IPC listener
    /// binds, so every descriptor-holding subsystem starts under the raised
    /// limit; and it stays gated to macOS rather than vanishing from it.
    #[test]
    fn main_raises_the_macos_nofile_limit_before_the_store_opens() {
        let main = super::main_rs_code();
        let body = &main[main.find("async fn daemon_main()").expect("main")..];
        let raise = body
            .find("\n    raise_nofile_soft_limit_macos();")
            .expect("main must raise the macOS RLIMIT_NOFILE");
        assert!(
            body[..raise].ends_with("#[cfg(target_os = \"macos\")]"),
            "the raise is gated to macOS"
        );
        let store = body
            .find("Store::open_prepared(")
            .expect("main opens the store");
        let bind = body
            .find("Listener::bind(")
            .expect("main binds the IPC listener");
        assert!(raise < store && raise < bind);
    }

    /// owed/gortyn/phase-7/01: the factors directory is made after
    /// `Store::open` (which makes the state directory it lives in; before it,
    /// a fresh seat's mkdir fails and only WARNs) and before the approval
    /// startup line (whose read then sees it), on Linux only.
    #[test]
    fn main_makes_the_factors_directory_after_the_store_opens() {
        let main = super::main_rs_code();
        let body = &main[main.find("async fn daemon_main()").expect("main")..];
        let ensure = body
            .find("\n    approval::enrollment::ensure_factors_dir(&state_dir);")
            .expect("main must make the factors directory");
        assert!(
            body[..ensure].ends_with("#[cfg(target_os = \"linux\")]"),
            "the call is gated to Linux"
        );
        let store = body
            .find("Store::open_prepared(")
            .expect("main opens the store");
        let line = body
            .find("approval::log_startup(")
            .expect("main logs the approval startup line");
        assert!(store < ensure && ensure < line);
    }
}

/// gortyn/phase-8 review W30: the host pipe's early held-name refusal.
#[cfg(test)]
mod host_pipe_tests {
    use std::path::Path;

    /// The decision, every lane: an absent name proceeds; a held one refuses
    /// naming the pipe and that another daemon (another user's) may hold it;
    /// a failed listing proceeds (the bind decides).
    #[test]
    fn a_held_host_pipe_refuses_early_and_a_failed_listing_defers_to_the_bind() {
        let pipe = Path::new("\\\\.\\pipe\\proxenos");
        super::classify_host_pipe(pipe, Ok(false)).expect("an absent name binds");
        let text = super::classify_host_pipe(pipe, Ok(true))
            .expect_err("a held name must refuse")
            .to_string();
        for named in [
            "\\\\.\\pipe\\proxenos",
            "another daemon",
            "another user's proxd",
        ] {
            assert!(text.contains(named), "{named}: {text}");
        }
        super::classify_host_pipe(pipe, Err(std::io::Error::other("listing failed")))
            .expect("a failed listing defers to the bind");
    }

    /// The call site: on Windows, with the listing of the daemon's own pipe
    /// name, before the store opens and before the bind.
    #[test]
    fn main_checks_the_host_pipe_name_before_the_store_opens() {
        let main = super::main_rs_code();
        let body = &main[main.find("async fn daemon_main()").expect("main")..];
        let call = body
            .find("classify_host_pipe(pipe, proxenos_ipc::pipe_exists(pipe))?;")
            .expect("main checks the host pipe name");
        let pipe = body
            .find("let pipe = std::path::Path::new(&pipe_name);")
            .expect("the checked name is the daemon's pipe name");
        let store = body
            .find("Store::open_prepared(")
            .expect("main opens the store");
        let bind = body
            .find("Listener::bind_pipe(pipe_name)")
            .expect("main binds the host pipe");
        assert!(pipe < call && call < store && store < bind);
        assert!(
            body[..pipe].trim_end().ends_with("#[cfg(windows)]\n    {"),
            "the check is the Windows arm's"
        );
    }
}

/// gortyn/4.6 review F-53: the N12 state-dir hook.
#[cfg(test)]
mod n12_hook_tests {
    /// The hook gets the ABSOLUTE state dir. The rule it feeds is lexical, so
    /// the raw `--state-dir` string (relative when the operator typed one)
    /// never overlaps an absolute bind and the warn never fires. `main` is not
    /// callable from a test, so this is a scrape of the one setter: the
    /// absolute binding must be the code line DIRECTLY before it, byte for
    /// byte, so nothing (a shadowing rebind included) can come between.
    #[test]
    fn main_hands_n12_the_absolute_state_dir() {
        let code = super::main_rs_code();
        let lines: Vec<&str> = code.lines().collect();
        // Spelled in two halves so this test's own text is not a match.
        let setter = concat!("kernel.state_dir", ".set(");
        let at: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i].contains(setter))
            .collect();
        assert_eq!(at.len(), 1, "one setter: {at:?}");
        assert_eq!(
            lines[at[0]],
            concat!("    let _ = kernel.state_dir", ".set(n12_state_dir);"),
            "the setter's shape"
        );
        assert_eq!(
            lines[at[0] - 1],
            concat!(
                "    let n12_state_dir = ",
                "std::path::absolute(&state_dir).unwrap_or_else(|_| state_dir.clone());"
            ),
            "the hook's value is bound from the ABSOLUTE state dir on the line \
             directly before the setter"
        );
    }
}

#[cfg(test)]
mod accept_loop_tests {
    use std::time::Duration;
    use tokio::task::JoinSet;

    /// M10/R34 — the accept loop reaps its `JoinSet` WHILE it serves.
    ///
    /// tokio retains a completed task's entry until it is joined, and the
    /// daemon's only reap used to be the post-`break` shutdown drain — while
    /// the same set also holds the long-lived background tasks, so nothing
    /// else ever emptied it. A long-running daemon therefore accumulated one
    /// entry per connection ever served, for the life of the process.
    ///
    /// The loop itself lives in `main`, driven by a real listener and a real
    /// signal handler, so the WIRING has no honest end-to-end test here; this
    /// pins the two things about the one-line arm that can go wrong. `biased`
    /// puts the arm before the always-ready work source, and the `Some(..)`
    /// pattern disables the branch while the set is EMPTY. A bare
    /// `res = tasks.join_next()` would resolve to `None` immediately and spin
    /// at the top of the select forever, starving the work arm; the loop
    /// completing inside the timeout is that property's assertion.
    #[tokio::test]
    async fn the_join_next_arm_reaps_while_the_loop_still_serves() {
        let mut tasks: JoinSet<()> = JoinSet::new();
        let (work_tx, mut work_rx) = tokio::sync::mpsc::unbounded_channel::<u32>();
        for i in 0..128u32 {
            work_tx.send(i).unwrap();
        }
        // Keep the sender alive: the work arm remains continuously ready for
        // the whole assertion, like a saturated listener backlog.
        let _work_tx = work_tx;
        // Put one ALREADY-completed entry in the JoinSet before the saturated
        // loop begins. Both select arms are therefore ready on its first poll:
        // ordering, not scheduler timing, decides whether reaping happens.
        tasks.spawn(async {});
        tokio::task::yield_now().await;

        let mut accepted = 0u32;
        let mut reaped_in_loop = 0u32;
        let ran = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                tokio::select! {
                    biased;
                    Some(res) = tasks.join_next() => {
                        res.expect("no task panicked");
                        reaped_in_loop += 1;
                    }
                    item = work_rx.recv() => match item {
                        Some(_) => {
                            accepted += 1;
                            tasks.spawn(async {});
                            if accepted == 64 {
                                break;
                            }
                        }
                        None => break,
                    }
                }
            }
        })
        .await;

        assert!(
            ran.is_ok(),
            "the loop must make progress — an always-ready reaping arm would \
             spin at the top of a biased select and starve the work arm"
        );
        assert_eq!(accepted, 64, "the bounded test workload was accepted");
        assert!(
            reaped_in_loop > 0,
            "no task was reaped while the loop ran; entries accumulate for the \
             life of the process"
        );

        // Whatever the loop had not reaped yet still drains, exactly as the
        // daemon's post-`break` shutdown drain does.
        let drained = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(res) = tasks.join_next().await {
                res.expect("no task panicked");
            }
        })
        .await;
        assert!(drained.is_ok(), "the drain must not hang");
        assert!(tasks.is_empty());
    }
}
