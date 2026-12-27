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

/// A boolean whose refusal does not repeat the value, as the library's own
/// does: a key pasted here by mistake must not reach a log.
fn true_or_false<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<bool>, D::Error> {
    let value = toml::Value::deserialize(value)?;
    value.as_bool().map(Some).ok_or_else(|| {
        serde::de::Error::custom(
            "http_listen_require_key must be true or false, without quotes (the value given is \
             not shown)",
        )
    })
}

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
    /// Whether that listener asks every caller for its key (`future/0179`);
    /// absent ⇒ `true`. Only the listener reads it.
    #[serde(default, deserialize_with = "true_or_false")]
    pub http_listen_require_key: Option<bool>,
    /// Operator's upstream SSH-agent socket; never the sandbox-facing socket.
    pub ssh_agent_socket: Option<PathBuf>,
    /// The mesh seat this seat's HOST-side ssh-agent door forwards to
    /// (gortyn/4.4, P4-48): a canonical device uuid, TOP-LEVEL rather than
    /// under `[mesh]` — the door is a property of this seat, and `[mesh]`
    /// table presence means "the mesh is on", which is a prerequisite here
    /// rather than the same statement. Unset ⇒ no door.
    pub ssh_agent_forward_seat: Option<String>,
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
    /// env `PROXENOS_FIRECRACKER_BINARY` ▸ this key ▸ a `firecracker`
    /// beside the running `proxd` (what a Linux bundle ships) ▸
    /// PATH-resolved `firecracker` ([`resolve_firecracker_binary`]). The
    /// daemon's startup probe verifies presence + the pinned version line
    /// and offers the micro-VM tier iff it passes.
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
    /// The runtime-approval table (gortyn/phase-6, decision 6). FILE-only —
    /// no flag, no env — like `[mesh]` and `[grants]`, and like `[grants]`
    /// **table presence is not enablement**: nothing asks unless a factor is
    /// enrolled and a sandbox holds a `prompt` capability. Parsed and validated
    /// on EVERY platform and never refused for platform (a config shared across
    /// seats must not brick a Linux seat, review F12 — the `[mesh]` refusal on a
    /// mesh-less build is the contrast); inert where no factor exists.
    pub approval: Option<ApprovalFileConfig>,
    /// The sandbox table (release-readiness T7f, ADR 0038). FILE-only, and
    /// table presence is not enablement: only `allow_container = true` opts in.
    /// Parsed on EVERY platform so one config can be shared across seats; the
    /// key is inert off Linux, where there is no container tier to allow.
    pub sandbox: Option<SandboxFileConfig>,
}

/// The `[sandbox]` table shape (release-readiness T7f). Every key optional.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SandboxFileConfig {
    /// Allow the Linux container tier (youki, the host's shared kernel).
    /// **Absent = false**: a container create — `--tier container`, `--kind
    /// native`, a stored container-tier recipe, or a request naming no tier —
    /// refuses `unavailable` naming this key. The virtualized tier needs no key.
    /// macOS and Windows refuse the first three whatever this says, and give a
    /// request naming no tier their VM.
    /// Only CREATE is gated; existing container sandboxes keep working.
    pub allow_container: Option<bool>,
}

/// The `[approval]` table shape (gortyn/phase-6). Every key optional.
///
/// `timeout_secs` is read as a raw TOML value rather than a `u64` so that
/// EVERY out-of-set value — a string, a float, a negative — refuses with the
/// same message naming the key and the allowed set
/// (`crate::approval::Settings::resolve`), instead of a serde type error that
/// names neither the set nor the fix.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ApprovalFileConfig {
    /// How long an ask waits for an answer, from enqueue, in seconds: one of
    /// `crate::approval::TIMEOUT_SECS_SET` ({15, 30, 60, 90}); default 30. The
    /// set is enumerated so a fat-fingered value cannot become a ten-minute
    /// hold, and 90 is the longest wait a `userauth` login is measured to
    /// survive (O8; every measured server drops a pending sign ~120 s after
    /// connect).
    pub timeout_secs: Option<toml::Value>,
    /// The factor kind an ask tries first (gortyn/phase-7 decision 16): one
    /// `FactorKind` name; absent → the native-first order. Judged against
    /// the FULL vocabulary on every platform, so a config shared across seats
    /// never bricks one where that kind has no helper (it just never leads);
    /// an unknown name refuses startup (`crate::approval::Settings::resolve`).
    /// File-only, like the table. A seat with this line cannot roll back below
    /// 0.30.0 until it is removed (`deny_unknown_fields` there).
    pub prefer_factor: Option<String>,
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
    /// may be absent: the start then uses the list the seat kept, and without a
    /// usable one it is deny-all (empty set, epoch 0) and keeps polling.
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
    /// admission-gated; it adds direct addresses only, and a relay URL in an
    /// answer is dropped); `lan_discovery = true` opts back in on macOS. See
    /// `mesh::LAN_DISCOVERY_DEFAULT` for the rationale.
    pub lan_discovery: Option<bool>,
    /// Serve fleet inference (byzantion/4.2). **Absent = OFF** (the
    /// byte-identical-daemon default): `true` serves the `query_pools` stoa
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
    /// the dialer as first-connect pin material. **Absent = `/etc/ssh`**,
    /// `C:\ProgramData\ssh` on Windows (gortyn/8.4; applied at wiring).
    /// Only the `.pub` halves are ever read; an empty or mis-pointed dir
    /// serves no keys, which the dialer refuses pre-splice.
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
    /// `proxenos/ssh-agent/1` (fail-closed — the ALPN is offered iff the handler
    /// is configured) and makes this seat a KEY-HOLDING seat, whose upstream
    /// ssh-agent signs for named peer requesters through its own `ssh-signing`
    /// verdict. It publishes NO directory service, decided against rather than
    /// deferred: an `agent` flag would be a fleet-wide map of where the keys
    /// are, readable passively by every member, with zero consumers — the
    /// dialing seat names its key-holding seat by uuid. Renamed from `serve_agent`, no alias: each
    /// seat's binary swap and config edit happen together, in the cutover sitting (t13/104).
    ///
    /// Set with no resolvable `ssh_agent_socket` it REFUSES STARTUP rather
    /// than serving something the operator did not mean: there would be no
    /// upstream to sign with, and every request would answer
    /// `upstream_unavailable` forever. Windows is no longer refused: since
    /// gortyn/8.1 the upstream dials the OpenSSH agent's pipe and since
    /// gortyn/8.2 the tenant is offered there (`refuse_serve_ssh_agent_if_unsatisfiable`).
    /// A Windows NETWORK logon refuses startup instead
    /// (`refuse_serve_ssh_agent_on_network_logon`, gortyn/phase-8 review W3).
    ///
    /// Unlike `serve_ssh`, arming this on a seat whose `[grants]` posture is
    /// `off` does NOT make it inert-by-refusal-at-`off`: the tenant enforces
    /// at EVERY posture for a peer (PRD decision 4), so an unarmed seat
    /// refuses because no grant covers the requester, not because the posture
    /// declines to look.
    pub serve_ssh_agent: Option<bool>,
    /// Give this machine's member list and its grant set to other machines of the mesh
    /// that have older ones (`future/0102`). **Absent = ON.** `false`: this machine gives
    /// neither its member list nor its grant set to other machines. It still takes both,
    /// and still says what it has. If it serves as a coordinator, it still gives the list
    /// to those that ask the coordinator.
    pub serve_signed_state: Option<bool>,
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
///
/// On Windows the file is read through `proxenos_ipc::read_trusted_file`,
/// which judges the custody rule on the handle the bytes come from
/// (gortyn/phase-8 Astra review A8-01). This read runs before `Store::open`
/// judges the directory and its files, and the settings it returns move
/// authority (`mesh.root_pub_path`, `snapshot_path`, `[grants]`), so a check
/// made only there would judge a file already consumed — one another account
/// could have changed and then removed in between. Elsewhere it is
/// `std::fs::read`, as before.
pub fn load(state_dir: &Path) -> anyhow::Result<FileConfig> {
    let path = state_dir.join("config.toml");
    parse_read(&path, proxenos_ipc::read_trusted_file(&path))
}

/// [`load`]'s judgment of the read, platform-neutral so its table runs on
/// every lane: only a file the read did not find is absent; a custody
/// refusal, like every other failure, refuses startup, naming the file.
fn parse_read(path: &Path, read: std::io::Result<Vec<u8>>) -> anyhow::Result<FileConfig> {
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(FileConfig::default()),
        Err(e) => {
            return Err(e).with_context(|| format!("read daemon config at {}", path.display()));
        }
    };
    let text = String::from_utf8(bytes)
        .with_context(|| format!("read daemon config at {}: not UTF-8", path.display()))?;
    toml::from_str(&text)
        .map_err(|e| anyhow::Error::msg(without_the_line(&text, e)))
        .with_context(|| format!("parse daemon config at {}", path.display()))
}

/// A parse error as the number of its line, its message and the setting's name
/// ([`proxenos_ipc::config_error`]).
fn without_the_line(text: &str, mut error: toml::de::Error) -> String {
    // Without the text it prints the name instead of the line.
    error.set_input(None);
    proxenos_ipc::config_error(text, error.span(), &error.to_string())
}

/// `[mesh].serve_ssh_agent` refuses STARTUP when this seat cannot honour it
/// (gortyn/4.2, P4-28).
///
/// The `Settings::resolve` doctrine, applied to a second key: honour the
/// intent or refuse it loudly; never accept it and do nothing. The refusal
/// names what to change.
///
/// - **No resolvable upstream.** A key-holding seat with no ssh-agent socket
///   has nothing to sign with. It would bind the ALPN, accept streams, run
///   verdicts, SPEND counted uses, and then answer `upstream_unavailable`
///   forever — the loudest possible way to do nothing. Both keys are named
///   because the fix could be either.
///
/// Until gortyn/8.2 a second arm refused Windows outright, because the
/// handler and its upstream client were `cfg(unix)` (gortyn/phase-4 decision
/// 13). Since 8.1 the upstream dials the OpenSSH agent's pipe and since 8.2
/// the handler is built there, so that arm is gone (gortyn/phase-8 decision
/// 6, a table flip). The platform is still passed IN — the
/// `agent_socket_refused_by_platform` idiom — so the table test keeps running
/// BOTH platforms on every lane and a platform arm that comes back turns it
/// red, rather than going unrun everywhere it is not Windows. No arm reads
/// the flag today; an arm that does must add a call-site pin that `main`
/// passes the real platform (the forward seat's P4-48 scrape is the shape).
pub fn refuse_serve_ssh_agent_if_unsatisfiable(
    mesh: &Option<MeshFileConfig>,
    agent_socket: Option<&Path>,
    _on_windows: bool,
) -> anyhow::Result<()> {
    if !mesh
        .as_ref()
        .and_then(|m| m.serve_ssh_agent)
        .unwrap_or(false)
    {
        return Ok(());
    }
    if agent_socket.is_none() {
        anyhow::bail!(
            "[mesh] serve_ssh_agent = true requires a resolvable ssh_agent_socket: a \
             key-holding seat with no upstream agent has nothing to sign with, and \
             every forwarded request would answer upstream_unavailable. Set \
             ssh_agent_socket in config.toml (or --ssh-agent-socket / \
             PROXENOS_SSH_AGENT_SOCKET, or export SSH_AUTH_SOCK for the daemon on a \
             seat without ssh_agent_forward_seat; on Windows the OpenSSH agent's pipe, \
             \\\\.\\pipe\\openssh-ssh-agent), or remove serve_ssh_agent."
        );
    }
    Ok(())
}

/// `[mesh].serve_ssh_agent` refuses STARTUP on a NETWORK logon (gortyn/phase-8
/// code security review, W3; operator ruling 2026-10-16) — a Windows token
/// carrying the enabled `NETWORK` group (`S-1-5-2`), e.g. a proxd started from
/// an SSH session. The OpenSSH agent lists keys to such a client but refuses
/// every sign (M8.1, measured on mjolnir at all three impersonation levels;
/// the cause is not known), and nothing else would say so: the startup probe
/// connects, passes and logs `probe=ok`, and each peer sign then SPENDS its
/// grant use and fails `upstream_refused`, the text a missing key gives.
///
/// `network_logon` is the token read (`main` passes
/// `proxenos_ipc::current_token_has_enabled_group(NETWORK_LOGON_SID)`, Windows
/// only), taken only when `serve_ssh_agent` is set; a read that fails refuses too
/// (fail closed: a seat that cannot tell must not spend uses it may not sign
/// for). Pure over that answer so its table runs on every lane. S4U (saga's
/// batch logon) is not a network logon and is not judged here.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn refuse_serve_ssh_agent_on_network_logon(
    mesh: &Option<MeshFileConfig>,
    network_logon: impl FnOnce() -> std::io::Result<bool>,
) -> anyhow::Result<()> {
    if !mesh
        .as_ref()
        .and_then(|m| m.serve_ssh_agent)
        .unwrap_or(false)
    {
        return Ok(());
    }
    match network_logon() {
        Ok(false) => Ok(()),
        Ok(true) => anyhow::bail!(
            "[mesh] serve_ssh_agent = true, but this proxd runs from a network logon (its token \
             holds the enabled NETWORK group, S-1-5-2; an SSH session is one): the OpenSSH \
             agent lists keys to such a process but refuses to sign for it, so every \
             forwarded sign would spend a grant use and fail upstream_refused. Start proxd \
             from an interactive logon (the seat's Interactive scheduled task), or remove \
             serve_ssh_agent."
        ),
        Err(error) => anyhow::bail!(
            "[mesh] serve_ssh_agent = true, but whether this proxd runs from a network logon \
             could not be read ({error}); refusing to serve signs that may all fail. Start \
             proxd from an interactive logon, or remove serve_ssh_agent."
        ),
    }
}

/// The OpenSSH-for-Windows agent service's pipe: the value a Windows seat
/// names as its upstream (gortyn/8.1; the service sets no `SSH_AUTH_SOCK`,
/// measured on mjolnir at gortyn/8.0).
pub const WINDOWS_AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// `ssh_agent_socket`'s SHAPE refuses startup when this platform cannot dial
/// it (gortyn/8.1, P8-11) — whatever the source, inheritance included on Unix
/// (an inherited non-pipe value on Windows never gets here:
/// [`resolve_agent_socket`] drops it).
///
/// - **Unix:** an absolute path, the text unchanged since the check lived in
///   `main.rs`. A Windows pipe path is relative here, so it refuses with it.
/// - **Windows:** a named-pipe path ([`proxenos_ipc::is_local_pipe_path`]);
///   anything else — a drive path, an AF_UNIX socket file, a remote pipe —
///   refuses naming the source and the agent service's pipe, rather than
///   failing every request. So does a pipe NAME Win32's open rewrites
///   ([`proxenos_ipc::local_pipe_name_opened_as_written`]: a `/`, with its `.` and
///   `..` segments, or a trailing dot or space): the prefix test reads the
///   text as written, the open reads it normalized, and a `..` climbs out of
///   `pipe\` — `\\.\pipe\x/../../UNC/host/pipe/name` opens
///   `\\.\UNC\host\pipe\name`, a REMOTE pipe (gortyn/phase-8 review W2,
///   measured on mjolnir). Refused, never rewritten.
///
/// `on_windows` is passed IN (the `refuse_serve_ssh_agent_if_unsatisfiable` idiom)
/// and the Unix test is byte-level (`/`, exactly Unix's `is_absolute`), so the
/// table exercises both arms on every lane.
pub fn refuse_agent_socket_if_unusable(
    path: Option<&Path>,
    source: AgentSocketSource,
    on_windows: bool,
) -> anyhow::Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    if on_windows {
        // Echo at most 96 characters, controls masked: the value reaches a
        // startup line and may have come from the environment.
        let shown = || -> String {
            path.to_string_lossy()
                .chars()
                .take(96)
                .map(|c| if c.is_control() { '?' } else { c })
                .collect()
        };
        if !proxenos_ipc::is_local_pipe_path(path) {
            anyhow::bail!(
                "ssh_agent_socket is not a named-pipe path: \"{}\" — {}. A Windows \
                 daemon dials its upstream agent as a local pipe (\\\\.\\pipe\\<name>); \
                 for the OpenSSH ssh-agent service that is {WINDOWS_AGENT_PIPE}.",
                shown(),
                source.describe()
            );
        }
        if proxenos_ipc::local_pipe_name_opened_as_written(path).is_none() {
            anyhow::bail!(
                "ssh_agent_socket names a pipe Windows would open under another name: \
                 \"{}\" — {}. A '/' (with its '.' and '..' segments) or a trailing dot or \
                 space is rewritten before the open, and can leave the local pipe \
                 namespace; name the pipe plainly (\\\\.\\pipe\\<name>) — for the OpenSSH \
                 ssh-agent service that is {WINDOWS_AGENT_PIPE}.",
                shown(),
                source.describe()
            );
        }
    } else if !path.as_os_str().as_encoded_bytes().starts_with(b"/") {
        anyhow::bail!("ssh_agent_socket must be an absolute upstream socket path");
    }
    Ok(())
}

/// `ssh_agent_forward_seat` refuses STARTUP when this seat cannot honour it
/// (gortyn/4.4, P4-48).
///
/// The `refuse_serve_ssh_agent_if_unsatisfiable` mould, one key later, and the same
/// doctrine: honour the intent or refuse it loudly; never accept it and do
/// nothing. Every refusal names `source.describe()`, so an operator who never
/// typed the flag learns that their ENVIRONMENT turned the door on.
///
/// The ORDER is load-bearing:
/// 1. **A non-canonical uuid** — REFUSED, never rewritten (P4-33b): the seat
///    string is matched byte-wise against the membership snapshot, so
///    canonicalizing here would silently forward to a seat the operator did
///    not name. It precedes the `[mesh]` check because a typo is a typo
///    whether or not the table is present, and it is the more actionable of
///    the two.
/// 2. **No `[mesh]` table** — a door with no mesh has nowhere to dial.
///
/// Until gortyn/8.3 a first arm refused Windows outright: the door and its
/// forwarding client were `cfg(unix)` (gortyn/phase-4 decision 13). Since 8.3
/// a Windows seat binds the door as the daemon pipe's `-agent` twin, so that
/// arm is gone (gortyn/phase-8 P8-19), and with it the platform parameter
/// (gortyn/8.3 review, F5): no arm reads the platform, and an arm that needs
/// it again takes it back together with a pin that `main` passes the real one.
pub fn refuse_forward_seat_if_unsatisfiable(
    seat: Option<&ForwardSeat>,
    mesh_present: bool,
) -> anyhow::Result<()> {
    let Some(seat) = seat else {
        return Ok(());
    };
    let source = seat.source.describe();
    if !proxenos_mesh_cert::is_canonical_device_uuid(&seat.device_uuid) {
        // Echo at most 48 bytes: the value is operator-supplied and reaches a
        // startup line, and a canonical uuid is 36.
        let shown: String = seat.device_uuid.chars().take(48).collect();
        anyhow::bail!(
            "ssh_agent_forward_seat is not a canonical device uuid: {shown:?} — {source}. \
             It must be the lowercase hyphenated 36-character form, exactly as the \
             membership snapshot spells it; it is refused rather than rewritten so the \
             door can never forward to a seat you did not name."
        );
    }
    if !mesh_present {
        anyhow::bail!(
            "ssh_agent_forward_seat requires a [mesh] table: the host agent door \
             forwards over the mesh, and a seat with no mesh has nowhere to dial. \
             Add the [mesh] table to config.toml, or remove the seat — {source}."
        );
    }
    Ok(())
}

/// `ssh_agent_forward_seat` must not name THIS seat (gortyn/4.4, P4-48).
///
/// Judged LATE, and that is not an oversight. The seat's own uuid exists only
/// after the boot snapshot installs, synchronously inside
/// `MeshSupervisor::start`, so there is nothing to compare against beside the
/// other startup refusals. NOTHING in the types orders this before the door's
/// bind — it returns `()`, and the bind takes neither it nor the seat — so
/// swapping the two statements compiles. The order is pinned by a scrape of
/// `main.rs`, `the_local_seat_check_precedes_the_bind_in_main`. (This doc, and
/// commit `c4f0841c`'s body, once claimed "bound before checked does not
/// compile". That was false. A proof token the bind would take and ignore was
/// weighed and declined: the bind has no use for the seat, so the parameter
/// would be a token a reviewer can delete without anything going red.)
///
/// An UNRESOLVABLE seat (`None` — not enrolled, or a tie the snapshot cannot
/// break) starts the door rather than refusing it: the read is LIVE and a
/// later install can change it, so a refusal here would be a verdict on a
/// state that has not settled. The driver's own per-request `self_dial`
/// refusal covers the rest of the daemon's life, and it never dials.
///
/// Called from both platforms' late door blocks since gortyn/8.3 (the Windows
/// door is the pipe twin); the scrape pins the order in each.
pub fn refuse_forward_seat_if_local(
    seat: &ForwardSeat,
    local_seat: Option<&str>,
) -> anyhow::Result<()> {
    if local_seat != Some(seat.device_uuid.as_str()) {
        return Ok(());
    }
    let source = seat.source.describe();
    anyhow::bail!(
        "ssh_agent_forward_seat names THIS seat ({}) — {source}. A seat never \
         forwards to itself: only proxd holds this seat's transport key, and the \
         LOCAL agent door is strictly better for a local ask. Name the \
         key-holding seat instead, or remove the key.",
        seat.device_uuid
    );
}

/// The door's socket path must fit the platform's `sockaddr_un.sun_path`
/// (gortyn/4.4, P4-51), or the bind fails with a bare `InvalidInput` that names
/// neither the length nor the remedy.
///
/// `sun_path_len` is a PARAMETER rather than a read of [`SUN_PATH_LEN`] so the
/// table test runs both platforms' limits on every lane — the
/// `refuse_serve_ssh_agent_if_unsatisfiable` pivot, applied to a number.
///
/// `cfg_attr(windows, allow(dead_code))`, not `cfg(unix)`: its one caller needs
/// the daemon's socket path, which Windows has none of — but the refusal is
/// pure, and its table must keep running both limits on every lane.
#[cfg_attr(windows, allow(dead_code))]
pub fn refuse_door_path_if_too_long(path: &Path, sun_path_len: usize) -> anyhow::Result<()> {
    let len = path.as_os_str().len();
    if len < sun_path_len {
        return Ok(());
    }
    anyhow::bail!(
        "the host agent door's socket path is {len} bytes, and this platform binds \
         only paths shorter than {sun_path_len}: {}. The door is bound beside the \
         daemon's own socket, in the runtime directory: point XDG_RUNTIME_DIR (or, \
         where it is unset, TMPDIR) at a shorter private directory.",
        path.display()
    );
}

/// A configured host door must stay outside the bind-mountable state directory.
/// The reverse is allowed: a state directory below the runtime directory cannot
/// expose its parent's sockets through a state-directory bind.
///
/// This is a lexical, component-wise check, like N12: make relative spellings
/// absolute and fold dot components, without resolving symlinks. An alias that
/// reaches the same directory is not seen.
/// It verifies placement, not the protected-ancestor precondition.
#[cfg_attr(windows, allow(dead_code))]
pub fn refuse_runtime_dir_if_in_state_dir(
    runtime_dir: &Path,
    state_dir: &Path,
) -> anyhow::Result<()> {
    if !lexical_absolute(runtime_dir)?.starts_with(lexical_absolute(state_dir)?) {
        return Ok(());
    }
    anyhow::bail!(
        "the host agent door's runtime directory {} is at or under --state-dir {}. \
         A state-directory bind would expose the owner-authority door: point \
         XDG_RUNTIME_DIR at a directory outside --state-dir.",
        runtime_dir.display(),
        state_dir.display()
    );
}

/// Make a path absolute and fold its dot components, without resolving
/// symlinks.
///
/// Do NOT unify this with N12's lexical normalizer
/// (`proxenos-kernel` `sandbox_create.rs` `paths_overlap`), though the two
/// look alike. That one folds dots but never makes a path absolute: it
/// compares exactly the spellings it is handed. Here the state dir comes from
/// `--state-dir` as typed, so it can be relative.
/// Under N12's rule a relative state dir would never prefix an absolute
/// runtime dir, and the placement refusal above would pass exactly the
/// configuration it exists to refuse (gortyn/4.6 review F-103).
fn lexical_absolute(path: &Path) -> anyhow::Result<PathBuf> {
    let absolute = std::path::absolute(path)
        .with_context(|| format!("resolve lexical absolute path for {}", path.display()))?;
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    Ok(normalized)
}

/// The daemon's upstream agent must never be its OWN host agent door.
///
/// Both doors dial `ssh_agent_socket` as the agent that holds the keys. If
/// that socket IS this seat's door, a sandbox holding only tag 28 reaches the
/// mesh under the owner's tag-28 + tag-29 pair: its request at the local door
/// is re-asked at the host door, which forwards under the owner's authority.
/// On a seat that also serves peers, an already-judged request is relayed
/// onward, so the far seat judges this seat instead of the requester. The
/// likely route, the inherited `SSH_AUTH_SOCK` of an operator whose own
/// clients use the door, cannot reach here: [`resolve_agent_socket`] never
/// consults it on a door seat. What is left is a CONFIGURED socket, and the
/// refusal names which configuration it came from.
///
/// Compared lexically, and again with the parent directory canonicalized and
/// a final symlink followed, because the door usually does not exist yet at
/// startup and an alias such as `/tmp` → `/private/tmp` is the common case.
/// A path that reaches the door some other way (a symlink swapped in later)
/// meets the door's own refusal of this process at accept. A relay process in
/// between (socat) defeats both — it presents its own pid — and is the
/// residual.
///
/// On Windows (gortyn/8.3, P8-19) the door is the daemon pipe's `-agent` twin.
/// Win32 rewrites every path not prefixed `\\?\` before the named-pipe file
/// system sees it: `/` becomes `\`, `.` and `..` segments resolve, and
/// trailing dots and spaces go, so `\\.\pipe\proxenos-agent.` opens the door.
/// Both sides are therefore compared as `CreateFileW` opens them, through
/// `std::path::absolute` (`GetFullPathNameW`, which leaves `\\?\` paths
/// alone), and then by name, ignoring case, as that file system compares;
/// `the_door_pipe_refusal_agrees_with_what_the_os_opens` checks each spelling
/// in its table against a real open. The pipe namespace has no symlink to
/// follow; the relay residual is the same.
pub fn refuse_upstream_if_door(
    upstream: Option<&Path>,
    source: AgentSocketSource,
    door: &Path,
) -> anyhow::Result<()> {
    let Some(upstream) = upstream else {
        return Ok(());
    };
    let reaches_door = match proxenos_ipc::local_pipe_name(door) {
        Some(_) => {
            #[cfg(windows)]
            let as_opened =
                |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            #[cfg(windows)]
            let (upstream, door) = (&as_opened(upstream), &as_opened(door));
            proxenos_ipc::local_pipe_name(upstream).is_some_and(|name| {
                proxenos_ipc::local_pipe_name(door)
                    .is_some_and(|door_name| name.eq_ignore_ascii_case(door_name))
            })
        }
        None => {
            let door_spellings = socket_spellings(door)?;
            socket_spellings(upstream)?
                .iter()
                .any(|spelling| door_spellings.contains(spelling))
        }
    };
    if !reaches_door {
        return Ok(());
    }
    anyhow::bail!(
        "the upstream agent socket {} — {} — is this daemon's own host agent door \
         ({}). proxd would forward its own requests through the door under the \
         owner's capabilities. Point ssh_agent_socket at the operator's own agent, \
         or unset it on a seat whose keys are another seat's.",
        upstream.display(),
        source.describe(),
        door.display()
    );
}

/// The spellings a socket path is known by: lexical, then with the parent
/// canonicalized and each final-component symlink followed (a bounded chain).
fn socket_spellings(path: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut spellings = vec![lexical_absolute(path)?];
    // Keep the filesystem walk distinct from the lexical comparison: in
    // `link/../agent.sock`, `..` applies AFTER following `link`. Folding it
    // first can miss this door even when every parent already exists.
    let mut current = path.to_path_buf();
    for _ in 0..8 {
        if let (Some(parent), Some(name)) = (current.parent(), current.file_name())
            && let Ok(parent) = std::fs::canonicalize(parent)
        {
            let canonical = parent.join(name);
            if !spellings.contains(&canonical) {
                spellings.push(canonical.clone());
            }
            current = canonical;
        }
        let Ok(target) = std::fs::read_link(&current) else {
            break;
        };
        let target = match current.parent() {
            Some(parent) if target.is_relative() => parent.join(target),
            _ => target,
        };
        spellings.push(lexical_absolute(&target)?);
        current = target;
    }
    Ok(spellings)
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
    /// No socket, although the daemon inherited an `SSH_AUTH_SOCK`: this seat
    /// runs a host agent door, and on such a seat only a CONFIGURED socket
    /// is an upstream (see [`resolve_agent_socket`]).
    InheritedIgnored,
    /// No socket, although the daemon inherited an `SSH_AUTH_SOCK`: on Windows
    /// the upstream is a named pipe, and the inherited value is not one — Git
    /// for Windows' `ssh-agent` exports an MSYS path (`/tmp/ssh-…/agent.N`)
    /// no Windows process can dial (gortyn/8.1). A pipe-prefixed value whose
    /// name Win32's open would rewrite lands here too (gortyn/phase-8 review
    /// W2): it is not the pipe it spells.
    InheritedNotAPipe,
}

impl AgentSocketSource {
    /// The startup line's `source` field, verbatim.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Explicit => "configured (--ssh-agent-socket / PROXENOS_SSH_AGENT_SOCKET)",
            Self::File => "configured (config.toml)",
            Self::SshAuthSock => "from SSH_AUTH_SOCK",
            Self::Unset => "unset (door unavailable)",
            Self::InheritedIgnored => {
                "unset: the inherited SSH_AUTH_SOCK is ignored on a seat with a host \
                 agent door (set ssh_agent_socket to give this seat an upstream)"
            }
            Self::InheritedNotAPipe => {
                "unset: the inherited SSH_AUTH_SOCK is not a named-pipe path, which a \
                 Windows daemon cannot dial (set ssh_agent_socket to \
                 \\\\.\\pipe\\openssh-ssh-agent to give this seat an upstream)"
            }
        }
    }
}

/// Which leg produced `ssh_agent_forward_seat` (gortyn/4.4, P4-48).
///
/// The flag and its `PROXENOS_SSH_AGENT_FORWARD_SEAT` env leg are ONE variant,
/// exactly as [`AgentSocketSource::Explicit`] is: clap layers them into the
/// same value and nothing downstream separates them. There is no `Unset`
/// variant — an unset key is `None` on the [`ForwardSeat`] option itself,
/// which is also what drives the leftover-socket removal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardSeatSource {
    /// `--ssh-agent-forward-seat` or `PROXENOS_SSH_AGENT_FORWARD_SEAT`.
    Explicit,
    /// `ssh_agent_forward_seat` in `<state_dir>/config.toml`.
    File,
}

impl ForwardSeatSource {
    /// The startup line's `source` field and every refusal's, verbatim.
    ///
    /// BOTH surfaces are named in the explicit arm on purpose: the host door
    /// can be turned on by any process running as this uid through the
    /// environment (the 4.4 review's finding 26), so an operator reading a
    /// refusal must be pointed at their environment and not only at the flag
    /// they did not pass.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Explicit => {
                "configured (--ssh-agent-forward-seat / PROXENOS_SSH_AGENT_FORWARD_SEAT)"
            }
            Self::File => "configured (config.toml)",
        }
    }
}

/// The resolved host-door target: the seat and where it came from, carried in
/// ONE value so the two cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardSeat {
    /// The canonical device uuid, exactly as the operator wrote it. NEVER
    /// canonicalized here — a non-canonical spelling is refused (P4-33b).
    pub device_uuid: String,
    /// Which launch-default surface set it.
    pub source: ForwardSeatSource,
}

/// The longest `sockaddr_un.sun_path` this platform accepts, NUL included —
/// a bind refuses AT this length, so the usable maximum is one less.
///
/// MEASURED on both platforms 2026-09-19 (macOS 104, Linux 108; `tokio` and
/// `std` refuse at the identical length, so mio reserves no extra byte) and
/// PINNED by `the_sun_path_limit_is_what_the_platform_actually_enforces`,
/// which BINDS at the boundary rather than trusting this number.
#[cfg_attr(windows, allow(dead_code))]
pub const SUN_PATH_LEN: usize = if cfg!(target_os = "linux") { 108 } else { 104 };

/// The launch defaults after layering flag ▸ env ▸ file ▸ default.
#[derive(Debug)]
pub struct ResolvedLaunchDefaults {
    pub http_listen: Option<String>,
    /// Whether the host listener asks for its key (`future/0179`).
    pub http_listen_require_key: bool,
    pub ssh_agent_socket: Option<PathBuf>,
    /// Provenance of `ssh_agent_socket`; `Unset` iff the path is `None`.
    #[cfg_attr(windows, allow(dead_code))]
    pub ssh_agent_socket_source: AgentSocketSource,
    /// The host-door target and its provenance (gortyn/4.4, P4-48), or `None`
    /// when no surface set it. The door exists on both platforms since
    /// gortyn/8.3 (a socket on Unix, the daemon pipe's `-agent` twin on
    /// Windows), and its refusals run on EVERY platform, so nothing here is
    /// dead code anywhere and no silencer is needed.
    pub ssh_agent_forward_seat: Option<ForwardSeat>,
    pub pool_probe_interval_secs: u64,
    pub route_policy: String,
    pub log_level: String,
    pub backend: BackendChoice,
    /// The `firecracker` binary path from the config file (byzantion/8.1).
    /// The env leg (`PROXENOS_FIRECRACKER_BINARY`), the beside-the-executable
    /// leg and the PATH default are applied at the daemon's Linux wiring
    /// ([`resolve_firecracker_binary`]), not here — this carries only the
    /// file value through (no flag participates). Read only in the Linux
    /// sandbox wiring; inert (but still parsed + validated) on other targets.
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
    /// File-only: the `[approval]` table, passed through verbatim and resolved
    /// by `crate::approval::Settings::resolve`.
    pub approval: Option<ApprovalFileConfig>,
    /// File-only: `[sandbox] allow_container`, absent ⇒ `false`. Read only in
    /// the Linux sandbox wiring; inert (but still parsed) on other targets.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub allow_container: bool,
}

/// Unset seat ⇒ remove any door socket an earlier run left behind
/// (gortyn/4.4, P4-48).
///
/// `door_path` is the sibling of the IPC socket this daemon has ALREADY bound
/// (`proxenos_ipc::agent_door_socket_path` over the listener's actual path),
/// and the call comes after that bind on purpose: a daemon that fails before
/// owning the runtime directory's name never touches a neighbour's door. What
/// the bind proves is that this daemon now owns the name — NOT that a previous
/// holder is dead (`Listener::bind` replaces a stale socket without a liveness
/// check, `docs/future/0020`); the door follows the IPC listener under the
/// same one-daemon-per-runtime-directory model, and no lock covers the path.
///
/// It NEVER fails startup: the whole point is that an unset key means no door,
/// and a stale socket is the shape that makes a dangling `IdentityAgent` line
/// hide the operator's own keys (the 4.4 review's probe-2 hazard).
///
/// A regular file or a directory at the path is left ALONE with a WARN —
/// something other than this daemon put it there, and silently deleting an
/// operator's file is not this function's authority. Classification is by
/// `symlink_metadata`, so a symlink is judged as the symlink it is.
#[cfg(unix)]
pub fn clear_leftover_door_socket(path: &Path) {
    use std::os::unix::fs::FileTypeExt as _;

    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        // The ordinary case, and `clear_cached_voucher`'s shape: nothing to do.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                error = %e,
                "could not inspect a possible leftover agent-door socket — leaving it"
            );
            return;
        }
    };
    if !meta.file_type().is_socket() {
        tracing::warn!(
            path = %path.display(),
            "the agent-door path exists but is not a socket — leaving it alone; \
             remove it by hand if the door should be able to bind there"
        );
        return;
    }
    match std::fs::remove_file(path) {
        // WARN, and naming the OTHER half: this is the moment an
        // `IdentityAgent` line written by `proxenos-ssh enable --identity-agent`
        // starts pointing at nothing, and ssh does not fall back to the
        // operator's own agent. The daemon never reads `~/.ssh`; it can still
        // say where to look.
        Ok(()) => tracing::warn!(
            path = %path.display(),
            "removed a leftover host agent door socket (ssh_agent_forward_seat is unset). If \
             `proxenos-ssh enable --identity-agent` was run on this seat, \
             ~/.ssh/config.d/proxenos still points ssh at this path for `*.mesh` hosts and \
             your own agent's keys are hidden from them: run `proxenos-ssh enable --force` \
             (without the flag) to remove the line"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(
            path = %path.display(),
            error = %e,
            "could not remove a leftover agent-door socket — leaving it"
        ),
    }
}

/// The upstream agent socket and its source, in ONE chain so the two cannot
/// drift: explicit ▸ config.toml ▸ the inherited `SSH_AUTH_SOCK` ▸ none.
///
/// On a seat that runs a host agent door (`door_seat`) the inherited leg is
/// never consulted. That seat's door is an agent socket too, and the operator's
/// own clients are the likely reason its path is in the environment proxd
/// was launched from — so an inherited value there is exactly the one that
/// would make proxd forward its own requests through its own door under the
/// owner's capabilities. Excluding the source removes that loop by
/// construction, where comparing paths could only detect the spellings it
/// knows. A CONFIGURED socket is a deliberate choice; it is still checked
/// against the door ([`refuse_upstream_if_door`]), and the door refuses this
/// process at accept whatever the source.
///
/// On Windows (gortyn/8.1) an inherited value that is not a named-pipe path —
/// or names one Win32's open would rewrite, the shape check's second refusal
/// (gortyn/phase-8 review W2) — is ignored the same way, and for the same reason the door seat's is: it is
/// the environment's, not the operator's choice — Git for Windows' bash
/// exports an MSYS socket path no Windows process can dial — so it never
/// becomes an upstream, and never refuses startup the way a CONFIGURED
/// non-pipe value does ([`refuse_agent_socket_if_unusable`]).
///
/// Pure over its inputs (the environment is read by the caller; `on_windows`
/// is passed in), so the table runs every combination on every lane without
/// touching the process environment.
pub fn resolve_agent_socket(
    explicit: Option<PathBuf>,
    file: Option<PathBuf>,
    inherited: Option<std::ffi::OsString>,
    door_seat: bool,
    on_windows: bool,
) -> (Option<PathBuf>, AgentSocketSource) {
    if let Some(path) = explicit {
        (Some(path), AgentSocketSource::Explicit)
    } else if let Some(path) = file {
        (Some(path), AgentSocketSource::File)
    } else if let Some(path) = inherited {
        if door_seat {
            (None, AgentSocketSource::InheritedIgnored)
        } else if on_windows
            && proxenos_ipc::local_pipe_name_opened_as_written(Path::new(&path)).is_none()
        {
            (None, AgentSocketSource::InheritedNotAPipe)
        } else {
            (Some(PathBuf::from(path)), AgentSocketSource::SshAuthSock)
        }
    } else {
        (None, AgentSocketSource::Unset)
    }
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
    // An `Option` too; without a word anywhere, the key is asked for.
    let http_listen_require_key = args
        .http_listen_require_key
        .or(file.http_listen_require_key)
        .unwrap_or(true);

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

    // One chain yields the seat and its source, so value and provenance cannot
    // drift. `explicitly_set` collapses flag and env deliberately (see
    // `ForwardSeatSource`). Note an EMPTY env value is `Some("")` to clap, not
    // absent, so it arrives here as an explicit seat and is REFUSED by the
    // uuid check below rather than silently falling through to the file.
    let ssh_agent_forward_seat = if explicitly_set(matches, "ssh_agent_forward_seat") {
        args.ssh_agent_forward_seat
            .clone()
            .map(|device_uuid| ForwardSeat {
                device_uuid,
                source: ForwardSeatSource::Explicit,
            })
    } else {
        file.ssh_agent_forward_seat.map(|device_uuid| ForwardSeat {
            device_uuid,
            source: ForwardSeatSource::File,
        })
    };

    let (ssh_agent_socket, ssh_agent_socket_source) = resolve_agent_socket(
        args.ssh_agent_socket.clone(),
        file.ssh_agent_socket,
        std::env::var_os("SSH_AUTH_SOCK"),
        ssh_agent_forward_seat.is_some(),
        cfg!(target_os = "windows"),
    );

    ResolvedLaunchDefaults {
        http_listen,
        http_listen_require_key,
        ssh_agent_socket,
        ssh_agent_socket_source,
        ssh_agent_forward_seat,
        pool_probe_interval_secs,
        route_policy,
        log_level,
        backend,
        firecracker_binary: file.firecracker_binary,
        mesh: file.mesh,
        grants: file.grants,
        approval: file.approval,
        allow_container: file
            .sandbox
            .and_then(|s| s.allow_container)
            .unwrap_or(false),
    }
}

/// The Firecracker VMM the micro-VM tier spawns, in precedence order: env
/// `PROXENOS_FIRECRACKER_BINARY` ▸ config.toml `firecracker_binary` ▸ a
/// `firecracker` beside the running `proxd` ▸ the bare name, which the spawn
/// resolves on `PATH`.
///
/// The beside-the-executable arm is how a bundle-installed seat finds the VMM
/// its bundle ships (ADR 0023 decision 7, as built 2026-10-01): an operator
/// override still wins, and a source build with no sibling falls through to
/// `PATH` as before. The startup probe's version-line check applies to
/// whichever arm wins. `proxenos-doctor`'s `resolve_firecracker_binary` is a
/// lockstep copy (that binary is backend-crate-free); change the two
/// together.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn resolve_firecracker_binary(
    env: Option<std::ffi::OsString>,
    config: Option<&str>,
    beside_exe: Option<PathBuf>,
) -> PathBuf {
    env.map(PathBuf::from)
        .or_else(|| config.map(PathBuf::from))
        .or(beside_exe)
        .unwrap_or_else(|| PathBuf::from("firecracker"))
}

/// A `firecracker` file in the running executable's directory, if one exists.
/// `current_exe` is the resolved path, so for selfhost's `bin/current`
/// (`current -> proxd-<sha> -> builds/<sha>/proxd`) this is `bin/builds/<sha>/`,
/// where selfhost stages the bundle's VMM.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn firecracker_beside_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join("firecracker");
    candidate.is_file().then_some(candidate)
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

    /// A state directory for a `load` test, holding nothing yet.
    struct StateDir {
        _tmp: tempfile::TempDir,
        path: PathBuf,
    }

    impl StateDir {
        fn path(&self) -> &Path {
            &self.path
        }
    }

    /// The temporary directory itself off Windows. On Windows a directory
    /// created in custody inside it (Astra review A8-01): `load` refuses a
    /// `config.toml` that grants anyone but this account and SYSTEM, and a
    /// temporary directory's entries are the profile's (the CI lane's grant
    /// `BUILTIN\Administrators`, review record §Corrections).
    fn state_dir() -> StateDir {
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(not(windows))]
        let path = tmp.path().to_path_buf();
        #[cfg(windows)]
        let path = {
            let path = tmp.path().join("state");
            let account = proxenos_ipc::current_process_user_sid().unwrap();
            proxenos_ipc::create_owner_only_dir(&path, &account).unwrap();
            path
        };
        StateDir { _tmp: tmp, path }
    }

    fn full_file() -> FileConfig {
        FileConfig {
            http_listen: Some("127.0.0.1:9000".into()),
            http_listen_require_key: None,
            ssh_agent_socket: None,
            ssh_agent_forward_seat: None,
            pool_probe_interval_secs: Some(15),
            route_policy: Some("prefer_fastest".into()),
            log_level: Some("debug".into()),
            backend: Some(BackendChoice::Memory),
            firecracker_binary: None,
            mesh: None,
            grants: None,
            approval: None,
            sandbox: None,
        }
    }

    /// The container tier is opt-in (release-readiness T7f): every spelling
    /// short of `allow_container = true` resolves to `false`, and the table
    /// keeps `deny_unknown_fields` — the key name is a compatibility
    /// commitment, so it is pinned from the TOML side.
    #[test]
    fn sandbox_table_resolves_allow_container_and_refuses_unknown_keys() {
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let dir = state_dir();
        let resolved = |body: Option<&str>| {
            let path = dir.path().join("config.toml");
            match body {
                Some(b) => std::fs::write(&path, b).unwrap(),
                None => {
                    let _ = std::fs::remove_file(&path);
                }
            }
            load(dir.path()).map(|f| resolve(&m, &a, f).allow_container)
        };
        for (body, want) in [
            (None, false),
            (Some("log_level = \"info\"\n"), false),
            (Some("[sandbox]\n"), false),
            (Some("[sandbox]\nallow_container = false\n"), false),
            (Some("[sandbox]\nallow_container = true\n"), true),
        ] {
            assert_eq!(resolved(body).unwrap(), want, "{body:?}");
        }
        for body in [
            "[sandbox]\nbogus = 1\n",
            "[sandbox]\nallow_container = \"yes\"\n",
            "allow_container = true\n",
        ] {
            assert!(resolved(Some(body)).is_err(), "{body:?} must fail startup");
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
        let dir = state_dir();
        let cfg = load(dir.path()).unwrap();
        assert!(cfg.http_listen.is_none());
        assert!(cfg.backend.is_none());
    }

    #[test]
    fn load_parses_toml() {
        let dir = state_dir();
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

    /// The key is asked for unless a flag, the variable or the file says
    /// otherwise, in that order.
    #[test]
    fn the_key_is_asked_for_unless_somebody_says_otherwise() {
        for (flag, file, want) in [
            (None, None, true),
            (None, Some(true), true),
            (None, Some(false), false),
            (Some("false"), None, false),
            (Some("false"), Some(true), false),
            (Some("true"), Some(false), true),
        ] {
            let mut line = vec!["proxd"];
            line.extend(flag.iter().flat_map(|v| ["--http-listen-require-key", v]));
            let m = matches_from(&line);
            let body = file.map(|v| format!("http_listen_require_key = {v}\n"));
            let read = body.unwrap_or_default().into_bytes();
            let file_config = parse_read(Path::new("/state/config.toml"), Ok(read)).unwrap();
            let resolved = resolve(&m, &args_from(&m), file_config);
            assert_eq!(resolved.http_listen_require_key, want, "{flag:?} {file:?}");
        }
    }

    /// A parse error names the line by its number and shows no key that stands
    /// in it, whichever setting it was pasted into; and a value of
    /// `http_listen_require_key` that is not a boolean is not repeated at all.
    #[test]
    fn a_parse_error_does_not_show_what_the_file_holds() {
        const KEY: &str = "pxk_0123456789abcdef";
        let after = "http_listen_require_key must be true or false";
        let left_out = "the message is left out, it would show a key";
        for (line, says) in [
            (format!("http_listen_require_key = {KEY}"), ""),
            (format!("http_listen_require_key = '{KEY}"), ""),
            (format!("http_listen_require_key = \"{KEY}\""), after),
            (format!("http_listen_require_key = [\"{KEY}\"]"), after),
            (format!("http_listen_require_key = {{ {KEY} = 1 }}"), after),
            ("http_listen_require_key = \"false\"".into(), after),
            ("http_listen_require_key = 0".into(), after),
            // The name of the setting is in the words, whichever it is.
            ("http_listen = 0".into(), "in `http_listen`"),
            (
                "[mesh]\nssh_target_port = 0".into(),
                "in `mesh.ssh_target_port`",
            ),
            (format!("http_listen_require_key = false {KEY}"), ""),
            (format!("log_level = {KEY}"), ""),
            (KEY.to_string(), ""),
            (format!("pool_probe_interval_secs = \"{KEY}\""), left_out),
            (format!("{KEY} = 1"), left_out),
            // Without a key the message says what is wrong.
            ("pool_probe_interval_secs = \"often\"".into(), "often"),
            ("bogus = 1".into(), "bogus"),
        ] {
            let text = format!("# one\r\nbackend = \"memory\"\n{line}\n");
            let error = parse_read(Path::new("/state/config.toml"), Ok(text.into())).unwrap_err();
            for shown in [format!("{error:#}"), format!("{error:?}")] {
                assert!(!shown.contains("pxk_"), "{line}: {shown}");
                let at = 3 + line.matches('\n').count();
                assert!(shown.contains(&format!("line {at}: ")), "{line}: {shown}");
                assert!(shown.contains(says), "{line}: {shown}");
            }
        }
    }

    #[test]
    fn load_rejects_malformed() {
        let dir = state_dir();
        std::fs::write(dir.path().join("config.toml"), "http_listen = \n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn load_rejects_unknown_key() {
        let dir = state_dir();
        std::fs::write(dir.path().join("config.toml"), "bogus_key = true\n").unwrap();
        assert!(load(dir.path()).is_err());
    }

    /// Test 22 of `future/0102`, commit 6: only a bool is a value of the setting.
    #[test]
    fn mesh_serve_signed_state_takes_true_and_false_only() {
        let dir = state_dir();
        let path = dir.path().join("config.toml");
        for (value, expected) in [("true", Some(true)), ("false", Some(false))] {
            std::fs::write(&path, format!("[mesh]\nserve_signed_state = {value}\n")).unwrap();
            let file = load(dir.path()).unwrap();
            assert_eq!(file.mesh.unwrap().serve_signed_state, expected);
        }
        for value in ["\"maybe\"", "\"false\"", "0"] {
            std::fs::write(&path, format!("[mesh]\nserve_signed_state = {value}\n")).unwrap();
            assert!(load(dir.path()).is_err(), "{value}");
        }
    }

    /// stoa (owed release-readiness t13/104): `[mesh].serve_agent` is renamed
    /// `serve_ssh_agent`, with no alias. The new key parses; a file still
    /// holding the old key refuses to load and the refusal names it, so a seat
    /// left unedited in the cutover sitting stops at startup saying why.
    #[test]
    fn mesh_serve_ssh_agent_parses_and_the_old_serve_agent_key_refuses() {
        let dir = state_dir();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[mesh]\nserve_ssh_agent = true\n").unwrap();
        let file = load(dir.path()).expect("the new key parses");
        assert_eq!(file.mesh.and_then(|m| m.serve_ssh_agent), Some(true));
        std::fs::write(&path, "[mesh]\nserve_agent = true\n").unwrap();
        let err = format!("{:#}", load(dir.path()).expect_err("the old key refuses"));
        assert!(err.contains("`serve_agent`"), "{err}");
    }

    /// The beta ring's seat TEMPLATE parses as a seat's `config.toml`: every
    /// table denies unknown keys, so a typo in it would otherwise be a startup
    /// refusal on a tester's seat. Its coordinator `endpoint_id` is a
    /// placeholder, replaced with agora-beta's at the runbook's B3 ceremony
    /// (`docs/beta/operator-runbook.md`, which checks seats for it). This test
    /// pins that the committed template still carries the placeholder, so a
    /// real id is never committed by accident; it does not check a filled-in
    /// seat config. Under the mesh feature it also pins the template to the
    /// relay template it points at: the coordinator's relay must be one the
    /// seat's voucher attaches to, and must be the relay
    /// `docs/beta/agora-beta.toml` serves.
    #[test]
    fn beta_ring_seat_template_parses() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/beta");
        let dir = state_dir();
        std::fs::write(
            dir.path().join("config.toml"),
            std::fs::read(docs.join("seat-config.toml")).unwrap(),
        )
        .unwrap();
        let mesh = load(dir.path())
            .unwrap()
            .mesh
            .expect("[mesh] tables present");
        let ent = mesh.entitlement.expect("[mesh.entitlement]");
        assert_eq!(
            ent.url.as_deref(),
            Some("https://entitlement.beta.proxenos.systems")
        );
        let suffixes = ent.managed_suffixes.expect("managed_suffixes set");
        assert_eq!(suffixes, vec!["relay.beta.proxenos.systems".to_string()]);
        let coords = mesh.coordinators.expect("[[mesh.coordinators]]");
        assert_eq!(coords.len(), 1, "agora-beta is the one coordinator");
        assert_eq!(
            coords[0].endpoint_id,
            "0".repeat(64),
            "the committed template carries the placeholder, never a real endpoint id"
        );
        let relay_url = coords[0].relay_url.as_deref().expect("relay_url");

        #[cfg(feature = "mesh")]
        {
            assert!(
                proxenos_mesh::relay_url_is_managed(relay_url, &suffixes),
                "the voucher must attach to the coordinator's relay"
            );
            let agora: toml::Value =
                toml::from_str(&std::fs::read_to_string(docs.join("agora-beta.toml")).unwrap())
                    .unwrap();
            let domain = agora["relay"]["tls"]["domain"].as_str().unwrap();
            let host = url::Url::parse(relay_url).unwrap();
            assert_eq!(
                host.host_str(),
                Some(domain),
                "the seat's coordinator relay is the beta relay template's domain"
            );
        }
        #[cfg(not(feature = "mesh"))]
        let _ = relay_url;
    }

    /// Astra review A8-01: `load`'s judgment of the read, on every lane. Only
    /// a file the read did not find is absent (the defaults); a custody
    /// refusal refuses startup naming the file and the rule, and so does
    /// every other failure, as before.
    #[test]
    fn load_takes_only_a_file_not_found_as_absent_table() {
        use std::io::{Error, ErrorKind};
        let path = Path::new("/state/config.toml");
        let refusal = || {
            Error::from(proxenos_ipc::CustodyRefusal {
                path: path.to_path_buf(),
                found: "its DACL grants Everyone (S-1-1-0)".to_string(),
                account: "S-1-5-21-1-2-3-1000".to_string(),
            })
        };
        // (case, the read, Ok(log_level) or the Err text's fragments)
        type Row = (
            &'static str,
            std::io::Result<Vec<u8>>,
            Result<Option<&'static str>, &'static [&'static str]>,
        );
        let rows: Vec<Row> = vec![
            (
                "a file in custody",
                Ok(b"log_level = \"debug\"\n".to_vec()),
                Ok(Some("debug")),
            ),
            ("absent", Err(Error::from(ErrorKind::NotFound)), Ok(None)),
            (
                "refused custody",
                Err(refusal()),
                Err(&[
                    "read daemon config at /state/config.toml",
                    "/state/config.toml is not in this daemon's custody",
                    "its DACL grants Everyone (S-1-1-0)",
                    "grant exactly that account and SYSTEM",
                ]),
            ),
            (
                "denied by the OS",
                Err(Error::from(ErrorKind::PermissionDenied)),
                Err(&["read daemon config at /state/config.toml"]),
            ),
            (
                "another failure",
                Err(Error::other("the disk went away")),
                Err(&[
                    "read daemon config at /state/config.toml",
                    "the disk went away",
                ]),
            ),
            (
                "not UTF-8",
                Ok(vec![0xff, 0xfe]),
                Err(&["read daemon config at /state/config.toml: not UTF-8"]),
            ),
            (
                "malformed",
                Ok(b"http_listen = \n".to_vec()),
                Err(&["parse daemon config at /state/config.toml"]),
            ),
        ];
        for (case, read, expected) in rows {
            match (parse_read(path, read), expected) {
                (Ok(cfg), Ok(log_level)) => {
                    assert_eq!(cfg.log_level.as_deref(), log_level, "{case}")
                }
                (Err(e), Err(fragments)) => {
                    let text = format!("{e:#}");
                    for fragment in fragments {
                        assert!(text.contains(fragment), "{case}: {fragment}: {text}");
                    }
                }
                (got, _) => panic!("{case}: {:?}", got.map(|c| c.log_level)),
            }
        }
    }

    /// Astra review A8-01, the call site, on every lane: `load` reads the file
    /// through the custody-checked reader (`std::fs::read` off Windows, the
    /// handle check on it) and hands the result to the judgment above; it
    /// opens nothing itself.
    #[test]
    fn load_reads_through_the_custody_checked_reader() {
        let code: String = include_str!("config.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let anchor = concat!(
            "pub fn load",
            "(state_dir: &Path) -> anyhow::Result<FileConfig> {"
        );
        let body = code
            .split_once(anchor)
            .unwrap_or_else(|| panic!("config.rs no longer contains `{anchor}`"))
            .1
            .split_once("\n}\n")
            .expect("`load` is unclosed")
            .0;
        assert!(
            body.contains(concat!(
                "parse_read(&path, proxenos_ipc::",
                "read_trusted_file(&path))"
            )),
            "{body}"
        );
        for opened in ["fs::read", "File::open", "read_to_string"] {
            assert!(
                !body.contains(opened),
                "`load` opens nothing itself: {body}"
            );
        }
    }

    /// Astra review A8-01, the Windows glue: a `config.toml` granting another
    /// principal refuses startup BEFORE it is parsed — the file holds no TOML,
    /// so a parse would have named it a parse failure — naming the file and
    /// the entry. In custody, the same bytes reach the parser.
    #[cfg(windows)]
    #[test]
    fn a_config_granting_another_principal_is_refused_before_it_is_parsed() {
        let dir = state_dir();
        let file = dir.path().join("config.toml");
        std::fs::write(&file, "this is [not toml\n").unwrap();
        let parsed = format!("{:#}", load(dir.path()).unwrap_err());
        assert!(
            parsed.contains("parse daemon config"),
            "INSTRUMENT: in custody, the file reaches the parser: {parsed}"
        );
        let status = std::process::Command::new("icacls")
            .arg(&file)
            .args(["/grant", "*S-1-1-0:(R)"])
            .stdout(std::process::Stdio::null())
            .status()
            .expect("INSTRUMENT: icacls runs");
        assert!(status.success(), "INSTRUMENT: icacls /grant");
        let refused = format!("{:#}", load(dir.path()).unwrap_err());
        assert!(
            refused.contains("is not in this daemon's custody")
                && refused.contains("(S-1-1-0)")
                && refused.contains(&file.display().to_string()),
            "{refused}"
        );
        assert!(!refused.contains("parse daemon config"), "{refused}");
    }

    // byzantion/1.3: the `[mesh]` table. These run in the DEFAULT gate — the
    // types are compiled unconditionally (pure serde), only the supervisor
    // wiring is feature-gated.

    #[test]
    fn mesh_absent_means_mesh_off() {
        let dir = state_dir();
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
        let dir = state_dir();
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
        let dir = state_dir();
        std::fs::write(dir.path().join("config.toml"), "[grants]\n").unwrap();
        let g = load(dir.path()).unwrap().grants.expect("table present");
        assert!(g.enforce.is_none(), "absent = off, applied at resolution");
        assert!(g.max_set_staleness_secs.is_none());
        assert!(g.set_path.is_none());
    }

    #[test]
    fn mesh_table_presence_is_enablement_even_when_empty() {
        let dir = state_dir();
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
            mesh.serve_ssh_agent.is_none(),
            "absent = OFF, applied at wiring (gortyn/4.2)"
        );
        assert!(
            mesh.serve_signed_state.is_none(),
            "absent = ON, applied at wiring (future/0102)"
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
        let dir = state_dir();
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

        let dir = state_dir();
        std::fs::write(
            dir.path().join("config.toml"),
            "[mesh]\n[mesh.entitlement]\nbogus = 1\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err(), "a typo'd key fails startup");
    }

    #[test]
    fn mesh_full_table_parses() {
        let dir = state_dir();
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
             serve_ssh_agent = true\n\
             serve_signed_state = false\n\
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
             direct_hints = [\"192.0.2.10:52400\"]\n\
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
        assert_eq!(mesh.serve_ssh_agent, Some(true));
        assert_eq!(mesh.serve_signed_state, Some(false));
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
            Some(&["192.0.2.10:52400".to_string()][..])
        );
        assert!(peers[1].relay_url.is_none());
    }

    #[test]
    fn mesh_rejects_unknown_keys_in_table_and_peer_entries() {
        let dir = state_dir();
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

    /// **gortyn/4.2 P4-28, retargeted by gortyn/8.2 (P8-12).** The one
    /// refusal, on BOTH platforms, on EVERY lane: the platform is passed in,
    /// so the Windows row runs on macOS and Linux too. Until 8.2 this pin was
    /// `serve_agent_refuses_startup_without_an_upstream_and_on_windows` and
    /// expected Windows refused even with an upstream; the table flip
    /// (gortyn/phase-8 decision 6) makes an upstream sufficient everywhere.
    #[test]
    fn serve_agent_refuses_startup_without_an_upstream_on_both_platforms() {
        let with_agent = |serve_ssh_agent: Option<bool>| {
            Some(MeshFileConfig {
                serve_ssh_agent,
                ..empty_mesh()
            })
        };

        for on_windows in [false, true] {
            // Each platform's own upstream shape: the value does not matter
            // to this function, but the rows read as the seats they model.
            let socket = std::path::PathBuf::from(if on_windows {
                WINDOWS_AGENT_PIPE
            } else {
                "/tmp/agent.sock"
            });

            // Absent and false are both OFF, with or without an upstream.
            for serve in [None, Some(false)] {
                refuse_serve_ssh_agent_if_unsatisfiable(&with_agent(serve), None, on_windows)
                    .unwrap_or_else(|e| {
                        panic!("absent or false asks for nothing ({on_windows}): {e}")
                    });
            }
            // No table at all is the same.
            refuse_serve_ssh_agent_if_unsatisfiable(&None, None, on_windows)
                .unwrap_or_else(|e| panic!("no [mesh] table ({on_windows}): {e}"));

            // Set, with an upstream: serves, on Windows as on Unix.
            refuse_serve_ssh_agent_if_unsatisfiable(
                &with_agent(Some(true)),
                Some(&socket),
                on_windows,
            )
            .unwrap_or_else(|e| {
                panic!("an upstream is exactly what serves (on_windows = {on_windows}): {e}")
            });

            // Set with no upstream: refused, naming BOTH keys so an operator
            // can tell which one to change.
            let err =
                refuse_serve_ssh_agent_if_unsatisfiable(&with_agent(Some(true)), None, on_windows)
                    .expect_err("no upstream must refuse startup");
            let text = format!("{err}");
            assert!(text.contains("serve_ssh_agent"), "{text}");
            assert!(text.contains("ssh_agent_socket"), "{text}");
            // gortyn/8.1 (P8-11): the remedy names the Windows pipe too.
            assert!(text.contains(WINDOWS_AGENT_PIPE), "{text}");
        }
    }

    /// W3 (gortyn/phase-8 review): `serve_ssh_agent` on a network logon refuses,
    /// naming the cause and the remedy; so does a token read that failed; an
    /// interactive logon serves; and with `serve_ssh_agent` off the token is never
    /// read (a seat that serves nothing, saga's S4U runner, asks nothing).
    #[test]
    fn serve_agent_refuses_startup_on_a_network_logon_table() {
        let with_agent = |serve_ssh_agent: Option<bool>| {
            Some(MeshFileConfig {
                serve_ssh_agent,
                ..empty_mesh()
            })
        };
        for mesh in [None, with_agent(None), with_agent(Some(false))] {
            refuse_serve_ssh_agent_on_network_logon(&mesh, || -> std::io::Result<bool> {
                panic!("the token is read only when serve_ssh_agent is set")
            })
            .unwrap_or_else(|e| panic!("off asks for nothing: {e}"));
        }
        let on = with_agent(Some(true));
        refuse_serve_ssh_agent_on_network_logon(&on, || Ok(false))
            .unwrap_or_else(|e| panic!("an interactive logon serves: {e}"));
        let text = refuse_serve_ssh_agent_on_network_logon(&on, || Ok(true))
            .expect_err("a network logon must refuse")
            .to_string();
        for named in [
            "serve_ssh_agent",
            "network logon",
            "S-1-5-2",
            "interactive logon",
        ] {
            assert!(text.contains(named), "{named}: {text}");
        }
        let text = refuse_serve_ssh_agent_on_network_logon(&on, || {
            Err(std::io::Error::other("the token read failed"))
        })
        .expect_err("an unreadable token must refuse")
        .to_string();
        assert!(text.contains("the token read failed"), "{text}");
    }

    /// W3's call site: `main` runs the refusal on Windows, with the NETWORK
    /// group's read, before the store opens (so a refused seat orphans
    /// nothing and binds nothing).
    #[test]
    fn main_refuses_serve_agent_on_a_network_logon_before_the_store_opens() {
        let main = crate::main_rs_code();
        let store = main
            .find("Store::open_prepared(")
            .expect("main opens the store");
        let calls: Vec<usize> = main
            .match_indices("config::refuse_serve_ssh_agent_on_network_logon(")
            .map(|(at, _)| at)
            .collect();
        assert_eq!(calls.len(), 1, "main calls the network-logon refusal once");
        assert!(calls[0] < store, "the refusal runs before the store opens");
        let before = &main[..calls[0]];
        assert!(
            before.trim_end().ends_with("#[cfg(windows)]"),
            "the call is the Windows arm's"
        );
        let call = &main[calls[0]..];
        let call = &call[..call.find(")?;").expect("the call ends")];
        assert!(
            call.contains(
                "proxenos_ipc::current_token_has_enabled_group(proxenos_ipc::NETWORK_LOGON_SID)"
            ),
            "the read is the NETWORK group's: {call}"
        );
    }

    /// A `[mesh]` table with every key absent.
    fn empty_mesh() -> MeshFileConfig {
        toml::from_str("").expect("an empty mesh table parses")
    }

    #[test]
    fn mesh_rejects_a_zero_ssh_target_port_at_config_load() {
        let dir = state_dir();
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
        let dir = state_dir();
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
                serve_ssh_agent: None,
                serve_signed_state: None,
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

    /// **gortyn/4.4 P4-48.** The launch-default chain, the two `describe()`
    /// texts, and the one case clap makes surprising: an EMPTY value.
    ///
    /// MEASURED 2026-09-19, clap 4.6.1: `PROXENOS_SSH_AGENT_FORWARD_SEAT=""`
    /// yields `Some("")` with `ValueSource::EnvVariable`, NOT an absent arg —
    /// so it does not fall through to the file, and the uuid refusal is what
    /// catches it. (The existing `ssh_agent_socket` is a `PathBuf`, which clap
    /// rejects at parse time instead; a `String` key gets no such help.) The
    /// env leg is simulated by setting the field rather than the process
    /// environment, the `agent_socket_…` mould, so the test owns its inputs.
    #[test]
    fn forward_seat_flag_and_environment_override_the_file() {
        const FLAG_SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        const FILE_SEAT: &str = "00000000-0000-4000-8000-000000005ea7";

        let m = matches_from(&["proxd", "--ssh-agent-forward-seat", FLAG_SEAT]);
        let mut a = args_from(&m);
        let file = || FileConfig {
            ssh_agent_forward_seat: Some(FILE_SEAT.to_string()),
            ..FileConfig::default()
        };

        let flag = resolve(&m, &a, file()).ssh_agent_forward_seat.unwrap();
        assert_eq!(flag.device_uuid, FLAG_SEAT);
        assert_eq!(flag.source, ForwardSeatSource::Explicit);

        a.ssh_agent_forward_seat = Some("11111111-1111-4111-8111-111111111111".into());
        let env = resolve(&m, &a, file()).ssh_agent_forward_seat.unwrap();
        assert_eq!(Some(env.device_uuid), a.ssh_agent_forward_seat);
        assert_eq!(env.source, ForwardSeatSource::Explicit);

        // An EMPTY explicit value stays explicit — it must NOT fall through to
        // the file's seat — and is refused downstream rather than accepted.
        a.ssh_agent_forward_seat = Some(String::new());
        let empty = resolve(&m, &a, file()).ssh_agent_forward_seat.unwrap();
        assert_eq!(
            empty.device_uuid, "",
            "an empty explicit value must not silently become the file's seat"
        );
        assert_eq!(empty.source, ForwardSeatSource::Explicit);
        let err = refuse_forward_seat_if_unsatisfiable(Some(&empty), true)
            .expect_err("an empty seat must refuse startup");
        let text = format!("{err}");
        assert!(text.contains("canonical device uuid"), "{text}");
        assert!(
            text.contains("PROXENOS_SSH_AGENT_FORWARD_SEAT"),
            "the refusal must name the environment surface: {text}"
        );

        // Unset on every explicit surface: the file supplies it.
        let m = matches_from(&["proxd"]);
        let a = args_from(&m);
        let from_file = resolve(&m, &a, file()).ssh_agent_forward_seat.unwrap();
        assert_eq!(from_file.device_uuid, FILE_SEAT);
        assert_eq!(from_file.source, ForwardSeatSource::File);

        // Unset everywhere: no door, which is what drives the leftover unlink.
        assert!(
            resolve(&m, &a, FileConfig::default())
                .ssh_agent_forward_seat
                .is_none()
        );

        // The startup line and every refusal print `describe()` verbatim.
        assert_eq!(
            ForwardSeatSource::Explicit.describe(),
            "configured (--ssh-agent-forward-seat / PROXENOS_SSH_AGENT_FORWARD_SEAT)"
        );
        assert_eq!(
            ForwardSeatSource::File.describe(),
            "configured (config.toml)"
        );
    }

    /// The key is TOP-LEVEL. Written under `[mesh]` — the table a reader might
    /// assume owns it, since the door needs the mesh — `deny_unknown_fields`
    /// refuses startup rather than ignoring it.
    #[test]
    fn a_forward_seat_written_under_a_table_header_refuses_startup() {
        const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        let dir = state_dir();

        std::fs::write(
            dir.path().join("config.toml"),
            format!("ssh_agent_forward_seat = \"{SEAT}\"\n"),
        )
        .unwrap();
        let ok = load(dir.path()).expect("the key parses at the top level");
        assert_eq!(ok.ssh_agent_forward_seat.as_deref(), Some(SEAT));

        std::fs::write(
            dir.path().join("config.toml"),
            format!("[mesh]\nssh_agent_forward_seat = \"{SEAT}\"\n"),
        )
        .unwrap();
        assert!(
            load(dir.path()).is_err(),
            "the key under [mesh] must refuse, not be ignored"
        );

        std::fs::write(
            dir.path().join("config.toml"),
            format!("[grants]\nssh_agent_forward_seat = \"{SEAT}\"\n"),
        )
        .unwrap();
        assert!(
            load(dir.path()).is_err(),
            "the key under [grants] must refuse, not be ignored"
        );
    }

    /// The LATE refusal (P4-48): the seat must not be this one. Judged after
    /// `MeshSupervisor::start`, because that is when the seat's own uuid
    /// exists at all.
    #[test]
    fn forward_seat_refuses_startup_when_it_names_the_local_seat() {
        const ME: &str = "00000000-0000-4000-8000-000000005ea7";
        const OTHER: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        let seat = |uuid: &str, source| ForwardSeat {
            device_uuid: uuid.to_string(),
            source,
        };

        // (what the local seat resolves to, the configured seat, refuses)
        for (local, configured, refuses, why) in [
            (Some(ME), OTHER, false, "the ordinary case: another seat"),
            (Some(ME), ME, true, "naming this seat refuses"),
            (
                None,
                ME,
                false,
                "an UNRESOLVABLE seat starts the door: the read is live, a later \
                 snapshot install can change it, and the driver's own per-request \
                 self_dial refusal covers the rest of the daemon's life",
            ),
            (
                Some(OTHER),
                ME,
                false,
                "a different local seat is not a match",
            ),
        ] {
            let result =
                refuse_forward_seat_if_local(&seat(configured, ForwardSeatSource::File), local);
            assert_eq!(result.is_err(), refuses, "{why}");
        }

        // The refusal names the seat AND the surface that set it, so an
        // operator who never typed the flag learns their ENVIRONMENT did.
        for source in [ForwardSeatSource::Explicit, ForwardSeatSource::File] {
            let text = format!(
                "{}",
                refuse_forward_seat_if_local(&seat(ME, source), Some(ME))
                    .expect_err("naming this seat refuses")
            );
            assert!(text.contains(ME), "the refusal names the seat: {text}");
            assert!(
                text.contains(source.describe()),
                "the refusal names the surface: {text}"
            );
        }
    }

    /// **gortyn/4.4 P4-48; gortyn/8.3 P8-19.** Both refusals on both
    /// platforms on EVERY lane, and — the point of the ordering — no arm
    /// blames the wrong cause: adding a `[mesh]` table would not save a
    /// misspelled seat. The Windows arm (a refusal of the key outright) went at
    /// 8.3 as a table flip: Windows now ACCEPTS the one serving configuration
    /// here, so restoring that arm turns this test red on the Windows lane.
    #[test]
    fn forward_seat_refuses_startup_when_unsatisfiable() {
        let seat = |uuid: &str| ForwardSeat {
            device_uuid: uuid.to_string(),
            source: ForwardSeatSource::File,
        };
        let good = seat("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b");

        // Unset asks for nothing, anywhere.
        for mesh_present in [false, true] {
            refuse_forward_seat_if_unsatisfiable(None, mesh_present)
                .expect("no seat asks for nothing");
        }

        // The one configuration that opens a door — on every platform since
        // gortyn/8.3 (P8-19): the Windows arm that refused here is gone, and
        // the Windows lane runs this row, so an arm that came back turns it red.
        refuse_forward_seat_if_unsatisfiable(Some(&good), true)
            .expect("a canonical seat and a mesh is exactly what serves, Unix or Windows");

        // A non-canonical spelling is refused, never rewritten (P4-33b), and
        // it outranks the missing table: a typo is a typo either way.
        for bad in [
            "odin-dev",
            "",
            "6F2A1C3E-9B4D-4E8F-8A1B-2C3D4E5F6A7B",
            "6f2a1c3e9b4d4e8f8a1b2c3d4e5f6a7b",
            "{6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b}",
            " 6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b",
        ] {
            for mesh_present in [false, true] {
                let text = format!(
                    "{}",
                    refuse_forward_seat_if_unsatisfiable(Some(&seat(bad)), mesh_present)
                        .expect_err("a non-canonical seat must refuse startup")
                );
                assert!(
                    text.contains("canonical device uuid"),
                    "{bad:?} (mesh={mesh_present}): {text}"
                );
                assert!(
                    !text.contains("Add the [mesh] table"),
                    "a typo must not be blamed on the table: {text}"
                );
            }
        }

        // Only a CANONICAL seat reaches the `[mesh]` refusal.
        let err = refuse_forward_seat_if_unsatisfiable(Some(&good), false)
            .expect_err("no [mesh] table must refuse startup");
        let text = format!("{err}");
        assert!(text.contains("[mesh]"), "{text}");
        assert!(!text.contains("canonical device uuid"), "{text}");
        assert!(
            !text.contains("Windows"),
            "no refusal blames the platform any more: {text}"
        );

        // Every refusal names the surface that set the key — an operator who
        // never typed the flag has to learn their environment did it.
        for source in [ForwardSeatSource::Explicit, ForwardSeatSource::File] {
            let s = ForwardSeat {
                device_uuid: "odin-dev".into(),
                source,
            };
            let text = format!(
                "{}",
                refuse_forward_seat_if_unsatisfiable(Some(&s), true).expect_err("refused")
            );
            assert!(text.contains(source.describe()), "{text}");
        }

        // The echoed value is bounded: it is operator-supplied and reaches a
        // startup line.
        let long = "z".repeat(4096);
        let text = format!(
            "{}",
            refuse_forward_seat_if_unsatisfiable(Some(&seat(&long)), true).expect_err("refused")
        );
        assert!(text.len() < 700, "the refusal echoed {} bytes", text.len());
    }

    /// Each refusal is one sentence an operator reads at startup. The literals
    /// span source lines, and a join that loses its `\` leaves a run of
    /// indentation mid-sentence — found live on mjolnir at gortyn/4.5.
    #[test]
    fn forward_seat_refusals_carry_no_indentation_runs() {
        let seat = |uuid: &str, source| ForwardSeat {
            device_uuid: uuid.to_string(),
            source,
        };
        let good = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        for source in [ForwardSeatSource::Explicit, ForwardSeatSource::File] {
            for (arm, s, mesh_present) in [
                ("non-canonical", seat("odin-dev", source), true),
                ("no mesh", seat(good, source), false),
            ] {
                let text = format!(
                    "{}",
                    refuse_forward_seat_if_unsatisfiable(Some(&s), mesh_present)
                        .expect_err("refused")
                );
                assert!(!text.contains("  "), "{arm}: {text:?}");
            }
        }
    }

    /// Only runtime-at-or-under-state refuses. In particular, a string prefix
    /// is insufficient, and putting state below runtime does not expose the door.
    /// Native absolute paths keep this pure table meaningful on Windows too.
    #[test]
    fn a_configured_door_refuses_runtime_at_or_under_state_table() {
        let root = std::env::current_dir().unwrap().join("door-placement-test");
        for (case, state, runtime, refuses) in [
            ("equal", "state", "state", true),
            ("under", "state", "state/runtime", true),
            ("above", "runtime/state", "runtime", false),
            ("disjoint", "state", "runtime", false),
            ("component boundary", "state", "state2", false),
            ("runtime dot-dot", "state", "other/../state", true),
            ("state dot-dot", "other/../state", "state/runtime", true),
        ] {
            let state = root.join(state);
            let runtime = root.join(runtime);
            let verdict = refuse_runtime_dir_if_in_state_dir(&runtime, &state);
            assert_eq!(verdict.is_err(), refuses, "{case}: {verdict:?}");
            if let Err(error) = verdict {
                let message = error.to_string();
                for required in [
                    state.display().to_string(),
                    runtime.display().to_string(),
                    "XDG_RUNTIME_DIR".into(),
                    "outside --state-dir".into(),
                ] {
                    assert!(message.contains(&required), "{case}: {message}");
                }
            }
        }
        let relative_state = Path::new("door-placement-test/state");
        assert!(
            refuse_runtime_dir_if_in_state_dir(&root.join("state/runtime"), relative_state)
                .is_err(),
            "a relative --state-dir must not bypass the check"
        );
    }

    /// On a seat with a host agent door the inherited `SSH_AUTH_SOCK` is never
    /// an upstream, whatever it names — the door's own path included, which
    /// is excluded here with no path comparison at all. Row 1 is the control:
    /// a seat without a door keeps the fallback. Configured sockets are
    /// untouched by the door (rows 4 and 5).
    #[test]
    fn the_inherited_agent_socket_is_never_an_upstream_on_a_door_seat() {
        let door = PathBuf::from("/run/user/501/proxd-agent.sock");
        let inherited = |p: &str| Some(std::ffi::OsString::from(p));
        // (case, explicit, config.toml, inherited, door seat) → (socket, source)
        type Row = (
            &'static str,
            Option<&'static str>,
            Option<&'static str>,
            Option<std::ffi::OsString>,
            bool,
            Option<PathBuf>,
            AgentSocketSource,
        );
        let rows: &[Row] = &[
            (
                "no door keeps the fallback",
                None,
                None,
                inherited("/run/agent.sock"),
                false,
                Some("/run/agent.sock".into()),
                AgentSocketSource::SshAuthSock,
            ),
            (
                "a door seat ignores the inherited socket",
                None,
                None,
                inherited("/run/agent.sock"),
                true,
                None,
                AgentSocketSource::InheritedIgnored,
            ),
            (
                "a door seat ignores an inherited path to its own door",
                None,
                None,
                Some(door.clone().into_os_string()),
                true,
                None,
                AgentSocketSource::InheritedIgnored,
            ),
            (
                "config.toml still wins on a door seat",
                None,
                Some("/cfg/agent.sock"),
                inherited("/run/agent.sock"),
                true,
                Some("/cfg/agent.sock".into()),
                AgentSocketSource::File,
            ),
            (
                "the flag still wins on a door seat",
                Some("/flag/agent.sock"),
                None,
                inherited("/run/agent.sock"),
                true,
                Some("/flag/agent.sock".into()),
                AgentSocketSource::Explicit,
            ),
            (
                "nothing anywhere",
                None,
                None,
                None,
                true,
                None,
                AgentSocketSource::Unset,
            ),
        ];
        for (case, explicit, file, env, door_seat, want_path, want_source) in rows {
            let got = resolve_agent_socket(
                explicit.map(PathBuf::from),
                file.map(PathBuf::from),
                env.clone(),
                *door_seat,
                false,
            );
            assert_eq!(got, (want_path.clone(), *want_source), "{case}");
        }
        assert!(
            AgentSocketSource::InheritedIgnored
                .describe()
                .contains("set ssh_agent_socket"),
            "the startup line names the fix"
        );
    }

    /// gortyn/8.1: on Windows an INHERITED value that is not a pipe path is
    /// dropped (the Git-Bash MSYS socket), never an upstream and never a
    /// startup refusal; an inherited pipe is the fallback as on Unix; a
    /// CONFIGURED non-pipe value is kept for the shape check to refuse; and
    /// Unix is unchanged (`on_windows = false` keeps the fallback whatever
    /// its shape, the absolute-path refusal judging it later).
    #[test]
    fn an_inherited_non_pipe_is_never_an_upstream_on_windows() {
        let os = |p: &str| Some(std::ffi::OsString::from(p));
        let git_bash = "/tmp/ssh-XXXXXXa1b2c3/agent.1234";
        // (case, explicit, inherited, on_windows) → (socket, source)
        type Row = (
            &'static str,
            Option<&'static str>,
            Option<std::ffi::OsString>,
            bool,
            Option<&'static str>,
            AgentSocketSource,
        );
        let rows: &[Row] = &[
            (
                "Git Bash's MSYS socket is dropped on Windows",
                None,
                os(git_bash),
                true,
                None,
                AgentSocketSource::InheritedNotAPipe,
            ),
            (
                "a drive path is dropped on Windows",
                None,
                os(r"C:\Users\x\agent.sock"),
                true,
                None,
                AgentSocketSource::InheritedNotAPipe,
            ),
            (
                "a pipe spelling Win32 rewrites out of `pipe\\` is dropped on Windows (W2)",
                None,
                os(r"\\.\pipe\x/../../UNC/host/pipe/name"),
                true,
                None,
                AgentSocketSource::InheritedNotAPipe,
            ),
            (
                "a `/` in an inherited pipe name is dropped on Windows (W2)",
                None,
                os(r"\\.\pipe\a/b"),
                true,
                None,
                AgentSocketSource::InheritedNotAPipe,
            ),
            (
                "an inherited pipe is the fallback on Windows",
                None,
                os(WINDOWS_AGENT_PIPE),
                true,
                Some(WINDOWS_AGENT_PIPE),
                AgentSocketSource::SshAuthSock,
            ),
            (
                "a configured non-pipe value is kept, for the shape check",
                Some(git_bash),
                None,
                true,
                Some(git_bash),
                AgentSocketSource::Explicit,
            ),
            (
                "Unix keeps the fallback, whatever its shape",
                None,
                os(git_bash),
                false,
                Some(git_bash),
                AgentSocketSource::SshAuthSock,
            ),
        ];
        for (case, explicit, env, on_windows, want_path, want_source) in rows {
            let got = resolve_agent_socket(
                explicit.map(PathBuf::from),
                None,
                env.clone(),
                false,
                *on_windows,
            );
            assert_eq!(got, (want_path.map(PathBuf::from), *want_source), "{case}");
            // Whatever survives resolution on Windows passes the shape check
            // or was configured: an inherited value never refuses startup.
            if *on_windows && *want_source == AgentSocketSource::SshAuthSock {
                refuse_agent_socket_if_unusable(got.0.as_deref(), got.1, true)
                    .unwrap_or_else(|e| panic!("{case}: {e}"));
            }
        }
        let line = AgentSocketSource::InheritedNotAPipe.describe();
        assert!(line.contains("SSH_AUTH_SOCK"), "{line}");
        assert!(
            line.contains(r"\\.\pipe\openssh-ssh-agent"),
            "the startup line names the fix: {line}"
        );
    }

    /// P8-11: the key's shape refuses STARTUP per platform, both arms on every
    /// lane. Unix keeps its text verbatim (a pipe value is relative there);
    /// Windows names the value, the source and the agent service's pipe.
    #[test]
    fn the_agent_socket_shape_refuses_startup_per_platform_table() {
        let src = AgentSocketSource::File;
        // (case, value, on_windows, accepted)
        let cases: &[(&str, &str, bool, bool)] = &[
            (
                "Unix: an absolute socket",
                "/run/user/501/agent.sock",
                false,
                true,
            ),
            ("Unix: a relative path", "agent.sock", false, false),
            (
                "Unix: a pipe path is relative there",
                WINDOWS_AGENT_PIPE,
                false,
                false,
            ),
            (
                "Windows: the agent service's pipe",
                WINDOWS_AGENT_PIPE,
                true,
                true,
            ),
            ("Windows: the \\\\?\\ form", r"\\?\pipe\x", true, true),
            (
                "Windows: a drive path",
                r"C:\Users\x\agent.sock",
                true,
                false,
            ),
            (
                "Windows: a Unix-shaped path",
                "/tmp/ssh-x/agent.1",
                true,
                false,
            ),
            ("Windows: a remote pipe", r"\\server\pipe\x", true, false),
        ];
        for (case, value, on_windows, accepted) in cases {
            let verdict = refuse_agent_socket_if_unusable(Some(Path::new(value)), src, *on_windows);
            assert_eq!(verdict.is_ok(), *accepted, "{case}: {verdict:?}");
            if let Err(error) = verdict {
                let text = error.to_string();
                if *on_windows {
                    assert!(text.contains("not a named-pipe path"), "{case}: {text}");
                    assert!(
                        text.contains(src.describe()),
                        "{case}: names the source: {text}"
                    );
                    assert!(
                        text.contains(WINDOWS_AGENT_PIPE),
                        "{case}: names the remedy: {text}"
                    );
                } else {
                    assert_eq!(
                        text, "ssh_agent_socket must be an absolute upstream socket path",
                        "{case}: the Unix text is unchanged"
                    );
                }
            }
        }
        // gortyn/phase-8 review W2: pipe-prefixed spellings the prefix test
        // admits (each row asserts that, so it exercises the second check)
        // but Win32's open rewrites — a `/` with its `.` and `..` segments, a
        // trailing dot or space — refuse on Windows, naming the rewrite. The
        // first row is the measured climb (mjolnir: it opens
        // `\\.\UNC\host\pipe\name`, a remote pipe); the second the
        // measured climb onto a drive (`\\.\C:\probe.txt`).
        let rewritten: &[(&str, &str)] = &[
            (
                "the measured UNC climb",
                r"\\.\pipe\x/../../UNC/host/pipe/name",
            ),
            ("the measured drive climb", r"\\.\pipe\x/../../C:/probe.txt"),
            ("a `/` in the name", r"\\.\pipe\a/b"),
            ("a `.` segment", r"\\.\pipe\./openssh-ssh-agent"),
            ("a `..` segment", r"\\.\pipe\x/../openssh-ssh-agent"),
            ("a `..` name", r"\\.\pipe\.."),
            ("a `.` name", r"\\.\pipe\."),
            ("a trailing dot", r"\\.\pipe\openssh-ssh-agent."),
            ("a trailing space", "\\\\.\\pipe\\openssh-ssh-agent "),
            (
                "a `..` segment, even verbatim (the door's rule, one predicate)",
                r"\\?\pipe\x/../openssh-ssh-agent",
            ),
        ];
        for (case, value) in rewritten {
            assert!(
                proxenos_ipc::is_local_pipe_path(Path::new(value)),
                "{case}: the prefix test alone admits it"
            );
            let text = refuse_agent_socket_if_unusable(Some(Path::new(value)), src, true)
                .expect_err(case)
                .to_string();
            assert!(
                text.contains("would open under another name"),
                "{case}: {text}"
            );
            assert!(text.contains(src.describe()), "{case}: {text}");
            assert!(text.contains(WINDOWS_AGENT_PIPE), "{case}: {text}");
            // Unix judges the same text by its own rule, unchanged.
            assert!(
                refuse_agent_socket_if_unusable(Some(Path::new(value)), src, false).is_err(),
                "{case}: relative on Unix"
            );
        }
        refuse_agent_socket_if_unusable(Some(Path::new(r"\\.\pipe\pro.xenos")), src, true)
            .expect("an interior dot is no rewrite");

        refuse_agent_socket_if_unusable(None, AgentSocketSource::Unset, true)
            .expect("no upstream is not a shape fault");
        refuse_agent_socket_if_unusable(None, AgentSocketSource::Unset, false)
            .expect("no upstream is not a shape fault");
        // A control byte in an echoed value is masked, never printed raw.
        let text = refuse_agent_socket_if_unusable(Some(Path::new("C:\\a\x1b[31mb")), src, true)
            .expect_err("not a pipe")
            .to_string();
        assert!(!text.contains('\x1b'), "{text:?}");
    }

    /// The upstream agent socket may not be this daemon's own host door, by
    /// any spelling the startup check can resolve: the same string, a
    /// dotted one, a parent reached through a symlinked directory, a final
    /// symlink (and a chain of them) to the door. A different socket, a
    /// symlink to one, and no upstream at all pass. Every refusal names the
    /// configuration it came from, because the remedy differs.
    #[cfg(unix)]
    #[test]
    fn an_upstream_that_reaches_the_host_door_refuses_startup() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let runtime = root.join("runtime");
        std::fs::create_dir(&runtime).unwrap();
        let door = runtime.join("proxd-agent.sock");
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&runtime, &alias).unwrap();
        let link = root.join("link.sock");
        std::os::unix::fs::symlink(&door, &link).unwrap();
        let chain = root.join("chain.sock");
        std::os::unix::fs::symlink("link.sock", &chain).unwrap();
        // Resolve the symlink BEFORE its following `..`, as connect(2) does.
        // The door itself need not exist yet: this check runs before bind.
        std::fs::create_dir(runtime.join("child")).unwrap();
        let via_child = root.join("via-child");
        std::os::unix::fs::symlink(runtime.join("child"), &via_child).unwrap();
        let link_with_parent = root.join("link-with-parent.sock");
        std::os::unix::fs::symlink("via-child/../proxd-agent.sock", &link_with_parent).unwrap();
        let other = runtime.join("operator-agent.sock");
        let to_other = root.join("to-other.sock");
        std::os::unix::fs::symlink(&other, &to_other).unwrap();

        let rows: &[(&str, Option<PathBuf>, bool)] = &[
            ("no upstream", None, false),
            ("the door itself", Some(door.clone()), true),
            (
                "a dotted spelling",
                Some(runtime.join("./x/../proxd-agent.sock")),
                true,
            ),
            (
                "through a symlinked parent",
                Some(alias.join("proxd-agent.sock")),
                true,
            ),
            ("a symlink to the door", Some(link.clone()), true),
            (
                "a relative symlink chain to the door",
                Some(chain.clone()),
                true,
            ),
            (
                "a symlinked parent followed by dot-dot",
                Some(via_child.join("../proxd-agent.sock")),
                true,
            ),
            (
                "a final symlink whose target traverses dot-dot",
                Some(link_with_parent),
                true,
            ),
            ("the operator's own agent", Some(other.clone()), false),
            (
                "a symlink to the operator's agent",
                Some(to_other.clone()),
                false,
            ),
        ];
        for (case, upstream, refuses) in rows {
            for source in [AgentSocketSource::Explicit, AgentSocketSource::File] {
                let verdict = refuse_upstream_if_door(upstream.as_deref(), source, &door);
                assert_eq!(
                    verdict.is_err(),
                    *refuses,
                    "{case} ({source:?}): {verdict:?}"
                );
                if let Err(error) = verdict {
                    let message = error.to_string();
                    assert!(message.contains(source.describe()), "{case}: {message}");
                    assert!(
                        message.contains(&door.display().to_string()),
                        "{case}: {message}"
                    );
                }
            }
        }
    }

    /// gortyn/8.3 P8-19: the Windows door is the daemon pipe's `-agent` twin,
    /// and an upstream naming it in any of a pipe's spellings — either local
    /// prefix, any case — refuses startup naming the source and the door. The
    /// operator's agent, the daemon's IPC pipe, a longer name and a remote pipe
    /// do not. Byte-level, so these rows run on every lane.
    #[test]
    fn an_upstream_naming_the_door_pipe_refuses_startup_table() {
        let door = Path::new(r"\\.\pipe\proxenos-agent");
        let rows: &[(&str, Option<&str>, bool)] = &[
            ("no upstream", None, false),
            ("the door itself", Some(r"\\.\pipe\proxenos-agent"), true),
            ("the \\\\?\\ prefix", Some(r"\\?\pipe\proxenos-agent"), true),
            (
                "the prefix in another case",
                Some(r"\\.\PIPE\proxenos-agent"),
                true,
            ),
            (
                "the name in another case",
                Some(r"\\.\pipe\Proxenos-Agent"),
                true,
            ),
            ("the OpenSSH agent service", Some(WINDOWS_AGENT_PIPE), false),
            (
                "the daemon's own IPC pipe",
                Some(r"\\.\pipe\proxenos"),
                false,
            ),
            (
                "a longer name that starts with the door's",
                Some(r"\\.\pipe\proxenos-agent-2"),
                false,
            ),
            (
                "a remote pipe of the same name",
                Some(r"\\server\pipe\proxenos-agent"),
                false,
            ),
        ];
        for (case, upstream, refuses) in rows {
            for source in [AgentSocketSource::Explicit, AgentSocketSource::File] {
                let verdict = refuse_upstream_if_door(upstream.map(Path::new), source, door);
                assert_eq!(
                    verdict.is_err(),
                    *refuses,
                    "{case} ({source:?}): {verdict:?}"
                );
                if let Err(error) = verdict {
                    let message = error.to_string();
                    assert!(message.contains(source.describe()), "{case}: {message}");
                    assert!(message.contains(r"proxenos-agent"), "{case}: {message}");
                }
            }
        }
        // The door's own spelling does not matter either.
        assert!(
            refuse_upstream_if_door(
                Some(Path::new(r"\\.\pipe\proxenos-agent")),
                AgentSocketSource::File,
                Path::new(r"\\?\PIPE\PROXENOS-AGENT"),
            )
            .is_err()
        );
    }

    /// The pipe arm checked against Windows itself (gortyn/8.3's local
    /// pre-check): per spelling, a real client open either reaches a server
    /// standing at the door's name or misses it, and the refusal must say the
    /// same. `reaches` is the expectation for Win32's rewrite (trailing dot or
    /// space, slashes, dot segments); a `\\?\` spelling is never rewritten,
    /// so its trailing dot names another pipe.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_door_pipe_refusal_agrees_with_what_the_os_opens() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
        static SEQ: AtomicU32 = AtomicU32::new(0);

        // (case, the spelling with `{}` for the door's name — `{UPPER}` for
        // it in capitals — and whether Win32 opens the door through it)
        let rows: &[(&str, &str, bool)] = &[
            ("the door itself", r"\\.\pipe\{}", true),
            ("the name in another case", r"\\.\PIPE\{UPPER}", true),
            ("the verbatim prefix", r"\\?\pipe\{}", true),
            ("a trailing dot", r"\\.\pipe\{}.", true),
            ("a trailing space", r"\\.\pipe\{} ", true),
            ("a dot segment", r"\\.\pipe\./{}", true),
            ("a dot-dot segment", r"\\.\pipe\x/../{}", true),
            ("a doubled separator", r"\\.\pipe\/{}", true),
            ("a verbatim trailing dot", r"\\?\pipe\{}.", false),
            ("a longer name", r"\\.\pipe\{}-2", false),
        ];
        for (case, template, reaches) in rows {
            let name = format!(
                "proxenos-aliastest-{}-{}-agent",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            );
            let door = PathBuf::from(format!(r"\\.\pipe\{name}"));
            let _server = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&door)
                .expect("the door's stand-in");
            let spelling = template
                .replace("{UPPER}", &name.to_ascii_uppercase())
                .replace("{}", &name);
            let reached = match ClientOptions::new().open(&spelling) {
                Ok(_client) => true,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
                Err(error) => panic!("{case}: {spelling:?} neither opened nor missed: {error}"),
            };
            assert_eq!(reached, *reaches, "{case}: Win32's open of {spelling:?}");
            let refused =
                refuse_upstream_if_door(Some(Path::new(&spelling)), AgentSocketSource::File, &door)
                    .is_err();
            assert_eq!(
                refused, reached,
                "{case}: the refusal disagrees with the open"
            );
        }
    }

    /// The refusal above only protects a daemon that RUNS it: `main` calls it
    /// with the door it will bind, before the store opens (so a refused
    /// config orphans nothing).
    ///
    /// gortyn/8.3: BOTH platforms' calls — the Unix socket door's and the
    /// Windows pipe twin's — and each before the store opens.
    #[test]
    fn main_refuses_an_upstream_that_is_the_door_before_the_store_opens() {
        let main = crate::main_rs_code();
        let store = main
            .find("Store::open_prepared(")
            .expect("main opens the store");
        let calls: Vec<usize> = main
            .match_indices("config::refuse_upstream_if_door(")
            .map(|(at, _)| at)
            .collect();
        assert_eq!(
            calls.len(),
            2,
            "main must call refuse_upstream_if_door once per platform's door"
        );
        for call in calls {
            assert!(call < store, "the refusal must run before the store opens");
        }
    }

    /// gortyn/phase-8 code security review, W37: with the key UNSET, main
    /// lists the Windows twin's name once, AFTER the IPC pipe's bind (named
    /// from the pipe this daemon bound, as the Unix leftover clear is), and
    /// WARNs. The call sits behind `cfg(windows)`, so a drop is the Windows
    /// lint's (`unset_door_pipe_warning` would be dead code) and a move or a
    /// drop off the windows lane is this scrape's. Every lane.
    #[test]
    fn main_warns_on_a_held_door_pipe_when_the_key_is_unset() {
        let main = crate::main_rs_code();
        let call =
            "agent::host_door::unset_door_pipe_warning(&door, proxenos_ipc::pipe_exists(&door))";
        let calls: Vec<usize> = main.match_indices(call).map(|(at, _)| at).collect();
        assert_eq!(calls.len(), 1, "main must list the unset twin exactly once");
        let bind = main
            .find("Listener::bind_pipe(pipe_name)")
            .expect("main binds the IPC pipe");
        assert!(calls[0] > bind, "the WARN must follow the IPC pipe's bind");
        let guard = main[..calls[0]]
            .rfind("if launch.ssh_agent_forward_seat.is_none()")
            .expect("the WARN is behind the key-unset guard");
        assert!(
            !main[guard..calls[0]].contains('{'),
            "the guard is this call's own `if`"
        );
        assert!(
            main[guard..calls[0]]
                .contains("proxenos_ipc::agent_door_pipe_name(listener.socket_path())"),
            "named from the pipe this daemon bound"
        );
    }

    /// gortyn/phase-8 review W45: the Windows early held-twin check runs
    /// exactly once, before the store opens and before ANY backend's
    /// `reconcile_at_startup` (the Windows one among them) — so a twin another
    /// process holds refuses startup before reconcile has orphaned anything,
    /// not at the late bind after it (the reconcile-and-die loop). A DROP of
    /// the call is the Windows lint's (`classify_door_pipe` would be dead
    /// code); a MOVE compiles and lints clean on every lane, so this scrape
    /// is its pin. Every lane: `main_rs_code()` reads `main.rs` as text.
    #[test]
    fn main_checks_a_held_door_pipe_before_the_store_opens_and_reconcile() {
        let main = crate::main_rs_code();
        let calls: Vec<usize> = main
            .match_indices(
                "agent::host_door::classify_door_pipe(&door, proxenos_ipc::pipe_exists(&door))?;",
            )
            .map(|(at, _)| at)
            .collect();
        assert_eq!(
            calls.len(),
            1,
            "main must run the Windows early held-twin check exactly once"
        );
        let check = calls[0];
        let store = main
            .find("Store::open_prepared(")
            .expect("main opens the store");
        assert!(
            check < store,
            "the held-twin check must run before the store opens"
        );
        let windows_backend = main
            .find("NativeWindowsVmBackend::new(")
            .expect("main builds the Windows backend");
        let reconciles: Vec<usize> = main
            .match_indices(".reconcile_at_startup()")
            .map(|(at, _)| at)
            .collect();
        assert!(
            reconciles.iter().any(|&at| at > windows_backend),
            "the Windows backend's reconcile is among the scraped calls"
        );
        for at in reconciles {
            assert!(
                check < at,
                "the held-twin check must run before every reconcile_at_startup"
            );
        }
    }

    /// The `sun_path` refusal names the length AND the remedy, rather than
    /// letting the bind fail with a bare `InvalidInput` that names neither.
    #[test]
    fn the_door_path_refusal_names_the_limit_and_the_remedy() {
        // Both platforms' limits on every lane: the number is a parameter.
        for limit in [104usize, 108] {
            let ok = std::path::PathBuf::from("a".repeat(limit - 1));
            refuse_door_path_if_too_long(&ok, limit)
                .unwrap_or_else(|e| panic!("{} bytes must fit a limit of {limit}: {e}", limit - 1));

            for len in [limit, limit + 1, limit + 64] {
                let too_long = std::path::PathBuf::from("a".repeat(len));
                let text = format!(
                    "{}",
                    refuse_door_path_if_too_long(&too_long, limit)
                        .expect_err("a path at or over the limit must refuse")
                );
                assert!(text.contains(&len.to_string()), "names the length: {text}");
                assert!(text.contains(&limit.to_string()), "names the limit: {text}");
                assert!(text.contains("XDG_RUNTIME_DIR"), "names the remedy: {text}");
                // The path is no longer under the state dir, so a shorter one fixes nothing.
                assert!(
                    !text.contains("--state-dir"),
                    "names a stale remedy: {text}"
                );
            }
        }
    }

    /// `SUN_PATH_LEN` is not trusted: this BINDS at the boundary, so a wrong
    /// constant reds on the platform it is wrong on rather than shipping.
    ///
    /// Measured 2026-09-19 — macOS 104, Linux 108, `std` and `tokio` refusing
    /// at the identical length (mio reserves no extra byte).
    #[cfg(unix)]
    #[test]
    fn the_sun_path_limit_is_what_the_platform_actually_enforces() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = format!("{}/", dir.path().display());
        assert!(
            prefix.len() + 8 < SUN_PATH_LEN,
            "the temp dir is too long to probe the boundary: {prefix}"
        );

        let at = |total: usize| -> std::path::PathBuf {
            std::path::PathBuf::from(format!("{prefix}{}", "s".repeat(total - prefix.len())))
        };

        let longest = at(SUN_PATH_LEN - 1);
        let listener = std::os::unix::net::UnixListener::bind(&longest).unwrap_or_else(|e| {
            panic!(
                "SUN_PATH_LEN is too LARGE: {} bytes must bind: {e}",
                SUN_PATH_LEN - 1
            )
        });
        drop(listener);
        let _ = std::fs::remove_file(&longest);

        let over = at(SUN_PATH_LEN);
        let err = std::os::unix::net::UnixListener::bind(&over)
            .err()
            .unwrap_or_else(|| panic!("SUN_PATH_LEN is too SMALL: {SUN_PATH_LEN} bytes bound"));
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);

        // And the pure refusal agrees with the platform at both ends.
        refuse_door_path_if_too_long(&longest, SUN_PATH_LEN).expect("the longest usable path");
        refuse_door_path_if_too_long(&over, SUN_PATH_LEN).expect_err("one byte too far");
    }

    /// The unlink is idempotent, never creates the path's parent, and refuses to
    /// delete anything that is not a socket.
    #[cfg(unix)]
    #[test]
    fn a_leftover_door_socket_is_removed_and_nothing_else_is() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path();
        // The derivation itself, over an IPC socket path in a directory that
        // does not exist yet: the parent is the runtime dir, which is not this
        // daemon's to create.
        let path =
            proxenos_ipc::agent_door_socket_path(&state.join("runtime").join("proxenos-501.sock"))
                .expect("has a file name");

        // Absent is the ordinary case: success, and no parent is created.
        clear_leftover_door_socket(&path);
        assert!(
            !path.parent().unwrap().exists(),
            "must not create the parent"
        );

        // A leftover SOCKET is removed.
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        drop(listener);
        assert!(path.exists());
        clear_leftover_door_socket(&path);
        assert!(!path.exists(), "a leftover socket must be removed");

        // Twice is a no-op, not an error.
        clear_leftover_door_socket(&path);

        // A regular FILE is left alone — something else put it there.
        std::fs::write(&path, b"not a socket").unwrap();
        clear_leftover_door_socket(&path);
        assert!(path.exists(), "a regular file must be left alone");
        std::fs::remove_file(&path).unwrap();

        // A DIRECTORY is left alone too.
        std::fs::create_dir(&path).unwrap();
        clear_leftover_door_socket(&path);
        assert!(path.is_dir(), "a directory must be left alone");
        std::fs::remove_dir(&path).unwrap();

        // A dangling SYMLINK is classified as the symlink it is, not followed.
        std::os::unix::fs::symlink(state.join("nowhere"), &path).unwrap();
        clear_leftover_door_socket(&path);
        assert!(
            std::fs::symlink_metadata(&path).is_ok(),
            "a symlink is not a socket and must be left alone"
        );
        std::fs::remove_file(&path).unwrap();

        // A symlink pointing at a LIVE socket is the case that discriminates
        // `symlink_metadata` from `metadata`: a dangling link reads as absent
        // either way, so it proves nothing. Following the link would let any
        // process at this uid aim the startup unlink at a socket elsewhere —
        // `remove_file` unlinks the LINK, so the target survives, but the
        // operator's own path is quietly rewired. Judge the symlink as itself.
        let elsewhere = state.join("elsewhere.sock");
        let live = std::os::unix::net::UnixListener::bind(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        clear_leftover_door_socket(&path);
        assert!(
            std::fs::symlink_metadata(&path).is_ok(),
            "a symlink to a live socket is still a symlink, not a socket"
        );
        assert!(elsewhere.exists(), "and its target is untouched");
        drop(live);
    }

    /// The VMM precedence, one row per arm: env ▸ config ▸ beside the
    /// executable ▸ the bare `PATH` name. `proxenos-doctor` carries the same
    /// table over its lockstep copy.
    #[test]
    fn firecracker_binary_precedence_table() {
        struct Row {
            why: &'static str,
            env: Option<&'static str>,
            config: Option<&'static str>,
            beside: Option<&'static str>,
            want: &'static str,
        }
        const BESIDE: Option<&str> = Some("/opt/bundle/firecracker");
        let rows = [
            Row {
                why: "env wins over everything",
                env: Some("/env/fc"),
                config: Some("/cfg/fc"),
                beside: BESIDE,
                want: "/env/fc",
            },
            Row {
                why: "config wins over the bundled sibling",
                env: None,
                config: Some("/cfg/fc"),
                beside: BESIDE,
                want: "/cfg/fc",
            },
            Row {
                why: "the bundled sibling wins over PATH",
                env: None,
                config: None,
                beside: BESIDE,
                want: "/opt/bundle/firecracker",
            },
            Row {
                why: "nothing set: the bare PATH name",
                env: None,
                config: None,
                beside: None,
                want: "firecracker",
            },
            Row {
                why: "env alone",
                env: Some("/env/fc"),
                config: None,
                beside: None,
                want: "/env/fc",
            },
            Row {
                why: "config alone",
                env: None,
                config: Some("/cfg/fc"),
                beside: None,
                want: "/cfg/fc",
            },
        ];
        for r in rows {
            assert_eq!(
                resolve_firecracker_binary(
                    r.env.map(std::ffi::OsString::from),
                    r.config,
                    r.beside.map(std::path::PathBuf::from),
                ),
                std::path::PathBuf::from(r.want),
                "{}",
                r.why
            );
        }
    }

    /// The bundled VMM's pinned release (assets/firecracker-vmm/fetch.sh)
    /// must pass the startup probe's version check (the pinned line and its
    /// floor), or every bundle would ship a VMM its own daemon refuses.
    #[cfg(target_os = "linux")]
    #[test]
    fn bundled_firecracker_pin_is_inside_the_probe_line() {
        let script = include_str!("../../../assets/firecracker-vmm/fetch.sh");
        let version = script
            .lines()
            .find_map(|l| l.strip_prefix("FC_VERSION=\""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("fetch.sh pins FC_VERSION=\"vX.Y.Z\"");
        assert_eq!(
            proxenos_sandbox::backend::firecracker::version_line_matches_pin(&format!(
                "Firecracker {version}"
            )),
            Ok(()),
            "fetch.sh pins {version}, which the startup probe's floor refuses"
        );
    }
}

// The refusal arm exists only on a mesh-less (--no-default-features) build,
// so its test compiles only there too — the no-mesh CI check runs it
// (`cargo nextest run -p proxenos-daemon --no-default-features --bin proxd
// -E 'test(mesh_refusal)'`).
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
