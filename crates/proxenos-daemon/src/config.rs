// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Daemon launch-defaults config file (v1.0/8.6).
//!
//! The bundled launchd helper (the v1.0/8.6 distribution build) runs a
//! bare `proxd` with no flags; its non-default launch settings — above
//! all `--http-listen`, which must be **on** for the app/CLI to reach
//! the loopback inference endpoint — come from an operator-editable
//! `<state_dir>/config.toml` instead of being hardcoded into the signed
//! plist's `ProgramArguments` (editing those would force an app update
//! or a hand-edit of a system file).
//!
//! Precedence is **flag ▸ env ▸ config file ▸ built-in default**: the
//! file only supplies a setting that neither a CLI flag nor an
//! environment variable set, so the dev loop (today's flags +
//! `PROXENOS_*` env) keeps working byte-for-byte. The file lives beside
//! the rest of the daemon's state (`node-name`, `socket-path`,
//! `state.db`) so it honours `--state-dir` and never fragments config
//! away from state — and the app's own UI preferences deliberately stay
//! client-side (the state-dir override can't live in a state-dir file:
//! the app needs the state dir to find it — chicken-and-egg).
//!
//! This is the one sanctioned daemon-behaviour addition of the
//! distribution milestone (design-notes decision 6; the recorded
//! acceptance-#10 brush — a deliberate, planned-up-front decision).

use crate::cli::{Args, BackendChoice};
use anyhow::Context;
use clap::ArgMatches;
use clap::parser::ValueSource;
use serde::Deserialize;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};

/// The on-disk `<state_dir>/config.toml` shape: every field optional, so
/// an absent key falls through to the flag/env/built-in default. Mirrors
/// exactly the launch settings in [`Args`] — no app UI preferences
/// (those stay in the app's localStorage). `deny_unknown_fields` turns a
/// typo'd key into a startup error rather than a silently-ignored
/// setting.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    /// Inference-endpoint host listener address (the launchd helper's
    /// primary use — must be on for the app/CLI). Loopback-only;
    /// validated downstream exactly like the flag.
    pub http_listen: Option<String>,
    /// Operator's upstream SSH-agent socket; never the sandbox-facing socket.
    pub ssh_agent_socket: Option<PathBuf>,
    /// Seconds between pool-registry probe passes.
    pub pool_probe_interval_secs: Option<u64>,
    /// Default routing preset.
    pub route_policy: Option<String>,
    /// `tracing_subscriber::EnvFilter` directive.
    pub log_level: Option<String>,
    /// Credential storage backend (`keyring` | `memory`).
    pub backend: Option<BackendChoice>,
    /// Path to the pinned `firecracker` VMM binary (byzantion/8.1, ADR
    /// 0023 decision 10). Linux-only; ignored elsewhere. Precedence is
    /// env `PROXENOS_FIRECRACKER_BINARY` ▸ this key ▸ PATH-resolved
    /// `firecracker`. The daemon's startup probe verifies presence +
    /// the pinned version line and offers the micro-VM tier iff it
    /// passes (never bundled in v1 — operator-installed).
    pub firecracker_binary: Option<String>,
    /// The mesh supervisor's config table (byzantion/1.3). **Table presence
    /// = mesh on**; keys are FILE-only (no flags, no env). Compiled
    /// UNCONDITIONALLY (pure serde, no iroh) so `deny_unknown_fields` never
    /// bricks a cross-build config — a mesh-less proxd instead refuses a
    /// present `[mesh]` table loudly at startup.
    pub mesh: Option<MeshFileConfig>,
    /// The factor-grant plane's config table (gortyn/1.1, ADR 0029). FILE-only,
    /// like `[mesh]`. Unlike `[mesh]`, **table presence is not enablement** —
    /// an absent table and `enforce = "off"` mean exactly the same thing, and
    /// both are the default. The plane installs sets, audits their lifecycle
    /// and answers the read in every posture; only the verdict is gated.
    /// Compiled unconditionally for the same reason `[mesh]` is: pure serde, so
    /// `deny_unknown_fields` never bricks a cross-build config.
    pub grants: Option<GrantsFileConfig>,
}

/// The `[grants]` table shape (gortyn/1.1). Every key optional.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GrantsFileConfig {
    /// `"off"` (the default) | `"audit"` | `"on"`.
    ///
    /// - **off** — no signing or egress verdict is computed; those paths
    ///   behave as a daemon built before the plane existed. ssh admission on
    ///   a serving seat is the exception: it evaluates and refuses at every
    ///   posture (`serve_ssh`'s doc below).
    /// - **audit** — the full verdict is computed and recorded, and the
    ///   operation proceeds regardless.
    /// - **on** — the verdict is honoured.
    ///
    /// Arming is a config edit, never a redeploy, and that is the primary
    /// rollback: drop to `"audit"` to keep the signal without the denials, or
    /// to `"off"`. **Deleting the grant-set file is NOT a rollback** — under
    /// `"on"` a seat with no installed set denies everything, so removing it
    /// makes an outage worse rather than better.
    pub enforce: Option<String>,
    /// How stale an installed set may be before every new operation denies, in
    /// seconds. Default `proxenos_grants::DEFAULT_MAX_SET_STALENESS_SECS`
    /// (90 days). The effective ceiling is
    /// `min(this, the set's signer-declared refresh_interval_secs)` —
    /// narrow-only, so a signer can tighten this seat and never loosen it.
    ///
    /// Zero is REFUSED at startup rather than clamped, on the same reasoning
    /// that refuses a zero `refresh_interval_secs` at mint: a zero ceiling
    /// declares every set stale at birth, which is a typo's outcome and never
    /// an intent.
    pub max_set_staleness_secs: Option<u64>,
    /// The grant-set artifact. Default `<state_dir>/mesh/grant-set.bin`.
    /// Written by the courier/ceremony and never by proxd — the `snapshot.bin`
    /// idiom.
    pub set_path: Option<PathBuf>,
}

/// The `[mesh]` table shape. Every key optional (defaults documented per
/// field, applied by the mesh wiring); an unknown key is a startup error.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MeshFileConfig {
    /// The pinned SEC1 root public key. Default
    /// `<state_dir>/mesh/root-pub.sec1`; REQUIRED readable at startup.
    pub root_pub_path: Option<PathBuf>,
    /// The membership snapshot file. Default `<state_dir>/mesh/snapshot.bin`;
    /// may be absent (deny-all boot, empty set epoch 0, keep polling).
    pub snapshot_path: Option<PathBuf>,
    /// Snapshot poll cadence — the teardown-latency bound. Default 5,
    /// clamped `.max(1)`.
    pub snapshot_poll_secs: Option<u64>,
    /// BOOTSTRAP-ONLY relay URLs (byzantion/5.3): the bind posture at
    /// installed epoch 0 — `RelayMode::Custom`; empty/absent →
    /// `RelayMode::Disabled`. Once a snapshot installs, the signed relay
    /// ceiling (∩ `relay_selection`) governs and these are ignored
    /// (out-of-ceiling entries dropped loudly). Relay names are config,
    /// never compiled in.
    pub relay_urls: Option<Vec<String>>,
    /// Relay selection by ceremony NAME beneath the signed ceiling
    /// (byzantion/5.3). Absent = all-authorized relays (the transparency
    /// default); an unknown name adds nothing — selection never widens the
    /// ceiling.
    pub relay_selection: Option<Vec<String>>,
    /// `"production"` | `"allow-dev-software"`. **Absent = production** (the
    /// fail-closed default; the dev opt-in is WARN-logged and the mesh
    /// startup line always names the resolved policy).
    pub verifier_policy: Option<String>,
    /// Keepalive ping cadence. Default 10.
    pub keepalive_interval_secs: Option<u64>,
    /// Misses at which a connection degrades. Default 2.
    pub keepalive_degraded_misses: Option<u32>,
    /// Misses at which the keepalive verdict fires. Default 4.
    pub keepalive_gone_misses: Option<u32>,
    /// The static dial list (`[[mesh.peers]]`) — since byzantion/2.1 the
    /// MANUAL OVERRIDE beside derived dialing (membership ∩ the coordinator
    /// directory); a static entry for a peer wins over its derived one.
    pub peers: Option<Vec<MeshPeerEntry>>,
    /// Configured coordinators (`[[mesh.coordinators]]`, byzantion/2.1 —
    /// PLURAL from birth; a single agora ships). The daemon polls each for
    /// membership over `proxenos/coord/1` and answers reconciliation.
    pub coordinators: Option<Vec<MeshCoordinatorEntry>>,
    /// mDNS LAN discovery (byzantion/2.1). **Absent = the platform default**
    /// when `[mesh]` is present: ON everywhere EXCEPT macOS (fix/macos-mdns),
    /// where the private 5353 socket collides with the system `mDNSResponder`
    /// and breaks all Bonjour. `lan_discovery = false` disables the
    /// local-segment announce/resolve (a stated broadcast concession,
    /// admission-gated so safety-neutral); `lan_discovery = true` opts back in
    /// on macOS. See `mesh::LAN_DISCOVERY_DEFAULT` for the rationale.
    pub lan_discovery: Option<bool>,
    /// Serve fleet inference (byzantion/4.2). **Absent = OFF** (the
    /// byte-identical-daemon default): `true` serves the `query_pools` a2a
    /// op and self-publishes the `inference` directory flag (and, from 4.3,
    /// binds `proxenos/inference/1`). Because unknown keys refuse at
    /// startup, the fleet rollout is BINARY-BEFORE-CONFIG: deploy the 4.x
    /// proxd everywhere before writing this key into any seat's config.
    pub serve_inference: Option<bool>,
    /// Serve the embedded coordinator (byzantion/5.4, ADR 0020). **Absent =
    /// OFF** (the byte-identical-daemon default): `true` binds
    /// `proxenos/coord/1` on the daemon endpoint (fail-closed), serves
    /// membership fetch/publish/notify + the advisory directory over the
    /// seat's OWN installed state, and self-publishes the `coord` directory
    /// flag. The rollout ordering rider (binary-before-config, the
    /// `serve_inference` precedent) applies: deploy the 5.x proxd before
    /// writing this key into any seat's config.
    pub serve_coordinator: Option<bool>,
    /// Serve fleet SSH admission (gortyn/1.1, ADR 0029). **Absent = OFF**
    /// (the byte-identical-daemon default): `true` binds `proxenos/ssh/1`
    /// (fail-closed — the ALPN is offered iff the handler is configured) and
    /// arms the grant sweep's retention clause. It publishes NO directory
    /// service (a recorded gortyn/2 decision, revisit at 2.4): the dialer
    /// resolves purely by uuid through the verified snapshot, so a directory
    /// hint adds nothing the relay-hint path does not already give. The
    /// rollout ordering rider (binary-before-config, the `serve_inference`
    /// precedent) applies.
    ///
    /// Arming it on a seat whose `[grants]` posture is `off` is legal and
    /// inert-by-refusal, not inert-by-absence: the handler exists, the ALPN
    /// binds, and every admission denies `no_grant_set` (or whatever the plane
    /// answers). There is no configuration in which an unarmed seat admits.
    pub serve_ssh: Option<bool>,
    /// Where a serving seat's sshd host PUBLIC keys are read from
    /// (gortyn/2.1): every `ssh_host_*_key.pub` here rides `SshAccepted` to
    /// the dialer as first-connect pin material. **Absent = `/etc/ssh`**
    /// (applied at wiring). Only the `.pub` halves are ever read; an empty or
    /// mis-pointed dir serves no keys, which the dialer refuses pre-splice.
    /// Meaningless without `serve_ssh`.
    pub ssh_host_keys_dir: Option<PathBuf>,
    /// The loopback port an admitted `"ssh"` stream splices to (gortyn/2.1).
    /// **Absent = 22** (applied at wiring). The host is always `127.0.0.1` —
    /// the bridge reaches only the seat's own loopback sshd, and this knob
    /// exists for the dedicated-loopback-instance rollout option. Zero is
    /// refused while parsing the config rather than surviving until a remote
    /// stream has been admitted and then failing the impossible destination
    /// connect.
    /// Meaningless without `serve_ssh`.
    pub ssh_target_port: Option<NonZeroU16>,
    /// Serve the mesh agent-forwarding tenant (gortyn/4.2, ADR 0029).
    /// **Absent = OFF** (the byte-identical-daemon default): `true` binds
    /// `proxenos/agent/1` (fail-closed — the ALPN is offered iff the handler
    /// is configured) and makes this seat a KEY-HOLDING seat, whose upstream
    /// ssh-agent signs for named peer requesters through its own `ssh-signing`
    /// verdict. It publishes NO directory service, decided against rather than
    /// deferred: an `agent` flag would be a fleet-wide map of where the keys
    /// are, readable passively by every member, with zero consumers — the
    /// dialing seat names its key-holding seat by uuid. The rollout ordering
    /// rider (binary-before-config, the `serve_inference` precedent) applies.
    ///
    /// Two configurations REFUSE STARTUP rather than serving something the
    /// operator did not mean: set with no resolvable `ssh_agent_socket` (there
    /// would be no upstream to sign with, and every request would answer
    /// `upstream_unavailable` forever), and set on Windows (the door and the
    /// upstream client are Unix-only, so the tenant is never offered there).
    ///
    /// Unlike `serve_ssh`, arming this on a seat whose `[grants]` posture is
    /// `off` does NOT make it inert-by-refusal-at-`off`: the tenant enforces
    /// at EVERY posture for a peer (PRD decision 4), so an unarmed seat
    /// refuses because no grant covers the requester, not because the posture
    /// declines to look.
    pub serve_agent: Option<bool>,
    /// Use fleet inference (byzantion/4.2). **Absent = OFF**: `true` runs
    /// the fleet-view puller and merges peers' pools into routing snapshots
    /// (and, from 4.3, permits the remote divert).
    pub use_fleet_inference: Option<bool>,
    /// Fleet-view pull cadence in seconds. Default 30, clamped `.max(1)`
    /// (the `snapshot_poll_secs` twin). Also fixes the view's staleness
    /// window (2× this cadence).
    pub fleet_view_poll_secs: Option<u64>,
    /// Relay entitlement (`[mesh.entitlement]`, byzantion/10.5a). **Absent =
    /// all defaults**, which is the same posture as present-and-default: the
    /// seat is DORMANT and makes zero HTTP calls unless a Proxenos-managed
    /// relay is actually in play. The table exists to point a seat at a
    /// self-hosted entitlement service or to name different managed suffixes,
    /// not to switch the feature on.
    pub entitlement: Option<MeshEntitlementConfig>,
}

/// The `[mesh.entitlement]` table (byzantion/10.5a) — where the seat fetches
/// its relay voucher, which relays that voucher may ride, and how often it
/// refreshes.
///
/// Naming these in config rather than compiling them in is the same rule the
/// relay URLs follow: a self-hoster running their own entitlement service and
/// their own managed relays must be able to say so.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MeshEntitlementConfig {
    /// The entitlement service's base URL. Default
    /// `https://entitlement.proxenos.systems`; the seat POSTs
    /// `<url>/v1/voucher`.
    pub url: Option<String>,
    /// Host suffixes identifying Proxenos-managed relays. Default
    /// `["relay.proxenos.systems"]`. The voucher attaches to these and
    /// NOWHERE else — a BYO or third-party relay authorized into the same
    /// ceiling never receives it. An empty list is the explicit
    /// "no managed relays" posture: fully dormant.
    pub managed_suffixes: Option<Vec<String>>,
    /// Refresh cadence in seconds. Default 86400 (daily), clamped `.max(60)`.
    /// ADR 0028 decision 7's triple is {7 d voucher / daily seat refresh /
    /// 24 h relay slack} — shortening this buys nothing, and lengthening it
    /// eats the outage headroom.
    pub refresh_secs: Option<u64>,
}

/// One `[[mesh.peers]]` entry.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MeshPeerEntry {
    /// The peer's Ed25519 `EndpointId`, 64 hex chars. Required.
    pub endpoint_id: String,
    /// The peer's home-relay URL, when it is reachable through a relay.
    pub relay_url: Option<String>,
    /// Direct `ip:port` address hints (LAN / same-host determinism).
    pub direct_hints: Option<Vec<String>>,
}

/// One `[[mesh.coordinators]]` entry. Deliberately NO `direct_hints` —
/// coordinator addressing is relay-assisted or LAN-discovered; the static
/// peer list remains the manual-hints mechanism.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MeshCoordinatorEntry {
    /// The coordinator's Ed25519 `EndpointId`, 64 hex chars. Required.
    pub endpoint_id: String,
    /// The coordinator's home-relay URL (typically agora's own relay half).
    pub relay_url: Option<String>,
}

/// Load `<state_dir>/config.toml`. An absent file is the ordinary case
/// (returns all-`None`); a present-but-malformed file is a startup error
/// — the operator wrote something, so we honour it or fail loudly,
/// never silently drop it.
pub fn load(state_dir: &Path) -> anyhow::Result<FileConfig> {
    let path = state_dir.join("config.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(FileConfig::default()),
        Err(e) => {
            return Err(e).with_context(|| format!("read daemon config at {}", path.display()));
        }
    };
    toml::from_str(&text).with_context(|| format!("parse daemon config at {}", path.display()))
}

/// `[mesh].serve_agent` refuses STARTUP when this seat cannot honour it
/// (gortyn/4.2, P4-28).
///
/// The `Settings::resolve` doctrine, applied to a second key: honour the
/// intent or refuse it loudly; never accept it and do nothing. Both refusals
/// name what to change.
///
/// - **No resolvable upstream.** A key-holding seat with no ssh-agent socket
///   has nothing to sign with. It would bind the ALPN, accept streams, run
///   verdicts, SPEND counted uses, and then answer `upstream_unavailable`
///   forever — the loudest possible way to do nothing. Both keys are named
///   because the fix could be either.
/// - **Windows.** The door and the upstream client are `cfg(unix)`, so a
///   Windows seat never offers the tenant (PRD decision 13). Accepting the key
///   there would leave an operator believing a seat serves when the ALPN is
///   not even bound.
///
/// `cfg!(target_os = "windows")` inside a PURE function rather than a
/// `#[cfg]`-gated one, deliberately: the `agent_socket_refused_by_platform`
/// idiom, so the refusal's table test exercises BOTH arms on every lane
/// instead of leaving the Windows arm unrun everywhere it is not Windows.
pub fn refuse_serve_agent_if_unsatisfiable(
    mesh: &Option<MeshFileConfig>,
    agent_socket: Option<&Path>,
    on_windows: bool,
) -> anyhow::Result<()> {
    if !mesh.as_ref().and_then(|m| m.serve_agent).unwrap_or(false) {
        return Ok(());
    }
    if on_windows {
        anyhow::bail!(
            "[mesh] serve_agent = true is not supported on Windows: the agent door and \
             the upstream agent client are Unix-only, so this seat never offers \
             proxenos/agent/1. Remove the key."
        );
    }
    if agent_socket.is_none() {
        anyhow::bail!(
            "[mesh] serve_agent = true requires a resolvable ssh_agent_socket: a \
             key-holding seat with no upstream agent has nothing to sign with, and \
             every forwarded request would answer upstream_unavailable. Set \
             ssh_agent_socket in config.toml (or --ssh-agent-socket / \
             PROXENOS_SSH_AGENT_SOCKET, or export SSH_AUTH_SOCK for the daemon), or \
             remove serve_agent."
        );
    }
    Ok(())
}

/// A mesh-less build refuses operator mesh intent LOUDLY, never silently:
/// `[mesh]` table presence is enablement, so a build that cannot honor it
/// must fail startup. Compiled only when the `mesh` feature is off — since
/// the 2026-08-07 default flip (ADR 0015 addendum) that means a
/// `--no-default-features` build, and the no-mesh CI check is the lane that
/// builds this arm and runs its test.
#[cfg(not(feature = "mesh"))]
pub fn refuse_mesh_config_if_unbuilt(mesh: &Option<MeshFileConfig>) -> anyhow::Result<()> {
    if mesh.is_some() {
        anyhow::bail!(
            "config.toml has a [mesh] table, but this proxd was built without mesh \
             support (--no-default-features) — rebuild with the default `mesh` feature, \
             or remove the [mesh] table"
        );
    }
    Ok(())
}

/// Which leg of the layering produced `ssh_agent_socket` (gortyn/3.4
/// P3-10). Kept beside the path so the startup line can say where the
/// upstream came from: an operator reading a restart log after a seat
/// update needs to know whether the door is on the socket they configured
/// or on one the daemon inherited from its launcher. The flag and its
/// `PROXENOS_SSH_AGENT_SOCKET` env leg are one variant — clap layers them
/// into the same value and nothing downstream separates them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum AgentSocketSource {
    /// `--ssh-agent-socket` or `PROXENOS_SSH_AGENT_SOCKET`.
    Explicit,
    /// `ssh_agent_socket` in `<state_dir>/config.toml`.
    File,
    /// The daemon's own `SSH_AUTH_SOCK` — inherited, not configured.
    SshAuthSock,
    /// No socket anywhere: the door answers `unavailable` at create.
    Unset,
}

impl AgentSocketSource {
    /// The startup line's `source` field, verbatim.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn describe(self) -> &'static str {
        match self {
            Self::Explicit => "configured (--ssh-agent-socket / PROXENOS_SSH_AGENT_SOCKET)",
            Self::File => "configured (config.toml)",
            Self::SshAuthSock => "from SSH_AUTH_SOCK",
            Self::Unset => "unset (door unavailable)",
        }
    }
}

/// The launch defaults after layering flag ▸ env ▸ file ▸ default.
#[derive(Debug)]
pub struct ResolvedLaunchDefaults {
    pub http_listen: Option<String>,
    pub ssh_agent_socket: Option<PathBuf>,
    /// Provenance of `ssh_agent_socket`; `Unset` iff the path is `None`.
    #[cfg_attr(windows, allow(dead_code))]
    pub ssh_agent_socket_source: AgentSocketSource,
    pub pool_probe_interval_secs: u64,
    pub route_policy: String,
    pub log_level: String,
    pub backend: BackendChoice,
    /// The `firecracker` binary path from the config file (byzantion/8.1).
    /// The env leg (`PROXENOS_FIRECRACKER_BINARY`) and the PATH default
    /// are applied at the daemon's Linux wiring, not here — this carries
    /// only the file value through (no flag participates). Read only in
    /// the Linux sandbox wiring; inert (but still parsed + validated) on
    /// other targets.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub firecracker_binary: Option<String>,
    /// File-only (no flag/env participates): the `[mesh]` table, passed
    /// through verbatim. Presence = mesh on.
    pub mesh: Option<MeshFileConfig>,
    /// File-only: the `[grants]` table, passed through verbatim. Unlike
    /// `[mesh]`, presence is NOT enablement — `crate::grants::Settings::resolve`
    /// reads the posture out of it, and an absent table resolves exactly as
    /// `enforce = "off"`.
    pub grants: Option<GrantsFileConfig>,
}

/// True iff the operator set this arg explicitly (a CLI flag or an
/// environment variable) — i.e. it must win over the config file. A
/// `DefaultValue` source (or no source at all, for an unset `Option`
/// arg) means the file may supply it.
fn explicitly_set(matches: &ArgMatches, id: &str) -> bool {
    matches
        .value_source(id)
        .is_some_and(|s| matches!(s, ValueSource::CommandLine | ValueSource::EnvVariable))
}

/// Layer the config file under the already-parsed flag/env values.
/// `args` carries clap's flag ▸ env ▸ default result; for any field clap
/// fell back to its built-in default, the file value (if present) takes
/// over. `log_level` and `backend` have no env var, so for them this is
/// flag ▸ file ▸ default (env simply never participates).
pub fn resolve(matches: &ArgMatches, args: &Args, file: FileConfig) -> ResolvedLaunchDefaults {
    // `http_listen` is an `Option` with no built-in default: an unset arg
    // has no value source, so `explicitly_set` is false and the file wins.
    let http_listen = if explicitly_set(matches, "http_listen") {
        args.http_listen.clone()
    } else {
        file.http_listen
    };

    // The remaining four have built-in defaults, so when not explicitly
    // set `args.<field>` already equals that default — `file.unwrap_or`
    // therefore yields exactly "file ▸ default".
    let pool_probe_interval_secs = if explicitly_set(matches, "pool_probe_interval_secs") {
        args.pool_probe_interval_secs
    } else {
        file.pool_probe_interval_secs
            .unwrap_or(args.pool_probe_interval_secs)
    };
    let route_policy = if explicitly_set(matches, "route_policy") {
        args.route_policy.clone()
    } else {
        file.route_policy
            .unwrap_or_else(|| args.route_policy.clone())
    };
    let log_level = if explicitly_set(matches, "log_level") {
        args.log_level.clone()
    } else {
        file.log_level.unwrap_or_else(|| args.log_level.clone())
    };
    let backend = if explicitly_set(matches, "backend") {
        args.backend
    } else {
        file.backend.unwrap_or(args.backend)
    };

    // One chain yields both the path and its source so the two cannot drift.
    let (ssh_agent_socket, ssh_agent_socket_source) = if let Some(path) = &args.ssh_agent_socket {
        (Some(path.clone()), AgentSocketSource::Explicit)
    } else if let Some(path) = file.ssh_agent_socket {
        (Some(path), AgentSocketSource::File)
    } else if let Some(path) = std::env::var_os("SSH_AUTH_SOCK") {
        (Some(PathBuf::from(path)), AgentSocketSource::SshAuthSock)
    } else {
        (None, AgentSocketSource::Unset)
    };

    ResolvedLaunchDefaults {
        http_listen,
        ssh_agent_socket,
        ssh_agent_socket_source,
        pool_probe_interval_secs,
        route_policy,
        log_level,
        backend,
        firecracker_binary: file.firecracker_binary,
        mesh: file.mesh,
        grants: file.grants,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, FromArgMatches};

    fn matches_from(argv: &[&str]) -> ArgMatches {
        Args::command().get_matches_from(argv)
    }

    fn args_from(m: &ArgMatches) -> Args {
        Args::from_arg_matches(m).unwrap()
    }

    fn full_file() -> FileConfig {
        FileConfig {
            http_listen: Some("127.0.0.1:9000".into()),
            ssh_agent_socket: None,
            pool_probe_interval_secs: Some(15),
            route_policy: Some("prefer_fastest".into()),
            log_level: Some("debug".into()),
            backend: Some(BackendChoice::Memory),
            firecracker_binary: None,
            mesh: None,
            grants: None,
        }
    }

    #[test]
    fn agent_socket_flag_and_environment_override_the_file_and_fallback() {
        let m = matches_from(&["proxd", "--ssh-agent-socket", "/flag/agent.sock"]);
        let mut a = args_from(&m);
        let file = || FileConfig {
            ssh_agent_socket: Some("/file/agent.sock".into()),
            ..FileConfig::default()
        };
        let flag = resolve(&m, &a, file());
        assert_eq!(flag.ssh_agent_socket, Some("/flag/agent.sock".into()));
        assert_eq!(flag.ssh_agent_socket_source, AgentSocketSource::Explicit);
        // clap supplies the same Option for its dedicated environment setting;
        // set it directly to avoid process-global environment races in tests.
        a.ssh_agent_socket = Some("/environment/agent.sock".into());
        let env = resolve(&m, &a, file());
        assert_eq!(env.ssh_agent_socket, a.ssh_agent_socket);
        assert_eq!(env.ssh_agent_socket_source, AgentSocketSource::Explicit);
        a.ssh_agent_socket = None;
        let from_file = resolve(&m, &a, file());
        assert_eq!(from_file.ssh_agent_socket, Some("/file/agent.sock".into()));
        assert_eq!(from_file.ssh_agent_socket_source, AgentSocketSource::File);
        // The fallback leg reads the process environment, which this test
        // does not own: assert the pair it must produce for whichever state
        // the environment is in, so the source can never disagree with the
        // path.
        let fallback = resolve(&m, &a, FileConfig::default());
        let inherited = std::env::var_os("SSH_AUTH_SOCK").map(PathBuf::from);
        assert_eq!(fallback.ssh_agent_socket, inherited);
        assert_eq!(
            fallback.ssh_agent_socket_source,
            if inherited.is_some() {
                AgentSocketSource::SshAuthSock
            } else {
                AgentSocketSource::Unset
            }
        );
        // The startup line prints `describe()` verbatim; pin the four texts
        // an operator greps a restart log for.
        assert_eq!(
            AgentSocketSource::Explicit.describe(),
            "configured (--ssh-agent-socket / PROXENOS_SSH_AGENT_SOCKET)"
        );
        assert_eq!(
            AgentSocketSource::File.describe(),
            "configured (config.toml)"
        );
        assert_eq!(
            AgentSocketSource::SshAuthSock.describe(),
            "from SSH_AUTH_SOCK"
        );
        assert_eq!(
            AgentSocketSource::Unset.describe(),
            "unset (door unavailable)"
        );
        let decoded: FileConfig =
            toml::from_str("ssh_agent_socket = '/configured/agent.sock'").unwrap();
        assert_eq!(
            decoded.ssh_agent_socket,
            Some("/configured/agent.sock".into())
        );
    }

    #[test]
    fn file_supplies_unset_values() {
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let r = resolve(&m, &a, full_file());
        assert_eq!(r.http_listen.as_deref(), Some("127.0.0.1:9000"));
        assert_eq!(r.pool_probe_interval_secs, 15);
        assert_eq!(r.route_policy, "prefer_fastest");
        assert_eq!(r.log_level, "debug");
        assert_eq!(r.backend, BackendChoice::Memory);
    }

    #[test]
    fn flag_beats_file() {
        let m = matches_from(&[
            "proxd",
            "--http-listen",
            "127.0.0.1:8645",
            "--pool-probe-interval-secs",
            "5",
            "--route-policy",
            "prefer_cheapest",
            "--log-level",
            "trace",
            "--backend",
            "keyring",
        ]);
        let a = args_from(&m);
        let r = resolve(&m, &a, full_file());
        assert_eq!(r.http_listen.as_deref(), Some("127.0.0.1:8645"));
        assert_eq!(r.pool_probe_interval_secs, 5);
        assert_eq!(r.route_policy, "prefer_cheapest");
        assert_eq!(r.log_level, "trace");
        assert_eq!(r.backend, BackendChoice::Keyring);
    }

    #[test]
    fn absent_file_yields_builtin_defaults() {
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let r = resolve(&m, &a, FileConfig::default());
        assert!(r.http_listen.is_none());
        assert_eq!(r.pool_probe_interval_secs, 30);
        assert_eq!(r.route_policy, "prefer_local");
        assert_eq!(r.log_level, "info");
        assert_eq!(r.backend, BackendChoice::Keyring);
    }

    #[test]
    fn load_absent_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = load(dir.path()).unwrap();
        assert!(cfg.http_listen.is_none());
        assert!(cfg.backend.is_none());
    }

    #[test]
    fn load_parses_toml() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "http_listen = \"127.0.0.1:8645\"\n\
             pool_probe_interval_secs = 20\n\
             backend = \"memory\"\n",
        )
        .unwrap();
        let cfg = load(dir.path()).unwrap();
        assert_eq!(cfg.http_listen.as_deref(), Some("127.0.0.1:8645"));
        assert_eq!(cfg.pool_probe_interval_secs, Some(20));
        assert_eq!(cfg.backend, Some(BackendChoice::Memory));
    }

    #[test]
    fn load_rejects_malformed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "http_listen = \n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn load_rejects_unknown_key() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "bogus_key = true\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    // byzantion/1.3: the `[mesh]` table. These run in the DEFAULT gate — the
    // types are compiled unconditionally (pure serde), only the supervisor
    // wiring is feature-gated.

    #[test]
    fn mesh_absent_means_mesh_off() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "http_listen = \"127.0.0.1:1\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).unwrap().mesh.is_none());
    }

    #[test]
    fn grants_table_parses_every_key_and_refuses_an_unknown_one() {
        // deny_unknown_fields makes these three names a permanent compatibility
        // commitment, so they are pinned from the TOML side rather than only
        // from the struct: a rename here is a config break for every seat that
        // already wrote the old spelling.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[grants]\n\
             enforce = \"audit\"\n\
             max_set_staleness_secs = 3600\n\
             set_path = \"/srv/grants.bin\"\n",
        )
        .unwrap();
        let g = load(dir.path()).unwrap().grants.expect("[grants] parses");
        assert_eq!(g.enforce.as_deref(), Some("audit"));
        assert_eq!(g.max_set_staleness_secs, Some(3600));
        assert_eq!(g.set_path.as_deref(), Some(Path::new("/srv/grants.bin")));

        std::fs::write(dir.path().join("config.toml"), "[grants]\nbogus = 1\n").unwrap();
        assert!(load(dir.path()).is_err(), "an unknown key fails startup");
    }

    #[test]
    fn an_empty_grants_table_is_not_enablement_unlike_mesh() {
        // The one place [grants] deliberately does NOT follow [mesh]: presence
        // means nothing on its own, and an empty table resolves exactly as
        // enforce = "off". Deleting the table is a rollback; deleting the
        // grant-set file is not.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "[grants]\n").unwrap();
        let g = load(dir.path()).unwrap().grants.expect("table present");
        assert!(g.enforce.is_none(), "absent = off, applied at resolution");
        assert!(g.max_set_staleness_secs.is_none());
        assert!(g.set_path.is_none());
    }

    #[test]
    fn mesh_table_presence_is_enablement_even_when_empty() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "[mesh]\n").unwrap();
        let cfg = load(dir.path()).unwrap();
        let mesh = cfg.mesh.expect("an empty [mesh] table still means mesh ON");
        assert!(mesh.root_pub_path.is_none());
        assert!(mesh.snapshot_poll_secs.is_none());
        assert!(mesh.verifier_policy.is_none());
        assert!(mesh.peers.is_none());
        assert!(mesh.coordinators.is_none());
        assert!(
            mesh.lan_discovery.is_none(),
            "absent in file; the platform default is applied at wiring"
        );
        assert!(
            mesh.serve_inference.is_none(),
            "absent = OFF, applied at wiring (byzantion/4.2)"
        );
        assert!(
            mesh.serve_coordinator.is_none(),
            "absent = OFF, applied at wiring (byzantion/5.4)"
        );
        assert!(
            mesh.serve_ssh.is_none(),
            "absent = OFF, applied at wiring (gortyn/1.1)"
        );
        assert!(
            mesh.serve_agent.is_none(),
            "absent = OFF, applied at wiring (gortyn/4.2)"
        );
        assert!(
            mesh.ssh_host_keys_dir.is_none(),
            "absent = /etc/ssh, applied at wiring (gortyn/2.1)"
        );
        assert!(
            mesh.ssh_target_port.is_none(),
            "absent = 22, applied at wiring (gortyn/2.1)"
        );
        assert!(
            mesh.entitlement.is_none(),
            "absent = all defaults, which is the DORMANT posture (byzantion/10.5a)"
        );
    }

    /// byzantion/10.5a: `[mesh.entitlement]` parses as a sub-table and rejects
    /// a typo'd key like every sibling. The defaults it resolves to live in
    /// `entitlement::Settings::resolve`; this is the serde shape only.
    #[test]
    fn mesh_entitlement_subtable_parses_and_refuses_unknown_keys() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\n\
             [mesh.entitlement]\n\
             url = \"https://ent.example\"\n\
             managed_suffixes = [\"relay.example\"]\n\
             refresh_secs = 3600\n",
        )
        .unwrap();
        let ent = load(dir.path())
            .unwrap()
            .mesh
            .expect("mesh on")
            .entitlement
            .expect("the sub-table parsed");
        assert_eq!(ent.url.as_deref(), Some("https://ent.example"));
        assert_eq!(
            ent.managed_suffixes,
            Some(vec!["relay.example".to_string()])
        );
        assert_eq!(ent.refresh_secs, Some(3600));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\n[mesh.entitlement]\nbogus = 1\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err(), "a typo'd key fails startup");
    }

    #[test]
    fn mesh_full_table_parses() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\n\
             root_pub_path = \"/etc/proxenos/root-pub.sec1\"\n\
             snapshot_path = \"/etc/proxenos/snapshot.bin\"\n\
             snapshot_poll_secs = 2\n\
             relay_urls = [\"https://fsn1.relay.proxenos.systems\"]\n\
             relay_selection = [\"fsn1\"]\n\
             verifier_policy = \"allow-dev-software\"\n\
             keepalive_interval_secs = 5\n\
             keepalive_degraded_misses = 2\n\
             keepalive_gone_misses = 4\n\
             lan_discovery = false\n\
             serve_inference = true\n\
             serve_coordinator = true\n\
             serve_ssh = true\n\
             serve_agent = true\n\
             ssh_target_port = 2222\n\
             use_fleet_inference = true\n\
             fleet_view_poll_secs = 10\n\
             \n\
             [[mesh.coordinators]]\n\
             endpoint_id = \"cc11bb22cc33dd44ee55ff660011223344556677889900aabbccddeeff001122\"\n\
             relay_url = \"https://fsn1.relay.proxenos.systems\"\n\
             \n\
             [[mesh.coordinators]]\n\
             endpoint_id = \"dd11bb22cc33dd44ee55ff660011223344556677889900aabbccddeeff001122\"\n\
             \n\
             [[mesh.peers]]\n\
             endpoint_id = \"aa11bb22cc33dd44ee55ff660011223344556677889900aabbccddeeff001122\"\n\
             relay_url = \"https://fsn1.relay.proxenos.systems\"\n\
             direct_hints = [\"192.168.1.10:52400\"]\n\
             \n\
             [[mesh.peers]]\n\
             endpoint_id = \"bb11bb22cc33dd44ee55ff660011223344556677889900aabbccddeeff001122\"\n",
        )
        .unwrap();
        let mesh = load(dir.path()).unwrap().mesh.unwrap();
        assert_eq!(
            mesh.root_pub_path.as_deref(),
            Some(Path::new("/etc/proxenos/root-pub.sec1"))
        );
        assert_eq!(mesh.snapshot_poll_secs, Some(2));
        assert_eq!(
            mesh.relay_urls.as_deref(),
            Some(&["https://fsn1.relay.proxenos.systems".to_string()][..])
        );
        assert_eq!(
            mesh.relay_selection.as_deref(),
            Some(&["fsn1".to_string()][..])
        );
        assert_eq!(mesh.verifier_policy.as_deref(), Some("allow-dev-software"));
        assert_eq!(mesh.keepalive_interval_secs, Some(5));
        assert_eq!(mesh.lan_discovery, Some(false));
        assert_eq!(mesh.serve_inference, Some(true));
        assert_eq!(mesh.serve_coordinator, Some(true));
        assert_eq!(mesh.serve_ssh, Some(true));
        assert_eq!(mesh.serve_agent, Some(true));
        assert_eq!(mesh.ssh_target_port.map(NonZeroU16::get), Some(2222));
        assert_eq!(mesh.use_fleet_inference, Some(true));
        assert_eq!(mesh.fleet_view_poll_secs, Some(10));
        let coordinators = mesh.coordinators.unwrap();
        assert_eq!(coordinators.len(), 2, "[[mesh.coordinators]] is PLURAL");
        assert_eq!(
            coordinators[0].relay_url.as_deref(),
            Some("https://fsn1.relay.proxenos.systems")
        );
        assert!(coordinators[1].relay_url.is_none());
        let peers = mesh.peers.unwrap();
        assert_eq!(peers.len(), 2);
        assert_eq!(
            peers[0].direct_hints.as_deref(),
            Some(&["192.168.1.10:52400".to_string()][..])
        );
        assert!(peers[1].relay_url.is_none());
    }

    #[test]
    fn mesh_rejects_unknown_keys_in_table_and_peer_entries() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), "[mesh]\nbogus = 1\n").unwrap();
        assert!(load(dir.path()).is_err(), "unknown [mesh] key must refuse");

        std::fs::write(
            dir.path().join("config.toml"),
            "[[mesh.peers]]\nendpoint_id = \"00\"\nbogus = 1\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err(), "unknown peer key must refuse");

        std::fs::write(
            dir.path().join("config.toml"),
            "[[mesh.coordinators]]\nendpoint_id = \"00\"\ndirect_hints = []\n",
        )
        .unwrap();
        assert!(
            load(dir.path()).is_err(),
            "coordinator entries have NO direct_hints (deliberate; refused)"
        );
    }

    /// **gortyn/4.2 P4-28.** Both refusals, and both platform arms, on EVERY
    /// lane: the pivot is `cfg!` rather than a `#[cfg]`-gated function, so the
    /// Windows refusal is exercised on macOS and Linux too instead of being
    /// unrun everywhere it is not Windows.
    #[test]
    fn serve_agent_refuses_startup_without_an_upstream_and_on_windows() {
        let socket = std::path::PathBuf::from("/tmp/agent.sock");
        let with_agent = |serve_agent: Option<bool>| {
            Some(MeshFileConfig {
                serve_agent,
                ..empty_mesh()
            })
        };

        // Absent and false are both OFF, with or without an upstream.
        for serve in [None, Some(false)] {
            refuse_serve_agent_if_unsatisfiable(&with_agent(serve), None, false)
                .expect("absent or false asks for nothing");
            refuse_serve_agent_if_unsatisfiable(&with_agent(serve), None, true)
                .expect("and asks for nothing on Windows either");
        }
        // No table at all is the same.
        refuse_serve_agent_if_unsatisfiable(&None, None, false).expect("no [mesh] table");

        // Set, with an upstream, off Windows: the one configuration that
        // serves.
        refuse_serve_agent_if_unsatisfiable(&with_agent(Some(true)), Some(&socket), false)
            .expect("an upstream and a Unix seat is exactly what serves");

        // Set with no upstream: refused, naming BOTH keys so an operator can
        // tell which one to change.
        let err = refuse_serve_agent_if_unsatisfiable(&with_agent(Some(true)), None, false)
            .expect_err("no upstream must refuse startup");
        let text = format!("{err}");
        assert!(text.contains("serve_agent"), "{text}");
        assert!(text.contains("ssh_agent_socket"), "{text}");

        // Windows: refused even WITH an upstream, and the upstream arm must
        // not be the one that fires — the platform is the reason.
        let err = refuse_serve_agent_if_unsatisfiable(&with_agent(Some(true)), Some(&socket), true)
            .expect_err("Windows must refuse startup");
        let text = format!("{err}");
        assert!(text.contains("Windows"), "{text}");
        assert!(
            !text.contains("ssh_agent_socket"),
            "the platform refusal must not blame the upstream: {text}"
        );
    }

    /// A `[mesh]` table with every key absent.
    fn empty_mesh() -> MeshFileConfig {
        toml::from_str("").expect("an empty mesh table parses")
    }

    #[test]
    fn mesh_rejects_a_zero_ssh_target_port_at_config_load() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\nserve_ssh = true\nssh_target_port = 0\n",
        )
        .unwrap();

        let err = load(dir.path()).expect_err("port zero must fail before mesh wiring");
        let message = format!("{err:#}");
        assert!(
            message.contains("ssh_target_port"),
            "names the key: {message}"
        );
        assert!(
            message.contains("nonzero"),
            "names the constraint: {message}"
        );
    }

    #[test]
    fn mesh_peer_entry_requires_endpoint_id() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "[[mesh.peers]]\nrelay_url = \"https://r\"\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err(), "a peer without an id is refused");
    }

    #[test]
    fn resolve_passes_mesh_through_untouched() {
        // File-only: no flag/env participates in the [mesh] table.
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let file = FileConfig {
            mesh: Some(MeshFileConfig {
                root_pub_path: None,
                snapshot_path: None,
                snapshot_poll_secs: Some(7),
                relay_urls: None,
                relay_selection: None,
                verifier_policy: None,
                keepalive_interval_secs: None,
                keepalive_degraded_misses: None,
                keepalive_gone_misses: None,
                peers: None,
                coordinators: None,
                lan_discovery: None,
                serve_inference: None,
                serve_coordinator: None,
                serve_ssh: None,
                serve_agent: None,
                ssh_host_keys_dir: None,
                ssh_target_port: None,
                use_fleet_inference: None,
                fleet_view_poll_secs: None,
                entitlement: None,
            }),
            ..FileConfig::default()
        };
        let r = resolve(&m, &a, file);
        assert_eq!(r.mesh.unwrap().snapshot_poll_secs, Some(7));
    }
}

// The refusal arm exists only on a mesh-less (--no-default-features) build,
// so its test compiles only there too — the no-mesh CI check runs it
// (`cargo nextest run -p proxenos-daemon --no-default-features -E 'test(mesh_refusal)'`).
// The default gate never sees this module.
#[cfg(all(test, not(feature = "mesh")))]
mod mesh_refusal {
    use super::*;

    #[test]
    fn mesh_table_refused_when_built_without_mesh() {
        let table: MeshFileConfig =
            toml::from_str("").expect("an empty [mesh] table parses (presence = enablement)");
        let err = refuse_mesh_config_if_unbuilt(&Some(table))
            .expect_err("a [mesh] table must refuse on a mesh-less build");
        let msg = format!("{err:#}");
        assert!(msg.contains("[mesh] table"), "names the table: {msg}");
        assert!(
            msg.contains("--no-default-features"),
            "names the cause + remedy: {msg}"
        );
    }

    #[test]
    fn mesh_refusal_absent_table_passes() {
        refuse_mesh_config_if_unbuilt(&None).expect("no [mesh] table, no refusal");
    }
}
