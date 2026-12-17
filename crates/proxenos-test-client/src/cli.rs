// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! CLI parser for `proxenos-test-client`.

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "proxenos-test-client",
    version,
    about = "Manual / scripted client for the Proxenos daemon"
)]
pub struct Args {
    /// State directory used to discover the socket path
    /// (reads `<state_dir>/socket-path`). Defaults to
    /// `proxenos_store::default_state_dir()`.
    #[arg(long)]
    pub state_dir: Option<PathBuf>,

    /// Override the socket path directly, skipping discovery (Unix).
    #[arg(long, conflicts_with = "state_dir")]
    pub socket: Option<PathBuf>,

    /// Windows: the daemon named-pipe name to connect to. Defaults to
    /// `proxenos_ipc::default_pipe_name()` (`\\.\pipe\proxenos`). Ignored on Unix,
    /// where the daemon listens on a UDS discovered via `--state-dir`/`--socket`.
    #[arg(long)]
    pub pipe: Option<String>,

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
        #[arg(long)]
        since: Option<u64>,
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
    /// Sandbox operations (create / exec / signal / destroy / list / get).
    #[command(subcommand)]
    Sandbox(SandboxCommand),
    /// Network observability (recent egress events).
    #[command(subcommand)]
    Network(NetworkCommand),
    /// Backend-instance registry operations (register / remove / list / get).
    #[command(subcommand)]
    Backend(BackendCommand),
    /// Pool registry operations (list / get / routable / enable / class).
    #[command(subcommand)]
    Pool(PoolCommand),
    /// Harness-recipe operations (register / remove / list / get / policy / launch).
    #[command(subcommand)]
    Recipe(RecipeCommand),
    /// Async-job operations (status / list) — v1.0/8.2. Jobs are
    /// session-scoped: only useful within one process's session (the
    /// in-process --async + poll pattern, or the app's long-lived
    /// connection).
    #[command(subcommand)]
    Job(JobCommand),
    /// Dry-run the routing engine for a target (alias name or model id): render
    /// the resolved target, the scoring preset, and the ranked candidate chain
    /// with per-candidate explanations — or the near-miss / unresolved report.
    /// The operator's what-if tool; `PoolManage`-gated, always audited
    /// (`route.decided`). No capability flag — it auto-discovers the session's
    /// `pool_manage` cap (the pool/recipe precedent).
    Route {
        /// The `model` field to resolve: an alias name (e.g. `proxenos/small`)
        /// or an exact `model_variant_id`.
        target: String,
        /// Opt into hosted pools. Default off — the fail-closed hosted gate
        /// keeps routing local-only unless asked.
        #[arg(long)]
        allow_hosted: bool,
        /// Minimum context window in tokens the request needs (omit = unstated;
        /// a pool with unknown context then passes).
        #[arg(long)]
        min_context: Option<u32>,
        /// Require a modality (omit = no modality constraint).
        #[arg(long, value_enum)]
        modality: Option<ModalityArg>,
        /// Override the daemon/alias default preset for this what-if (omit =
        /// defer to the resolved alias's policy, then the daemon default).
        #[arg(long, value_enum)]
        policy: Option<PresetArg>,
    },
    /// Route-alias operations (set / remove / list / get). The operator-editable
    /// named-target table; `PoolManage`-gated (writes audited).
    #[command(subcommand)]
    RouteAlias(RouteAliasCommand),
    /// Cross-node stoa operations over the mesh (byzantion/3.2).
    #[command(subcommand)]
    Peer(PeerCommand),
    /// Fleet-view operations (byzantion/4.2): the LOCAL RAM view of mesh
    /// peers' pools (no dial - the daemon's puller feeds it on cadence).
    #[command(subcommand)]
    Fleet(FleetCommand),
}

/// Fleet-view operations (byzantion/4.2). `fleet view` reads THIS seat's
/// RAM-only view (tag 97) - `PoolManage`-session-gated, the same grant the
/// local pool read demands; origin-tagged and staleness-stamped, empty when
/// `[mesh].use_fleet_inference` is off.
#[derive(Debug, Subcommand)]
pub enum FleetCommand {
    /// Render per-peer pools with presence + staleness.
    View,
    /// Render the seat's own mesh status (byzantion/6.1, tag 98): per-peer
    /// presence with reasons/timestamps/paths, the installed epoch +
    /// membership, the relay ceiling/selection/effective state, and the
    /// coordinator serving flag. `PoolManage`-session-gated like `view`;
    /// a mesh-off daemon renders `enabled: false`, never an error.
    Status,
}

/// Cross-node stoa operations (byzantion/3.2 — the mesh ingress). Gated like
/// their local twins: `peer audit` requires HOLDING `SystemMetadata` (the
/// grant the envelope wraps — you cannot delegate what you do not hold) and
/// a provisioned seat capability key; the daemon refuses loudly otherwise.
#[derive(Debug, Subcommand)]
pub enum PeerCommand {
    /// Query a fleet peer's audit log over `proxenos/stoa/1` (tag 96). The
    /// response is origin-tagged with the serving seat's device UUID;
    /// fetched entries are never persisted locally.
    Audit {
        /// The serving seat's device UUID (resolved against THIS seat's
        /// installed authorized set — never an address).
        #[arg(long)]
        device: String,
        /// Return entries with `sequence > since`.
        #[arg(long)]
        since: Option<u64>,
        /// Cap the number of entries returned (the serving seat also caps
        /// at 10_000).
        #[arg(long, default_value_t = 100)]
        limit: u32,
        /// Filter by `event_kind`. Empty string means no filter.
        #[arg(long, default_value = "")]
        kind: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum CapCommand {
    /// List capabilities visible to the calling session.
    List {
        /// Listing scope: "session" | "user" | "user:live" (only the user's
        /// UNREVOKED, USER-bound rows; expired ones included) | "task:UUID".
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
    /// Arm this seat's HOST ssh-agent door for a key-holding seat
    /// (gortyn/4.4): issue the User-bound capability PAIR the door looks for
    /// on every request — the tag-29 `AgentForward{[SEAT]}` half and the
    /// tag-28 `AgentBrokering` half.
    ///
    /// The daemon must already be configured with
    /// `ssh_agent_forward_seat = "<SEAT_UUID>"`; arming an unconfigured
    /// daemon issues the pair and changes nothing else. Disarming uses
    /// `cap revoke`: remove every qualifying row of either grant kind.
    /// With just one pair, revoking either half suffices.
    ///
    /// Whichever qualifying half is missing is issued; if both are already
    /// live the command refuses and lists every qualifying row. The tag-28
    /// half carries no seat and is reused across seats. Manual issuance or
    /// concurrent arms can leave duplicates; a surviving pair keeps the door on.
    ///
    /// The spelling of this subcommand is in lockstep with the daemon's
    /// unarmed-door WARN (`agent/host_door.rs`'s `ARM_COMMAND`); the pin is
    /// `the_arm_command_the_daemon_prints_is_this_subcommand`.
    ArmAgentForward {
        /// The KEY-HOLDING seat's device uuid, canonical lowercase
        /// hyphenated — the same spelling `fleet view` prints and the
        /// daemon's `ssh_agent_forward_seat` carries.
        #[arg(value_name = "SEAT_UUID", value_parser = canonical_device_uuid)]
        seat: String,
    },
}

/// A canonical lowercase hyphenated device uuid, or a parse error.
///
/// REFUSED, never rewritten (P4-33b's rule, and `HarnessRecipe`'s
/// `agent_forward_target` before it): the daemon compares
/// `ssh_agent_forward_seat` to a grant's target as TEXT, and silently
/// canonicalizing a braced or uppercase spelling here would mint a capability
/// whose printed target is not the one the operator typed.
///
/// At the clap `value_parser`, so the refusal is exit 2 with usage — before
/// the client opens a socket, and long before anything is issued.
fn canonical_device_uuid(raw: &str) -> Result<String, String> {
    match uuid::Uuid::parse_str(raw) {
        Ok(parsed) if parsed.to_string() == raw => Ok(raw.to_owned()),
        Ok(parsed) => Err(format!(
            "not a canonical device uuid; canonical spelling is `{parsed}`"
        )),
        Err(_) => Err("not a device uuid".to_string()),
    }
}

/// A tmux session name, which lands in the server socket's name
/// (`/run/proxenos-tmux-<name>.sock` in the macOS guest, the label
/// `proxenos-<name>` on Linux): 1-32 characters of `[A-Za-z0-9_-]`, so it
/// cannot leave that directory or collide with a dotfile.
/// Refused at parse time, before the client opens a socket.
#[cfg(unix)]
fn tmux_session_name(raw: &str) -> Result<String, String> {
    let ok = (1..=32).contains(&raw.len())
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(raw.to_owned())
    } else {
        Err("a session name is 1-32 characters of [A-Za-z0-9_-] (it names a socket path)".into())
    }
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

#[derive(Debug, Subcommand)]
pub enum SandboxCommand {
    /// Create a sandbox from a minimal generated spec.
    Create {
        /// CapabilityId of the `SandboxLifecycle` cap authorizing the
        /// create.
        #[arg(long)]
        lifecycle_cap: String,
        /// Requested kind: "native-vm" (the default) | "native" | "wasm".
        /// `native-vm` requests the virtualized floor (byzantion/8.3 —
        /// Linux: Firecracker, or `unavailable` on a KVM-less host;
        /// macOS/Windows: resolves to the platform VM). `native` is the
        /// platform primitive — on Linux the container tier, which is opt-in
        /// (`[sandbox] allow_container` in the daemon's config.toml) and
        /// refused `unavailable` without it (release-readiness T7f). (wasm is
        /// rejected until milestone 4.6 — useful for exercising the
        /// FeatureUnsupported path.)
        #[arg(long, default_value = "native-vm")]
        kind: String,
        /// Optional owning-task UUID; empty = session-scoped.
        #[arg(long, default_value = "")]
        task: String,
        /// Memory limit in bytes.
        #[arg(long, default_value_t = 256 * 1024 * 1024)]
        memory_bytes: u64,
        /// CPU limit in millicores.
        #[arg(long, default_value_t = 1000)]
        cpu_millicores: u32,
        /// Wall-clock limit in milliseconds.
        #[arg(long, default_value_t = 30_000)]
        wall_time_ms: u64,
        /// Human-readable label.
        #[arg(long, default_value = "")]
        label: String,
        /// Name hint for the sandbox (informs the generated name).
        #[arg(long, default_value = "")]
        name_hint: String,
        /// Bind mount as `host:guest:ro|rw`; repeatable (byzantion/9.2).
        /// The mode and guest path parse from the RIGHT, so a Windows
        /// host path's drive colon survives. On VM tiers the guest path
        /// must be a pre-baked role dir (/workspace, /harness, /scratch).
        #[arg(long = "bind")]
        bind: Vec<String>,
    },
    /// Run a one-shot command inside an existing sandbox.
    Exec {
        sandbox_id: String,
        /// CapabilityId of the `SandboxExec` cap covering the sandbox.
        #[arg(long)]
        exec_cap: String,
        /// argv; pass repeatedly. The first entry is the program.
        #[arg(long = "arg", required = true)]
        argv: Vec<String>,
        /// Wall-clock limit for this exec, in milliseconds.
        #[arg(long, default_value_t = 30_000)]
        wall_time_ms: u64,
    },
    /// Attach an interactive PTY exec to a sandbox (v1.0/8.1). The
    /// local terminal goes raw and the connection mode-switches into
    /// the PTY relay after the daemon's OK; Ctrl-C is byte 0x03 to
    /// the guest, and the session ends when the command exits (e.g.
    /// `exit` in a shell). Each attach starts a FRESH process: closing
    /// the terminal hangs it up (SIGHUP); there is no reattach
    /// (docs/future/0019) except through `--tmux`. Unix-only (termios
    /// raw mode); Windows ConPTY attach is a later milestone.
    ///
    /// Typed at the start of a line (as in ssh), `~.` detaches — the
    /// connection closes, which hangs the program up like closing the
    /// terminal — and `~~` sends one `~`; only when stdin is a terminal.
    /// On the way out the client resets the terminal modes a full-screen
    /// program leaves on (mouse, bracketed paste, alternate screen, keypad,
    /// colors). Exit status: the program's own, 128+N if signal N killed
    /// it, 255 if the session ended without one (detached, the connection
    /// failed, a signal ended the client, or a --raw handshake was refused);
    /// the printed record says why.
    #[cfg(unix)]
    Attach {
        /// The sandbox: its UUID, a unique UUID prefix (4+ hex chars),
        /// its exact name, or the name it was launched under (`hermes-fn`
        /// for `hermes-fn-8f314de0`). Only running sandboxes match; an
        /// ambiguous target lists the candidates.
        sandbox: String,
        /// CapabilityId of a `SandboxExec` cap covering the sandbox. Each
        /// invocation is a fresh session, so only a capability bound to the
        /// user (`cap issue --binding user`) can work here. Normally
        /// omitted: the client then mints its own, scoped to exactly this
        /// sandbox's name and bound to this session (revoked when the
        /// client exits) — what the app's terminal pane does. No new
        /// authority: the daemon checks ownership and the exec capability
        /// exactly as before.
        #[arg(long)]
        exec_cap: Option<String>,
        /// argv; pass repeatedly. The first entry is the program. Default:
        /// `/bin/sh`.
        #[arg(long = "arg")]
        argv: Vec<String>,
        /// Run (or rejoin) a tmux session instead: `--tmux` for session
        /// "main", `--tmux=NAME` for another (1-32 of [A-Za-z0-9_-]).
        /// Closing the terminal then only detaches, and the next `--tmux`
        /// attach rejoins it. tmux ships in the macOS, Linux container and
        /// Linux micro-VM guests; a Windows (HCS) sandbox refuses --tmux
        /// before anything is minted. Note what it changes:
        /// closing the terminal no longer stops what runs inside — Destroy
        /// or the wall clock does — and any process in the sandbox can
        /// drive the session. Copy-mode copies reach your clipboard only
        /// with --raw-output: tmux sends them to your terminal as OSC 52,
        /// which the output filter drops.
        #[arg(
            long,
            value_name = "SESSION",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "main",
            value_parser = tmux_session_name,
            conflicts_with = "argv"
        )]
        tmux: Option<String>,
        /// Extra literal env (KEY=VALUE); pass repeatedly.
        #[arg(long = "env")]
        env: Vec<String>,
        /// Working directory inside the sandbox.
        #[arg(long, default_value = "")]
        cwd: String,
        /// The guest PTY's `TERM`. Default: yours, except Ghostty's and
        /// kitty's `xterm-*` names, which no Debian package carries and
        /// which are sent as `xterm-256color`. (`--env TERM=` cannot do
        /// this: the daemon sets TERM after the env.) Every Unix guest has
        /// `ghostty` and `kitty` entries: `--term ghostty` uses them.
        #[arg(long, value_name = "TERM")]
        term: Option<String>,
        /// Write the sandbox's output to the terminal unfiltered. By
        /// default the client drops the escape sequences that make a
        /// terminal act on the HOST — clipboard writes (OSC 52 and kin),
        /// file transfer, desktop notifications, kitty graphics and every
        /// other APC/PM/SOS string, tmux passthrough, iTerm2's tmux
        /// integration, kitty remote control, C1 controls in any encoding,
        /// malformed UTF-8 — because the program in the sandbox is
        /// untrusted. Inline images need this flag. --raw turns it on.
        #[arg(long, default_value_t = false, default_value_if("raw", "true", "true"))]
        raw_output: bool,
        /// For a program on the other end, not a person: the guest terminal
        /// is set raw (no echo, no Ctrl-C translation, no line editing)
        /// BEFORE any input is sent, so the program's first bytes arrive
        /// unchanged. The guest runs `sh -c '… stty raw -echo …; exec
        /// PROGRAM'`, so it needs `sh` and `stty`; without them the attach is
        /// refused by name. Implies --raw-output: the output filter is off,
        /// so whatever reads this output is responsible for any terminal
        /// escapes in it. Refused when stdout is a terminal. Stdin's end
        /// sends nothing (0x04 would be data), so the program must end on
        /// its own; a signal detaches, and so does `~.` at the start of a
        /// line once the guest is ready, when stdin is a terminal. Stdin
        /// that is not a terminal (a pipe, a file) is not scanned: a `~.`
        /// in it is sent as data. The exit record is printed to stderr, so
        /// stdout carries only the program's bytes. A refused handshake
        /// exits 255, its record saying why; a session that ends before the
        /// guest is ready (a signal, a lost connection) exits 255 with
        /// `before_ready` in its record.
        #[arg(
            long,
            default_value_t = false,
            requires = "argv",
            conflicts_with = "tmux"
        )]
        raw: bool,
    },
    /// Send a signal to a sandbox.
    Signal {
        sandbox_id: String,
        /// One of: term | kill | int | hup | usr1 | usr2.
        #[arg(long)]
        signal: String,
        /// CapabilityId of the `SandboxLifecycle` cap. Default: this
        /// session's own owner lifecycle cap (`main.rs::sandbox_lifecycle_cap`).
        #[arg(long)]
        lifecycle_cap: Option<String>,
    },
    /// Destroy a sandbox — any of the caller's, including one whose
    /// launching session has closed (future/0073's orphan).
    Destroy {
        sandbox_id: String,
        #[arg(long, default_value = "client_requested")]
        reason: String,
        /// CapabilityId of the `SandboxLifecycle` cap. Default: this
        /// session's own owner lifecycle cap (`main.rs::sandbox_lifecycle_cap`).
        #[arg(long)]
        lifecycle_cap: Option<String>,
    },
    /// List the calling user's sandboxes.
    List {
        /// Include terminated sandboxes in the listing.
        #[arg(long, default_value_t = false)]
        include_terminated: bool,
    },
    /// Fetch a single sandbox by id.
    Get { sandbox_id: String },
}

#[derive(Debug, Subcommand)]
pub enum NetworkCommand {
    /// List recent egress connection events, newest first.
    Events {
        /// Restrict to one sandbox (UUID); empty = all the caller's
        /// sandboxes.
        #[arg(long, default_value = "")]
        sandbox: String,
        /// Cap the number of events returned (server also caps at
        /// 10_000).
        #[arg(long, default_value_t = 100)]
        limit: u32,
        /// Page forward from a previously-returned `event_id`; empty =
        /// newest first.
        #[arg(long, default_value = "")]
        after: String,
    },
}

// =============================================================================
// Pool-registry dispatch (v1.0/phase-1 milestone 1.6)
// =============================================================================
//
// Every backend/pool RPC is `PoolManage`-gated. None of these commands takes a
// capability flag: each invocation opens a fresh session whose owner caps are
// re-minted bound to *that* session, so a cap id from an earlier invocation is
// unusable here (the engine's binding check rejects it). Instead each gated
// command auto-discovers its session's `pool_manage` cap at dispatch time. See
// `main.rs::pool_manage_cap`.

#[derive(Debug, Subcommand)]
pub enum BackendCommand {
    /// Register a backend instance. The daemon stamps its pinned node identity
    /// (there is deliberately no `--node` flag); the output prints the assigned
    /// id and the full descriptor.
    Register {
        /// Backend engine / provider identity.
        #[arg(long, value_enum)]
        kind: BackendKindArg,
        /// How the backend manages its loaded model set.
        #[arg(long, value_enum)]
        paging_policy: PagingPolicyArg,
        /// Backend endpoint URL (e.g. `http://127.0.0.1:8080/v1`).
        #[arg(long)]
        endpoint: String,
        /// Memory ceiling in bytes; 0 = unknown/unbounded.
        #[arg(long, default_value_t = 0)]
        memory_ceiling_bytes: u64,
        /// Max concurrent requests the backend will accept.
        #[arg(long)]
        concurrency_budget: u32,
        /// Concurrency profile. `queue` additionally requires `--queue-depth`.
        #[arg(long, value_enum)]
        concurrency_profile: ConcurrencyProfileArg,
        /// Queue depth — required iff `--concurrency-profile queue`.
        #[arg(long)]
        queue_depth: Option<u32>,
        /// Batch behavior. Default: neutral.
        #[arg(long, value_enum, default_value = "neutral")]
        batch_behavior: BatchBehaviorArg,
        /// Sovereignty class. Default: local.
        #[arg(long, value_enum, default_value = "local")]
        sovereignty: SovereigntyArg,
        /// Trust-class isolation. Default: shared.
        #[arg(long, value_enum, default_value = "shared")]
        isolation: IsolationArg,
        /// Backend management. Default: external.
        #[arg(long, value_enum, default_value = "external")]
        management: ManagementArg,
        /// Model-id prefix filter; repeatable. Empty = no filter
        /// (v1.0/phase-5; applied by the reconcile, not the adapter).
        #[arg(long = "model-filter")]
        model_filter: Vec<String>,
        /// Credential the probe authenticates with (v1.0/phase-5):
        /// a credential label (resolved via the list RPC; labels are
        /// unique per (owner, provider) — an ambiguous label errors)
        /// or a raw CredentialId UUID. Omit for keyless backends.
        #[arg(long)]
        credential: Option<String>,
    },
    /// Remove a backend instance (cascades to its pools).
    Remove { backend_id: String },
    /// List all registered backend instances.
    List,
    /// Fetch a single backend instance by id.
    Get { backend_id: String },
}

#[derive(Debug, Subcommand)]
pub enum PoolCommand {
    /// List pools (probe-derived). Disabled pools are hidden unless asked for.
    List {
        /// Include operator-disabled pools in the listing.
        #[arg(long, default_value_t = false)]
        include_disabled: bool,
    },
    /// Fetch a single pool by id.
    Get { pool_id: String },
    /// List routable pools (enabled AND on a reachable backend). The canonical
    /// routable view.
    Routable {
        /// Narrow to one model variant id; omit for all.
        #[arg(long)]
        model: Option<String>,
        /// Narrow to one node; omit for all.
        #[arg(long)]
        node: Option<String>,
    },
    /// Enable a pool for routing.
    Enable { pool_id: String },
    /// Disable a pool (excluded from routable).
    Disable { pool_id: String },
    /// Trigger an on-demand throughput calibration (the bench trigger).
    ///
    /// WARNING: this faults the model into memory and runs real inference,
    /// which on a demand-paged backend (oMLX) EVICTS whatever is currently
    /// resident. It is the only writer of `effective_throughput`. Hosted pools
    /// are not supported (their throughput is never measured).
    Calibrate {
        pool_id: String,
        /// Submit as an async job (tag 93, v1.0/8.2); see `recipe launch
        /// --async` for the session-scoping caveat.
        #[arg(long = "async")]
        submit_async: bool,
    },
    /// Model-class override operations (get / set / clear).
    #[command(subcommand)]
    Class(PoolClassCommand),
}

#[derive(Debug, Subcommand)]
pub enum JobCommand {
    /// Print one job's status (state, timestamps, decoded result or
    /// the wire error).
    Status { job_id: String },
    /// List the calling session's jobs, submission order.
    List,
}

#[derive(Debug, Subcommand)]
pub enum PoolClassCommand {
    /// Print the class override for a model variant, or "no override".
    Get { model: String },
    /// Set the class override for a model variant.
    Set {
        model: String,
        #[arg(value_enum)]
        class: ClassArg,
    },
    /// Clear the class override for a model variant.
    Clear { model: String },
}

// =============================================================================
// Harness-recipe dispatch (v1.0/phase-4 milestone 4.6)
// =============================================================================
//
// Every recipe RPC is `RecipeManage`-gated. Like the pool commands, none takes
// a capability flag: each invocation opens a fresh session and auto-discovers
// that session's `recipe_manage` cap at dispatch time (`main.rs::recipe_manage_cap`).

#[derive(Debug, Subcommand)]
pub enum RecipeCommand {
    /// Register the built-in Claude Code recipe, optionally as an operator
    /// variant (the documented `claude-code-api` shape: a base-url override
    /// derives the matching egress destination; `--credential` fills the
    /// flavor's API-key slot with a launch-issued handle). The daemon assigns
    /// a fresh server-side id and prints the descriptor.
    Register {
        /// Name to register the recipe under (REQUIRED; must be unique among
        /// enabled). No default — the daemon seeds the brokered `claude-code`,
        /// so a bare `register` needs an explicit name. With no `--base-url`
        /// this registers a BROKERED recipe (the same shape as the seeded
        /// `claude-code`); `--base-url <https-url>` registers a direct-to-
        /// backend recipe (the `claude-code-api` shape).
        #[arg(long)]
        name: String,
        /// Which built-in harness to register (default: `claude-code`). `pi`,
        /// `opencode` (both seeded, v1.0/phase-11) and `hermes` (registerable
        /// only) are the brokered, keyless, OpenAI-compatible recipes — they
        /// REJECT `--base-url` / `--credential` / `--interactive` (those are
        /// claude-code-only); `--model` overrides the brokered alias. `hermes`
        /// refuses a model with under 64K context — see the harness-recipes
        /// runbook.
        #[arg(long, value_enum, default_value = "claude-code")]
        harness: HarnessArg,
        /// Endpoint base-url override (`http(s)://host[:port]`, a host root
        /// — no `/v1` suffix). Also allow-lists `host:port` in the recipe's
        /// egress policy. claude-code only.
        #[arg(long)]
        base_url: Option<String>,
        /// Model the harness should request (`endpoint_config.model_override`).
        #[arg(long)]
        model: Option<String>,
        /// Credential id (from `credential enroll`) to issue a handle for at
        /// launch, injected as the flavor's API-key env var. The recipe row
        /// stores only this id — never key material.
        #[arg(long)]
        credential: Option<String>,
        /// Register an INTERACTIVE-broker recipe (v1.0/0.10.5,
        /// `docs/future/0030`): brokered inference to a LOCAL pool, but with
        /// the two startup-preflight egress hosts (`api.anthropic.com`,
        /// `platform.claude.com`) and an `ANTHROPIC_API_KEY` credential the
        /// interactive `claude` TUI needs at startup (it ignores
        /// `ANTHROPIC_BASE_URL` for its preflight + auth gate; `claude -p`
        /// does not). REQUIRES `--credential`; REJECTS `--base-url`
        /// (interactive is broker-only). See the claude-code-interactive-broker
        /// runbook in `harness-recipes.md`.
        #[arg(long, default_value_t = false)]
        interactive: bool,
        /// Isolation tier the registered recipe requests (byzantion/8.3).
        /// `virtualized` (the default, release-readiness T7f) requests the VM
        /// floor, the seeded defaults' posture: on Linux it requires the
        /// Firecracker micro-VM tier (the workspace is guest tmpfs scratch
        /// unless `--workspace` supplies a host path at launch, and the
        /// harness always is — byzantion/9.5, so an `--interactive`
        /// subscription login lasts one launch). `container` is the
        /// platform's default primitive — on Linux the youki container, which
        /// is opt-in (`[sandbox] allow_container` in the daemon's
        /// config.toml) and refused `unavailable` at launch without it. On
        /// macOS/Windows the platform sandbox is already a VM, so both values
        /// run the same VM there; on Windows `virtualized` makes the harness
        /// VM scratch (an `--interactive` login lasts one launch) while
        /// `container` binds the recipe's managed harness folder.
        #[arg(long, value_enum, default_value = "virtualized")]
        tier: TierArg,
        /// Broker the operator's SSH agent into this recipe's sandbox (every
        /// Unix tier since gortyn/3.3: container, Firecracker, AVF).
        #[arg(long, default_value_t = false)]
        agent_brokering: bool,
        /// Forward this recipe's agent socket to ANOTHER seat's keys
        /// (gortyn/4.3): the sandbox's signing requests cross the mesh to the
        /// named device, which runs its own verdict, instead of reaching this
        /// seat's upstream agent. Requires `--agent-brokering`. `recipe
        /// launch` pre-issues `AgentForward{[this uuid]}` beside the
        /// brokering capability, and a create whose target that capability
        /// does not cover is refused.
        #[arg(long, value_name = "DEVICE_UUID", requires = "agent_brokering")]
        agent_forward: Option<String>,
        /// The approval rung this recipe's agent door carries (gortyn/phase-6),
        /// for a signing request only a human-in-loop grant covers. `deny`
        /// (the default): refused `prompt_unavailable` at posture `on`.
        /// `prompt`: at `on` the local agent door asks this seat's operator
        /// (Touch ID on a Mac with a factor enrolled), and each ask spends
        /// one use of the allowance, answered or not; at `audit` the would-be
        /// ask is recorded and spends with no sheet; `off` evaluates nothing.
        /// `prompt` requires `--agent-brokering` and is refused beside
        /// `--agent-forward`; the recipe's own validation refuses both, the
        /// rule the daemon runs again at registration, so `deny` stays legal
        /// on every recipe.
        #[arg(long, value_enum, default_value = "deny")]
        agent_approval: AgentApprovalArg,
        /// Append an `Ssh` egress destination (repeatable; gortyn/3.4). A
        /// bare `HOST` admits the scheme default, port 22; a nonstandard port
        /// is declared explicitly as `HOST:PORT` (ADR 0037 — the label is a
        /// declaration, host+port are enforced). Hostnames and IPv4 literals
        /// only. The row is added beside the harness Https rows, so
        /// `--ssh github.com` is a SEPARATE row from the seeded
        /// `github.com:443 https` one.
        #[arg(long = "ssh", value_name = "HOST[:PORT]")]
        ssh: Vec<String>,
        /// `--ssh`, with the destination's private-address opt-in set
        /// (future/0158): the egress proxy dials a PRIVATE address (RFC 1918,
        /// CGNAT, unique-local) that the name resolves to only for such a
        /// destination — a homelab LAN host. Loopback, link-local and the
        /// rest of the always-deny set have no opt-in.
        #[arg(long = "ssh-private", value_name = "HOST[:PORT]")]
        ssh_private: Vec<String>,
    },
    /// Remove a recipe by id. Its harness folder, if it has one, is kept on
    /// disk and named in the output; no later recipe reaches it (except a
    /// re-seeded default, which carries the same fixed id).
    Remove { recipe_id: String },
    /// List recipes. Disabled recipes are hidden unless asked for.
    List {
        /// Include operator-disabled recipes in the listing.
        #[arg(long, default_value_t = false)]
        include_disabled: bool,
    },
    /// Fetch a single recipe by id.
    Get { recipe_id: String },
    /// Show the `NetworkPolicy` a recipe would launch with (tag-60).
    Policy { recipe_id: String },
    /// Set the private-address opt-in (future/0158) on every destination of
    /// a stored recipe whose host pattern is exactly HOST (`*.lan.example`
    /// names a glob row), in place: an `UpdateRecipe` (tag 104) that keeps
    /// the recipe's id, compare-and-swap on the descriptor just loaded.
    /// `--off` clears it.
    AllowPrivate {
        recipe_id: String,
        host: String,
        #[arg(long, default_value_t = false)]
        off: bool,
    },
    /// Launch a sandbox from a recipe. `--workspace` supplies the workspace
    /// mount's host path; `--harness` supplies the harness mount's host path.
    ///
    /// On a Linux or Windows VM-floor (`virtualized`) recipe, `--workspace`
    /// is OPTIONAL (omit it for VM-private tmpfs scratch, supply it to share
    /// the directory in) and `--harness` is REFUSED: that role is always
    /// VM-private there (byzantion/9.5, 9.10). Everywhere else — the Linux
    /// container tier, macOS (either tier), Windows `container` —
    /// `--workspace` is required when the recipe declares it, and an omitted
    /// `--harness` uses the recipe's harness folder, which proxd creates on
    /// first launch and keeps: `~/.proxenos/recipes/<recipe id>/harness`
    /// (`%LOCALAPPDATA%\proxenos-recipes\<recipe id>\harness` on Windows),
    /// kept across edits of the recipe. One sandbox at a time uses it on this
    /// daemon; `--harness` with a folder outside that collection is the
    /// override. Any path inside the collection other than the recipe's own
    /// harness folder, or one CONTAINING the collection (such as `~` as the
    /// workspace), is refused.
    Launch {
        /// The recipe id to launch.
        recipe_id: String,
        /// Host path bound at the recipe's `workspace` mount role. Optional
        /// on a Linux or Windows VM-floor recipe (omit for guest tmpfs
        /// scratch).
        #[arg(long)]
        workspace: Option<String>,
        /// Host path bound at the recipe's `harness` mount role, if it has
        /// one. Omit it to use the recipe's harness folder; refused on a
        /// Linux or Windows VM-floor recipe (always VM-private there).
        #[arg(long)]
        harness: Option<String>,
        /// Submit as an async job (tag 92, v1.0/8.2): print the job id
        /// immediately and poll with `job status <id>` — note jobs are
        /// session-scoped, so the poll must reuse THIS process's session;
        /// across invocations the id reads not_found (the recorded
        /// limitation; the app's long-lived session is the real consumer).
        #[arg(long = "async")]
        submit_async: bool,
        /// Run this shell command in the launched sandbox (repeatable, in
        /// order; gortyn/3.4). Each value runs as `/bin/sh -c VALUE` through
        /// the launch-returned exec capability, over THIS process's one IPC
        /// session — those capabilities are session-bound, so a separate
        /// `sandbox exec` invocation could never use them. One JSON record
        /// per step; the sandbox is destroyed at the end unless `--keep`.
        /// The process exits nonzero if any step exits nonzero. Refused with
        /// `--async` (a job returns only an id; there is no sandbox here).
        #[arg(
            long = "exec",
            value_name = "SHELL_CMD",
            conflicts_with = "submit_async"
        )]
        exec: Vec<String>,
        /// Per-step wall-time ceiling in ms (the `sandbox exec` default).
        #[arg(long, default_value_t = 30_000)]
        exec_wall_ms: u64,
        /// Leave the sandbox running after the last `--exec` step.
        #[arg(long, requires = "exec")]
        keep: bool,
    },
}

/// Isolation tier a registered recipe requests (byzantion/8.3). Clap renders
/// `container` / `virtualized`; the `main.rs` mapper sets the built
/// descriptor's `kind_requested`. `virtualized` is the user-facing name of
/// the spec's separate-kernel tier, whose identifiers stay
/// (`IsolationTier::SeparateKernel`, proto `ISOLATION_TIER_SEPARATE_KERNEL`).
/// It replaced the value `separate-kernel` in 2026-09 with no alias: the old
/// value is refused (see the CHANGELOG).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TierArg {
    /// The platform's default sandbox primitive (Linux: the youki
    /// container, opt-in via `[sandbox] allow_container`).
    Container,
    /// The VM floor ("at least a separate kernel"; Linux: a Firecracker
    /// micro-VM — refused `unavailable` on a KVM-less host) — the register
    /// default (release-readiness T7f).
    #[value(name = "virtualized")]
    SeparateKernel,
}

/// The approval rung `recipe register --agent-approval` declares
/// (gortyn/phase-6). Clap renders exactly `deny` / `prompt`; the `main.rs`
/// mapper sets the built descriptor's `agent_approval`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AgentApprovalArg {
    /// Only standing grants authorize at posture `on` — the default, and
    /// what an absent field on the wire means.
    Deny,
    /// The local agent door may ask the operator (Touch ID, posture `on`);
    /// each ask spends one use of the allowance.
    Prompt,
}

/// Which built-in harness `recipe register` builds the descriptor for. Clap
/// renders these kebab-case (`claude-code` / `pi` / `opencode` / `hermes`); the
/// `main.rs` `recipe_register` mapper picks the matching builder.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum HarnessArg {
    /// Claude Code (the default) — supports `--base-url` / `--credential` /
    /// `--interactive` operator variants.
    ClaudeCode,
    /// Pi — brokered, keyless, OpenAI-compatible (a seeded default; this
    /// registers an operator copy under a fresh `--name`).
    Pi,
    /// OpenCode — brokered, keyless, OpenAI-compatible (a seeded default since
    /// its local tool-calling validated live; this registers an operator copy
    /// under a fresh `--name`).
    Opencode,
    /// Hermes Agent — brokered, keyless, OpenAI-compatible. Registerable but NOT
    /// a seeded default (seeding waits on a recorded live validation).
    Hermes,
}

/// Backend engine / provider identity. Clap renders these kebab-case; the
/// `main.rs` mapper translates to the proto enum (whose stored discriminant the
/// daemon records).
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BackendKindArg {
    Mlx,
    Lemonade,
    Vllm,
    LmStudio,
    LlamaCpp,
    OpenaiCompatible,
    Anthropic,
    Openai,
    Google,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PagingPolicyArg {
    Pinned,
    DemandPaged,
    Fronted,
    Hosted,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ClassArg {
    Small,
    Mid,
    Large,
    Frontier,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SovereigntyArg {
    Local,
    HostedTrusted,
    HostedAggregator,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum IsolationArg {
    Shared,
    Partitioned,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ManagementArg {
    External,
    Managed,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BatchBehaviorArg {
    RewardsBatch,
    Neutral,
    PenaltyOnBatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ConcurrencyProfileArg {
    ConcurrentOk,
    SerializesStrict,
    Queue,
}

// =============================================================================
// Routing (v1.0/phase-6 milestone 6.3)
// =============================================================================
//
// Every route / route-alias RPC is `PoolManage`-gated. Like the pool/recipe
// commands, none takes a capability flag: each invocation opens a fresh session
// and auto-discovers that session's `pool_manage` cap at dispatch time
// (`main.rs::pool_manage_cap`).

#[derive(Debug, Subcommand)]
pub enum RouteAliasCommand {
    /// Create or update a route alias (upsert). Exactly one of `--class` /
    /// `--model` names the target.
    Set {
        /// The alias name a client puts in the `model` field (e.g.
        /// `proxenos/haiku`, `fast-local`).
        name: String,
        /// A capability-class floor target (mutually exclusive with `--model`).
        #[arg(long, value_enum, conflicts_with = "model")]
        class: Option<ClassArg>,
        /// An exact `model_variant_id` target (mutually exclusive with
        /// `--class`).
        #[arg(long, conflicts_with = "class")]
        model: Option<String>,
        /// The preset to route through this alias with (omit = the
        /// request/daemon default).
        #[arg(long, value_enum)]
        policy: Option<PresetArg>,
        /// Allow this alias to select hosted pools (default false — the
        /// fail-closed gate; the seeded class aliases never set it).
        #[arg(long)]
        allow_hosted: bool,
    },
    /// Remove a route alias by name (idempotent; reports whether one existed).
    Remove { name: String },
    /// List all route aliases (name-ordered).
    List,
    /// Fetch one route alias by name.
    Get { name: String },
}

/// A required-modality argument for `route`. The value names match the
/// `proxenos.pools.v1.ModalityProto` discriminants.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ModalityArg {
    Text,
    Vision,
    Audio,
}

/// A policy-preset argument. The value names are the append-only
/// `policy_preset_str` discriminants exactly (CLI vocabulary = stored
/// discriminants), not clap's default kebab-case.
// The shared `Prefer` prefix mirrors the domain `PolicyPreset` and the
// `prefer_*` discriminants exactly; dropping it to satisfy the lint would
// diverge the CLI vocabulary from the canonical names (the domain enum dodges
// this same lint via `#[non_exhaustive]`, which a clap ValueEnum can't be).
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PresetArg {
    #[value(name = "prefer_local")]
    PreferLocal,
    #[value(name = "prefer_fastest")]
    PreferFastest,
    #[value(name = "prefer_cheapest")]
    PreferCheapest,
    #[value(name = "prefer_largest_model")]
    PreferLargestModel,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same canonical uuid the recipe codec's round-trip test uses, so a
    /// reader can follow one target through both layers.
    const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    #[test]
    fn parses_open_session() {
        let args = Args::try_parse_from(["proxenos-test-client", "open-session"]).unwrap();
        assert!(matches!(args.command, Command::OpenSession));
        assert!(args.state_dir.is_none());
        assert!(args.socket.is_none());
    }

    #[test]
    fn parses_query_audit_with_filters() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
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
                assert_eq!(since, Some(5));
                assert_eq!(limit, 10);
                assert_eq!(kind, "session.opened");
            }
            other => panic!("expected QueryAudit, got {other:?}"),
        }
    }

    #[test]
    fn query_audit_defaults() {
        let args = Args::try_parse_from(["proxenos-test-client", "query-audit"]).unwrap();
        match args.command {
            Command::QueryAudit { since, limit, kind } => {
                assert_eq!(since, None);
                assert_eq!(limit, 100);
                assert_eq!(kind, "");
            }
            other => panic!("expected QueryAudit, got {other:?}"),
        }
    }

    #[test]
    fn parses_peer_audit_with_filters_and_defaults() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "peer",
            "audit",
            "--device",
            "dev-odin",
            "--kind",
            "mesh.stoa_served",
        ])
        .unwrap();
        match args.command {
            Command::Peer(PeerCommand::Audit {
                device,
                since,
                limit,
                kind,
            }) => {
                assert_eq!(device, "dev-odin");
                assert_eq!(since, None);
                assert_eq!(limit, 100);
                assert_eq!(kind, "mesh.stoa_served");
            }
            other => panic!("expected Peer Audit, got {other:?}"),
        }
        // --device is required: naming the serving seat is not optional.
        assert!(Args::try_parse_from(["proxenos-test-client", "peer", "audit"]).is_err());
    }

    #[test]
    fn parses_fleet_view() {
        let args = Args::try_parse_from(["proxenos-test-client", "fleet", "view"]).unwrap();
        assert!(matches!(args.command, Command::Fleet(FleetCommand::View)));
    }

    #[test]
    fn parses_fleet_status() {
        let args = Args::try_parse_from(["proxenos-test-client", "fleet", "status"]).unwrap();
        assert!(matches!(args.command, Command::Fleet(FleetCommand::Status)));
    }

    #[test]
    fn parses_network_events_with_filters() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "network",
            "events",
            "--sandbox",
            "00000000-0000-0000-0000-000000000001",
            "--limit",
            "50",
        ])
        .unwrap();
        match args.command {
            Command::Network(NetworkCommand::Events {
                sandbox,
                limit,
                after,
            }) => {
                assert_eq!(sandbox, "00000000-0000-0000-0000-000000000001");
                assert_eq!(limit, 50);
                assert_eq!(after, "");
            }
            other => panic!("expected Network Events, got {other:?}"),
        }
    }

    #[test]
    fn network_events_defaults() {
        let args = Args::try_parse_from(["proxenos-test-client", "network", "events"]).unwrap();
        match args.command {
            Command::Network(NetworkCommand::Events {
                sandbox,
                limit,
                after,
            }) => {
                assert_eq!(sandbox, "");
                assert_eq!(limit, 100);
                assert_eq!(after, "");
            }
            other => panic!("expected Network Events, got {other:?}"),
        }
    }

    #[test]
    fn state_dir_and_socket_conflict() {
        let err = Args::try_parse_from([
            "proxenos-test-client",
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
        let args = Args::try_parse_from(["proxenos-test-client", "cap", "list"]).unwrap();
        match args.command {
            Command::Cap(CapCommand::List { scope }) => assert_eq!(scope, "session"),
            other => panic!("expected Cap List, got {other:?}"),
        }
    }

    #[test]
    fn parses_cap_revoke_with_reason() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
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

    /// gortyn/4.4 C7: the arm verb takes ONE positional, and the canonical
    /// uuid rule is enforced at the parse door.
    ///
    /// The refusal KINDS matter. A non-canonical spelling must be
    /// `ValueValidation` (the `value_parser` ran and said no), not
    /// `InvalidValue`/`UnknownArgument` — those would also be produced by a
    /// typo in the arguments below, which would let this test pass with the
    /// parser removed.
    #[test]
    fn parses_cap_arm_agent_forward() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "cap",
            "arm-agent-forward",
            FORWARD_TARGET,
        ])
        .unwrap();
        match args.command {
            Command::Cap(CapCommand::ArmAgentForward { seat }) => {
                assert_eq!(seat, FORWARD_TARGET);
            }
            other => panic!("expected Cap ArmAgentForward, got {other:?}"),
        }

        // Uppercase and braced are the two spellings `Uuid::parse_str`
        // accepts and `to_string` would rewrite — exactly the silent
        // canonicalization the daemon's comparison cannot survive.
        for raw in [
            &FORWARD_TARGET.to_uppercase(),
            &format!("{{{FORWARD_TARGET}}}"),
            &FORWARD_TARGET.replace('-', ""),
        ] {
            let err =
                Args::try_parse_from(["proxenos-test-client", "cap", "arm-agent-forward", raw])
                    .expect_err("a non-canonical uuid must not parse");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ValueValidation,
                "{raw} was refused by something other than the value_parser"
            );
        }

        let not_a_uuid = Args::try_parse_from([
            "proxenos-test-client",
            "cap",
            "arm-agent-forward",
            "mac-dev",
        ])
        .expect_err("a seat NAME must not parse");
        assert_eq!(not_a_uuid.kind(), clap::error::ErrorKind::ValueValidation);

        let bare = Args::try_parse_from(["proxenos-test-client", "cap", "arm-agent-forward"])
            .expect_err("the seat is required");
        assert_eq!(bare.kind(), clap::error::ErrorKind::MissingRequiredArgument);
    }

    /// The LOCKSTEP the daemon's `host_door.rs` carries a TODO about: the
    /// unarmed-door WARN prints a command, and that command has to be one
    /// this binary answers.
    ///
    /// Scraped rather than shared through a constant: `proxenos-daemon` is
    /// `[[bin]]`-only and a CLI string does not belong in `proxenos-types`
    /// with two users. The scrape does not merely COMPARE the string — it
    /// feeds it to clap, so a renamed variant (whose kebab-case spelling
    /// clap derives) fails the parse rather than the comparison.
    #[test]
    fn the_arm_command_the_daemon_prints_is_this_subcommand() {
        let src = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../proxenos-daemon/src/agent/host_door.rs"
        ))
        .expect("read the daemon's host-door module");
        let decl = "const ARM_COMMAND: &str = \"";
        let start = src.find(decl).expect("host_door.rs declares ARM_COMMAND") + decl.len();
        let printed = &src[start..][..src[start..].find('"').expect("a closed literal")];

        let mut argv: Vec<&str> = printed.split_whitespace().collect();
        assert_eq!(
            argv.first().copied(),
            Some("proxenos-test-client"),
            "the WARN names another binary: {printed}"
        );
        argv.push(FORWARD_TARGET);
        match Args::try_parse_from(argv)
            .unwrap_or_else(|e| panic!("`{printed} <seat>` must parse: {e}"))
            .command
        {
            Command::Cap(CapCommand::ArmAgentForward { seat }) => {
                assert_eq!(seat, FORWARD_TARGET);
            }
            other => panic!("`{printed}` parsed to {other:?}, not the arm verb"),
        }
    }

    #[test]
    fn parses_cred_enroll() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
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
            "proxenos-test-client",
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
    fn sandbox_destroy_and_signal_take_an_optional_lifecycle_cap() {
        let parse = |argv: &[&str]| {
            Args::try_parse_from(["proxenos-test-client", "sandbox"].iter().chain(argv))
                .unwrap()
                .command
        };
        match parse(&["destroy", "sbx"]) {
            Command::Sandbox(SandboxCommand::Destroy {
                sandbox_id,
                reason,
                lifecycle_cap,
            }) => {
                assert_eq!(sandbox_id, "sbx");
                assert_eq!(reason, "client_requested");
                assert_eq!(lifecycle_cap, None);
            }
            other => panic!("expected Sandbox Destroy, got {other:?}"),
        }
        match parse(&["destroy", "sbx", "--lifecycle-cap", "lc"]) {
            Command::Sandbox(SandboxCommand::Destroy { lifecycle_cap, .. }) => {
                assert_eq!(lifecycle_cap.as_deref(), Some("lc"));
            }
            other => panic!("expected Sandbox Destroy, got {other:?}"),
        }
        match parse(&["signal", "sbx", "--signal", "term"]) {
            Command::Sandbox(SandboxCommand::Signal { lifecycle_cap, .. }) => {
                assert_eq!(lifecycle_cap, None);
            }
            other => panic!("expected Sandbox Signal, got {other:?}"),
        }
    }

    #[test]
    fn parses_sandbox_create_defaults() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "sandbox",
            "create",
            "--lifecycle-cap",
            "00000000-0000-0000-0000-000000000001",
        ])
        .unwrap();
        match args.command {
            Command::Sandbox(SandboxCommand::Create {
                lifecycle_cap,
                kind,
                task,
                cpu_millicores,
                ..
            }) => {
                assert_eq!(lifecycle_cap, "00000000-0000-0000-0000-000000000001");
                assert_eq!(kind, "native-vm");
                assert_eq!(task, "");
                assert_eq!(cpu_millicores, 1000);
            }
            other => panic!("expected Sandbox Create, got {other:?}"),
        }
    }

    #[test]
    fn parses_sandbox_create_with_binds() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "sandbox",
            "create",
            "--lifecycle-cap",
            "00000000-0000-0000-0000-000000000001",
            "--bind",
            "/home/op/proj:/workspace:rw",
            "--bind",
            "/home/op/ref:/harness:ro",
        ])
        .unwrap();
        match args.command {
            Command::Sandbox(SandboxCommand::Create { bind, .. }) => {
                assert_eq!(
                    bind,
                    vec![
                        "/home/op/proj:/workspace:rw".to_string(),
                        "/home/op/ref:/harness:ro".to_string(),
                    ]
                );
            }
            other => panic!("expected Sandbox Create, got {other:?}"),
        }
    }

    #[test]
    fn parses_recipe_register_with_repeatable_ssh() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "recipe",
            "register",
            "--name",
            "m34",
            "--agent-brokering",
            "--ssh",
            "github.com",
            "--ssh",
            "localhost:2222",
        ])
        .unwrap();
        match args.command {
            Command::Recipe(RecipeCommand::Register {
                name,
                agent_brokering,
                ssh,
                ..
            }) => {
                assert_eq!(name, "m34");
                assert!(agent_brokering);
                assert_eq!(ssh, ["github.com", "localhost:2222"]);
            }
            other => panic!("unexpected: {other:?}"),
        }
        let bare =
            Args::try_parse_from(["proxenos-test-client", "recipe", "register", "--name", "x"])
                .unwrap();
        match bare.command {
            Command::Recipe(RecipeCommand::Register { ssh, .. }) => assert!(ssh.is_empty()),
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// gortyn/4.3 P4-47: the forwarding target rides `recipe register`, and
    /// it is meaningless without brokering — a socket to forward is what
    /// `--agent-brokering` asks for. The pairing is asserted here, at the
    /// parse, so a recipe naming a target it can never mount cannot be built.
    #[test]
    fn parses_recipe_register_with_an_agent_forward_target() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "recipe",
            "register",
            "--name",
            "m43",
            "--agent-brokering",
            "--agent-forward",
            FORWARD_TARGET,
        ])
        .unwrap();
        match args.command {
            Command::Recipe(RecipeCommand::Register {
                agent_brokering,
                agent_forward,
                ..
            }) => {
                assert!(agent_brokering);
                assert_eq!(agent_forward.as_deref(), Some(FORWARD_TARGET));
            }
            other => panic!("unexpected: {other:?}"),
        }

        // Absent is the local upstream, not an empty target.
        let local =
            Args::try_parse_from(["proxenos-test-client", "recipe", "register", "--name", "x"])
                .unwrap();
        match local.command {
            Command::Recipe(RecipeCommand::Register { agent_forward, .. }) => {
                assert_eq!(agent_forward, None);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // Without brokering there is no socket to forward, so the parse
        // refuses rather than registering a recipe that could never mount one.
        let unpaired = Args::try_parse_from([
            "proxenos-test-client",
            "recipe",
            "register",
            "--name",
            "x",
            "--agent-forward",
            FORWARD_TARGET,
        ]);
        // The KIND matters: `is_err()` alone would also be satisfied by a
        // typo in the arguments above, which would make this assertion pass
        // while the pairing rule did nothing.
        assert_eq!(
            unpaired
                .expect_err("--agent-forward alone must not parse")
                .kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }

    /// gortyn/phase-6: `--agent-approval` takes exactly `deny` / `prompt`,
    /// defaults to `deny`, and — unlike `--agent-forward` — carries no clap
    /// pairing: `deny` is legal on every recipe, and the refusal of `prompt`
    /// without brokering is the recipe's own validation (the daemon's rule),
    /// pinned in `main.rs`'s `register_approval_tests`.
    #[test]
    fn parses_recipe_register_with_an_agent_approval_rung() {
        let register = |extra: &[&'static str]| {
            let mut argv = vec!["proxenos-test-client", "recipe", "register", "--name", "x"];
            argv.extend_from_slice(extra);
            Args::try_parse_from(argv)
        };
        let rung_of = |args: Args| match args.command {
            Command::Recipe(RecipeCommand::Register { agent_approval, .. }) => agent_approval,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(rung_of(register(&[]).unwrap()), AgentApprovalArg::Deny);
        assert_eq!(
            rung_of(register(&["--agent-approval", "deny"]).unwrap()),
            AgentApprovalArg::Deny
        );
        assert_eq!(
            rung_of(register(&["--agent-brokering", "--agent-approval", "prompt"]).unwrap()),
            AgentApprovalArg::Prompt
        );
        // No clap pairing: the parse admits `prompt` alone, so the refusal
        // an operator sees is the recipe rule's own text.
        assert_eq!(
            rung_of(register(&["--agent-approval", "prompt"]).unwrap()),
            AgentApprovalArg::Prompt
        );
        // The KIND matters: `is_err()` alone would also pass on an argv typo.
        for bad in ["ask", "Prompt", "allow", ""] {
            assert_eq!(
                register(&["--agent-approval", bad]).expect_err(bad).kind(),
                clap::error::ErrorKind::InvalidValue,
                "{bad:?}"
            );
        }
    }

    /// The Hermes demo's whole register line parses: `--harness hermes`
    /// with its model, the brokered agent, the declared test sshd and the
    /// VM floor.
    #[test]
    fn parses_recipe_register_with_harness_hermes() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "recipe",
            "register",
            "--name",
            "hermes-demo",
            "--harness",
            "hermes",
            "--model",
            "qwen3.8-27b-vllm",
            "--agent-brokering",
            "--ssh",
            "localhost:2222",
            "--tier",
            "virtualized",
        ])
        .unwrap();
        match args.command {
            Command::Recipe(RecipeCommand::Register {
                harness,
                model,
                agent_brokering,
                ssh,
                tier,
                ..
            }) => {
                assert!(matches!(harness, HarnessArg::Hermes), "{harness:?}");
                assert_eq!(model.as_deref(), Some("qwen3.8-27b-vllm"));
                assert!(agent_brokering);
                assert_eq!(ssh, ["localhost:2222"]);
                assert_eq!(tier, TierArg::SeparateKernel);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    /// `--tier virtualized` selects the VM floor and is the default
    /// (release-readiness T7f), `container` still parses, and the pre-rename value `separate-kernel` is REFUSED —
    /// the rename took no alias. The refusal's KIND is pinned: `is_err()`
    /// alone would also pass on a typo in the argv.
    #[test]
    fn tier_virtualized_parses_and_separate_kernel_is_refused() {
        let register = |tier: Option<&str>| {
            let mut argv = vec!["proxenos-test-client", "recipe", "register", "--name", "x"];
            if let Some(t) = tier {
                argv.extend(["--tier", t]);
            }
            Args::try_parse_from(argv)
        };
        let tier_of = |args: Args| match args.command {
            Command::Recipe(RecipeCommand::Register { tier, .. }) => tier,
            other => panic!("unexpected: {other:?}"),
        };
        assert_eq!(
            tier_of(register(Some("virtualized")).unwrap()),
            TierArg::SeparateKernel
        );
        assert_eq!(
            tier_of(register(Some("container")).unwrap()),
            TierArg::Container
        );
        assert_eq!(tier_of(register(None).unwrap()), TierArg::SeparateKernel);
        assert_eq!(
            register(Some("separate-kernel"))
                .expect_err("the old value must not parse")
                .kind(),
            clap::error::ErrorKind::InvalidValue
        );
    }

    /// The `--tier` values are exactly the user-facing names — no alias
    /// left behind for `separate-kernel`.
    #[test]
    fn tier_values_are_container_and_virtualized() {
        use clap::ValueEnum as _;
        let names: Vec<String> = TierArg::value_variants()
            .iter()
            .flat_map(|v| {
                let value = v.to_possible_value().expect("no variant is skipped");
                value
                    .get_name_and_aliases()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(names, ["container", "virtualized"]);
    }

    /// The `--harness` values are the names operators type and the runbooks
    /// print; clap derives them from the variant names, so a variant rename
    /// (`Hermes` → `HermesAgent`) would silently change one. Pin the set.
    #[test]
    fn harness_values_are_the_documented_names() {
        use clap::ValueEnum as _;
        let names: Vec<String> = HarnessArg::value_variants()
            .iter()
            .map(|v| {
                v.to_possible_value()
                    .expect("no variant is skipped")
                    .get_name()
                    .to_owned()
            })
            .collect();
        assert_eq!(names, ["claude-code", "pi", "opencode", "hermes"]);
    }

    #[test]
    fn parses_recipe_launch_with_repeatable_exec_keep_and_wall_ms() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "recipe",
            "launch",
            "r1",
            "--workspace",
            "/w",
            "--exec",
            "echo one",
            "--exec",
            "printf two; exit 3",
            "--exec-wall-ms",
            "600000",
            "--keep",
        ])
        .unwrap();
        match args.command {
            Command::Recipe(RecipeCommand::Launch {
                recipe_id,
                exec,
                exec_wall_ms,
                keep,
                submit_async,
                ..
            }) => {
                assert_eq!(recipe_id, "r1");
                assert_eq!(exec, ["echo one", "printf two; exit 3"]);
                assert_eq!(exec_wall_ms, 600_000);
                assert!(keep);
                assert!(!submit_async);
            }
            other => panic!("unexpected: {other:?}"),
        }
        let plain =
            Args::try_parse_from(["proxenos-test-client", "recipe", "launch", "r1"]).unwrap();
        match plain.command {
            Command::Recipe(RecipeCommand::Launch {
                exec,
                exec_wall_ms,
                keep,
                ..
            }) => {
                assert!(exec.is_empty());
                assert_eq!(exec_wall_ms, 30_000);
                assert!(!keep);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn recipe_launch_refuses_exec_with_async_and_keep_without_exec() {
        assert!(
            Args::try_parse_from([
                "proxenos-test-client",
                "recipe",
                "launch",
                "r1",
                "--async",
                "--exec",
                "true"
            ])
            .is_err(),
            "--exec needs a sandbox in this process; a job returns only an id"
        );
        assert!(
            Args::try_parse_from(["proxenos-test-client", "recipe", "launch", "r1", "--keep"])
                .is_err(),
            "--keep only means something after --exec"
        );
    }

    #[test]
    fn parses_sandbox_exec_with_args() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "sandbox",
            "exec",
            "00000000-0000-0000-0000-000000000009",
            "--exec-cap",
            "00000000-0000-0000-0000-000000000002",
            "--arg",
            "/bin/echo",
            "--arg",
            "hi",
        ])
        .unwrap();
        match args.command {
            Command::Sandbox(SandboxCommand::Exec {
                sandbox_id,
                exec_cap,
                argv,
                wall_time_ms,
            }) => {
                assert_eq!(sandbox_id, "00000000-0000-0000-0000-000000000009");
                assert_eq!(exec_cap, "00000000-0000-0000-0000-000000000002");
                assert_eq!(argv, vec!["/bin/echo".to_string(), "hi".to_string()]);
                assert_eq!(wall_time_ms, 30_000);
            }
            other => panic!("expected Sandbox Exec, got {other:?}"),
        }
    }

    #[test]
    fn parses_backend_register_defaults() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "backend",
            "register",
            "--kind",
            "mlx",
            "--paging-policy",
            "demand-paged",
            "--endpoint",
            "http://127.0.0.1:8080/v1",
            "--concurrency-budget",
            "4",
            "--concurrency-profile",
            "concurrent-ok",
        ])
        .unwrap();
        match args.command {
            Command::Backend(BackendCommand::Register {
                kind,
                paging_policy,
                endpoint,
                concurrency_budget,
                concurrency_profile,
                queue_depth,
                batch_behavior,
                sovereignty,
                isolation,
                management,
                model_filter,
                ..
            }) => {
                assert!(matches!(kind, BackendKindArg::Mlx));
                assert!(matches!(paging_policy, PagingPolicyArg::DemandPaged));
                assert_eq!(endpoint, "http://127.0.0.1:8080/v1");
                assert_eq!(concurrency_budget, 4);
                assert!(matches!(
                    concurrency_profile,
                    ConcurrencyProfileArg::ConcurrentOk
                ));
                assert_eq!(queue_depth, None);
                // PRD §37 defaults.
                assert!(matches!(batch_behavior, BatchBehaviorArg::Neutral));
                assert!(matches!(sovereignty, SovereigntyArg::Local));
                assert!(matches!(isolation, IsolationArg::Shared));
                assert!(matches!(management, ManagementArg::External));
                assert!(model_filter.is_empty());
            }
            other => panic!("expected Backend Register, got {other:?}"),
        }
    }

    #[test]
    fn backend_register_credential_defaults_to_none() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "backend",
            "register",
            "--kind",
            "mlx",
            "--paging-policy",
            "demand-paged",
            "--endpoint",
            "http://127.0.0.1:8080/v1",
            "--concurrency-budget",
            "4",
            "--concurrency-profile",
            "concurrent-ok",
        ])
        .unwrap();
        match args.command {
            Command::Backend(BackendCommand::Register { credential, .. }) => {
                assert_eq!(credential, None);
            }
            other => panic!("expected Backend Register, got {other:?}"),
        }
    }

    #[test]
    fn parses_backend_register_repeatable_model_filter() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "backend",
            "register",
            "--kind",
            "anthropic",
            "--paging-policy",
            "hosted",
            "--endpoint",
            "https://api.anthropic.com",
            "--concurrency-budget",
            "4",
            "--concurrency-profile",
            "concurrent-ok",
            "--model-filter",
            "claude-",
            "--model-filter",
            "gpt-",
            "--credential",
            "work",
        ])
        .unwrap();
        match args.command {
            Command::Backend(BackendCommand::Register {
                kind,
                paging_policy,
                model_filter,
                credential,
                ..
            }) => {
                assert!(matches!(kind, BackendKindArg::Anthropic));
                assert!(matches!(paging_policy, PagingPolicyArg::Hosted));
                assert_eq!(model_filter, ["claude-", "gpt-"]);
                assert_eq!(credential.as_deref(), Some("work"));
            }
            other => panic!("expected Backend Register, got {other:?}"),
        }
    }

    #[test]
    fn backend_register_rejects_unknown_kind() {
        let err = Args::try_parse_from([
            "proxenos-test-client",
            "backend",
            "register",
            "--kind",
            "frobnicate",
            "--paging-policy",
            "pinned",
            "--endpoint",
            "http://x/v1",
            "--concurrency-budget",
            "1",
            "--concurrency-profile",
            "concurrent-ok",
        ])
        .unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }

    #[test]
    fn parses_pool_routable_filters() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "pool",
            "routable",
            "--model",
            "llama-3.3",
            "--node",
            "thor",
        ])
        .unwrap();
        match args.command {
            Command::Pool(PoolCommand::Routable { model, node }) => {
                assert_eq!(model.as_deref(), Some("llama-3.3"));
                assert_eq!(node.as_deref(), Some("thor"));
            }
            other => panic!("expected Pool Routable, got {other:?}"),
        }
    }

    #[test]
    fn parses_pool_class_set() {
        let args = Args::try_parse_from([
            "proxenos-test-client",
            "pool",
            "class",
            "set",
            "some-model",
            "large",
        ])
        .unwrap();
        match args.command {
            Command::Pool(PoolCommand::Class(PoolClassCommand::Set { model, class })) => {
                assert_eq!(model, "some-model");
                assert!(matches!(class, ClassArg::Large));
            }
            other => panic!("expected Pool Class Set, got {other:?}"),
        }
    }

    #[cfg(unix)]
    fn parse_attach(extra: &[&str]) -> Result<SandboxCommand, clap::Error> {
        let mut argv = vec!["proxenos-test-client", "sandbox", "attach"];
        argv.extend_from_slice(extra);
        Args::try_parse_from(argv).map(|a| match a.command {
            Command::Sandbox(cmd) => cmd,
            other => panic!("expected Sandbox, got {other:?}"),
        })
    }

    #[cfg(unix)]
    #[test]
    fn attach_needs_no_exec_cap_or_argv() {
        match parse_attach(&["hermes-fn"]).unwrap() {
            SandboxCommand::Attach {
                sandbox,
                exec_cap,
                argv,
                tmux,
                raw_output,
                ..
            } => {
                assert_eq!(sandbox, "hermes-fn");
                assert_eq!(exec_cap, None);
                assert!(argv.is_empty());
                assert_eq!(tmux, None);
                assert!(!raw_output, "the output filter is on by default");
            }
            other => panic!("expected Attach, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn attach_raw_names_a_program_and_excludes_tmux() {
        match parse_attach(&["sbx", "--raw", "--arg", "prog"]).unwrap() {
            SandboxCommand::Attach {
                raw, raw_output, ..
            } => {
                assert!(raw);
                assert!(
                    raw_output,
                    "--raw implies --raw-output: the filter would corrupt a program's bytes"
                );
            }
            other => panic!("expected Attach, got {other:?}"),
        }
        assert!(
            parse_attach(&["sbx", "--raw"]).is_err(),
            "--raw needs an explicit program, never the default shell"
        );
        assert!(parse_attach(&["sbx", "--raw", "--tmux"]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn attach_tmux_session_defaults_to_main() {
        let bare = parse_attach(&["sbx", "--tmux"]).unwrap();
        assert!(matches!(bare, SandboxCommand::Attach { tmux: Some(ref s), .. } if s == "main"));
        let named = parse_attach(&["sbx", "--tmux=work"]).unwrap();
        assert!(matches!(named, SandboxCommand::Attach { tmux: Some(ref s), .. } if s == "work"));
    }

    /// `--tmux` takes its name only with `=`, so a sandbox after it is the
    /// positional, not the session.
    #[cfg(unix)]
    #[test]
    fn attach_tmux_does_not_swallow_the_sandbox() {
        match parse_attach(&["--tmux", "mybox"]).unwrap() {
            SandboxCommand::Attach { sandbox, tmux, .. } => {
                assert_eq!(sandbox, "mybox");
                assert_eq!(tmux.as_deref(), Some("main"));
            }
            other => panic!("expected Attach, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn attach_tmux_refuses_a_session_name_that_could_leave_run() {
        let long = format!("--tmux={}", "x".repeat(33));
        for bad in [
            "--tmux=",
            "--tmux=../x",
            "--tmux=a/b",
            "--tmux=a b",
            "--tmux=sémi",
            &long,
        ] {
            let err = parse_attach(&["sbx", bad]).unwrap_err();
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ValueValidation,
                "{bad:?}"
            );
        }
        assert!(parse_attach(&["sbx", "--tmux=Work_1-2"]).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn attach_term_overrides_the_request() {
        match parse_attach(&["sbx", "--term", "ghostty"]).unwrap() {
            SandboxCommand::Attach { term, .. } => assert_eq!(term.as_deref(), Some("ghostty")),
            other => panic!("expected Attach, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn attach_tmux_conflicts_with_argv() {
        let err = parse_attach(&["sbx", "--tmux", "--arg", "/bin/sh"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[cfg(unix)]
    #[test]
    fn attach_keeps_explicit_exec_cap_and_raw_output() {
        match parse_attach(&[
            "sbx",
            "--exec-cap",
            "cap-1",
            "--raw-output",
            "--arg",
            "bash",
        ])
        .unwrap()
        {
            SandboxCommand::Attach {
                exec_cap,
                raw_output,
                argv,
                ..
            } => {
                assert_eq!(exec_cap.as_deref(), Some("cap-1"));
                assert!(raw_output);
                assert_eq!(argv, vec!["bash"]);
            }
            other => panic!("expected Attach, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_subcommand() {
        let err = Args::try_parse_from(["proxenos-test-client", "frobnicate"]).unwrap_err();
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
