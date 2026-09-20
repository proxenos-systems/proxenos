// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The HOST-side forwarding door (gortyn/4.4): the seat's own
//! `<state_dir>/ssh/agent.sock`, whose keys are another seat's. This module is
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
//! it, because `<state_dir>/ssh` is proved to be a real directory owned by
//! this uid with `mode & 0o077 == 0` before the bind is attempted. That is
//! what makes bind-then-chmod safe here.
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

use std::path::{Path, PathBuf};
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
/// TODO(gortyn/4.5c): `proxenos-test-client`'s arm verb lands in S5c and its
/// clap spelling MUST stay byte-identical to this. There is no cross-crate
/// scrape precedent in the tree and a CLI string does not belong in
/// `proxenos-types`, so the lockstep is this comment plus S5c's handoff slot.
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

    /// The owner's live armed pair for this door's seat, chosen fresh.
    ///
    /// A list error is an `Unarmed`, not a pass: the door fails CLOSED on a
    /// store it cannot read.
    pub(crate) async fn armed_pair(
        &self,
        capabilities: &dyn CapabilityEngine,
        plane: &GrantPlane,
    ) -> Result<ArmedPair, Unarmed> {
        let owner = plane
            .subject_user()
            .as_deref()
            .and_then(|subject| uuid::Uuid::parse_str(subject).ok())
            .map(UserId);
        let Some(owner) = owner else {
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
/// PURE, so its twins can table-drive and property-drive it on every lane.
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
        CapabilityGrant::AgentBrokering.is_at_most_as_permissive_as(&cap.grant)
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

/// The parent directory's mode. Created AT this mode, never chmodded into it.
#[cfg(unix)]
const DOOR_PARENT_MODE: u32 = 0o700;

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
/// the check runs, so nothing can rebind between the stat and the unlink.
#[cfg(unix)]
pub(crate) struct DoorSocket {
    listener: Option<tokio::net::UnixListener>,
    path: PathBuf,
    /// `(dev, ino)` of the socket this listener actually bound.
    identity: (u64, u64),
    /// The uid every peer is compared against, captured at bind.
    daemon_uid: u32,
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
        // The listener outlives the identity check on purpose: while it is
        // open, nothing else can bind this name, so the inode cannot change
        // between the stat above and the unlink.
        drop(self.listener.take());
    }
}

/// Bind the host door's socket at `<state_dir>/ssh/agent.sock`.
///
/// Order, and every step's authority:
///
/// 1. The parent is created AT 0700 with `DirBuilder` — atomically, so there
///    is no create-then-chmod window. `AlreadyExists` is the ordinary case
///    (`SshPinStore` writes host pins into the same directory).
/// 2. The parent is then VERIFIED by `symlink_metadata`: a real directory,
///    owned by this uid, with no group or other bits. A SYMLINK or a WRONG
///    OWNER refuses — following a link would let any process at this uid aim
///    the bind, and the unlink, somewhere else. A merely WIDE mode is WARNed,
///    tightened and re-verified rather than refused: there is no secret at
///    rest under `ssh/`, `Store::open` and the pin store both tighten
///    silently, and the WARN is what says the host pins beside it may have
///    been readable.
/// 3. The path is classified BEFORE the bind, whenever anything is already
///    there — and that ordering is load-bearing, not tidiness. `bind(2)`
///    FOLLOWS a symlink: a dangling link at this path does NOT raise
///    `AddrInUse`, it silently creates the socket at the link's target. So a
///    bind-first design would have bound a live door at a path of somebody
///    else's choosing and only then noticed. Anything that is not a socket
///    refuses; a socket is probed, and one that ANSWERS is WARNed about
///    before it is unlinked, because a live peer there is either a second
///    daemon or something impersonating this door.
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
    create_parent_at_mode(parent)?;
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
    })
}

/// Create the parent AT 0700. `recursive` applies the mode only to the
/// directories this call creates, which is why step 2 verifies rather than
/// trusts.
#[cfg(unix)]
fn create_parent_at_mode(parent: &Path) -> anyhow::Result<()> {
    use anyhow::Context as _;
    use std::os::unix::fs::DirBuilderExt as _;

    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    builder.mode(DOOR_PARENT_MODE);
    match builder.create(parent) {
        Ok(()) => Ok(()),
        // Something is already at this path and is not a directory we could
        // reuse. Say nothing here: `verify_parent` runs next and names WHAT
        // it is, which is the actionable half. Failing loudly here would
        // replace "it is a symlink" with "mkdir failed".
        Err(_) if std::fs::symlink_metadata(parent).is_ok() => Ok(()),
        Err(error) => Err(error).with_context(|| {
            format!(
                "create the host agent door's directory {}",
                parent.display()
            )
        }),
    }
}

/// A real directory, owned by this uid, with no group or other bits.
#[cfg(unix)]
fn verify_parent(parent: &Path, daemon_uid: u32) -> anyhow::Result<()> {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

    let meta = std::fs::symlink_metadata(parent).map_err(|error| {
        anyhow::anyhow!(
            "cannot inspect the host agent door's directory {}: {error}",
            parent.display()
        )
    })?;
    if meta.file_type().is_symlink() {
        anyhow::bail!(
            "the host agent door's directory {} is a SYMLINK. Following it would let \
             any process at this uid aim the door's bind — and its unlink — at a path \
             of its choosing. Replace it with a real directory.",
            parent.display()
        );
    }
    if !meta.is_dir() {
        anyhow::bail!(
            "the host agent door's path {} exists but is not a directory. Remove it \
             by hand; the door will not overwrite it.",
            parent.display()
        );
    }
    if meta.uid() != daemon_uid {
        anyhow::bail!(
            "the host agent door's directory {} is owned by uid {}, not this daemon's \
             uid {daemon_uid}. Every peer that reaches this door is trusted as this \
             uid, so a directory another user controls is not a boundary the door can \
             stand on.",
            parent.display(),
            meta.uid()
        );
    }
    if meta.permissions().mode() & 0o077 != 0 {
        tracing::warn!(
            target: "agent",
            path = %parent.display(),
            mode = format!("{:o}", meta.permissions().mode() & 0o7777),
            "the host agent door's directory was readable or writable beyond its \
             owner; tightening it to 0700. Anything already in it — the ssh host \
             pins — may have been read or altered; review them"
        );
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(DOOR_PARENT_MODE))
            .map_err(|error| {
                anyhow::anyhow!("could not tighten {} to 0700: {error}", parent.display())
            })?;
        let again = std::fs::symlink_metadata(parent)?;
        if again.permissions().mode() & 0o077 != 0 {
            anyhow::bail!(
                "the host agent door's directory {} is still group- or world-accessible \
                 after tightening it",
                parent.display()
            );
        }
    }
    Ok(())
}

/// The pre-bind classification, and the ONE unlink site on this path.
/// Deliberately NOT
/// `config::clear_leftover_door_socket`: that one runs at startup with an
/// UNSET key and leaves a symlink alone with a WARN, which is right there and
/// wrong here — a symlink at a path this daemon is about to BIND must refuse,
/// because unlinking it would follow the operator's link, not this path.
#[cfg(unix)]
async fn clear_stale_socket(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::FileTypeExt as _;

    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        // Nothing there: the ordinary case, and the only one that binds a
        // fresh name.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(anyhow::anyhow!(
                "the host agent door's path {} exists but cannot be inspected: {error}",
                path.display()
            ));
        }
    };
    if meta.file_type().is_symlink() {
        anyhow::bail!(
            "the host agent door's path {} is a SYMLINK. It is refused rather than \
             replaced: unlinking it would act on the link's target, not on this path.",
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
    let answered =
        tokio::time::timeout(STALE_PROBE_DEADLINE, tokio::net::UnixStream::connect(path))
            .await
            .is_ok_and(|connect| connect.is_ok());
    if answered {
        tracing::warn!(
            target: "agent",
            path = %path.display(),
            "something ANSWERED at the host agent door's path before this daemon bound \
             it — a second proxd, or a process impersonating the door. Replacing it; \
             any client that was talking to it is now talking to this daemon"
        );
    } else {
        tracing::info!(
            target: "agent",
            path = %path.display(),
            "removing a stale host agent door socket that nothing was answering on"
        );
    }
    std::fs::remove_file(path)
        .map_err(|error| anyhow::anyhow!("remove the stale socket {}: {error}", path.display()))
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
/// on every lane.
#[cfg(unix)]
pub(crate) fn peer_verdict(peer_uid: u32, daemon_uid: u32) -> bool {
    peer_uid == daemon_uid
}

/// How the accept loop learns a peer's uid. Injected so a test can BE the
/// wrong uid without running as one — the uid boundary is the door's only
/// admission control, and a boundary no test can cross is not proved.
#[cfg(unix)]
pub(crate) type PeerUidReader =
    Arc<dyn Fn(&tokio::net::UnixStream) -> std::io::Result<u32> + Send + Sync>;

/// The door's accept loop: ONE accept site, one uid gate, one queue.
///
/// Everything admitted goes to `handle.push`, which IS the per-door cap
/// (P4-45). A peer whose uid differs, or whose credentials cannot be read at
/// all, is DROPPED — the client reads EOF — and never reaches the queue: an
/// unreadable credential is not a pass, it is the absence of the only evidence
/// this door has.
///
/// `read_uid` is injected so a test can be a peer of the wrong uid without
/// running as one.
#[cfg(unix)]
pub(crate) async fn run_door_accept_loop(
    socket: DoorSocket,
    handle: proxenos_sandbox::agent::AgentChannelHandle,
    read_uid: PeerUidReader,
    stop: tokio_util::sync::CancellationToken,
) {
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    let daemon_uid = socket.daemon_uid;
    let Some(listener) = socket.listener.as_ref() else {
        return;
    };
    let mut refused_uid = false;
    let mut refused_creds = false;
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
                    rejected = accepting.rejected_count(),
                    "the host agent door is closing"
                );
                return;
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
                    rejected = accepting.rejected_count(),
                    "the host agent door's accept loop ended on a fatal fault; the door \
                     is no longer answering until proxd restarts"
                );
                return;
            }
        };
        let peer_uid = match read_uid(&stream) {
            Ok(uid) => uid,
            Err(error) => {
                once(&mut refused_creds, || {
                    tracing::warn!(
                        target: "agent",
                        %error,
                        "could not read a peer's credentials at the host agent door; \
                         refusing the connection (further refusals at debug)"
                    );
                });
                drop(stream);
                continue;
            }
        };
        if !peer_verdict(peer_uid, daemon_uid) {
            once(&mut refused_uid, || {
                tracing::warn!(
                    target: "agent",
                    peer_uid,
                    daemon_uid,
                    "refusing a host agent door connection from another uid (further \
                     refusals at debug)"
                );
            });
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
#[cfg(unix)]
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
pub(crate) fn real_peer_uid(stream: &tokio::net::UnixStream) -> std::io::Result<u32> {
    proxenos_ipc::read_peer_info(stream)
        .map(|peer| peer.uid)
        .map_err(std::io::Error::other)
}
