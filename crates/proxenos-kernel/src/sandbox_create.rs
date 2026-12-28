// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The connection-free sandbox-create core (v1.0/4.3).
//!
//! Extracted from `handle_sandbox_create` when `recipe_launch` became its
//! second caller: the capability checks, the network-policy gate, and the
//! `registry.create` call — everything between wire decode and wire
//! response — now live here, returning typed refusals instead of sending
//! error frames. The dispatch handler maps each refusal to the exact
//! frame it sent before the extraction (behavior-preserving); the
//! recipe-launch path maps them into [`RecipeLaunchError`].
//!
//! The check ORDER is load-bearing and preserved verbatim: the
//! `SandboxLifecycle` authorization runs BEFORE the network-policy gate,
//! and both run BEFORE the backend-availability guard — an unauthorized
//! caller gets `permission_denied` on every host and never learns whether
//! this host has a sandbox backend.
//!
//! [`RecipeLaunchError`]: crate::recipe_launch::RecipeLaunchError

use crate::Kernel;
use proxenos_capabilities::{
    Attenuable, CapabilityCheckPass, CapabilityError, CapabilityGrant, CheckContext, IsolationTier,
};
use proxenos_ipc::{SHARED_PATH_LIMIT, SharedPathError};
use proxenos_sandbox::{
    EgressCapabilities, Mount, NetworkingMode, Sandbox, SandboxError, SandboxKindRequest,
    SandboxSpec,
};
use proxenos_types::{CapabilityId, SessionId, TaskId, UserId};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use time::OffsetDateTime;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Map a requested sandbox kind to the isolation tier a `SandboxLifecycle`
/// grant must authorize for CREATE (byzantion/phase-8). `NativeVm` is the
/// separate-kernel floor. `Wasm` and a kind that does not exist map to the
/// container tier and are refused at the registry immediately
/// after the gate, so their tier is inert. Lives kernel-side because it
/// bridges the wire `SandboxKindRequest` (proxenos-sandbox) and the
/// capability-domain `IsolationTier` (proxenos-capabilities), which cannot
/// depend on each other.
pub(crate) fn tier_of(kind: SandboxKindRequest) -> IsolationTier {
    match kind {
        SandboxKindRequest::NativeVm => IsolationTier::SeparateKernel,
        SandboxKindRequest::Unknown(_) | SandboxKindRequest::Wasm => IsolationTier::Container,
        // `SandboxKindRequest` is #[non_exhaustive]; a future kind maps
        // conservatively to the container tier until it is classified.
        _ => IsolationTier::Container,
    }
}

/// Why the create core refused (or failed) a create. The dispatch layer
/// maps each variant to its pre-extraction wire frame; `recipe_launch`
/// embeds the value in its own error.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CreateRefusal {
    /// A malformed or contradictory request — the carried message is the
    /// exact wire message the dispatch layer sends with `bad_request`
    /// (mitm refusal, missing/unexpected network-policy capability id, a
    /// capability id that is not a UUID).
    #[error("{0}")]
    BadRequest(&'static str),

    /// The named capability does not exist or belongs to another user
    /// (cross-user opacity: `not_found`, never `permission_denied`).
    #[error("capability not found")]
    CapabilityNotFound,

    /// The capability engine refused the check (denied, revoked,
    /// expired, …). The engine already emitted `capability.denied`.
    #[error("capability check failed: {0}")]
    Capability(CapabilityError),

    /// No sandbox backend on this host.
    #[error("sandbox backend not available on this host")]
    Unavailable,

    /// The host path of a folder or file to share is a link, goes through one,
    /// or could not be looked at.
    #[error(transparent)]
    SharedPath(SharedPathError),

    /// The registry accepted the request but creation failed.
    #[error("sandbox error: {0}")]
    Sandbox(SandboxError),
}

/// Which door a create came through — the explicit raw/recipe distinction
/// fleet-seat destinations need (gortyn/5.1 P5-12; the kickoff's Q3).
///
/// A raw `SandboxCreateRequest` cannot declare a fleet seat at all: its spec
/// carries no `SshDial` id (decision 3 keeps the wire unchanged), and a
/// `.mesh` row on it is refused. `recipe_launch` is the one door that mints
/// the seat authority, so it is the one door that may carry a seat.
#[derive(Debug, Clone, Copy)]
pub(crate) enum CreateOrigin {
    /// `SandboxCreateRequest` over IPC.
    Raw,
    /// `recipe_launch`, carrying the `SshDial` it pre-issued iff the recipe
    /// declares fleet seats (P5-1b).
    Recipe {
        /// The pre-issued `SshDial` capability, or `None` for a recipe
        /// that declares no seat.
        ssh_dial: Option<CapabilityId>,
    },
}

/// Refusals from [`check_supplied_capability_value`]. Folded into
/// [`CreateRefusal`] by the create core and into wire frames by the
/// dispatch layer's `check_supplied_capability`.
pub(crate) enum SuppliedCapRefusal {
    /// The supplied id string did not parse as a UUID.
    NotAUuid,
    /// No such capability, or it belongs to another user.
    NotFound,
    /// `engine.check` refused.
    Check(CapabilityError),
}

impl From<SuppliedCapRefusal> for CreateRefusal {
    fn from(r: SuppliedCapRefusal) -> Self {
        match r {
            SuppliedCapRefusal::NotAUuid => {
                CreateRefusal::BadRequest("capability_id is not a UUID")
            }
            SuppliedCapRefusal::NotFound => CreateRefusal::CapabilityNotFound,
            SuppliedCapRefusal::Check(e) => CreateRefusal::Capability(e),
        }
    }
}

/// The connection-free body of the dispatch layer's
/// `check_supplied_capability`: parse the id, confirm same-user
/// ownership (cross-user opacity wants `NotFound`, not a permission
/// error), then `engine.check` (which emits `capability.checked` /
/// `capability.denied` itself).
///
/// The outer `Err` is a storage-level failure from the ownership
/// lookup — the dispatch layer propagates it as a `KernelError`
/// exactly as it did before the extraction; refusals the caller maps
/// to frames come back in the inner `Err`.
pub(crate) async fn check_supplied_capability_value(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    cap_id_str: &str,
    required: &CapabilityGrant,
    operation_summary: &str,
) -> Result<Result<CapabilityCheckPass, SuppliedCapRefusal>, CapabilityError> {
    let cap_id = match Uuid::parse_str(cap_id_str) {
        Ok(u) => CapabilityId(u),
        Err(_) => return Ok(Err(SuppliedCapRefusal::NotAUuid)),
    };
    // Confirm ownership by user before delegating to engine.check.
    // Engine.check does its own binding validation but doesn't know
    // about cross-user opacity — we want NotFound, not
    // PermissionDenied, for caps owned by a different user.
    match kernel.capabilities.get(cap_id).await? {
        Some(c) if c.owner_user == user_id => {}
        Some(_) | None => return Ok(Err(SuppliedCapRefusal::NotFound)),
    }
    let ctx = CheckContext {
        calling_task: None,
        calling_session: Some(session_id),
        calling_sandbox: None,
        operation_summary: operation_summary.to_string(),
    };
    match kernel.capabilities.check(cap_id, required, ctx).await {
        Ok(pass) => Ok(Ok(pass)),
        Err(e) => Ok(Err(SuppliedCapRefusal::Check(e))),
    }
}

/// What a create of `spec` needs. The grant names the isolation tier that the
/// request would create, so a lifecycle cap attenuated to a narrower tier set
/// (the recipe-declared floor) is denied `permission_denied` if it does not admit
/// this tier (byzantion/phase-8). The tier is host-agnostic here; the registry
/// resolves availability (a KVM-less host → `unavailable`).
///
/// It also names whether the spec carries a WRITABLE host bind (the sandbox→host
/// write window), so a cap attenuated to `allow_writable_binds: false` refuses
/// such a create with the same standing idiom (byzantion/9.11). Only writable
/// `Bind`s claim the axis — tmpfs/ro-bind/socket mounts open no host write
/// surface.
fn required_lifecycle(spec: &SandboxSpec) -> CapabilityGrant {
    CapabilityGrant::SandboxLifecycle {
        allowed_tiers: vec![tier_of(spec.kind_requested)],
        allow_writable_binds: spec.mounts.iter().any(|m| {
            matches!(
                m,
                Mount::Bind {
                    readonly: false,
                    ..
                }
            )
        }),
    }
}

/// The refusal of a caller whose lifecycle capability does not allow `spec`,
/// before its host paths are looked at: a look may take its time, and one of the
/// daemon's places for it.
///
/// Any other caller is let through on a plain read, with no audit row: the check
/// that counts is the create core's, after the look, and so are those of the
/// other capabilities. A caller refused here gets that same check, with its
/// refusal and its `capability.denied` row.
pub(crate) async fn refused_before_the_look(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    spec: &SandboxSpec,
    lifecycle_capability_id: &str,
) -> Result<Option<CreateRefusal>, CapabilityError> {
    let required = required_lifecycle(spec);
    if let Ok(id) = Uuid::parse_str(lifecycle_capability_id)
        && let Some(held) = kernel.capabilities.get(CapabilityId(id)).await?
        && held.owner_user == user_id
        && held.revoked_at.is_none()
        && held
            .expires_at
            .is_none_or(|end| end > OffsetDateTime::now_utc())
        && held.bound_to_session.is_none_or(|s| s == session_id)
        && held.bound_to_task.is_none()
        && required.is_at_most_as_permissive_as(&held.grant)
    {
        return Ok(None);
    }
    let checked = check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        lifecycle_capability_id,
        &required,
        "sandbox_create",
    )
    .await?;
    Ok(checked.err().map(CreateRefusal::from))
}

/// The ssh hook-path names a writable bind can cover (threat-model N12,
/// gortyn/2.2 P2-12). Log vocabulary only — never a refusal reason.
pub(crate) const SSH_HOOK_CONFIG_DIR: &str = "ssh_config_dir";
/// See [`SSH_HOOK_CONFIG_DIR`].
pub(crate) const SSH_HOOK_CLIENT_BINARY_DIR: &str = "client_binary_dir";
/// See [`SSH_HOOK_CONFIG_DIR`]. The daemon's state directory (gortyn/3.2
/// S9): not an ssh hook, but the same advisory net — `sandbox-sockets/<id>/`
/// under it holds every sandbox's control, inference and agent sockets,
/// beside the audit database and the pin store.
pub(crate) const SSH_HOOK_STATE_DIR: &str = "state_dir";
/// See [`SSH_HOOK_CONFIG_DIR`]. The daemon's runtime directory (gortyn/4.4):
/// where its OWNER-authority listeners are bound — the IPC socket and, beside
/// it, the host agent door. Not an ssh hook either; the same advisory net.
pub(crate) const SSH_HOOK_RUNTIME_DIR: &str = "runtime_dir";

/// Lexical, component-wise overlap: after collapsing `.` and `..`, either
/// path is a prefix of the other. It looks at no file: a caller that wants a
/// bind's real place tested resolves the path first ([`resolve_shared_path`]) and
/// asks for both spellings, as the create core and `recipe_launch` do.
///
/// On a path as given, collapsing `..` without resolving symlinks is unsound
/// in BOTH directions, and knowingly so: it can MISS a real overlap (`~/.ssh/../x`
/// collapses to `~/x`, but if `~/.ssh` is a symlink the kernel walks the
/// LINK's parent, so the real path may sit under a hook after all), and it
/// can REPORT one that does not exist (`~/link/../.ssh` collapses to
/// `~/.ssh` even when `link` points somewhere else entirely). The check is
/// advisory precisely because it is allowed to be wrong either way: the
/// cost is a spurious or a missing log line, never an admission decision.
/// The one exception is the managed harness folder (`crate::harness_folder`),
/// which REFUSES on it: a collection overlapping the daemon's state or
/// runtime directory, and (through [`is_within`]) a foreign path inside the
/// collection. There the paths are the daemon's own and the operator's, a
/// spurious refusal names its way out, and a missed one is the pre-existing
/// override.
pub(crate) fn paths_overlap(a: &Path, b: &Path) -> bool {
    let a = normalized_components(a);
    let b = normalized_components(b);
    a.starts_with(&b) || b.starts_with(&a)
}

/// Whether `path` is `base` or below it, under the same lexical
/// normalization (the managed harness collection's inside-test).
pub(crate) fn is_within(path: &Path, base: &Path) -> bool {
    normalized_components(path).starts_with(&normalized_components(base))
}

/// `path`'s components with `.` dropped and `..` collapsed lexically (clamped
/// at the root) — the one normalization behind every N12 comparison.
fn normalized_components(path: &Path) -> Vec<Component<'_>> {
    let mut normalized = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.last() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => normalized.push(component),
            },
            _ => normalized.push(component),
        }
    }
    normalized
}

/// Does a bind of `host` reach one of the daemon's owner-authority listeners
/// in `runtime_dir`? Only the directory ITSELF, an ancestor, or one of the
/// listener sockets in it does — [`proxenos_ipc::runtime_dir_listeners`] of the
/// IPC socket named `ipc_socket_name`, the one list the daemon's own
/// real-daemon test holds to what it binds. A DESCENDANT — `$TMPDIR/proj` on macOS, `/tmp/*`
/// under the fallback — cannot name either socket, so it is not this hook
/// (gortyn/4.6 review F-35: the two-way overlap warned on every one). With no
/// name recorded (kernel-level rigs) only the directory and its ancestors
/// match. Same lexical rule as [`paths_overlap`].
fn covers_runtime_dir(host: &Path, runtime_dir: &Path, ipc_socket_name: Option<&OsStr>) -> bool {
    let host = normalized_components(host);
    if normalized_components(runtime_dir).starts_with(&host) {
        return true;
    }
    let Some(name) = ipc_socket_name else {
        return false;
    };
    proxenos_ipc::runtime_dir_listeners(&runtime_dir.join(name))
        .iter()
        .any(|listener| normalized_components(listener) == host)
}

/// Which ssh hook paths a host bind path covers (threat-model N12).
///
/// `proxenos-ssh enable` writes two executable hooks (`ProxyCommand`,
/// `KnownHostsCommand`) under `~/.ssh`, invoked as the operator on every
/// later `ssh`; a sandbox holding a writable bind over that directory — or
/// over the directory the client binary lives in — could rewrite them.
/// Four paths are checked: `<home>/.ssh`, `exe_dir`, `state_dir` and
/// `runtime_dir`.
/// `exe_dir` is the daemon's own binary directory, an APPROXIMATION of
/// "where the client lives": the bundle places `proxenos-ssh` beside
/// `proxd`, so a client installed anywhere else is not detected. The same
/// directory holds the approval helpers — `proxenos-approval` on macOS
/// (gortyn/phase-6) and `proxenos-factor` on Linux (gortyn/phase-7): the host
/// executables a sandbox can have proxd run on demand — one signing request
/// on a human-in-loop key runs one as the operator, outside every sandbox —
/// so the warning names them too (the phase-6 security review's S1; Linux's
/// helper named by the gortyn/phase-7 code security review's S15).
/// `state_dir` is the daemon's state directory (gortyn/3.2 S9): any bind,
/// read-only included, hands the sandbox every other sandbox's control directory
/// under `sandbox-sockets/` — and so their `agent.sock`, which attributes
/// by listener — beside the audit database and the pin store. Read-only
/// mounts prevent file writes, not socket connections.
/// `runtime_dir` is the directory the daemon's IPC socket is ACTUALLY bound in
/// (gortyn/4.4; taken from the listener's path, never re-derived from the
/// environment): any bind over it, read-only included, hands the sandbox the
/// owner-authority listeners themselves — the IPC socket ADR 0007 D1 says a
/// sandbox never gets, and the host agent door beside it, whose only gate is
/// uid equality and which a container-tier sandbox passes (container-root IS
/// the daemon's uid). The door lives here precisely so that this one hook
/// names every directory whose bind reaches it. Unlike the other three, this
/// hook is one-way: a bind BELOW the runtime dir reaches neither socket unless
/// it names one ([`covers_runtime_dir`]). The rule is
/// lexical (above), so [`warn_on_ssh_hook_binds`] asks for each bind's two
/// spellings; a hook whose own path holds a link is tested by its name. `None`
/// for a path the daemon cannot resolve means that hook is simply not
/// checked.
pub(crate) fn ssh_hook_overlaps(
    host: &Path,
    home: Option<&Path>,
    exe_dir: Option<&Path>,
    state_dir: Option<&Path>,
    runtime_dirs: &[PathBuf],
    ipc_socket_name: Option<&OsStr>,
) -> Vec<&'static str> {
    let mut covers = Vec::new();
    if let Some(home) = home
        && paths_overlap(host, &home.join(".ssh"))
    {
        covers.push(SSH_HOOK_CONFIG_DIR);
    }
    if let Some(exe_dir) = exe_dir
        && paths_overlap(host, exe_dir)
    {
        covers.push(SSH_HOOK_CLIENT_BINARY_DIR);
    }
    if let Some(state_dir) = state_dir
        && paths_overlap(host, state_dir)
    {
        covers.push(SSH_HOOK_STATE_DIR);
    }
    // Every spelling the daemon recorded — as given, and canonical — names the
    // one hook: the rule is lexical, so an alias is a different string.
    if runtime_dirs
        .iter()
        .any(|runtime_dir| covers_runtime_dir(host, runtime_dir, ipc_socket_name))
    {
        covers.push(SSH_HOOK_RUNTIME_DIR);
    }
    covers
}

/// Emit ONE `WARN` per writable host bind that covers an ssh hook path, or
/// per host bind in either mode that covers the daemon's state directory or
/// its runtime directory (threat-model N12; read-only mounts still expose
/// their live sockets — ONE warn per bind even when it covers both). ONE
/// more per read-only bind that covers `~/.ssh`: it can rewrite no hook, but
/// the sandbox can read the private keys. And — in an agent-brokered
/// sandbox — ONE more per bind, read-only included, that covers `~/.ssh`
/// (gortyn/3.2, ADR 0037 D5: a mounted ssh config carrying
/// `IdentityAgent` shadows the brokered socket, because OpenSSH reads the
/// user config first, keeps the first value it obtains, and a global
/// `IdentityAgent` silently overrides `$SSH_AUTH_SOCK`). All advisory by decision — the bind is an explicit
/// operator grant (the `allow_writable_binds` axis already authorized a
/// writable one) and the PRD's mitigation is visibility, never a refusal.
/// Tmpfs and socket mounts open no host surface and are skipped. Each bind is
/// tested by both its spellings, since the test is lexical: `mounts` holds the
/// resolved paths, `given` the same mounts as the caller named them. Returns
/// the number of warns emitted (the test seam).
pub(crate) fn warn_on_ssh_hook_binds(
    mounts: &[Mount],
    given: &[Mount],
    home: Option<&Path>,
    exe_dir: Option<&Path>,
    state_dir: Option<&Path>,
    runtime_dirs: &[PathBuf],
    ipc_socket_name: Option<&OsStr>,
) -> usize {
    let agent_brokered = mounts
        .iter()
        .any(|m| matches!(m, Mount::AgentSocket { .. }));
    let mut emitted = 0;
    for (mount, given) in mounts.iter().zip(given) {
        let Mount::Bind {
            host,
            guest,
            readonly,
        } = mount
        else {
            continue;
        };
        let overlaps = |host: &Path| {
            ssh_hook_overlaps(
                host,
                home,
                exe_dir,
                state_dir,
                runtime_dirs,
                ipc_socket_name,
            )
        };
        let mut covers = overlaps(host);
        if let Mount::Bind { host: given, .. } = given
            && given != host
        {
            for hook in overlaps(given) {
                if !covers.contains(&hook) {
                    covers.push(hook);
                }
            }
        }
        if !*readonly && !covers.is_empty() {
            tracing::warn!(
                host = %host.display(),
                guest = %guest.display(),
                covers = ?covers,
                "writable bind covers an ssh hook path or the daemon's state or runtime \
                 directory (threat-model N12): a sandbox holding it can rewrite the \
                 ProxyCommand/KnownHostsCommand hooks, the client binary or the approval \
                 helper proxd runs for an ask, read the private keys in `~/.ssh`, or reach \
                 every sandbox's control sockets and the daemon's own store, or — in the \
                 runtime directory — the daemon's own socket and the host agent door, and \
                 typically this user's own ssh-agent socket and session bus as well; advisory only — the bind \
                 is an explicit operator grant"
            );
            emitted += 1;
        } else if *readonly
            && (covers.contains(&SSH_HOOK_STATE_DIR) || covers.contains(&SSH_HOOK_RUNTIME_DIR))
        {
            // Only the socket-bearing directories: what a read-only bind over
            // `~/.ssh` gives away has a line of its own, below.
            let socket_dirs: Vec<&str> = covers
                .iter()
                .copied()
                .filter(|hook| [SSH_HOOK_STATE_DIR, SSH_HOOK_RUNTIME_DIR].contains(hook))
                .collect();
            tracing::warn!(
                host = %host.display(),
                guest = %guest.display(),
                covers = ?socket_dirs,
                "read-only bind covers the daemon's state or runtime directory \
                 (threat-model N12): read-only mounts still permit connections to the \
                 sockets there — under the state directory every sandbox's control, \
                 inference and agent sockets, so a sandbox can reach another sandbox's \
                 listener and use its attribution and presence capability; in the \
                 runtime directory the daemon's own socket and the host agent door, \
                 which admit the daemon's uid, and typically this user's own ssh-agent \
                 socket and session bus as well — a bind there is a session-wide \
                 grant, not a per-socket one; advisory only — the bind is an explicit \
                 operator grant"
            );
            emitted += 1;
        }
        if *readonly && covers.contains(&SSH_HOOK_CONFIG_DIR) {
            tracing::warn!(
                host = %host.display(),
                guest = %guest.display(),
                "read-only bind covers `~/.ssh` (threat-model N12): it keeps the sandbox from \
                 changing the files there, not from reading the private keys that it covers; \
                 advisory only — the bind is an explicit operator grant"
            );
            emitted += 1;
        }
        if agent_brokered && covers.contains(&SSH_HOOK_CONFIG_DIR) {
            tracing::warn!(
                host = %host.display(),
                guest = %guest.display(),
                readonly = *readonly,
                "bind covers `~/.ssh` in an agent-brokered sandbox: an ssh config there \
                 carrying `IdentityAgent` shadows the brokered socket (`SSH_AUTH_SOCK`), \
                 read-only or not; advisory only (ADR 0037)"
            );
            emitted += 1;
        }
    }
    emitted
}

/// [`proxenos_ipc::resolve_shared_path`], refused after
/// [`SHARED_PATH_LIMIT`]: a network folder may never answer.
pub(crate) async fn resolve_shared_path(
    kernel: &Kernel,
    path: PathBuf,
) -> Result<PathBuf, SharedPathError> {
    look_at(kernel, path, proxenos_ipc::resolve_shared_path).await
}

/// `look` at `path` under this daemon's limits.
pub(crate) async fn look_at(
    kernel: &Kernel,
    path: PathBuf,
    look: impl FnOnce(&Path) -> Result<PathBuf, SharedPathError> + Send + 'static,
) -> Result<PathBuf, SharedPathError> {
    look_within(SHARED_PATH_LIMIT, &kernel.shared_path_looks, path, look).await
}

/// `look` at `path` on the blocking pool, in one of `places`, waited for at most
/// `limit`, the wait for a place included. A look that is given up keeps its
/// thread and its place until the system answers it; nothing else waits for it.
async fn look_within(
    limit: Duration,
    places: &Arc<Semaphore>,
    path: PathBuf,
    look: impl FnOnce(&Path) -> Result<PathBuf, SharedPathError> + Send + 'static,
) -> Result<PathBuf, SharedPathError> {
    let looked_at = path.clone();
    let looking = async {
        let place = Arc::clone(places)
            .acquire_owned()
            .await
            .map_err(io::Error::other)?;
        tokio::task::spawn_blocking(move || {
            let _place = place;
            look(&looked_at)
        })
        .await
        .map_err(|join| io::Error::other(format!("the look did not finish: {join}")))
    };
    let source = match tokio::time::timeout(limit, looking).await {
        Ok(Ok(result)) => return result,
        Ok(Err(e)) => e,
        Err(_) => io::Error::new(
            io::ErrorKind::TimedOut,
            format!("no answer within {} seconds", limit.as_secs()),
        ),
    };
    Err(SharedPathError::Unreadable {
        part: path.clone(),
        path,
        source,
    })
}

/// A spec whose host paths to share have been looked at. The create core takes no
/// other, and the look, which may take its time, is over before the core checks
/// whether the caller may create: a capability revoked meanwhile creates nothing.
/// A raw create asks once before the look too ([`refused_before_the_look`]).
pub(crate) struct LookedAtSpec {
    /// With the resolved paths, unless `refused`.
    spec: SandboxSpec,
    /// Its mounts as the caller named them.
    given: Vec<Mount>,
    /// Why a path is not shared. Told only to a caller that may create.
    refused: Option<SharedPathError>,
}

/// Resolve every host path that `spec` shares ([`resolve_shared_path`]).
pub(crate) async fn look_at_shares(kernel: &Kernel, mut spec: SandboxSpec) -> LookedAtSpec {
    let given = spec.mounts.clone();
    let mut refused = None;
    for mount in &mut spec.mounts {
        if let Mount::Bind { host, .. } = mount {
            match resolve_shared_path(kernel, host.clone()).await {
                Ok(resolved) => *host = resolved,
                Err(e) => {
                    refused = Some(e);
                    break;
                }
            }
        }
    }
    LookedAtSpec {
        spec,
        given,
        refused,
    }
}

/// The operator's home directory as the daemon sees it (`HOME` on Unix,
/// `USERPROFILE` on Windows — the `proxenos_store::default_state_dir`
/// precedent; no `dirs` crate). The daemon runs as the operator, so this is
/// the `~` that `proxenos-ssh enable` writes under.
fn home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
}

/// shared core of `handle_sandbox_create` (wire) and `recipe_launch`
/// (in-process).
///
/// Flow (order preserved from the pre-extraction handler):
/// 1. `lifecycle_capability_id` must check against `SandboxLifecycle`.
/// 2. The network-policy gate: a `DnsAllowList` spec refuses
///    `mitm_enabled` (the v1.0/3.9 guardrail), requires a non-empty
///    `network_policy_capability_id`, and checks it against
///    `NetworkPolicy(requested)` (`requested ⊆ grant`); any other
///    networking mode refuses a supplied capability id.
///    gortyn/5.1 P5-12: inside the same arm, a `.mesh` row refuses a RAW
///    create outright, and on the recipe path the pre-issued `SshDial` is
///    value-checked against exactly the declared seats.
/// 3. A host path to share that was refused when it was looked at
///    ([`look_at_shares`], before all of this) refuses the create.
/// 4. The backend-availability guard.
/// 5. `registry.create`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_sandbox_in_process(
    kernel: &Kernel,
    user_id: UserId,
    session_id: SessionId,
    looked_at: LookedAtSpec,
    owning_task: Option<TaskId>,
    lifecycle_capability_id: &str,
    network_policy_capability_id: &str,
    origin: CreateOrigin,
) -> Result<Result<Sandbox, CreateRefusal>, CapabilityError> {
    let LookedAtSpec {
        spec,
        given,
        refused,
    } = looked_at;
    // Authorize BEFORE the backend-availability guard: an unauthorized
    // caller gets `permission_denied` on every host, never a leak of
    // whether this host has a sandbox backend.
    let pass = match check_supplied_capability_value(
        kernel,
        user_id,
        session_id,
        lifecycle_capability_id,
        &required_lifecycle(&spec),
        "sandbox_create",
    )
    .await?
    {
        Ok(p) => p,
        Err(r) => return Ok(Err(r.into())),
    };
    // v1.0/3.7: network-policy gate. The spec's networking mode is the
    // source of truth for whether an egress policy is requested. A
    // `DnsAllowList` spec REQUIRES a `NetworkPolicy` capability whose
    // grant is at-least-as-permissive-as the requested policy: the
    // engine's lattice check enforces `requested ⊆ grant`, and the
    // egress proxy re-checks the same capability on every connection.
    // Kept before the backend-availability guard so an unauthorized
    // caller never learns whether this host has a sandbox backend.
    let egress = match &spec.networking {
        NetworkingMode::DnsAllowList(requested_policy) => {
            // v1.0/3.9: MITM deep-audit (TLS termination) is deferred to
            // v1.x. The TLS-terminating engine, the CA-on-disk that would
            // mint per-host certs, and the guest trust-store wiring all
            // wait on a concrete deep-audit requirement (docs/future/0013).
            // The wire field is reserved (`NetworkPolicyProto.mitm_enabled =
            // 3`), but v1.0 ships CONNECT-passthrough only; refuse a mitm
            // request rather than silently downgrade it to plaintext
            // passthrough (which is what leaving the flag unhandled does).
            if requested_policy.mitm_enabled {
                return Ok(Err(CreateRefusal::BadRequest(
                    "mitm_enabled is reserved for a future release and not supported in v1.0",
                )));
            }
            // gortyn/5.1 P5-12 (decision 3): fleet seats are recipe-only. A
            // raw create carries no `SshDial` id — there is no wire field
            // for one — so ANY `.mesh` row, well-formed or not, refuses here
            // before any backend work. The recipe path declares its seats
            // through `recipe_launch`, which minted their authority.
            let ssh_dial = match (origin, requested_policy.declares_mesh()) {
                (CreateOrigin::Raw, true) => {
                    return Ok(Err(CreateRefusal::BadRequest(
                        "fleet-seat (.mesh) destinations are recipe-only: declare the seat in \
                         a recipe and launch it with recipe_launch",
                    )));
                }
                (CreateOrigin::Raw, false) | (CreateOrigin::Recipe { ssh_dial: None }, false) => {
                    None
                }
                (CreateOrigin::Recipe { ssh_dial: Some(id) }, true) => Some(id),
                // `recipe_launch` pre-issues iff the resolved policy declares
                // a seat, so a mismatch is a launch bug: fail closed rather
                // than register a seat without its authority (or authority
                // with no seat).
                (CreateOrigin::Recipe { .. }, _) => {
                    return Ok(Err(CreateRefusal::BadRequest(
                        "a recipe's fleet-seat declaration and its SshDial capability disagree",
                    )));
                }
            };
            if network_policy_capability_id.is_empty() {
                return Ok(Err(CreateRefusal::BadRequest(
                    "a DnsAllowList sandbox requires network_policy_capability_id",
                )));
            }
            let np_pass = match check_supplied_capability_value(
                kernel,
                user_id,
                session_id,
                network_policy_capability_id,
                &CapabilityGrant::NetworkPolicy(requested_policy.clone()),
                "sandbox_create_network_policy",
            )
            .await?
            {
                Ok(p) => p,
                Err(r) => return Ok(Err(r.into())),
            };
            // gortyn/5.1 P5-1b: the pre-issued `SshDial` is value-checked
            // against EXACTLY the declared seats, so the id the backend
            // registers is one the create gate validated — the NetworkPolicy
            // precedent above. The required set is never empty: the empty
            // set is the lattice bottom and would pass against any dial
            // grant. `resolve_launch` already ran the shape rule, so the
            // check cannot fail on the recipe path; it stays a refusal.
            let ssh_dial = match ssh_dial {
                None => None,
                Some(id) => {
                    let seats = match requested_policy.check_mesh_shape() {
                        Ok(seats) => seats,
                        Err(CapabilityError::InvalidNetworkPolicy(msg)) => {
                            return Ok(Err(CreateRefusal::BadRequest(msg)));
                        }
                        Err(e) => return Err(e),
                    };
                    match check_supplied_capability_value(
                        kernel,
                        user_id,
                        session_id,
                        &id.0.to_string(),
                        &CapabilityGrant::SshDial {
                            target_device_uuids: seats,
                        },
                        "sandbox_create_ssh_dial",
                    )
                    .await?
                    {
                        Ok(pass) => Some(pass.capability_id()),
                        Err(r) => return Ok(Err(r.into())),
                    }
                }
            };
            EgressCapabilities {
                network_policy: Some(np_pass.capability_id()),
                ssh_dial,
            }
        }
        // None / DaemonOnly / Host (and any future non-egress mode):
        // no egress policy is requested, so a supplied cap id is an
        // evidently-confused client — reject rather than silently
        // ignore it. `NetworkingMode` is `#[non_exhaustive]`, so the
        // wildcard is required.
        _ => {
            if !network_policy_capability_id.is_empty() {
                return Ok(Err(CreateRefusal::BadRequest(
                    "network_policy_capability_id is only valid for a DnsAllowList sandbox",
                )));
            }
            if matches!(origin, CreateOrigin::Recipe { ssh_dial: Some(_) }) {
                return Ok(Err(CreateRefusal::BadRequest(
                    "a recipe's fleet-seat declaration and its SshDial capability disagree",
                )));
            }
            EgressCapabilities::default()
        }
    };
    let agent_mounts: Vec<_> = spec
        .mounts
        .iter()
        .filter_map(|mount| match mount {
            Mount::AgentSocket {
                capability_id,
                forward_target_device_uuid,
                forward_capability_id,
            } => Some((
                *capability_id,
                forward_target_device_uuid.clone(),
                *forward_capability_id,
            )),
            _ => None,
        })
        .collect();
    if agent_mounts.len() > 1 {
        return Ok(Err(CreateRefusal::BadRequest(
            "duplicate agent socket directive",
        )));
    }
    if !agent_mounts.is_empty() && spec.env.iter().any(|entry| entry.name == "SSH_AUTH_SOCK") {
        return Ok(Err(CreateRefusal::BadRequest(
            "SSH_AUTH_SOCK is supplied by the agent socket directive",
        )));
    }
    if let Some((capability, forward_target, forward_capability)) = agent_mounts.first() {
        let Some(id) = capability else {
            return Ok(Err(CreateRefusal::BadRequest(
                "agent socket requires a presence capability",
            )));
        };
        match check_supplied_capability_value(
            kernel,
            user_id,
            session_id,
            &id.0.to_string(),
            &CapabilityGrant::agent_brokering_presence(),
            "sandbox_create_agent_brokering",
        )
        .await?
        {
            Ok(_) => (),
            Err(refusal) => return Ok(Err(refusal.into())),
        }
        // gortyn/4.3 (P4-34): the forwarding half. Fields 2 and 3 are present
        // together or not at all, then the tag-29 capability is value-checked
        // against EXACTLY `{this spec's target}` — so a capability minted for
        // K1 behind a spec naming K2 refuses here, not at the door. The
        // requested set is never empty: the empty set is the lattice bottom
        // and would pass against any held forward capability.
        match (forward_target, forward_capability) {
            (None, None) => (),
            (Some(target), Some(forward_id)) => {
                match check_supplied_capability_value(
                    kernel,
                    user_id,
                    session_id,
                    &forward_id.0.to_string(),
                    &CapabilityGrant::AgentForward {
                        target_device_uuids: vec![target.clone()],
                    },
                    "sandbox_create_agent_forward",
                )
                .await?
                {
                    Ok(_) => (),
                    Err(refusal) => return Ok(Err(refusal.into())),
                }
            }
            _ => {
                return Ok(Err(CreateRefusal::BadRequest(
                    "agent socket forwarding needs both a target and its capability",
                )));
            }
        }
    }
    // AFTER both capability gates: an unauthorized caller learns nothing about
    // the files here.
    if let Some(e) = refused {
        return Ok(Err(CreateRefusal::SharedPath(e)));
    }
    // gortyn/2.2 P2-12 (threat-model N12): the advisory hook-path warn.
    // AFTER both capability gates — an unauthorized caller leaves no log
    // line — and in this shared core so `recipe_launch` is covered too.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    warn_on_ssh_hook_binds(
        &spec.mounts,
        &given,
        home_dir().as_deref(),
        exe_dir.as_deref(),
        kernel.state_dir.get().map(PathBuf::as_path),
        kernel.runtime_dir.get().map_or(&[], Vec::as_slice),
        kernel.ipc_socket_name.get().map(OsString::as_os_str),
    );
    let Some(registry) = kernel.sandbox_registry.as_ref() else {
        return Ok(Err(CreateRefusal::Unavailable));
    };
    match registry
        .create(pass, spec, user_id, owning_task, session_id, egress)
        .await
    {
        Ok(sandbox) => Ok(Ok(sandbox)),
        Err(e) => Ok(Err(CreateRefusal::Sandbox(e))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The IPC socket file name the daemon records beside the runtime dir.
    const IPC_SOCKET_NAME: &str = "proxenos-1000.sock";

    /// The warn over binds whose resolved path is the one given.
    fn warn_on_ssh_hook_binds(
        mounts: &[Mount],
        home: Option<&Path>,
        exe_dir: Option<&Path>,
        state_dir: Option<&Path>,
        runtime_dirs: &[PathBuf],
        ipc_socket_name: Option<&OsStr>,
    ) -> usize {
        super::warn_on_ssh_hook_binds(
            mounts,
            mounts,
            home,
            exe_dir,
            state_dir,
            runtime_dirs,
            ipc_socket_name,
        )
    }

    /// A look that gets no answer keeps its place until the answer comes. Until
    /// then one that finds no place is refused at the limit, without a look.
    #[tokio::test]
    async fn a_look_without_an_answer_keeps_its_place() {
        let one = Arc::new(Semaphore::new(1));
        assert_eq!(proxenos_ipc::SHARED_PATH_PLACES, 64);
        let limit = Duration::from_millis(50);
        let (answer, answered) = std::sync::mpsc::channel::<()>();
        let hangs = look_within(limit, &one, "/net/x".into(), move |path| {
            let _ = answered.recv();
            Ok(path.to_owned())
        });
        hangs.await.expect_err("no answer");
        let (looked, look) = std::sync::mpsc::channel::<()>();
        let next = look_within(limit, &one, "/y".into(), move |path| {
            let _ = looked.send(());
            Ok(path.to_owned())
        });
        let err = tokio::time::timeout(Duration::from_secs(3), next)
            .await
            .expect("the wait for a place ends at the limit")
            .expect_err("no place")
            .to_string();
        assert!(
            err.contains("\"/y\" cannot be checked: no answer within "),
            "{err}"
        );
        assert!(look.recv().is_err(), "no look was made");

        drop(answer);
        let _place = tokio::time::timeout(Duration::from_secs(10), one.acquire())
            .await
            .expect("the answer gives the place back")
            .unwrap();
    }

    /// A look that gets no answer is refused after the limit, and its thread ends
    /// when the answer comes. One that answers in time is not touched.
    #[tokio::test]
    async fn a_look_that_gets_no_answer_is_refused_after_the_limit() {
        let places = Arc::new(Semaphore::new(2));
        assert_eq!(SHARED_PATH_LIMIT, Duration::from_secs(30));
        let (answer, answered) = std::sync::mpsc::channel::<()>();
        let (ended, end) = tokio::sync::oneshot::channel();
        let look = look_within(
            Duration::from_millis(50),
            &places,
            "/net/x".into(),
            move |path| {
                let _ = answered.recv();
                let _ = ended.send(());
                Ok(path.to_owned())
            },
        );
        let err = tokio::time::timeout(Duration::from_secs(3), look)
            .await
            .expect("given up at the limit")
            .unwrap_err()
            .to_string();
        assert!(
            err.starts_with("cannot share \"/net/x\" with the sandbox: \"/net/x\" cannot be checked: no answer within "),
            "{err}"
        );
        drop(answer);
        tokio::time::timeout(Duration::from_secs(10), end)
            .await
            .expect("the look's thread ends with the answer")
            .unwrap();

        let seen = look_within(SHARED_PATH_LIMIT, &places, "/x".into(), |_| Ok("/y".into())).await;
        assert_eq!(seen.unwrap(), Path::new("/y"));
    }

    /// The hooks are spelled as the environment gives them, so a bind warns by
    /// the path the caller gave as well as by the resolved one, and once for both.
    #[test]
    fn a_bind_warns_by_either_of_its_spellings_once() {
        let bind = |host: &str| {
            [Mount::Bind {
                host: PathBuf::from(host),
                guest: PathBuf::from("/mnt"),
                readonly: false,
            }]
        };
        for (home, resolved, given, warns) in [
            ("/h/u", "/var/h/u/.ssh", "/h/u/.ssh", 1),
            ("/var/h/u", "/var/h/u/.ssh", "/h/u/.ssh", 1),
            ("/h/u", "/h/u/.ssh", "/h/u/.ssh", 1),
            ("/h/u", "/var/h/u/code", "/h/u/code", 0),
        ] {
            assert_eq!(
                super::warn_on_ssh_hook_binds(
                    &bind(resolved),
                    &bind(given),
                    Some(Path::new(home)),
                    None,
                    None,
                    &[],
                    None,
                ),
                warns,
                "home {home}, {resolved}, {given}"
            );
        }
    }

    /// byzantion/8.3: the wire→tier bridge. `NativeVm` is the one
    /// separate-kernel cell; everything else — `Unknown`, `Wasm`, and any
    /// future kind via the conservative wildcard — is the container tier.
    #[test]
    fn tier_of_maps_native_vm_to_separate_kernel() {
        assert_eq!(
            tier_of(SandboxKindRequest::NativeVm),
            IsolationTier::SeparateKernel
        );
        assert_eq!(
            tier_of(SandboxKindRequest::Unknown(1)),
            IsolationTier::Container
        );
        assert_eq!(tier_of(SandboxKindRequest::Wasm), IsolationTier::Container);
    }

    /// gortyn/2.2 P2-12 (threat-model N12): the overlap predicate is
    /// lexical and component-wise — a bind over `~`, `~/.ssh`, a child of
    /// `~/.ssh`, or `/` covers the ssh config dir; `.` and `..` components
    /// are collapsed without probing the filesystem; `~/.sshx` and a sibling
    /// project dir do not; the client-binary dir is checked the same way; an
    /// unresolvable path (`None`) is simply not checked. gortyn/3.2 S9: the
    /// daemon's state dir is the third hook — the dir itself, a sandbox's
    /// control dir under `sandbox-sockets/`, and a parent all cover it; a
    /// sibling sharing a prefix does not; unset ⇒ not checked. gortyn/4.4:
    /// the runtime dir is the fourth, by the same rule — and a runtime dir that
    /// IS the state dir (the e2e rigs' shape) names both.
    #[test]
    fn ssh_hook_overlaps_table() {
        let home = Path::new("/h/u");
        let exe_dir = Path::new("/opt/px/bin");
        let state = Path::new("/var/lib/px");
        let runtime = Path::new("/run/user/1000");
        type Row = (
            &'static str,
            Option<&'static Path>,
            Option<&'static Path>,
            Option<&'static Path>,
            Option<&'static Path>,
            &'static [&'static str],
        );
        // Every hook resolvable — the production shape.
        let full = |host: &'static str, expected: &'static [&'static str]| -> Row {
            (
                host,
                Some(home),
                Some(exe_dir),
                Some(state),
                Some(runtime),
                expected,
            )
        };
        let cases: Vec<Row> = vec![
            full("/h/u/.ssh", &[SSH_HOOK_CONFIG_DIR]),
            full("/h/u/.ssh/config.d", &[SSH_HOOK_CONFIG_DIR]),
            full("/h/u", &[SSH_HOOK_CONFIG_DIR]),
            full(
                "/",
                &[
                    SSH_HOOK_CONFIG_DIR,
                    SSH_HOOK_CLIENT_BINARY_DIR,
                    SSH_HOOK_STATE_DIR,
                    SSH_HOOK_RUNTIME_DIR,
                ],
            ),
            full("/h/u/.sshx", &[]),
            full("/h/u/project", &[]),
            full("/h/u/project/../.ssh", &[SSH_HOOK_CONFIG_DIR]),
            // The other direction of the same collapse, frozen: before
            // `..` was collapsed these two matched the hook by raw
            // component prefix and warned. Suppressing them is the
            // deliberate half of that change.
            full("/h/u/.ssh/../project", &[]),
            full("/opt/px/bin/../../other", &[]),
            // The root clamp: `..` above `/` stays at `/`, so a bind on
            // `/..` still covers everything.
            full(
                "/..",
                &[
                    SSH_HOOK_CONFIG_DIR,
                    SSH_HOOK_CLIENT_BINARY_DIR,
                    SSH_HOOK_STATE_DIR,
                    SSH_HOOK_RUNTIME_DIR,
                ],
            ),
            full("/opt/px/bin", &[SSH_HOOK_CLIENT_BINARY_DIR]),
            full("/opt/px", &[SSH_HOOK_CLIENT_BINARY_DIR]),
            full("/opt/px/bin/proxd", &[SSH_HOOK_CLIENT_BINARY_DIR]),
            full("/tmp/../opt/px/bin", &[SSH_HOOK_CLIENT_BINARY_DIR]),
            // The state-dir hook (gortyn/3.2 S9).
            full("/var/lib/px", &[SSH_HOOK_STATE_DIR]),
            full("/var/lib/px/sandbox-sockets/7f3c", &[SSH_HOOK_STATE_DIR]),
            full("/var/lib/px/proxenos.db", &[SSH_HOOK_STATE_DIR]),
            full("/var/lib", &[SSH_HOOK_STATE_DIR]),
            full("/var/lib/pxx", &[]),
            full("/var/lib/px/../pxx", &[]),
            // The runtime-dir hook (gortyn/4.4): the dir itself, the door or the
            // IPC socket inside it, and a parent all cover it; a sibling
            // sharing a prefix does not.
            full("/run/user/1000", &[SSH_HOOK_RUNTIME_DIR]),
            full(
                "/run/user/1000/proxenos-1000-agent.sock",
                &[SSH_HOOK_RUNTIME_DIR],
            ),
            full("/run/user/1000/proxenos-1000.sock", &[SSH_HOOK_RUNTIME_DIR]),
            full(
                "/run/user/1000/proj/../proxenos-1000.sock",
                &[SSH_HOOK_RUNTIME_DIR],
            ),
            full("/run/user", &[SSH_HOOK_RUNTIME_DIR]),
            full("/run/user/10000", &[]),
            full("/run/user/1000/../1001", &[]),
            // gortyn/4.6 review F-35: ONE-way. A bind BELOW the runtime dir
            // that names neither listener reaches neither (`$TMPDIR/proj` on
            // macOS, `/tmp/*` under the fallback) — not this hook.
            full("/run/user/1000/proj", &[]),
            full("/run/user/1000/proj/deep", &[]),
            full("/run/user/1000/other.sock", &[]),
            full("/run/user/1000/proxenos-1000.sock/x", &[]),
            // Coincident directories name BOTH hooks — one bind, two facts.
            (
                "/var/lib/px",
                Some(home),
                Some(exe_dir),
                Some(state),
                Some(state),
                &[SSH_HOOK_STATE_DIR, SSH_HOOK_RUNTIME_DIR],
            ),
            (
                "/var/lib/px",
                Some(home),
                Some(exe_dir),
                None,
                Some(runtime),
                &[],
            ),
            (
                "/run/user/1000",
                Some(home),
                Some(exe_dir),
                Some(state),
                None,
                &[],
            ),
            (
                "/h/u/.ssh",
                None,
                Some(exe_dir),
                Some(state),
                Some(runtime),
                &[],
            ),
            (
                "/opt/px/bin",
                Some(home),
                None,
                Some(state),
                Some(runtime),
                &[],
            ),
            ("/", None, None, None, None, &[]),
            // A relative bind never overlaps an absolute hook — and the
            // leading `./` is the ONLY way a `CurDir` component survives
            // (`Path::components` drops interior `.`), so that arm of the
            // normalizer cannot change an answer here. The wire door takes a
            // relative bind `host`; the warn also tests it as resolved, which
            // is absolute.
            full(".ssh", &[]),
            full("./.ssh", &[]),
        ];
        for (host, home, exe_dir, state_dir, runtime_dir, expected) in cases {
            let runtime_dirs: Vec<PathBuf> =
                runtime_dir.map(Path::to_path_buf).into_iter().collect();
            assert_eq!(
                ssh_hook_overlaps(
                    Path::new(host),
                    home,
                    exe_dir,
                    state_dir,
                    &runtime_dirs,
                    Some(IPC_SOCKET_NAME.as_ref()),
                ),
                expected,
                "host {host}"
            );
        }
        // No socket name recorded (a kernel-level rig): the directory and its
        // ancestors still match, a socket inside it is no longer nameable.
        let runtime_dirs = [runtime.to_path_buf()];
        for (host, expected) in [
            ("/run/user/1000", &[SSH_HOOK_RUNTIME_DIR][..]),
            ("/run/user", &[SSH_HOOK_RUNTIME_DIR][..]),
            ("/run/user/1000/proxenos-1000.sock", &[][..]),
        ] {
            assert_eq!(
                ssh_hook_overlaps(Path::new(host), None, None, None, &runtime_dirs, None),
                expected,
                "host {host}, no socket name"
            );
        }
        // The daemon records BOTH spellings of its runtime dir, because the
        // rule is lexical: macOS's `/var/folders/…` is `/private/var/folders/…`,
        // and a bind spelled the canonical way must still name the hook. ONE
        // hook, however many spellings match.
        let spellings = [
            PathBuf::from("/var/folders/pz/x/T"),
            PathBuf::from("/private/var/folders/pz/x/T"),
        ];
        for host in [
            "/var/folders/pz/x/T",
            "/private/var/folders/pz/x/T",
            "/private/var",
            "/private/var/folders/pz/x/T/proxenos-1000-agent.sock",
        ] {
            assert_eq!(
                ssh_hook_overlaps(
                    Path::new(host),
                    None,
                    None,
                    None,
                    &spellings,
                    Some(IPC_SOCKET_NAME.as_ref()),
                ),
                [SSH_HOOK_RUNTIME_DIR],
                "host {host}"
            );
        }
        // An alias in the BIND's own spelling is not resolved here: the warn
        // asks again with the resolved path.
        assert_eq!(
            ssh_hook_overlaps(
                Path::new("/var/run/user/1000"),
                None,
                None,
                None,
                &[PathBuf::from("/run/user/1000")],
                Some(IPC_SOCKET_NAME.as_ref()),
            ),
            [] as [&str; 0]
        );
    }

    /// Writable ssh hooks and state-directory binds in either mode warn once
    /// per bind. Read-only state binds expose live sockets even though they
    /// cannot rewrite files; a read-only bind over `~/.ssh` exposes the keys
    /// and has a warning of its own. A read-only client directory stays silent.
    #[test]
    fn warn_on_ssh_hook_binds_counts_writable_hooks_and_all_state_binds() {
        let home = Path::new("/h/u");
        let exe_dir = Path::new("/opt/px/bin");
        let state = Path::new("/var/lib/px");
        let runtime = Path::new("/run/user/1000");
        let bind = |host: &str, readonly: bool| Mount::Bind {
            host: PathBuf::from(host),
            guest: PathBuf::from("/mnt"),
            readonly,
        };
        let cases: &[(Vec<Mount>, usize)] = &[
            (vec![bind("/h/u/.ssh", true)], 1),
            // The rule is two-way: a file below it, and a folder above it.
            (vec![bind("/h/u/.ssh/id_ed25519", true)], 1),
            (vec![bind("/h/u", true)], 1),
            (vec![bind("/h/u/.sshx", true)], 0),
            (vec![bind("/h/u/.ssh", false)], 1),
            (vec![bind("/tmp/x", false)], 0),
            (
                vec![Mount::Tmpfs {
                    guest: PathBuf::from("/h/u/.ssh"),
                    size_bytes: 1,
                }],
                0,
            ),
            (vec![bind("/", false)], 1),
            (vec![bind("/var/lib/px", false)], 1),
            (vec![bind("/var/lib/px", true)], 1),
            (vec![bind("/var/lib/px/sandbox-sockets", true)], 1),
            (vec![bind("/var/lib", true)], 1),
            (vec![bind("/var/lib/pxx", true)], 0),
            (vec![bind("/opt/px/bin", true)], 0),
            // The sockets, and the keys.
            (vec![bind("/", true)], 2),
            (vec![bind("/var/lib/px/sandbox-sockets", false)], 1),
            (vec![bind("/var/lib/pxx", false)], 0),
            // The runtime dir (gortyn/4.4), read-only INCLUDED: connect(2) to
            // the IPC socket and the host agent door needs no write bit.
            (vec![bind("/run/user/1000", true)], 1),
            (vec![bind("/run/user/1000", false)], 1),
            (vec![bind("/run/user", true)], 1),
            (vec![bind("/run/user/10000", true)], 0),
            // gortyn/4.6 review F-35: a bind BELOW the runtime dir naming
            // neither listener is routine (`$TMPDIR/proj`), not N12 — in
            // either mode; one naming the door still warns.
            (vec![bind("/run/user/1000/proj", true)], 0),
            (vec![bind("/run/user/1000/proj", false)], 0),
            (
                vec![bind("/run/user/1000/proxenos-1000-agent.sock", true)],
                1,
            ),
            (
                vec![
                    bind("/h/u/.ssh", false),
                    bind("/opt/px/bin", false),
                    bind("/var/lib/px", false),
                    bind("/srv/data", false),
                    bind("/h/u", true),
                    bind("/var/lib/px", true),
                ],
                5,
            ),
        ];
        for (mounts, expected) in cases {
            assert_eq!(
                warn_on_ssh_hook_binds(
                    mounts,
                    Some(home),
                    Some(exe_dir),
                    Some(state),
                    &[runtime.to_path_buf()],
                    Some(IPC_SOCKET_NAME.as_ref()),
                ),
                *expected,
                "mounts {mounts:?}"
            );
        }
        assert_eq!(
            warn_on_ssh_hook_binds(&[bind("/", false)], None, None, None, &[], None),
            0,
            "nothing to check ⇒ nothing emitted"
        );
        assert_eq!(
            warn_on_ssh_hook_binds(
                &[bind("/var/lib/px", false)],
                Some(home),
                Some(exe_dir),
                None,
                &[runtime.to_path_buf()],
                Some(IPC_SOCKET_NAME.as_ref()),
            ),
            0,
            "an unset state dir is simply not checked"
        );
        assert_eq!(
            warn_on_ssh_hook_binds(
                &[bind("/run/user/1000", true)],
                Some(home),
                Some(exe_dir),
                Some(state),
                &[],
                Some(IPC_SOCKET_NAME.as_ref()),
            ),
            0,
            "an unset runtime dir is simply not checked"
        );
        // Per BIND, not per hook: the rigs' coincident directories warn once.
        for readonly in [true, false] {
            assert_eq!(
                warn_on_ssh_hook_binds(
                    &[bind("/var/lib/px", readonly)],
                    Some(home),
                    Some(exe_dir),
                    Some(state),
                    &[state.to_path_buf()],
                    Some(IPC_SOCKET_NAME.as_ref()),
                ),
                1,
                "one bind over a coincident state + runtime dir, readonly={readonly}"
            );
        }
    }

    /// gortyn/3.2 (ADR 0037 D5): in an agent-brokered sandbox a bind
    /// covering `~/.ssh` warns READ-ONLY INCLUDED — a mounted config
    /// carrying `IdentityAgent` shadows the brokered socket. That is one more
    /// warning than the same bind gets without the directive; a writable
    /// `.ssh` bind in a brokered sandbox names both hazards. State-directory
    /// binds warn in either mode regardless of agent brokering, because
    /// read-only mounts also expose their sockets.
    #[test]
    fn agent_brokered_sandboxes_warn_on_ssh_binds_read_only_included() {
        let home = Path::new("/h/u");
        let exe_dir = Path::new("/opt/px/bin");
        let state = Path::new("/var/lib/px");
        let bind = |host: &str, readonly: bool| Mount::Bind {
            host: PathBuf::from(host),
            guest: PathBuf::from("/mnt"),
            readonly,
        };
        let agent = || Mount::AgentSocket {
            capability_id: Some(CapabilityId(Uuid::new_v4())),
            forward_target_device_uuid: None,
            forward_capability_id: None,
        };
        let cases: &[(Vec<Mount>, usize)] = &[
            (vec![bind("/h/u/.ssh", true), agent()], 2),
            (vec![bind("/h/u/.ssh", true)], 1),
            (vec![bind("/h/u/.ssh", false), agent()], 2),
            (vec![bind("/h/u/.ssh", false)], 1),
            (vec![bind("/h/u/.ssh/config.d", true), agent()], 2),
            (vec![bind("/h/u", true), agent()], 2),
            (vec![bind("/tmp/x", true), agent()], 0),
            (vec![bind("/opt/px/bin", true), agent()], 0),
            (vec![bind("/opt/px/bin", false), agent()], 1),
            (vec![bind("/var/lib/px", true), agent()], 1),
            (vec![bind("/", true), agent()], 3),
            (vec![bind("/var/lib/px", false), agent()], 1),
            (vec![agent()], 0),
            (
                vec![
                    bind("/h/u/.ssh", true),
                    bind("/srv/data", false),
                    agent(),
                    Mount::DaemonSocket,
                ],
                2,
            ),
        ];
        for (mounts, expected) in cases {
            assert_eq!(
                warn_on_ssh_hook_binds(mounts, Some(home), Some(exe_dir), Some(state), &[], None),
                *expected,
                "mounts {mounts:?}"
            );
        }
        assert_eq!(
            warn_on_ssh_hook_binds(
                &[bind("/h/u/.ssh", true), agent()],
                None,
                Some(exe_dir),
                Some(state),
                &[],
                Some(IPC_SOCKET_NAME.as_ref()),
            ),
            0,
            "no home to check ⇒ nothing emitted"
        );
    }

    /// Count actual WARN events as well as the helper's return value: deleting
    /// the tracing call while retaining `emitted += 1` must not remain green.
    #[derive(Default)]
    struct HookWarnings(std::sync::Mutex<Vec<std::collections::BTreeMap<String, String>>>);

    impl tracing::Subscriber for HookWarnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            metadata.target() == module_path!().strip_suffix("::tests").unwrap()
                && *metadata.level() == tracing::Level::WARN
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            #[derive(Default)]
            struct Fields(std::collections::BTreeMap<String, String>);
            impl tracing::field::Visit for Fields {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    self.0.insert(field.name().to_owned(), format!("{value:?}"));
                }
            }
            let mut fields = Fields::default();
            event.record(&mut fields);
            self.0.lock().unwrap().push(fields.0);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[test]
    fn read_only_state_binds_emit_a_socket_warning_without_agent_brokering() {
        let state = Path::new("/var/lib/px");
        let runtime = Path::new("/run/user/1000");
        for brokered in [false, true] {
            // (the bind, what the WARN's `covers` field must name)
            for (host, covers) in [
                ("/var/lib/px", r#"["state_dir"]"#),
                ("/var/lib/px/sandbox-sockets/peer", r#"["state_dir"]"#),
                ("/var/lib", r#"["state_dir"]"#),
                // gortyn/4.4: the runtime dir, where the host agent door is.
                ("/run/user/1000", r#"["runtime_dir"]"#),
                ("/run/user", r#"["runtime_dir"]"#),
                // Both at once — and NOT the ssh hook `/` also covers: what a
                // read-only bind over `~/.ssh` gives away is another line's.
                ("/", r#"["state_dir", "runtime_dir"]"#),
            ] {
                let mut mounts = vec![Mount::Bind {
                    host: host.into(),
                    guest: "/mounted-state".into(),
                    readonly: true,
                }];
                if brokered {
                    mounts.push(Mount::AgentSocket {
                        capability_id: Some(CapabilityId(Uuid::new_v4())),
                        forward_target_device_uuid: None,
                        forward_capability_id: None,
                    });
                }
                let warnings = std::sync::Arc::new(HookWarnings::default());
                // No home: the brokered `~/.ssh` WARN is another test's.
                let count = tracing::subscriber::with_default(warnings.clone(), || {
                    warn_on_ssh_hook_binds(
                        &mounts,
                        None,
                        None,
                        Some(state),
                        &[runtime.to_path_buf()],
                        Some(IPC_SOCKET_NAME.as_ref()),
                    )
                });
                assert_eq!(count, 1, "readonly {host}, brokered={brokered}");
                let rows = warnings.0.lock().unwrap();
                assert_eq!(rows.len(), 1, "the WARN itself must be emitted");
                assert_eq!(rows[0]["host"], host);
                assert_eq!(rows[0]["guest"], "/mounted-state");
                assert_eq!(rows[0]["covers"], covers, "{host}");
                assert!(rows[0]["message"].contains("read-only"));
                assert!(rows[0]["message"].contains("socket"));
                assert!(rows[0]["message"].contains("host agent door"));
                assert!(rows[0]["message"].contains("session-wide"));
            }
        }
    }

    /// A read-only bind over `~/.ssh` warns that the sandbox can read the keys,
    /// in a WARN that names the bind; one over the client's directory, which
    /// holds nothing secret, does not warn.
    #[test]
    fn a_read_only_bind_over_the_ssh_directory_warns_that_the_keys_can_be_read() {
        for (host, warns) in [("/h/u/.ssh", true), ("/h/u", true), ("/opt/px/bin", false)] {
            let mounts = [Mount::Bind {
                host: host.into(),
                guest: "/mounted".into(),
                readonly: true,
            }];
            let warnings = std::sync::Arc::new(HookWarnings::default());
            let count = tracing::subscriber::with_default(warnings.clone(), || {
                warn_on_ssh_hook_binds(
                    &mounts,
                    Some(Path::new("/h/u")),
                    Some(Path::new("/opt/px/bin")),
                    None,
                    &[],
                    None,
                )
            });
            let rows = warnings.0.lock().unwrap();
            assert_eq!(
                (count, rows.len()),
                if warns { (1, 1) } else { (0, 0) },
                "{host}"
            );
            if warns {
                assert_eq!(rows[0]["host"], host);
                assert_eq!(rows[0]["guest"], "/mounted");
                assert!(rows[0]["message"].contains("read-only"));
                assert!(rows[0]["message"].contains("private keys"));
            }
        }
    }

    /// `home_dir` reads the operator's home from the environment (`HOME` on
    /// Unix, `USERPROFILE` on Windows) — the value the create path hands to
    /// `warn_on_ssh_hook_binds`; a stub returning `None` or an empty path
    /// would silently disable the `~/.ssh` half of the check.
    #[test]
    fn home_dir_reads_the_operator_home_from_the_environment() {
        #[cfg(unix)]
        let expected = std::env::var_os("HOME").map(PathBuf::from);
        #[cfg(windows)]
        let expected = std::env::var_os("USERPROFILE").map(PathBuf::from);
        let home = home_dir();
        assert_eq!(home, expected);
        assert!(
            home.as_deref().is_some_and(|h| !h.as_os_str().is_empty()),
            "the test environment must carry a home directory"
        );
    }
}
