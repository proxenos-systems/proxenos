// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The HOST-side forwarding door (gortyn/4.4): the seat's own
//! agent socket — the IPC socket's sibling in the runtime directory
//! (`proxenos_ipc::agent_door_socket_path`) — whose keys are another seat's.
//! On Windows (gortyn/8.3) it is the daemon pipe's `-agent` twin
//! (`proxenos_ipc::agent_door_pipe_name`); see the pipe section at the end.
//!
//! It lives BESIDE the IPC socket, never under the state dir, because its only
//! admission gate is uid equality: an owner-authority listener must not be
//! reachable more widely than the IPC listener is, and the state dir is a
//! directory N12 lets an operator share with a sandbox (see `peer_verdict`,
//! Unix-only like the socket's bind; the pipe twin's gates are
//! `pipe_client_refusal`'s).
//!
//! This module is
//! the door's AUTHORITY — who may ask, and under which two capabilities. The
//! bytes are [`super::forward`]'s, unchanged: the host door is a second ASKER
//! of the one driver, never a second driver.
//!
//! # The config key declares the socket; the OWNER supplies the authority
//!
//! `ssh_agent_forward_seat` names WHICH key-holding seat this door forwards
//! to. It grants nothing. The authority is an ordinary pair of capabilities
//! the owner issues through the ordinary `IssueCapability` door — a User-bound
//! `AgentBrokering` (tag 28) and a User-bound `AgentForward` covering the
//! configured seat (tag 29) — which is why no daemon code path mints a
//! capability and why revocation is the ordinary `cap revoke` (decision 14,
//! ruling 5; the engine requires an issuing session and the store's
//! `issued_by_session` is `NOT NULL`, so daemon minting was never available
//! without a rebuild migration and invented pair semantics).
//!
//! # Chosen per REQUEST, and the engine stays the judge
//!
//! [`HostDoor::armed_pair`] finds CANDIDATES; `check` decides. Nothing is
//! cached across a request, so revoking either half refuses the next request
//! on an already-open connection — which is what P4-49 asks for, and what a
//! per-connection "armed" flag would quietly break. A row revoked between the
//! list and the check fails the check: the race is closed for that request,
//! never retried onto the next candidate.
//!
//! # Where ownership is enforced
//!
//! In exactly ONE place: the `owner_user` bind of the store's query. The
//! engine's `check` deliberately does not compare `owner_user` against
//! anything — binding is its axis, and a User-bound capability satisfies any
//! caller's binding (`check_binding`'s fall-through). So a second Rust-side
//! ownership test here would be a second gate on the same property, and no
//! single splice could then red the "another user's pair" pin.
//!
//! # The socket, and what its mode does and does not buy (P4-51)
//!
//! "Never connectable at a wider mode" rests on the VERIFIED 0700 PARENT, not
//! on the socket's own mode. Between `bind(2)` and the `chmod` the socket does
//! exist at the umask's mode — but no other uid can RESOLVE the path to reach
//! it, because the runtime directory is proved to be a real directory owned by
//! this uid with `mode & 0o077 == 0` before the bind is attempted. That is
//! what makes bind-then-chmod safe here, and it is why a wide parent REFUSES
//! rather than being tightened: the parent is the runtime directory
//! (`XDG_RUNTIME_DIR`, the per-user `TMPDIR`, or the `/tmp` fallback), which
//! is not this daemon's to create or chmod — a root daemon under the `/tmp`
//! fallback would pass the owner check and chmod `/tmp` itself.
//!
//! Two alternatives were rejected with reasons. **Temp-name + rename** (the
//! guest entrypoint's shape) has the SAME window under its temp name, which
//! its own doc says; it adds a second name to clean up, a longer `sun_path`
//! against a limit this path already tests, a silent atomic displacement of a
//! live foreign socket, and it leans on rename-a-bound-socket semantics proven
//! only on Linux. **`umask`** is process-global in a multi-threaded daemon and
//! nothing in `crates/` touches it.
//!
//! The door's whole byte path is this one socket. Everything the accept loop
//! admits goes to [`super::open_door`]'s handle, which drives at most
//! `AGENT_DRIVEN_LIMIT` connections with `AGENT_QUEUE_DEPTH` queued — so the
//! host door's concurrent stream cap is P4-45's, structurally, exactly as a
//! sandbox door's is. It is ANOTHER door beside a seat's sandbox doors, which
//! is `docs/future/0122`'s open item; 4.4 invents no coefficient.

// The door's binds (the Unix socket; since gortyn/8.3 the Windows pipe twin)
// and the Unix peer reader are the users.
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use proxenos_capabilities::{Capability, CapabilityEngine, CapabilityGrant};
use proxenos_kernel::GrantPlane;
use proxenos_types::{CapabilityId, UserId};
use time::OffsetDateTime;

/// The two `grant_kind` discriminants the selector asks the store for. The
/// filter is applied to the stored column before any payload is decoded, so a
/// row of some OTHER kind that this build cannot decode cannot fail the
/// lookup.
const ARMED_KINDS: &[&str] = &["agent_brokering", "agent_forward"];

/// The operation summary on this door's `capability.checked` rows. The LOCAL
/// and sandbox-forwarding doors write `agent_request`; this one is named
/// apart, because it is the one check site in the tree with no calling
/// session and a human's own capability under it.
pub(crate) const HOST_DOOR_OPERATION: &str = "ssh_agent_forward_door";

/// The `agent.connection_closed` reason when the host door's LISTENER is shut
/// — the host-side twin of a sandbox door's `sandbox_closed`. Reserved in
/// `audit_events.proto` since gortyn/4.2 and first produced here.
pub(crate) const DOOR_CLOSED: &str = "door_closed";

/// What an operator must run to arm this door, rendered into the unarmed
/// WARN so the fix is in the log rather than in a document.
///
/// LOCKSTEP with `proxenos-test-client`'s clap spelling, byte for byte: the
/// verb is `CapCommand::ArmAgentForward`, and its test
/// `the_arm_command_the_daemon_prints_is_this_subcommand` reads THIS file and
/// asserts the const equals the rendered subcommand path — so a rename on
/// either side reds there. (A CLI string does not belong in `proxenos-types`
/// with one producer and one consumer.)
const ARM_COMMAND: &str = "proxenos-test-client cap arm-agent-forward";

/// The host door's authority, and the state that keeps its log honest.
///
/// It holds no capability id: an armed pair is re-found per request. What it
/// does hold is the seat it was configured for and the WARN latch below.
pub(crate) struct HostDoor {
    /// The key-holding seat, exactly as `ssh_agent_forward_seat` spelled it.
    /// Never canonicalized — the refusal at startup is P4-33b's rule.
    pub(crate) target_device_uuid: String,
    /// Whether the CURRENT unarmed streak has already been WARNed about.
    ///
    /// Edge-latched rather than logged once at startup: a door armed at boot
    /// and disarmed by a `cap revoke` an hour later must still say so, and a
    /// startup-only line cannot. Edge-latched rather than per-request: a
    /// client walking its keys asks several times a second, and an unarmed
    /// door would otherwise fill the log with one operator mistake.
    warned: AtomicBool,
}

/// The pair one request is judged under, with the owner that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArmedPair {
    /// The seat's owner — this door's rows' actor.
    pub(crate) owner: UserId,
    /// The User-bound tag-28 `AgentBrokering` half.
    pub(crate) presence: CapabilityId,
    /// The User-bound tag-29 `AgentForward` half covering the seat.
    pub(crate) forward: CapabilityId,
}

/// The door has no authority for this request.
///
/// It carries the owner the selector READ while finding that out, rather than
/// leaving the refusal to re-read it: `observe_subject` latches the seat's
/// subject on a first connection, so a re-read could name an owner the
/// verdict never saw. One read, threaded — the row then reports the state the
/// decision was actually made under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unarmed {
    /// `None` on a seat that has never accepted a client, whose `users` table
    /// is still empty. Nothing is created to fill it: resolving the daemon's
    /// own uid through `get_or_create_local_user` would claim the single-user
    /// slot for whoever proxd runs as — root, under a system launcher — and
    /// permanently `AutoCreateRefused` the real operator.
    pub(crate) owner: Option<UserId>,
}

impl HostDoor {
    pub(crate) fn new(target_device_uuid: String) -> Self {
        Self {
            target_device_uuid,
            warned: AtomicBool::new(false),
        }
    }

    /// The seat's owner user, as the grant plane names it right now; `None` on
    /// a seat that has never accepted a client. Read per request by
    /// [`Self::armed_pair`], and once at a host connection's ENTRY so that a
    /// connection which never sends a request still names the owner on its
    /// close row.
    pub(crate) fn owner(plane: &GrantPlane) -> Option<UserId> {
        plane
            .subject_user()
            .as_deref()
            .and_then(|subject| uuid::Uuid::parse_str(subject).ok())
            .map(UserId)
    }

    /// The owner's live armed pair for this door's seat, chosen fresh.
    ///
    /// A list error is an `Unarmed`, not a pass: the door fails CLOSED on a
    /// store it cannot read.
    pub(crate) async fn armed_pair(
        &self,
        capabilities: &dyn CapabilityEngine,
        plane: &GrantPlane,
    ) -> Result<ArmedPair, Unarmed> {
        let Some(owner) = Self::owner(plane) else {
            self.warn_unarmed("this seat has no owner user yet");
            return Err(Unarmed { owner: None });
        };
        let rows = match capabilities.list_live_user_bound(owner, ARMED_KINDS).await {
            Ok(rows) => rows,
            Err(error) => {
                self.warn_unarmed("the capability store could not be read");
                tracing::debug!(target: "agent", %error, "host door capability lookup failed");
                return Err(Unarmed { owner: Some(owner) });
            }
        };
        match pick_pair(&rows, &self.target_device_uuid, OffsetDateTime::now_utc()) {
            Some((presence, forward)) => {
                // A full pair resets the latch, so the NEXT disarming warns.
                self.warned.store(false, Ordering::Relaxed);
                Ok(ArmedPair {
                    owner,
                    presence,
                    forward,
                })
            }
            None => {
                self.warn_unarmed("no live owner-issued pair covers this seat");
                Err(Unarmed { owner: Some(owner) })
            }
        }
    }

    /// The first refusal of a streak at WARN, the rest at debug.
    fn warn_unarmed(&self, why: &'static str) {
        let arm = format!("{ARM_COMMAND} {}", self.target_device_uuid);
        if self.warned.swap(true, Ordering::Relaxed) {
            tracing::debug!(
                target: "agent",
                seat = %self.target_device_uuid,
                why,
                "the host agent door is not armed"
            );
        } else {
            tracing::warn!(
                target: "agent",
                seat = %self.target_device_uuid,
                why,
                arm = %arm,
                "the host agent door is configured but NOT ARMED — every request is \
                 refused until the owner issues the pair; run the arm command"
            );
        }
    }
}

/// The two halves, chosen INDEPENDENTLY, over rows the store has already
/// narrowed to this owner's live User-bound capabilities of the two kinds.
///
/// PURE, so its twins can table-drive and property-drive it on every lane
/// (Windows included since gortyn/8.1).
///
/// # Independently, and why that is the point
///
/// Tag 28 carries no seat, so one live `AgentBrokering` qualifies for every
/// seat the operator ever arms; tag 29 is per-seat. Requiring the two to have
/// been issued together would make "arm seat B" force "disarm seat A", which
/// is exactly the A→B→A story decision 14 is phrased in halves to support.
///
/// # Coverage is the ENGINE's own lattice
///
/// `is_at_most_as_permissive_as` with a required value of exactly
/// `{the seat}` — never a hand-rolled containment test, and never the empty
/// set. An empty `target_device_uuids` is the lattice BOTTOM and is vacuously
/// covered by every `AgentForward` capability, including one minted for a
/// completely different seat. Asking the engine the same question the
/// subsequent `check` will ask is also what makes a selected capability
/// unable to fail that check for coverage.
///
/// # Expiry before the pick, never after
///
/// An expired row is dropped FIRST. Filtering afterwards would let an expired
/// oldest half shadow a live newer one for as long as the expired row exists
/// — the door would refuse while a perfectly good pair sat behind it.
///
/// # Oldest, deterministically, in Rust
///
/// `(issued_at, id)`, compared as a timestamp and a uuid rather than as text:
/// `format_rfc3339` emits variable-width fractional seconds, so the column's
/// lexical order is not its time order. The pick is deterministic so that two
/// requests a millisecond apart name the same pair on their rows.
pub(crate) fn pick_pair(
    rows: &[Capability],
    target: &str,
    now: OffsetDateTime,
) -> Option<(CapabilityId, CapabilityId)> {
    let required = CapabilityGrant::AgentForward {
        target_device_uuids: vec![target.to_owned()],
    };
    let live = || {
        rows.iter()
            .filter(|cap| cap.expires_at.is_none_or(|expiry| expiry > now))
    };
    let presence = oldest(live().filter(|cap| {
        use proxenos_capabilities::Attenuable as _;
        CapabilityGrant::agent_brokering_presence().is_at_most_as_permissive_as(&cap.grant)
    }))?;
    let forward = oldest(live().filter(|cap| {
        use proxenos_capabilities::Attenuable as _;
        required.is_at_most_as_permissive_as(&cap.grant)
    }))?;
    Some((presence, forward))
}

/// The oldest capability by `(issued_at, id)`; `None` on an empty iterator.
fn oldest<'a>(mut candidates: impl Iterator<Item = &'a Capability>) -> Option<CapabilityId> {
    let mut best = candidates.next()?;
    for cap in candidates {
        if (cap.issued_at, cap.id.0) < (best.issued_at, best.id.0) {
            best = cap;
        }
    }
    Some(best.id)
}

// ---- the socket (P4-51) --------------------------------------------------------

/// The socket's mode. `proxenos_ipc`'s `SOCKET_MODE` is private to that crate,
/// so this is declared rather than imported; the two are the same number for
/// the same reason.
#[cfg(unix)]
const DOOR_SOCKET_MODE: u32 = 0o600;

/// How long the stale-socket probe waits for an answer before concluding that
/// nothing is listening. The broker's `UPSTREAM_PROBE_DEADLINE` mould: a live
/// local socket answers `connect(2)` in microseconds, and a path whose peer
/// never answers must not hold startup.
#[cfg(unix)]
const STALE_PROBE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// A bound host-door socket, and the identity it will check before unlinking.
///
/// Dropping it unlinks the path — but ONLY if the path still names the inode
/// this listener bound. A daemon that lingers past a restart would otherwise
/// unlink its successor's socket and leave a door that answers nothing, which
/// is indistinguishable from an unset key. The listener is still open while
/// the check runs, so its inode number cannot have been recycled onto a
/// successor's socket — which is what makes the identity comparison mean
/// something (see the Drop).
#[cfg(unix)]
pub(crate) struct DoorSocket {
    listener: Option<tokio::net::UnixListener>,
    path: PathBuf,
    /// `(dev, ino)` of the socket this listener actually bound.
    identity: (u64, u64),
    /// The uid every peer is compared against, captured at bind.
    daemon_uid: u32,
    /// This process's pid, captured at bind: the one peer the door refuses
    /// at its own uid (see [`run_door_accept_loop`]).
    daemon_pid: i32,
}

#[cfg(all(test, unix))]
impl DoorSocket {
    /// Every in-process test client presents THIS process's pid, so a test
    /// that needs an admitted peer names some other pid as the daemon's.
    pub(super) fn with_daemon_pid(mut self, pid: i32) -> Self {
        self.daemon_pid = pid;
        self
    }
}

/// A [`DoorSocket`] over one end of a connected socket PAIR, whose `accept(2)`
/// the kernel refuses with `EINVAL` — which `proxenos_ipc` classifies FATAL.
/// Writing a byte on the returned peer makes it readable, so the loop meets
/// the fault at once.
///
/// `shutdown(2)` on a real listener is NOT an injection: tokio's non-blocking
/// accept then sees `EAGAIN`, clears readiness and parks forever. Measured
/// 2026-09-19: macOS 27.0 returns `EINVAL` here exactly as Linux does, so this
/// needs no platform gate.
#[cfg(all(test, unix))]
pub(super) fn fatal_door_socket() -> (DoorSocket, std::os::unix::net::UnixStream) {
    let (ours, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let listener = std::os::unix::net::UnixListener::from(std::os::fd::OwnedFd::from(ours));
    listener.set_nonblocking(true).unwrap();
    let socket = DoorSocket {
        listener: Some(tokio::net::UnixListener::from_std(listener).unwrap()),
        // A path nothing ever created, so the Drop's stat finds nothing and
        // the identity check has nothing to unlink.
        path: PathBuf::from("/nonexistent/proxenos-fatal-door.sock"),
        identity: (0, 0),
        daemon_uid: 0,
        daemon_pid: own_pid(),
    };
    (socket, peer)
}

#[cfg(unix)]
impl Drop for DoorSocket {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt as _;
        match std::fs::symlink_metadata(&self.path) {
            Ok(meta) if (meta.dev(), meta.ino()) == self.identity => {
                if let Err(error) = std::fs::remove_file(&self.path) {
                    tracing::warn!(
                        target: "agent",
                        path = %self.path.display(),
                        %error,
                        "could not remove the host agent door's socket"
                    );
                }
            }
            Ok(_) => tracing::warn!(
                target: "agent",
                path = %self.path.display(),
                "the host agent door's path no longer names the socket this daemon \
                 bound; leaving it alone rather than unlinking a successor's"
            ),
            // Already gone: nothing to do and nothing to say.
            Err(_) => {}
        }
        // The listener outlives the unlink ON PURPOSE, and the order is pinned
        // structurally (`the_unlink_lexically_precedes_the_listener_drop`).
        // What holding it open buys is NOT a hold on the name — an open
        // listener places none, and the unlink acts on the PATH, so another
        // process can still replace the name between the stat and the unlink.
        // It keeps this socket's INODE NUMBER from being recycled: close the
        // listener first and the freed inode is reused by the very next socket
        // bound in the directory (measured on ext4: 200/200 closed-first,
        // 0/200 held), so a successor's socket would carry THIS identity and
        // the check above would unlink it. Held open, a `(dev, ino)` match can
        // only be this daemon's own socket.
        drop(self.listener.take());
    }
}

/// The door's path: the sibling of the IPC socket at `socket_path`. The ONE
/// derivation is `proxenos_ipc`'s; this only phrases the daemon's refusal for a
/// socket path with no file name, which no real runtime directory produces.
#[cfg(unix)]
pub(crate) fn door_path_beside(socket_path: &Path) -> anyhow::Result<PathBuf> {
    proxenos_ipc::agent_door_socket_path(socket_path).ok_or_else(|| {
        anyhow::anyhow!(
            "the daemon's socket path {} has no file name, so the host agent door \
             has no sibling to bind beside it",
            socket_path.display()
        )
    })
}

/// Bind the host door's socket at `path` — the IPC socket's sibling.
///
/// Order, and every step's authority:
///
/// 1. The parent is NEVER created and NEVER chmodded: it is the runtime
///    directory, which exists before this daemon and is not its own.
/// 2. The parent is VERIFIED by `symlink_metadata`: a real directory, owned by
///    this uid, with no group or other bits. Anything else REFUSES and names
///    `XDG_RUNTIME_DIR` — a symlink would let any process at this uid aim the
///    bind, and the unlink, somewhere else; a foreign owner or a wide mode
///    (the `/tmp` fallback is both) is not a boundary the door can stand on,
///    and it is left byte-unchanged.
/// 3. The path is classified BEFORE the bind, whenever anything is already
///    there — and that ordering is load-bearing, not tidiness. On XNU,
///    `bind(2)` FOLLOWS a symlink: a dangling link at this path does NOT
///    raise `AddrInUse`, it silently creates the socket at the link's target
///    (Linux refuses with `EADDRINUSE` instead). So a bind-first design would,
///    on macOS, have bound a live door at a path of somebody else's choosing
///    and only then noticed. Anything that is not a socket refuses
///    ([`classify_door_path`], which `main` also runs before any state is
///    touched); a socket is probed, and one with a LIVE listener is WARNed
///    about before it is unlinked, because a live peer there is either a
///    second daemon or something impersonating this door.
/// 4. The bind. `AddrInUse` now means a genuine race — another process took
///    the name between the classification and the bind — and it REFUSES
///    rather than looping to fight for it.
/// 5. `chmod` 0600, then verify the result is a socket, owned by this uid, at
///    exactly that mode, and record its `(dev, ino)` for the Drop above.
#[cfg(unix)]
pub(crate) async fn bind_door_socket(path: &Path, daemon_uid: u32) -> anyhow::Result<DoorSocket> {
    use anyhow::Context as _;

    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("the host agent door's socket path has no parent"))?;
    verify_parent(parent, daemon_uid)?;
    clear_stale_socket(path).await?;

    let listener = tokio::net::UnixListener::bind(path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AddrInUse {
                // Something took the name between the classification above and
                // this call. Refuse rather than loop: a second process competing
                // for this path is a fact to report, not a race to win.
                anyhow::anyhow!(
                    "the host agent door's path {} was taken between checking it and \
                 binding it — another proxd, or a process racing for the name. \
                 Refusing rather than competing for it.",
                    path.display()
                )
            } else {
                anyhow::Error::new(error)
            }
        })
        .with_context(|| format!("bind the host agent door at {}", path.display()))?;

    let identity = chmod_and_verify(path, daemon_uid)?;
    Ok(DoorSocket {
        listener: Some(listener),
        path: path.to_path_buf(),
        identity,
        daemon_uid,
        daemon_pid: own_pid(),
    })
}

/// This process's pid in the width the peer credential reports it.
fn own_pid() -> i32 {
    pid_to_compare(std::process::id())
}

/// A pid in the width the door compares, by THE conversion `proxenos_ipc`
/// gives a named-pipe client's pid ([`proxenos_ipc::client_pid_i32`],
/// gortyn/phase-8 review W20; called, not re-implemented, since the #667
/// round): `try_from`, never a wrap or a saturation. A pid that does not fit
/// is that conversion's `Err`, read here as `-1`, a value it never yields —
/// a client of such a pid is dropped there as pid-unreadable — so no client
/// can equal it. (Before, this saturated to `i32::MAX` while the client side
/// wrapped, and the two could disagree past 2^31.) Unix pids always fit.
/// Pure, so its table runs on every lane.
pub(crate) fn pid_to_compare(pid: u32) -> i32 {
    proxenos_ipc::client_pid_i32(pid).unwrap_or(-1)
}

/// A real directory, owned by this uid, with no group or other bits — VERIFIED,
/// never repaired. Every refusal names the remedy, because the directory is
/// chosen by the daemon's environment and not by anything in its config.
///
/// Pure over the filesystem, so `main` ALSO runs it early, beside the
/// `sun_path` refusal and before any state is touched: at the bind it would
/// fire only after `reconcile_at_startup` had orphaned every live sandbox, and
/// under a restart loop that is an orphan-and-die cycle whose message talks
/// about a door. The bind's call stays the authoritative one.
#[cfg(unix)]
pub(crate) fn verify_parent(parent: &Path, daemon_uid: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    const REMEDY: &str = "The host agent door is bound beside the daemon's own socket, in \
         the runtime directory: set XDG_RUNTIME_DIR (or, where it is unset, TMPDIR) to a \
         real directory owned by this user at mode 0700.";

    // An exported-but-EMPTY `XDG_RUNTIME_DIR` is `Some("")`, not unset, so the
    // daemon's socket path is relative and its parent is the empty path.
    if !parent.is_absolute() {
        anyhow::bail!(
            "the daemon's runtime directory is {:?}, which is not an absolute path — \
             XDG_RUNTIME_DIR (or TMPDIR) is set but empty or relative. {REMEDY}",
            parent.display().to_string()
        );
    }
    let meta = std::fs::symlink_metadata(parent).map_err(|error| {
        anyhow::anyhow!(
            "cannot inspect the daemon's runtime directory {}: {error}. {REMEDY}",
            parent.display()
        )
    })?;
    if meta.file_type().is_symlink() {
        anyhow::bail!(
            "the daemon's runtime directory {} is a SYMLINK, and a symlink is refused \
             without being resolved: a link this uid could re-aim would aim the host \
             agent door's bind — and its unlink — at a path of someone's choosing. On \
             macOS `/tmp` and `/var` are system symlinks, so point TMPDIR at the \
             per-user directory (`getconf DARWIN_USER_TEMP_DIR`), not at `/tmp`. \
             {REMEDY}",
            parent.display()
        );
    }
    if !meta.is_dir() {
        anyhow::bail!(
            "the daemon's runtime directory {} exists but is not a directory. {REMEDY}",
            parent.display()
        );
    }
    if meta.uid() != daemon_uid {
        anyhow::bail!(
            "the daemon's runtime directory {} is owned by uid {}, not this daemon's \
             uid {daemon_uid}. Every peer that reaches the host agent door is trusted \
             as this uid, so a directory another user controls is not a boundary the \
             door can stand on. {REMEDY}",
            parent.display(),
            meta.uid()
        );
    }
    let mode = meta.permissions().mode() & 0o7777;
    if mode & 0o077 != 0 {
        // REFUSED, never tightened: the directory is not this daemon's. Under
        // the `/tmp` fallback a root daemon passes the owner check above, and
        // a tighten arm here would chmod `/tmp` to 0700.
        anyhow::bail!(
            "the daemon's runtime directory {} is at mode {mode:o}: group- or \
             world-accessible. Between bind(2) and the chmod the host agent door's \
             socket exists at the umask's mode, and only a private parent keeps \
             another uid from reaching it. It is left unchanged. {REMEDY}",
            parent.display()
        );
    }
    Ok(())
}

/// What is at the door's path before the bind: nothing, or a socket.
/// Anything else has already been refused by [`classify_door_path`].
#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DoorPath {
    Absent,
    Socket,
}

/// The pre-bind classification: absent, or a socket, and NEVER a symlink or
/// anything else. Deliberately NOT `config::clear_leftover_door_socket`: that
/// one runs at startup with an UNSET key and leaves a symlink alone with a
/// WARN, which is right there and wrong here — a symlink at a path this
/// daemon is about to BIND must refuse.
///
/// Not because the unlink would follow it. `unlink(2)` removes the LINK, never
/// its target (MEASURED 2026-09-20), so replacing a link here would be safe.
/// It refuses because XNU's `bind(2)` does follow one: a link at this name
/// means something has already aimed the door somewhere, and the door deletes
/// an operator's link no more than it deletes their file (the arm below).
///
/// Pure over the filesystem (one `lstat`), so `main` ALSO runs it early,
/// beside [`verify_parent`] and before any state is touched: at the bind alone
/// a file left at this path would refuse only after `reconcile_at_startup` had
/// orphaned every live sandbox (review F-33). The bind's call stays the
/// authoritative one.
#[cfg(unix)]
pub(crate) fn classify_door_path(path: &Path) -> anyhow::Result<DoorPath> {
    use std::os::unix::fs::FileTypeExt as _;

    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        // Nothing there: the ordinary case, and the only one that binds a
        // fresh name.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(DoorPath::Absent),
        Err(error) => {
            return Err(anyhow::anyhow!(
                "the host agent door's path {} exists but cannot be inspected: {error}",
                path.display()
            ));
        }
    };
    if meta.file_type().is_symlink() {
        anyhow::bail!(
            "the host agent door's path {} is a SYMLINK. On macOS `bind(2)` follows \
             one, so the door would open at a path of someone else's choosing. \
             Refused rather than replaced: the door does not delete an operator's link.",
            path.display()
        );
    }
    if !meta.file_type().is_socket() {
        anyhow::bail!(
            "the host agent door's path {} exists and is not a socket. Remove it by \
             hand; the door will not delete an operator's file.",
            path.display()
        );
    }
    Ok(DoorPath::Socket)
}

/// The pre-bind clear, and the ONE unlink site on this path besides the
/// identity-checked Drop.
#[cfg(unix)]
async fn clear_stale_socket(path: &Path) -> anyhow::Result<()> {
    if classify_door_path(path)? == DoorPath::Absent {
        return Ok(());
    }
    let probe = probe_stale_socket(path).await;
    if probe.level() == tracing::Level::WARN {
        tracing::warn!(target: "agent", path = %path.display(), "{}", probe.message());
    } else {
        tracing::info!(target: "agent", path = %path.display(), "{}", probe.message());
    }
    unlink_stale_socket(path)
}

/// The unlink, where a socket that VANISHED since the classification is done,
/// not a fault: a lingering predecessor's identity-checked Drop can unlink it
/// in between, and the name being free is all this wanted (review F-50).
/// `config::clear_leftover_door_socket` treats `NotFound` the same way.
#[cfg(unix)]
pub(super) fn unlink_stale_socket(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(anyhow::anyhow!(
            "remove the stale socket {}: {error}",
            path.display()
        )),
    }
}

/// One real `connect(2)` to the socket at `path`, classified by
/// [`stale_probe`] for THIS platform.
#[cfg(unix)]
pub(super) async fn probe_stale_socket(path: &Path) -> StaleProbe {
    stale_probe(
        tokio::time::timeout(STALE_PROBE_DEADLINE, tokio::net::UnixStream::connect(path))
            .await
            .map(|connect| connect.map(drop)),
        cfg!(any(target_os = "macos", target_os = "ios")),
    )
}

/// What the pre-bind probe established.
#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum StaleProbe {
    /// A listener exists: it accepted, or its backlog is full.
    Listening,
    /// Nothing is listening.
    Refused,
    /// XNU's `ECONNREFUSED`: a dead leftover socket, OR a live listener whose
    /// backlog is full. XNU answers both identically.
    Ambiguous,
    /// The probe did not finish within its deadline.
    Undetermined,
}

#[cfg(unix)]
impl StaleProbe {
    /// The level the pre-bind clear logs this outcome at. WARN only where
    /// something is, or may be, holding the door's name: a live listener,
    /// or a probe that timed out. XNU's ambiguous refusal is INFO. Its
    /// likely cause is an unclean exit's leftover, the replacement goes ahead
    /// regardless, and the line names both possibilities (operator ruling
    /// 2026-09-23 on review F-34).
    pub(super) fn level(&self) -> tracing::Level {
        match self {
            Self::Listening | Self::Undetermined => tracing::Level::WARN,
            Self::Refused | Self::Ambiguous => tracing::Level::INFO,
        }
    }

    /// The pre-bind clear's line for this outcome.
    pub(super) fn message(&self) -> &'static str {
        match self {
            Self::Listening => {
                "something is LISTENING at the host agent door's path before this \
                 daemon bound it — a second proxd, or a process impersonating the door. \
                 Replacing it; any client that was talking to it is now talking to \
                 this daemon"
            }
            Self::Refused => {
                "removing a stale host agent door socket that nothing was listening on"
            }
            Self::Ambiguous => {
                "replacing the socket at the host agent door's path: its connect was \
                 refused, which on macOS means EITHER a stale socket left by an earlier \
                 run OR a live listener whose accept backlog is full (a second proxd, \
                 or a process holding the name). macOS cannot tell the two apart"
            }
            Self::Undetermined => {
                "could not determine whether anything was listening at the host agent \
                 door's path: the probe did not connect within its deadline. Replacing \
                 the socket; if another proxd or another process holds it, its clients \
                 are now talking to this daemon"
            }
        }
    }
}

/// Classify the probe: `Err` is the deadline elapsing, `Ok` is `connect(2)`'s
/// own answer. Pure, and `xnu` is a parameter, so both kernels' rows run on
/// both Unix lanes.
///
/// The connect is NON-blocking (tokio, over mio, swallows only `EINPROGRESS`),
/// so a live listener whose accept backlog is full does not block it — it
/// fails AT ONCE, and differently per kernel (review F-34):
/// - Linux answers `EAGAIN` (`WouldBlock`), which only a live listener can
///   produce: [`StaleProbe::Listening`]. Its `ECONNREFUSED` means nothing is
///   listening.
/// - XNU answers `ECONNREFUSED`, exactly as it does for a dead socket, so
///   there that answer is [`StaleProbe::Ambiguous`], never `Refused`. Its
///   log line names both possibilities ([`StaleProbe::message`]); it is at
///   INFO by ruling ([`StaleProbe::level`]).
#[cfg(unix)]
pub(super) fn stale_probe<E>(probe: Result<std::io::Result<()>, E>, xnu: bool) -> StaleProbe {
    use std::io::ErrorKind;
    match probe {
        Err(_) => StaleProbe::Undetermined,
        Ok(Ok(())) => StaleProbe::Listening,
        Ok(Err(error)) if error.kind() == ErrorKind::WouldBlock => StaleProbe::Listening,
        Ok(Err(error)) if xnu && error.kind() == ErrorKind::ConnectionRefused => {
            StaleProbe::Ambiguous
        }
        Ok(Err(_)) => StaleProbe::Refused,
    }
}

/// `chmod` 0600, then prove it: a socket, owned by this uid, at exactly that
/// mode. Returns the `(dev, ino)` the Drop will check before unlinking.
#[cfg(unix)]
fn chmod_and_verify(path: &Path, daemon_uid: u32) -> anyhow::Result<(u64, u64)> {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(DOOR_SOCKET_MODE))
        .map_err(|error| anyhow::anyhow!("chmod {} to 0600: {error}", path.display()))?;
    let meta = std::fs::symlink_metadata(path)
        .map_err(|error| anyhow::anyhow!("stat {} after binding: {error}", path.display()))?;
    if !meta.file_type().is_socket() {
        anyhow::bail!(
            "{} is not a socket after this daemon bound one there",
            path.display()
        );
    }
    if meta.uid() != daemon_uid {
        anyhow::bail!(
            "{} is owned by uid {} after this daemon bound it, not {daemon_uid}",
            path.display(),
            meta.uid()
        );
    }
    let mode = meta.permissions().mode() & 0o777;
    if mode != DOOR_SOCKET_MODE {
        anyhow::bail!(
            "{} is at mode {mode:o} after the chmod, not {DOOR_SOCKET_MODE:o}",
            path.display()
        );
    }
    Ok((meta.dev(), meta.ino()))
}

/// Whether one accepted peer may use the door.
///
/// STRICT equality, so root is refused like anyone else: the door forwards
/// under the OWNER's capabilities, and a root process is not that owner
/// however much else it could do on this box. Pure, so the table twin runs it
/// on every Unix lane.
///
/// What uid equality CAN distinguish: another user's process from this one's.
/// What it CANNOT: one process at this uid from another — and that includes a
/// process inside a Linux container-tier sandbox. There the user namespace and
/// its id mapping are unconditional, so container-root IS this uid, and a
/// socket inode seen through a bind mount is the host's live listener: the
/// class needs BOTH a tier that shares the host kernel AND container-root
/// mapped to the daemon's uid, and only that tier has either. Such a peer
/// genuinely presents this uid; comparing uids harder cannot tell it apart,
/// and classifying the peer at accept (pid, cgroup, namespace) is the
/// detect-and-reject shape ADR 0007 D1 rejected by name. So this gate is NOT
/// what keeps a sandbox out. The socket's LOCATION is: it lives beside the IPC
/// socket, in a directory a sandbox reaches only through a bind N12 warns
/// about, never under the state dir (measured 2026-09-20: through a read-only
/// state-dir bind the old location ADMITTED a sandbox, which then acted under
/// the owner's pair with an honest host-side signature).
#[cfg(unix)]
pub(crate) fn peer_verdict(peer_uid: u32, daemon_uid: u32) -> bool {
    peer_uid == daemon_uid
}

/// What the accept loop learns about a peer: its uid, and its pid where the
/// platform reports one (always on Linux, best-effort on macOS).
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DoorPeer {
    pub(crate) uid: u32,
    pub(crate) pid: Option<i32>,
}

/// How the accept loop learns a peer's credentials. Injected so a test can BE
/// the wrong uid without running as one — the uid boundary is the door's only
/// admission control, and a boundary no test can cross is not proved.
#[cfg(unix)]
pub(crate) type PeerUidReader =
    Arc<dyn Fn(&tokio::net::UnixStream) -> std::io::Result<DoorPeer> + Send + Sync>;

/// The door's accept loop: ONE accept site, one uid gate, one queue.
///
/// Everything admitted goes to `handle.push`, which IS the per-door cap
/// (P4-45). A peer whose uid differs, or whose credentials cannot be read at
/// all, is DROPPED — the client reads EOF — and never reaches the queue: an
/// unreadable credential is not a pass, it is the absence of the only evidence
/// this door has.
///
/// EVERY refused peer is WARNed with its uid and counted — `Listener::
/// accept_unix`'s shape, which this loop cites as its precedent: a refusal at
/// this door is another uid (or an unreadable credential) reaching for the
/// owner's forwarding authority, and "it happened once, some time ago" is not
/// what an operator reading the log after an incident needs. Returns the
/// number of peers refused over the loop's life; the closing line logs it
/// beside — and distinct from — the accept faults the loop absorbed. Only the
/// connection-cap line stays latched: that one a same-uid client can repeat
/// at will.
///
/// `read_uid` is injected so a test can be a peer of the wrong uid without
/// running as one.
#[cfg(unix)]
pub(crate) async fn run_door_accept_loop(
    socket: DoorSocket,
    handle: proxenos_sandbox::agent::AgentChannelHandle,
    read_uid: PeerUidReader,
    stop: tokio_util::sync::CancellationToken,
) -> u64 {
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    let daemon_uid = socket.daemon_uid;
    let Some(listener) = socket.listener.as_ref() else {
        return 0;
    };
    // Refused PEERS, counted here. `accepting.rejected_count()` is a different
    // number — accept FAULTS the loop absorbed — and reading it as
    // "connections refused" would be wrong.
    let mut refused_peers: u64 = 0;
    let mut full = false;
    loop {
        // Shutdown ends the loop so `socket` DROPS here rather than living to
        // the process's end — that Drop is the identity-checked unlink, and a
        // door whose socket outlives its daemon is the leftover shape that
        // makes a dangling `IdentityAgent` line hide the operator's own keys.
        let accepted = tokio::select! {
            biased;
            () = stop.cancelled() => {
                tracing::info!(
                    target: "agent",
                    refused_peers,
                    accept_faults = accepting.rejected_count(),
                    "the host agent door is closing"
                );
                return refused_peers;
            }
            accepted = accepting.accept(listener) => accepted,
        };
        let (stream, _addr) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                // A fault a retry cannot repair. Ending at WARN rather than
                // silently is the invariant every accept loop in the tree
                // shares; the door stops answering and says so.
                tracing::warn!(
                    target: "agent",
                    %error,
                    refused_peers,
                    accept_faults = accepting.rejected_count(),
                    "the host agent door's accept loop ended on a fatal fault; the door \
                     is no longer answering until proxd restarts"
                );
                return refused_peers;
            }
        };
        let peer = match read_uid(&stream) {
            Ok(peer) => peer,
            Err(error) => {
                refused_peers += 1;
                tracing::warn!(
                    target: "agent",
                    %error,
                    refused_peers,
                    "could not read a peer's credentials at the host agent door; \
                     refusing the connection"
                );
                drop(stream);
                continue;
            }
        };
        let peer_uid = peer.uid;
        if !peer_verdict(peer_uid, daemon_uid) {
            refused_peers += 1;
            tracing::warn!(
                target: "agent",
                peer_uid,
                daemon_uid,
                refused_peers,
                "refusing a host agent door connection from another uid"
            );
            drop(stream);
            continue;
        }
        // proxd ITSELF, dialing its upstream agent: `ssh_agent_socket` reaches
        // this door. Admitted, it would relay
        // requests that a sandbox holding only tag 28 made at the local door
        // on under the OWNER's tag-28 + tag-29 pair — and, on a seat that also
        // serves peers, relay already-judged requests onward, so the far seat
        // judges this seat rather than the requester. A door seat never takes
        // the inherited SSH_AUTH_SOCK as its upstream
        // (`config::resolve_agent_socket`), and startup refuses a configured
        // spelling of the door (`config::refuse_upstream_if_door`); this is the
        // backstop for a path that reaches the door some other way. It
        // recognises only this process, never classifies other peers — the
        // ADR 0007 D1 line above still holds — and where the platform reports
        // no pid it cannot fire. A relay process between proxd and the door
        // presents its own pid and defeats this and the startup check alike.
        if peer.pid == Some(socket.daemon_pid) {
            refused_peers += 1;
            tracing::warn!(
                target: "agent",
                refused_peers,
                "refusing a host agent door connection from this proxd itself: its \
                 upstream agent socket reaches its own door. Point ssh_agent_socket \
                 at the operator's own agent, or unset it"
            );
            drop(stream);
            continue;
        }
        if !handle.push(Box::new(stream)) {
            once(&mut full, || {
                tracing::warn!(
                    target: "agent",
                    "the host agent door is at its connection cap; refusing further \
                     connects until one ends (further refusals at debug)"
                );
            });
        }
    }
}

/// The repeated-refusal shape the tree's other accept loops use: the first at
/// WARN, the rest at debug, so one misconfigured client cannot drown the log.
fn once(latched: &mut bool, warn: impl FnOnce()) {
    if *latched {
        tracing::debug!(target: "agent", "host agent door refused another connection");
    } else {
        *latched = true;
        warn();
    }
}

/// `read_peer_info`, as the accept loop's injected reader.
#[cfg(unix)]
pub(crate) fn real_peer_uid(stream: &tokio::net::UnixStream) -> std::io::Result<DoorPeer> {
    proxenos_ipc::read_peer_info(stream)
        .map(|peer| DoorPeer {
            uid: peer.uid,
            pid: peer.pid,
        })
        .map_err(std::io::Error::other)
}

// ---- the pipe (gortyn/8.3, P8-17, P8-18) -----------------------------------------
//
// The Windows door is the daemon pipe's `-agent` twin. Everything about its
// AUTHORITY is above and shared — `HostDoor`, the per-request pair, the one
// driver. What differs is the listener: a pipe bound through
// `Listener::bind_pipe` (the host pipe's own call, so the twin carries the
// host pipe's owner + `LocalSystem` DACL), whose clients `proxenos_ipc`
// attributes by PID and SID before this module sees them. A pipe has no file
// to verify, chmod or unlink: the name lives while a server handle is open and
// vanishes with the last one, so there is no stale twin to clear and no
// identity-checked unlink — a crashed proxd leaves nothing behind.
//
// Session is NOT a boundary: pipe names are machine-global, so a process at
// the owner's SID reaches the door from any session (measured at gortyn/8.0:
// a session-0 SSH logon opened the session-1 seat's pipe). The DACL, and the
// SID gate below, are the boundary.

/// The door's pipe: the daemon pipe's `-agent` twin. The ONE derivation is
/// `proxenos_ipc`'s; this only phrases the daemon's refusal for a pipe with no
/// twin, which the daemon's own name never produces.
#[cfg(windows)]
pub(crate) fn door_pipe_beside(pipe: &Path) -> anyhow::Result<PathBuf> {
    proxenos_ipc::agent_door_pipe_name(pipe).ok_or_else(|| {
        anyhow::anyhow!(
            "the daemon's pipe {} is not a local pipe name with room for an `-agent` \
             twin, or is one Windows rewrites when it opens it (a `/`, or a trailing dot \
             or space), so the host agent door has no name to bind and check as written",
            pipe.display()
        )
    })
}

/// The early look at the door pipe's NAME, before the store opens (P8-18) —
/// `classify_door_path`'s Windows twin, and for its reason: at the bind
/// alone a held name would refuse only after `reconcile_at_startup` had run,
/// and under the seat task's restart loop that is a reconcile-and-die cycle
/// whose message talks about a door.
///
/// A listed name REFUSES: a pipe lives only while a server handle is open, so
/// a listed twin has a LIVE holder — a second proxd (perhaps another user's;
/// the daemon's pipe name is not per-user, `proxenos_ipc::default_pipe_name`)
/// or a process holding the name. A listing that FAILED does not refuse: the
/// bind's first-instance claim is the authority and refuses a held name on its
/// own (`bind_door_pipe`, Windows); this check only moves that refusal
/// earlier. Pure over the listing's answer (`proxenos_ipc::pipe_exists`, which
/// opens no instance), so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn classify_door_pipe(door: &Path, listed: std::io::Result<bool>) -> anyhow::Result<()> {
    match listed {
        Ok(false) => Ok(()),
        Ok(true) => anyhow::bail!(
            "the host agent door's pipe {} is already held: by a proxd of this account \
             that has not finished exiting (if proxd was just restarted, start it again \
             once the old one is gone), by a second proxd (perhaps another user's: the \
             daemon's pipe names are not per-user), or by another process holding the \
             name. Refusing to start rather than serving without the door, or leaving ssh \
             pointed at someone else's pipe.",
            door.display()
        ),
        Err(error) => {
            tracing::warn!(
                target: "agent",
                pipe = %door.display(),
                %error,
                "could not list the pipe namespace to check the host agent door's name \
                 early; the bind will still refuse a name another process holds"
            );
            Ok(())
        }
    }
}

/// With `ssh_agent_forward_seat` UNSET, what a listing of the door pipe's
/// name says (gortyn/phase-8 code security review, W37) — the Windows
/// counterpart of the Unix leftover-door WARN (`clear_leftover_door_socket`),
/// for a namespace this daemon cannot clean. This proxd opens no twin, so a
/// LISTED name is someone else's: a proxd still exiting, a second proxd, or
/// another local account. An `IdentityAgent` line `proxenos-ssh enable
/// --identity-agent` left behind still points `.mesh` ssh at that name, and
/// whoever holds it receives this user's agent requests — so the text WARNs
/// and names the remedy. `None` for an absent name (the ordinary case); a
/// failed listing is WARNed like the Unix inspect failure. Never refuses: no
/// door is configured. Pure over the listing's answer, so its table runs on
/// every lane.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn unset_door_pipe_warning(
    door: &Path,
    listed: std::io::Result<bool>,
) -> Option<String> {
    match listed {
        Ok(false) => None,
        Ok(true) => Some(format!(
            "the host agent door's pipe {} is held by another process \
             (ssh_agent_forward_seat is unset, so this proxd does not open it): a proxd \
             still exiting, a second proxd, or another local account holding the name. If \
             `proxenos-ssh enable --identity-agent` was run on this seat, \
             ~/.ssh/config.d/proxenos still points ssh at this name for `*.mesh` hosts, and \
             its holder receives your ssh clients' agent requests (the key list and each \
             sign request): run `proxenos-ssh enable --force` (without the flag), or remove \
             the `IdentityAgent` line",
            door.display()
        )),
        Err(error) => Some(format!(
            "could not list the pipe namespace to check whether another process holds the \
             host agent door's pipe {} (ssh_agent_forward_seat is unset): {error}",
            door.display()
        )),
    }
}

/// Bind the door's pipe (P8-18) through `Listener::bind_pipe` — the host
/// pipe's OWN call, never `bind_pipe_scoped` with a string of this module's:
/// the twin's DACL is the host pipe's (owner + `LocalSystem`, protected) by
/// construction, which `windows_seam` reads back off a live twin. The first
/// instance claims the name with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a name
/// another process holds fails HERE, and that REFUSES STARTUP like the Unix
/// door's lost race (a seat never serves without its door).
#[cfg(windows)]
pub(crate) fn bind_door_pipe(door: &Path) -> anyhow::Result<proxenos_ipc::Listener> {
    proxenos_ipc::Listener::bind_pipe(door.as_os_str()).map_err(|error| {
        anyhow::anyhow!(
            "could not bind the host agent door's pipe {}: {error}. Its first instance \
             claims the name, so a name still held fails here: by a proxd of this account \
             that has not finished exiting, by a second proxd (perhaps another user's), or \
             by another process. Refusing to start rather than serving without the door.",
            door.display()
        )
    })
}

/// Whether one accepted PIPE client may use the door — `peer_verdict`'s
/// Windows twin (operator ruling 2026-10-14: "Yes, restrict it"): STRICT SID
/// equality. The R39 DACL admits `LocalSystem` (so a future installer or
/// supervisor can reach the IPC pipe), and this refuses it: the door forwards
/// under the OWNER's capabilities, and a SYSTEM process is not that owner,
/// however much else it could do on this box — defense in depth, as root's
/// refusal is on Unix. An elevated process of the owner carries the owner's
/// SID and is admitted; the platforms' identities differ, the rule does not.
/// A client with no readable SID never gets here: [`pipe_client_refusal`]
/// refuses it as unattributed first. Pure, so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pipe_peer_verdict(peer_sid: &str, daemon_sid: &str) -> bool {
    peer_sid == daemon_sid
}

/// Why the Windows door refuses one accepted client.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PipeRefusal {
    /// This proxd's own anonymous dial: its upstream agent pipe reaches its
    /// own door.
    SelfDial,
    /// Any other connection from this proxd's own process: refused, without
    /// the upstream advice.
    OwnProcess,
    /// A client whose token could not be read: an anonymous-level open, or a
    /// failed impersonation.
    Unattributed,
    /// A client of another account, `LocalSystem` included.
    OtherAccount,
}

/// The Windows door's admission: `None` admits. proxd's OWN process is
/// refused whatever its identity, as the Unix door refuses its own pid
/// (operator ruling, 2026-10-14, restoring what review D7 had narrowed).
/// Without a SID it is the upstream dial, which opens at
/// `SECURITY_ANONYMOUS`; that is the configuration error the self-dial
/// refusal names (F6). With a SID it is some other self-connection, refused
/// without that advice (D7's point). Then a client with no readable SID is
/// refused as unattributed, and one with a SID meets [`pipe_peer_verdict`],
/// strict SID equality. Pure, so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn pipe_client_refusal(
    peer_pid: Option<i32>,
    peer_sid: Option<&str>,
    daemon_pid: i32,
    daemon_sid: &str,
) -> Option<PipeRefusal> {
    if peer_pid == Some(daemon_pid) {
        return Some(match peer_sid {
            None => PipeRefusal::SelfDial,
            Some(_) => PipeRefusal::OwnProcess,
        });
    }
    match peer_sid {
        None => Some(PipeRefusal::Unattributed),
        Some(sid) if pipe_peer_verdict(sid, daemon_sid) => None,
        Some(_) => Some(PipeRefusal::OtherAccount),
    }
}

/// How many distinct refused principals (foreign accounts by SID, anonymous
/// clients by pid) WARN before the rest log at debug.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const REFUSAL_WARN_CAP: usize = 64;

/// Which Windows door refusals already WARNed (gortyn/8.3 review, D2, N1 and
/// N2). Each refused PRINCIPAL WARNs once: another account by its SID, an
/// anonymous client by its pid (the only handle it has; a recycled pid reads
/// as a repeat), so a NEW one is seen at WARN. Those keys share
/// [`REFUSAL_WARN_CAP`], past which new ones log at debug. The first refusal
/// of each kind that names no principal of its own — proxd's self-dial, its
/// own process, and the first anonymous client — is RESERVED: it WARNs
/// whatever the cap, so a flood of foreign SIDs cannot hide the configuration
/// error the self-dial names. Repeats log at debug with the kind, SID and pid;
/// the count is kept either way.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Default)]
pub(crate) struct RefusalWarnings {
    reserved: std::collections::HashSet<PipeRefusal>,
    sids: std::collections::HashSet<Box<str>>,
    pids: std::collections::HashSet<i32>,
}

impl RefusalWarnings {
    /// Whether this refusal is the first of its key, and so WARNs.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn first(
        &mut self,
        refusal: PipeRefusal,
        sid: Option<&str>,
        pid: Option<i32>,
    ) -> bool {
        let room = self.sids.len() + self.pids.len() < REFUSAL_WARN_CAP;
        match refusal {
            PipeRefusal::SelfDial | PipeRefusal::OwnProcess => self.reserved.insert(refusal),
            PipeRefusal::Unattributed => {
                let reserved = self.reserved.insert(refusal);
                let new_pid = match pid {
                    Some(pid) if room => self.pids.insert(pid),
                    _ => false,
                };
                reserved || new_pid
            }
            PipeRefusal::OtherAccount => match sid {
                Some(sid) if room && !self.sids.contains(sid) => self.sids.insert(sid.into()),
                _ => false,
            },
        }
    }
}

/// What the Windows door refused over its life, by kind: the accept loop's
/// return, so a rig row asserts WHICH refusal a live client met, not only that
/// one happened (gortyn/8.3 review, N5).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PipeRefusals {
    pub(crate) self_dial: u64,
    pub(crate) own_process: u64,
    pub(crate) unattributed: u64,
    pub(crate) other_account: u64,
}

impl PipeRefusals {
    /// Count one refusal; the running total, which every refusal line carries.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn count(&mut self, refusal: PipeRefusal) -> u64 {
        *match refusal {
            PipeRefusal::SelfDial => &mut self.self_dial,
            PipeRefusal::OwnProcess => &mut self.own_process,
            PipeRefusal::Unattributed => &mut self.unattributed,
            PipeRefusal::OtherAccount => &mut self.other_account,
        } += 1;
        self.total()
    }

    /// Every refusal, whatever its kind.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn total(&self) -> u64 {
        self.self_dial + self.own_process + self.unattributed + self.other_account
    }
}

/// Shuts proxd down if the task holding it ends while `shutdown` is still
/// live (gortyn/phase-8 review W14): fail-stop rather than a seat that keeps
/// serving without its door. The Windows door's accept loop ends only on
/// `stop` — which IS `shutdown` — so the one way past this guard with the
/// token live is a panic unwinding the task (or a return a future edit
/// adds). Its name then goes with the listener, free for another process to
/// create and answer `.mesh` ssh's agent requests, while proxd, still
/// running, says nothing past the reaper's generic WARN. So the drop logs an
/// ERROR and cancels `shutdown`, which the daemon's main loop takes as a
/// shutdown (and proxd exits non-zero). A guard dropped after shutdown began
/// does nothing. Platform-neutral, so its table runs on every lane.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct DoorFailStop {
    shutdown: tokio_util::sync::CancellationToken,
}

impl DoorFailStop {
    /// Arm the guard over the daemon's shutdown token.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn arm(shutdown: tokio_util::sync::CancellationToken) -> Self {
        Self { shutdown }
    }
}

impl Drop for DoorFailStop {
    fn drop(&mut self) {
        if self.shutdown.is_cancelled() {
            return;
        }
        tracing::error!(
            target: "agent",
            panicked = std::thread::panicking(),
            "the host agent door's accept loop ended without a shutdown, so its pipe name \
             is free for another process to take; shutting proxd down rather than serve \
             without its door"
        );
        self.shutdown.cancel();
    }
}

/// The pause before the Windows door's accept loop retries a failed accept:
/// the Unix loops' exhaustion backoff, so a failure that persists is a slow
/// retry, never a spin.
#[cfg(windows)]
const PIPE_ACCEPT_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// What the Windows door compares each client against: this daemon's SID and
/// pid. Passed in, never read inside the loop, so a test can be a client of a
/// FOREIGN account, or not be proxd, without running as either — the SID is
/// the door's only admission control, and a boundary no test can cross is not
/// proved.
#[cfg(windows)]
pub(crate) struct DoorPipeIdentity {
    pub(crate) sid: String,
    pub(crate) pid: i32,
}

#[cfg(windows)]
impl DoorPipeIdentity {
    /// This process: its token's user SID and its pid.
    pub(crate) fn this_process() -> anyhow::Result<Self> {
        Ok(Self {
            sid: proxenos_ipc::current_process_user_sid().map_err(|error| {
                anyhow::anyhow!(
                    "cannot read this daemon's own SID, so the host agent door could \
                     not tell its owner from anyone else: {error}"
                )
            })?,
            pid: own_pid(),
        })
    }
}

/// The Windows door's accept loop — `run_door_accept_loop`'s twin, gate for
/// gate: ONE accept site, the SID gate, the self gate, one queue.
///
/// `proxenos_ipc` attributes each client by pid and SID. A client whose pid
/// cannot be read is dropped there (counted by the listener, reported here as
/// `dropped_clients`); one whose token cannot be read arrives as
/// `RawPipeClient::Unattributed`, carrying the read's error. Each meets
/// [`pipe_client_refusal`]. proxd's own process is refused first, whatever
/// its identity. Its anonymous upstream dial is the self-dial: an upstream
/// that reaches the door is refused at startup by name
/// (`refuse_upstream_if_door`), and this is the backstop. Then a client with
/// no SID is unattributed, and one with a SID meets strict SID equality.
/// Everything admitted goes to `handle.push`, the per-door cap (P4-45). Every
/// refusal is counted by kind, and the tally is the loop's return
/// ([`PipeRefusals`]). Each refused principal WARNs once and repeats log at
/// debug ([`RefusalWarnings`], gortyn/8.3 review F7, D2, N1 and N2), so a
/// process that opens the door in a loop (the DACL admits `LocalSystem`)
/// cannot flood the log, a new principal is still seen, and proxd's own first
/// refusal is never crowded out.
///
/// An accept ERROR does not end the loop — unlike the Unix twin's fatal
/// `accept(2)` fault. The only error `accept_raw_pipe` returns is a failure to
/// stand up a pipe instance after a connect, failed or not (a connect that
/// fails, and a client whose pid cannot be read, are absorbed inside
/// `proxenos_ipc`). A client that opens and closes at once is NOT a failed
/// connect: mio maps its `ERROR_NO_DATA` to a successful one, so it is
/// attributed like any other — dropped there if its pid is unreadable, else
/// met here as unattributed and refused (gortyn/phase-8 review W13). After a
/// create failure the listener tries again on its next call: the host IPC
/// pipe's own loop logs it and continues (`main.rs`'s `spawn_accept`).
/// That next call finds its slot empty, and an empty slot's create retries
/// INSIDE `proxenos_ipc` after the same pause, its streak logged there, so
/// neither loop can spin on a create that keeps failing (gortyn/phase-8
/// review W5). Ending here would drop every instance and release the door's
/// NAME while proxd keeps running — for a squatter to take. So the loop
/// retries after [`PIPE_ACCEPT_RETRY_PAUSE`], WARNs the
/// first failure of a streak (debug after, INFO on recovery), and ends only
/// on `stop`. A retry cannot take back a name another process created in the
/// gap: the refill does not claim the first instance, so it joins that pipe
/// where its DACL allows and fails where it does not (`docs/future/0262`).
///
/// A PANIC is the one other way out (a poisoned listener mutex inside
/// `proxenos_ipc`; none reachable is known). It would end the task without
/// `stop` and free the name just the same, so `main.rs` runs this loop under a
/// [`DoorFailStop`], which shuts proxd down when the task ends that way
/// (gortyn/phase-8 review W14).
#[cfg(windows)]
pub(crate) async fn run_door_pipe_accept_loop(
    listener: proxenos_ipc::Listener,
    handle: proxenos_sandbox::agent::AgentChannelHandle,
    daemon: DoorPipeIdentity,
    stop: tokio_util::sync::CancellationToken,
) -> PipeRefusals {
    let mut refused = PipeRefusals::default();
    let mut full = false;
    let mut failing = false;
    let mut warned = RefusalWarnings::default();
    loop {
        // Shutdown ends the loop so the listener — every instance of the
        // door's pipe — closes here, before the store does.
        let accepted = tokio::select! {
            biased;
            () = stop.cancelled() => {
                tracing::info!(
                    target: "agent",
                    refused_peers = refused.total(),
                    dropped_clients = listener.rejected_count(),
                    "the host agent door is closing"
                );
                return refused;
            }
            accepted = listener.accept_raw_pipe() => accepted,
        };
        let client = match accepted {
            Ok(accepted) => {
                if std::mem::take(&mut failing) {
                    tracing::info!(
                        target: "agent",
                        "the host agent door is standing up pipe instances again"
                    );
                }
                accepted
            }
            Err(error) => {
                if std::mem::replace(&mut failing, true) {
                    tracing::debug!(target: "agent", %error, "host agent door accept failed again");
                } else {
                    tracing::warn!(
                        target: "agent",
                        %error,
                        retry_ms = PIPE_ACCEPT_RETRY_PAUSE.as_millis() as u64,
                        "the host agent door could not stand up its next pipe instance; \
                         retrying (further failures at debug until it recovers)"
                    );
                }
                tokio::select! {
                    biased;
                    () = stop.cancelled() => {}
                    () = tokio::time::sleep(PIPE_ACCEPT_RETRY_PAUSE) => {}
                }
                continue;
            }
        };
        // A client whose token could not be read is its own variant (R39): it
        // carries the read's error for the log line, and it is never admitted.
        // Both are moved, never copied: this runs once per connection, and a
        // refusal loop is exactly what the latch below exists for (review N8).
        let (peer_pid, peer_sid, cause, stream) = match client {
            proxenos_ipc::RawPipeClient::Attributed(peer, stream) => {
                (peer.pid, peer.sid, None, stream)
            }
            proxenos_ipc::RawPipeClient::Unattributed { pid, error, server } => {
                (Some(pid), None, Some(error), server)
            }
        };
        if let Some(refusal) =
            pipe_client_refusal(peer_pid, peer_sid.as_deref(), daemon.pid, &daemon.sid)
        {
            let refused_peers = refused.count(refusal);
            let cause = cause.as_ref().map(tracing::field::display);
            if !warned.first(refusal, peer_sid.as_deref(), peer_pid) {
                tracing::debug!(
                    target: "agent",
                    kind = ?refusal,
                    peer_sid = peer_sid.as_deref().unwrap_or_default(),
                    peer_pid = ?peer_pid,
                    cause,
                    refused_peers,
                    "host agent door refused another connection"
                );
            } else {
                match refusal {
                    PipeRefusal::SelfDial => tracing::warn!(
                        target: "agent",
                        peer_pid = ?peer_pid,
                        cause,
                        refused_peers,
                        "refusing a host agent door connection from this proxd itself: its \
                         upstream agent pipe reaches its own door. Point ssh_agent_socket at \
                         the operator's own agent, or unset it (repeats at debug)"
                    ),
                    PipeRefusal::OwnProcess => tracing::warn!(
                        target: "agent",
                        peer_pid = ?peer_pid,
                        refused_peers,
                        "refusing a host agent door connection from this proxd's own process \
                         (repeats at debug)"
                    ),
                    PipeRefusal::Unattributed => tracing::warn!(
                        target: "agent",
                        peer_pid = ?peer_pid,
                        cause,
                        refused_peers,
                        "refusing a host agent door connection whose identity could not be \
                         read (later connections from this process log at debug)"
                    ),
                    PipeRefusal::OtherAccount => tracing::warn!(
                        target: "agent",
                        peer_sid = peer_sid.as_deref().unwrap_or_default(),
                        peer_pid = ?peer_pid,
                        daemon_sid = %daemon.sid,
                        refused_peers,
                        "refusing a host agent door connection from another account (later \
                         connections from this account log at debug)"
                    ),
                }
            }
            drop(stream);
            continue;
        }
        if !handle.push(Box::new(stream)) {
            once(&mut full, || {
                tracing::warn!(
                    target: "agent",
                    "the host agent door is at its connection cap; refusing further \
                     connects until one ends (further refusals at debug)"
                );
            });
        }
    }
}
