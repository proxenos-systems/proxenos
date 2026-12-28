// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-daemon 9P2000.L file-share server for the Firecracker micro-VM
//! backend (byzantion/9.3, ADR 0026 decisions 1–4).
//!
//! Firecracker has no virtio-fs, so a host `Bind` on this tier
//! is served as a 9P2000.L share over the guest's hybrid-vsock mux: one
//! extra per-VM UDS listener per `Bind`
//! (`v.sock_5200{3+i}`, [`P9_SHARE_PORT_BASE`]..; [`MAX_P9_SHARES`] max),
//! bound before `InstanceStart` beside the control/egress/inference
//! trio. The guest PID 1 dials `AF_VSOCK` CID 2 on the port and mounts
//! `-t 9p trans=fd`; the wire realization is [`crate::backend::firecracker`]'s
//! (the token emit + listener lifecycle), the guest realization is the
//! `proxenos-agent-entrypoint` `proxenos.mount9p.<i>` branch (byzantion/9.4).
//!
//! ## The serving model (a recorded as-built deviation)
//!
//! ADR 0026 decision 2 / the PRD ledger describe a `spawn_blocking`
//! serving thread. The shipped shape is a **dedicated `std::thread` per
//! accepted connection** (operator-ruled at the 9.2 security review):
//! each connection's thread **landlock-self-restricts to its share root
//! before reading the first frame**, and landlock applies per-thread —
//! so a self-restricted thread from tokio's `spawn_blocking` pool would
//! poison the pool for every later, unrelated user. `spawn_blocking` is
//! therefore forbidden for serving. Threads are bounded at ≤ [`MAX_P9_SHARES`]
//! per sandbox (a share takes one connection for the life of its VM); the
//! VMM's death closes the UDS peers and the threads exit.
//!
//! ## Confinement is ours, not the crate's (the security-load-bearing note)
//!
//! We serve with the [`p9`] crate (google/rust-p9, crosvm's 9P2000.L
//! server), which is written to run *inside* a mount-namespace/`pivot_root`
//! minijail (the crosvm deployment). Its `open_fid` reopens a fid through
//! `/proc/self/fd/N` with `O_NOFOLLOW` **cleared**, so an in-share
//! symlink pointing outside the root is followed to its target on open.
//! Our per-thread landlock is what confines every open, create, remove,
//! rename and link the server makes.
//!
//! Landlock has no right for a change of mode, owner or times, nor for
//! reading attributes. There the vendored server's own checks hold
//! (`p9-server-hardening.patch`): a name in a request is one component,
//! never `..`, so a walk only leads down from the root, and an attribute
//! change checks that its fid is still beneath it. What the host moves out
//! while the guest holds a fid on it can still be looked at (names, attributes
//! and link targets); its attributes cannot be changed, and landlock refuses a
//! new open. A file that the guest already has open stays open to it, as for
//! any process. The server also refuses an open that asks for neither read nor
//! write, so each open asks landlock for something.
//!
//! The daemon process is not namespaced, so a serving thread that fails to
//! arm landlock would have full daemon-euid filesystem reach from a
//! hostile guest. The backend therefore **fails closed**: it refuses a
//! `Bind` at create-time on a host where Landlock cannot be
//! armed
//! ([`probe_landlock_support`](crate::backend::kernel_features::probe_landlock_support)
//! — the LSM's own answer via `landlock_create_ruleset(2)`, NOT a
//! `/proc/sys/kernel/osrelease` parse, which passed a ≥ 5.19 kernel with
//! the LSM compiled out and then served it unconfined). The
//! `restrict_thread_to_share_root` call below is the SECOND half of that
//! property, not a signal: it returns `Err` on every arm where the
//! ruleset is not in force — `set_no_new_privs` failing, the build
//! failing, or `NotEnforced` — and the caller then **closes the
//! connection without reading a single frame**. It accepts
//! `FullyEnforced` AND `PartiallyEnforced`, because the confinement rests
//! on the v1 access bits alone; a later right the kernel lacks is not
//! always more restrictive, and `probe_landlock_support` says why each one
//! is acceptable; the match is exhaustive over
//! `RulesetStatus`'s named variants ON PURPOSE, so a future variant is a
//! compile error rather than a silent accept. The escape tests assert the
//! confinement empirically against the real server on every Linux lane —
//! the crate's property is verified, never trusted.
//!
//! ## A read-only share
//!
//! proxd refuses every change on its own side, in two layers that do not rest
//! on each other. The vendored server answers `EROFS` to a request that would
//! change something, before it acts on it (`Config.read_only`). And the serving
//! thread's landlock rule grants reading files and folders alone. Landlock has
//! no right for a change of mode, owner or times, and before its ABI 3 none for
//! an open that empties the file: there the server's check stands by itself. How
//! the guest mounts the share protects nothing here: root in the guest can undo
//! its own read-only mount.
//!
//! ## Symlink creation: admitted under a containment policy (ADR 0027)
//!
//! Upstream `p9` refuses `TSYMLINK` unconditionally (a crosvm/Crostini
//! policy), which broke every package install in a shared workspace (npm
//! AND bun realize `node_modules/.bin` as symlinks — byzantion/9.5,
//! `future/0049` §1). The vendored crate (`third_party/p9`,
//! `p9-server-hardening.patch`) implements it behind a default-OFF
//! `Config.allow_symlinks` knob; this call site is the only opt-in.
//! Policy, enforced in the patched server BEFORE the syscall: absolute
//! targets refuse `EACCES`; so do relative ones with a `..` after a name,
//! or with more of them than folders between the link and the share root;
//! a parent fid outside the root (a directory the host has moved out)
//! refuses `EACCES`; malformed names refuse `EINVAL`. `mknod` stays
//! refused. A move or a second name refuses `EXDEV` when it would bring a
//! link, or a folder, nearer to the root, so a target stays contained. That
//! holds for what the guest does, not for what the user moves on the host;
//! the server itself opens nothing out of root through any link: that is
//! landlock's part.
//!
//! ## The share root is a handle
//!
//! Create opens the shared directory once ([`open_share_root`]). The landlock
//! rule and the 9p server are both built from that handle, and no path is
//! resolved again, so whatever later stands at the path is not served.
//!
//! ## The sidecar-ready seam
//!
//! [`serve_p9_connection`] is a function of `(stream, share_root, readonly)` with zero
//! daemon-state capture; that a listing has left out a name goes to its caller
//! through a callback. A future out-of-process, landlocked sidecar per share
//! root (ADR 0026's recorded hardening revisit — the remaining delta being
//! address-space isolation) would move only *who* calls it; the listener, mux,
//! and token grammar are unchanged. This is deliberate — keep it stateless.
//! One thing is shared by all shares of the process: the lock of names
//! ([`p9::names_lock`]), since two shares may serve the same folder. A sidecar
//! per share root has to put something in its place.

use crate::error::SandboxError;
use landlock::RulesetStatus;
use proxenos_ipc::{SHARED_PATH_PLACES, SharedPathError, resolve_shared_path};
use proxenos_types::SandboxId;
use std::fs::File;
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::Interest;
use tokio::net::UnixListener;
use tokio::sync::Semaphore;

// The share ports and the share ceiling live beside the cmdline token that
// names them (`super::cmdline`), which builds on every host.
pub(super) use super::cmdline::{MAX_P9_SHARES, P9_SHARE_PORT_BASE};

/// Per-connection ceiling on the 9p server's fid table (the vendored
/// crate's `Config.max_fids`; upstream's default is unbounded).
///
/// Every fid owns a host `O_PATH` descriptor and an opened fid owns a
/// second descriptor in `Fid.file`; the only removers are
/// `Tclunk` and `Tversion`'s clear, so without a ceiling a hostile guest
/// spends at least one host fd per 17-byte `Twalk(fid=0, newfid=k,
/// nwname=0)` and can double that with `Tlopen`, then
/// never clunks. The upstream crate runs in a separate minijailed crosvm
/// process where that is self-contained; here it runs IN the daemon, so
/// exhaustion takes down SQLite opens, IPC `accept`, and every other
/// sandbox's control channel with it.
///
/// 4096 is far above anything the real client asks for — the kernel v9fs
/// client holds one fid per open file plus a handful for the mount. It is
/// also the number the two-descriptor admission budget multiplies, which is
/// why the daemon raises
/// `RLIMIT_NOFILE` at startup — a ceiling above the process's own fd limit
/// bounds nothing.
pub(super) const P9_MAX_FIDS_PER_CONNECTION: usize = 4096;

/// An opened vendored `p9::Fid` holds its rooted `O_PATH` descriptor plus the
/// opened file descriptor stored in `Fid.file`.
pub(super) const P9_FDS_PER_FID: u64 = 2;

/// Listener/stream/server bookkeeping outside the fid table for one share.
/// Before the mount: the listener, the accept loop's spare, the root handle and
/// a stream not yet taken. After it: the stream, the root handle, and the
/// server's `/proc` and its own clone of the root handle.
pub(super) const P9_FIXED_FDS_PER_SHARE: u64 = 4;

/// Descriptor reservation charged for one active share listener.
pub(super) const P9_FD_RESERVATION_PER_SHARE: u64 =
    P9_MAX_FIDS_PER_CONNECTION as u64 * P9_FDS_PER_FID + P9_FIXED_FDS_PER_SHARE;

/// Intended daemon-wide share concurrency: four fully populated sandboxes.
pub(super) const MAX_RESERVED_P9_SHARES: usize = 4 * MAX_P9_SHARES as usize;

/// Descriptors the admitted 9p share plane may legitimately hold daemon-wide:
/// [`MAX_RESERVED_P9_SHARES`] shares, each reserving two fds per fid plus
/// fixed listener/server overhead.
///
/// This is the number that makes the fid ceiling mean something. A ceiling
/// above the serving process's own `RLIMIT_NOFILE` bounds nothing: the
/// daemon would hit `EMFILE` daemon-wide — the SQLite pool, the IPC
/// listener's `accept`, every other sandbox's control channel — long
/// before the p9 server refused a single `Twalk`. The ceiling and the
/// descriptor budget are ONE change.
pub(super) const NOFILE_SHARE_PLANE_BUDGET: u64 =
    MAX_RESERVED_P9_SHARES as u64 * P9_FD_RESERVATION_PER_SHARE;

/// Descriptors kept outside the share reservation for SQLite, IPC, VM muxes,
/// logs, and ordinary daemon work.
pub(super) const NOFILE_DAEMON_HEADROOM: u64 = 65_536;

/// The soft `RLIMIT_NOFILE` the daemon asks for at startup — a round power of
/// two above the full share-plane reservation plus explicit daemon headroom.
/// Deliberately a
/// concrete number rather than "the hard limit": a hard limit is often
/// `RLIM_INFINITY`, and asking for infinity is both meaningless as a
/// budget and rejected outright on some platforms.
pub(super) const NOFILE_TARGET: u64 = 262_144;

/// What soft `RLIMIT_NOFILE` should the daemon set, given the current
/// `(soft, hard)`? `None` means leave it alone. `None` for either input
/// means "unlimited" (rustix's representation).
///
/// Pure, so the policy is testable without touching the process — the
/// syscall half is [`raise_nofile_soft_limit`]. Never raises the hard
/// limit (that needs `CAP_SYS_RESOURCE`, an authority the daemon
/// deliberately does not hold) and never lowers anything.
pub(super) fn nofile_soft_target(soft: Option<u64>, hard: Option<u64>) -> Option<u64> {
    let want = match hard {
        Some(h) => NOFILE_TARGET.min(h),
        None => NOFILE_TARGET,
    };
    match soft {
        // Already unlimited — nothing to raise.
        None => None,
        Some(s) if s >= want => None,
        Some(_) => Some(want),
    }
}

/// The daemon must ask for at least one sandbox's worth of share
/// descriptors, or the fid ceiling is decorative. A compile-time
/// assertion, not a test: it is a relation between two constants, and
/// clippy rightly refuses a runtime `assert!` on a constant value.
const _: () = assert!(NOFILE_TARGET >= NOFILE_SHARE_PLANE_BUDGET + NOFILE_DAEMON_HEADROOM);

/// Share permits supported by the actual post-raise soft limit. `None` is an
/// unlimited rlimit. Headroom is subtracted before the per-share reservation;
/// a low limit therefore refuses shares instead of allowing a guest to drive
/// unrelated daemon descriptors into EMFILE.
pub(super) fn p9_share_capacity(soft: Option<u64>) -> usize {
    match soft {
        None => MAX_RESERVED_P9_SHARES,
        Some(soft) => ((soft.saturating_sub(NOFILE_DAEMON_HEADROOM) / P9_FD_RESERVATION_PER_SHARE)
            as usize)
            .min(MAX_RESERVED_P9_SHARES),
    }
}

/// Raise this process's soft `RLIMIT_NOFILE` toward `NOFILE_TARGET`
/// (262144), bounded by the hard limit. Returns the resulting soft limit
/// (`None` = unlimited).
///
/// The 9p share plane can hold two host descriptors per opened fid, so its
/// per-connection fid ceiling is only a bound when admission reserves that
/// worst case beneath the process limit. Otherwise the daemon hits `EMFILE`
/// daemon-wide — the SQLite pool, the IPC listener's `accept`, every other
/// sandbox's control channel — before the p9 server refuses anything.
///
/// Best-effort by design: a host whose hard limit sits below that budget
/// gets a WARN naming the number, not a refusal to start — the share plane
/// is one tier of one backend, and the daemon has plenty to do without it.
/// Never raises the hard limit (that needs `CAP_SYS_RESOURCE`, an authority
/// the daemon deliberately does not hold) and never lowers anything.
pub fn raise_nofile_soft_limit() -> Option<u64> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    let before = getrlimit(Resource::Nofile);
    if let Some(want) = nofile_soft_target(before.current, before.maximum) {
        let r = setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(want),
                maximum: before.maximum,
            },
        );
        match r {
            Ok(()) => tracing::info!(
                soft_before = ?before.current,
                soft_after = want,
                hard = ?before.maximum,
                budget = NOFILE_SHARE_PLANE_BUDGET,
                "raised RLIMIT_NOFILE for the 9p share plane"
            ),
            Err(e) => tracing::warn!(
                error = %e,
                soft = ?before.current,
                hard = ?before.maximum,
                "could not raise RLIMIT_NOFILE; the 9p share fid ceiling may be \
                 above this process's descriptor limit"
            ),
        }
    }

    let after = getrlimit(Resource::Nofile).current;
    if p9_share_capacity(after) == 0 {
        tracing::warn!(
            soft = ?after,
            reservation = P9_FD_RESERVATION_PER_SHARE,
            headroom = NOFILE_DAEMON_HEADROOM,
            "RLIMIT_NOFILE cannot admit one 9p share without consuming daemon \
             headroom; sandboxes with a Bind will be refused. Raise \
             LimitNOFILE on the service unit."
        );
    }
    after
}

/// Open the directory a `Bind` shares. Called once, at create: the
/// handle, not the path, is what the landlock rule and the 9p server are built
/// from, so the share stays the directory the caller named then.
///
/// Refuses a path that does not exist, is no directory, or has a link in any part.
/// The daemon has resolved the path before ([`resolve_shared_path`]), but a folder on
/// it can change between that look and this open, so no link is followed here, not
/// even one of the system's: a resolved path has none.
pub(super) fn open_share_root(host: &Path) -> Result<File, SandboxError> {
    use rustix::fs::{CWD, Mode, OFlags, ResolveFlags, openat2};

    // As messages name it: without a trailing slash or dot.
    let host: PathBuf = host.components().collect();
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    openat2(CWD, &host, flags, Mode::empty(), ResolveFlags::NO_SYMLINKS)
        .map(File::from)
        .map_err(|error| {
            // A second look names the link, if it is still there.
            if error == rustix::io::Errno::LOOP
                && let Err(link @ SharedPathError::Link { .. }) = resolve_shared_path(&host)
            {
                return SandboxError::InvalidSpec(link.to_string());
            }
            let why = if error == rustix::io::Errno::NOTDIR {
                "it is not a folder".to_string()
            } else {
                format!("it cannot be opened: {error}")
            };
            SandboxError::InvalidSpec(format!("cannot share {host:?} with the sandbox: {why}"))
        })
}

/// The places of the opens, daemon-wide. The looks have their own.
static OPENING: Semaphore = Semaphore::const_new(SHARED_PATH_PLACES);

/// [`open_share_root`] off the async workers, for at most `limit`, the wait
/// for a place in [`SHARED_PATH_PLACES`] included. An open that is still
/// waiting then keeps its thread and its place until the system answers.
pub(super) async fn open_share_root_within(
    host: PathBuf,
    limit: Duration,
) -> Result<File, SandboxError> {
    let named = host.clone();
    let opening = async move {
        let place = OPENING.acquire().await;
        tokio::task::spawn_blocking(move || {
            let _until_answered = place;
            open_share_root(&host)
        })
        .await
    };
    match tokio::time::timeout(limit, opening).await {
        Ok(opened) => opened.map_err(|e| SandboxError::Backend(format!("share root task: {e}")))?,
        Err(_) => Err(SandboxError::InvalidSpec(format!(
            "cannot share {named:?} with the sandbox: it cannot be opened: no answer within \
             {limit:?}"
        ))),
    }
}

/// Serve one accepted 9p connection to completion, rooted at the directory
/// `share_root` is open on, with a uid/gid map of `{daemon-euid → 0}` /
/// `{daemon-egid → 0}` so the root-running guest sees the operator's
/// files as root-owned (git's "dubious ownership" would otherwise break
/// the primary `/workspace` use case; the map affects only `getattr`
/// display — it grants no `chown` authority).
///
/// No daemon state is captured (the sidecar-ready seam, and the one lock that
/// all shares of the process have in common; see the
/// module doc). Ordering is load-bearing: the [`p9::Server`] is built
/// **first** (it opens `/proc` with `O_PATH`, which must happen before
/// the landlock restriction), then the thread self-restricts to
/// `share_root`, then the serve loop runs.
///
/// `readonly` refuses every change, in both layers (module doc).
///
/// `left_out` is called at most once, when a listing has left out a name that
/// is not UTF-8.
pub(super) fn serve_p9_connection(
    stream: StdUnixStream,
    share_root: &File,
    readonly: bool,
    left_out: impl FnOnce(),
) {
    let uid = rustix::process::geteuid().as_raw();
    let gid = rustix::process::getegid().as_raw();
    let config = share_server_config(uid, gid, readonly);
    serve_p9_connection_with(stream, share_root, config, readonly, left_out);
}

/// [`serve_p9_connection`] with the server's config given, so that a test can
/// have the landlock layer without the server's.
fn serve_p9_connection_with(
    stream: StdUnixStream,
    share_root: &File,
    config: p9::Config,
    readonly: bool,
    left_out: impl FnOnce(),
) {
    // Build the server FIRST — it opens /proc (O_PATH) at construction,
    // which the landlock restriction below would otherwise deny.
    let server = share_root
        .try_clone()
        .and_then(|root| p9::Server::with_root(config, root));
    let mut server = match server {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                share_root = ?share_root,
                error = %e,
                "p9 Server::with_root failed; closing share connection"
            );
            return;
        }
    };
    // Self-restrict THIS thread to the share root before reading the
    // first frame (what it confines, and what not: the module doc).
    // FAIL CLOSED: on any arm where the ruleset is not in force we drop the
    // stream instead of entering the serve loop, so the guest's mount fails
    // rather than being answered by an unconfined daemon-euid server.
    if let Err(e) = restrict_thread_to_share_root(share_root, readonly) {
        tracing::error!(
            share_root = ?share_root,
            error = %e,
            "9p share confinement could not be armed; CLOSING the connection \
             unserved (the create-time gate should have refused this sandbox)"
        );
        return;
    }

    // `&UnixStream` is both `Read` and `Write`; handle_message reads one
    // Tframe and writes one Rframe per call. Loop until the guest closes
    // (clean EOF) or a transport error ends the connection.
    let mut reader = &stream;
    let mut writer = &stream;
    let mut left_out = Some(left_out);
    loop {
        match server.handle_message(&mut reader, &mut writer) {
            Ok(()) => {
                if server.left_out_a_name()
                    && let Some(left_out) = left_out.take()
                {
                    left_out();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                tracing::debug!(error = %e, "p9 share connection ended");
                break;
            }
        }
    }
}

/// The 9p `Config` every share connection is served with. Extracted so the
/// non-default fields — all security-relevant, all opting out of the
/// vendored crate's upstream-identical defaults — have exactly one
/// definition that a test can read back.
///
/// `allow_symlinks` opts into the vendored TSYMLINK containment policy (ADR
/// 0027; the crate's default stays upstream's unconditional refusal).
/// `max_fids` opts into a real per-connection fid ceiling (the crate's
/// default is unbounded). `read_only` is set for a read-only share. Every
/// other field keeps `Server::new`'s exact default.
fn share_server_config(uid: u32, gid: u32, readonly: bool) -> p9::Config {
    p9::Config {
        // Not read by `Server::with_root`, and no directory by itself.
        root: Path::new("").into(),
        uid_map: std::collections::BTreeMap::from([(uid, 0u32)]),
        gid_map: std::collections::BTreeMap::from([(gid, 0u32)]),
        allow_symlinks: true,
        max_fids: P9_MAX_FIDS_PER_CONNECTION,
        read_only: readonly,
        ..Default::default()
    }
}

/// Restrict the calling thread to `share_root` via Landlock, which confines
/// every open, create, remove, rename and link of a 9p share (module doc).
/// Best-effort ABI v5, matching the entrypoint's `apply_landlock_from_env`
/// posture. With `readonly` the root gets the rights to read files and folders
/// and no other.
///
/// `Err` means the ruleset is NOT in force and the caller must close the
/// connection unserved. Every failure arm returns `Err`, including the two
/// that used to `warn!` and fall through to the serve loop
/// (`RulesetStatus::NotEnforced`, and a build error). Reaching one at all
/// means the create-time gate was bypassed — in production
/// `probe_landlock_support` refuses the `Bind` before a listener
/// is ever bound.
fn restrict_thread_to_share_root(
    share_root: &File,
    readonly: bool,
) -> Result<RulesetStatus, String> {
    use landlock::{
        ABI, Access, AccessFs, CompatLevel, Compatible, PathBeneath, Ruleset, RulesetAttr,
        RulesetCreatedAttr,
    };

    // Landlock requires no_new_privs on the calling thread. It is
    // per-thread (per-task), so setting it on this serving thread does not
    // affect other daemon threads; the serving thread never execs, so NNP is
    // harmless here beyond satisfying landlock_restrict_self. rustix's safe
    // wrapper keeps this crate's 9p path `unsafe`-free.
    rustix::thread::set_no_new_privs(true)
        .map_err(|e| format!("set_no_new_privs (landlock_restrict_self requires it): {e}"))?;

    let abi = ABI::V5;
    // The share root only — the thread serves openat-rooted ops under the
    // root and reopens fids via /proc/self/fd, whose *resolved targets*
    // landlock checks (in-root → allowed, out-of-root → EACCES). Every right
    // is handled below, so what a read-only root is not granted is refused.
    let granted = if readonly {
        AccessFs::ReadFile | AccessFs::ReadDir
    } else {
        AccessFs::from_all(abi)
    };
    let restrict = || -> Result<RulesetStatus, String> {
        let status = Ruleset::default()
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(abi))
            .map_err(|e| format!("handle_access: {e}"))?
            .create()
            .map_err(|e| format!("create: {e}"))?
            .add_rule(PathBeneath::new(share_root, granted))
            .map_err(|e| format!("add_rule: {e}"))?
            .restrict_self()
            .map_err(|e| format!("restrict_self: {e}"))?;
        Ok(status.ruleset)
    };
    // Exhaustive over the named variants ON PURPOSE — a new `RulesetStatus`
    // variant must be a compile error here, not a silent accept. The old
    // catch-all `Ok(_) => {}` is exactly how `PartiallyEnforced` came to be
    // accepted without anyone deciding it should be.
    match restrict()? {
        // Every requested right is in force.
        RulesetStatus::FullyEnforced => Ok(RulesetStatus::FullyEnforced),
        // Best-effort dropped rights the kernel does not know (an older
        // kernel under our ABI-v5 request). ACCEPTED, deliberately, but the
        // drops are not all alike: a missing `REFER` (ABI v2) is MORE
        // restrictive, since a v1 domain denies every cross-directory
        // rename or link; a missing `TRUNCATE` (ABI v3) or `IOCTL_DEV`
        // (ABI v5) leaves the operation it governs unrestricted. See
        // `probe_landlock_support` for why v1 is still the floor.
        RulesetStatus::PartiallyEnforced => Ok(RulesetStatus::PartiallyEnforced),
        // No ruleset is in force at all. This is the arm that used to warn
        // and serve.
        RulesetStatus::NotEnforced => {
            Err("landlock reported NotEnforced: no ruleset is in force on this host".to_string())
        }
    }
}

/// 9P2000.L has no way to send a name that is not UTF-8, and nothing in the
/// guest says that one is missing. Once per share; the name itself stays out.
fn warn_of_a_name_left_out(sandbox_id: SandboxId, share_index: usize) {
    tracing::warn!(
        sandbox_id = %sandbox_id,
        share_index,
        "a file in this shared folder has a name that is not valid UTF-8; the sandbox does \
         not see it"
    );
}

/// Per-VM 9p-share-mux accept loop (`v.sock_5200{3+i}`, byzantion/9.3). The
/// accepted `UnixStream` is the guest's `trans=fd` mount connection; it is
/// handed to a dedicated `std::thread` running [`serve_p9_connection`]
/// (never `spawn_blocking` — the thread self-restricts; module doc).
///
/// Each share takes ONE connection for the life of its VM: the guest mounts it
/// once, at boot, and never dials again. The listener closes as soon as that
/// connection has sent its first byte, so a share whose connection has ended
/// stays gone for as long as the sandbox lives. A connection that ends before
/// its first byte was never the mount's (the guest retries a connect that timed
/// out), so the loop waits for the next.
///
/// Like egress/inference there is no per-connection attribution and no
/// handshake — the per-(VM, share) listener is the identity, stronger than
/// egress: one listener, one `(sandbox_id, share_root)` pair fixed at create,
/// `readonly` with it.
pub(super) async fn run_p9_share_accept_loop(
    listener: UnixListener,
    share_root: File,
    readonly: bool,
    sandbox_id: SandboxId,
    share_index: usize,
) {
    // future/0089: the shared IPC accept support (see the control loop in
    // `firecracker.rs`). The share plane is the one closest to the
    // daemon's descriptor ceiling (8196 reserved per share), so an EMFILE
    // here was the most likely way to lose a live VM's share for good.
    let accepting = proxenos_ipc::UnixAcceptSupport::new();
    let stream = loop {
        let stream = match accepting.accept(&listener).await {
            Ok((s, _)) => s,
            Err(e) => {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    share_index,
                    error = %e,
                    "firecracker 9p share mux accept loop closed on a fatal accept fault"
                );
                return;
            }
        };
        match stream.ready(Interest::READABLE).await {
            Ok(ready) if !ready.is_read_closed() => break stream,
            _ => tracing::debug!(
                sandbox_id = %sandbox_id,
                share_index,
                "9p share connection ended before its first byte; waiting for the next"
            ),
        }
    };
    drop((listener, accepting));

    // Hand the async stream to a blocking std stream for the dedicated
    // serving thread.
    let served = stream
        .into_std()
        .and_then(|s| {
            s.set_nonblocking(false)?;
            Ok(s)
        })
        .and_then(|s| {
            std::thread::Builder::new()
                .name(format!("p9-share-{share_index}"))
                .spawn(move || {
                    serve_p9_connection(s, &share_root, readonly, || {
                        warn_of_a_name_left_out(sandbox_id, share_index);
                    });
                    tracing::info!(
                        sandbox_id = %sandbox_id,
                        share_index,
                        "9p share connection ended; this sandbox does not get the share back"
                    );
                })
        });
    if let Err(e) = served {
        tracing::warn!(
            sandbox_id = %sandbox_id,
            share_index,
            error = %e,
            "9p share could not be served; this sandbox does not get the share back"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::Arc;

    // 9P2000.L message type codes (see the Linux `net/9p` protocol).
    const TVERSION: u8 = 100;
    const RVERSION: u8 = 101;
    const TATTACH: u8 = 104;
    const RATTACH: u8 = 105;
    const TWALK: u8 = 110;
    const RWALK: u8 = 111;
    const TLOPEN: u8 = 12;
    const RLOPEN: u8 = 13;
    const TREADDIR: u8 = 40;
    const RREADDIR: u8 = 41;
    const TREAD: u8 = 116;
    const RREAD: u8 = 117;
    const TSYMLINK: u8 = 16;
    const RSYMLINK: u8 = 17;
    const TREADLINK: u8 = 22;
    const RREADLINK: u8 = 23;
    const TRENAMEAT: u8 = 74;
    const RRENAMEAT: u8 = 75;
    const TSETATTR: u8 = 26;
    const RSETATTR: u8 = 27;
    const TGETATTR: u8 = 24;
    const RGETATTR: u8 = 25;
    const TSTATFS: u8 = 8;
    const RSTATFS: u8 = 9;
    const TLCREATE: u8 = 14;
    const RLCREATE: u8 = 15;
    const TLINK: u8 = 70;
    const RLINK: u8 = 71;
    const TMKDIR: u8 = 72;
    const RMKDIR: u8 = 73;
    const TUNLINKAT: u8 = 76;
    const RUNLINKAT: u8 = 77;
    const TCLUNK: u8 = 120;
    const RCLUNK: u8 = 121;
    const RLERROR: u8 = 7;
    const TMKNOD: u8 = 18;
    const TRENAME: u8 = 20;
    const TXATTRWALK: u8 = 30;
    const TXATTRCREATE: u8 = 32;
    const TFSYNC: u8 = 50;
    const RFSYNC: u8 = 51;
    const TLOCK: u8 = 52;
    const RLOCK: u8 = 53;
    const TGETLOCK: u8 = 54;
    const RGETLOCK: u8 = 55;
    const TFLUSH: u8 = 108;
    const RFLUSH: u8 = 109;
    const TWRITE: u8 = 118;
    const RWRITE: u8 = 119;
    const TREMOVE: u8 = 122;

    const NOTAG: u16 = u16::MAX;
    const NOFID: u32 = u32::MAX;
    const QTSYMLINK: u8 = 0x02;
    const P9_SETATTR_MODE: u32 = 0x0000_0001;
    const P9_SETATTR_UID: u32 = 0x0000_0002;
    const P9_SETATTR_SIZE: u32 = 0x0000_0008;
    const P9_SETATTR_MTIME: u32 = 0x0000_0020;
    const P9_SETATTR_MTIME_SET: u32 = 0x0000_0100;

    /// A minimal hand-encoded 9P2000.L client — the p9 crate's wire types
    /// (`Tframe`/`Rframe`/`WireFormat`) are private in 0.3, so the escape
    /// tests speak the wire directly. Framing: `size[4] type[1] tag[2]
    /// body`, all little-endian; strings are `len[2] bytes`.
    struct Client {
        stream: StdUnixStream,
    }

    impl Client {
        fn new(stream: StdUnixStream) -> Self {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            Client { stream }
        }

        /// Send a T-message, read the reply. Returns `(reply_type, body)`.
        fn rpc(&mut self, ty: u8, tag: u16, body: &[u8]) -> (u8, Vec<u8>) {
            self.try_rpc(ty, tag, body).unwrap()
        }

        /// [`Client::rpc`] for a test that expects the connection to end.
        fn try_rpc(&mut self, ty: u8, tag: u16, body: &[u8]) -> std::io::Result<(u8, Vec<u8>)> {
            let size = (7 + body.len()) as u32;
            let mut frame = Vec::with_capacity(size as usize);
            frame.extend_from_slice(&size.to_le_bytes());
            frame.push(ty);
            frame.extend_from_slice(&tag.to_le_bytes());
            frame.extend_from_slice(body);
            self.stream.write_all(&frame)?;

            let mut hdr = [0u8; 7];
            self.stream.read_exact(&mut hdr)?;
            let rsize = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
            let rty = hdr[4];
            let mut rest = vec![0u8; rsize as usize - 7];
            self.stream.read_exact(&mut rest)?;
            Ok((rty, rest))
        }
    }

    /// Whether this host can arm a Landlock ruleset — the LSM's own
    /// answer, not a kernel-version parse.
    fn landlock_available() -> bool {
        use crate::backend::kernel_features::{LandlockSupport, probe_landlock_support};
        probe_landlock_support() == LandlockSupport::Enforcing
    }

    /// Defer a test that CANNOT run where landlock is unavailable, and say
    /// so in a greppable way. Returns `true` when the caller should return.
    ///
    /// Since the serving thread became fail-closed, every test that drives
    /// the real server needs this: without landlock the connection is
    /// closed unserved, which is correct behaviour and not a test failure.
    /// But "this host cannot run this test" and "this test passed" must
    /// never look the same, which is exactly what the old bare `eprintln`
    /// self-skips did — the pre-fix suite was green on precisely the hosts
    /// where the fail-open was live.
    ///
    /// `PROXENOS_REQUIRE_LANDLOCK=1` turns the deferral into a hard
    /// failure. Set it on lanes that must not defer — CI's Linux job does,
    /// and those runners demonstrably enforce landlock today (the
    /// confinement assertions are green there).
    #[must_use]
    fn defer_without_landlock(what: &str) -> bool {
        if landlock_available() {
            return false;
        }
        assert!(
            std::env::var_os("PROXENOS_REQUIRE_LANDLOCK").is_none(),
            "PROXENOS_REQUIRE_LANDLOCK is set, but this host cannot arm a landlock \
             ruleset — refusing to defer {what}"
        );
        eprintln!("DEFERRED[landlock-unenforceable]: {what}");
        true
    }

    fn put_str(b: &mut Vec<u8>, s: &str) {
        put_bytes(b, s.as_bytes());
    }

    /// A string field whose bytes need not be UTF-8.
    fn put_bytes(b: &mut Vec<u8>, s: &[u8]) {
        b.extend_from_slice(&(s.len() as u16).to_le_bytes());
        b.extend_from_slice(s);
    }

    fn le_u32(b: &[u8]) -> u32 {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }

    /// Tversion + Tattach(fid 0 = root). Panics on any non-happy reply.
    fn handshake(c: &mut Client) {
        let mut b = Vec::new();
        b.extend_from_slice(&65536u32.to_le_bytes()); // msize hint
        put_str(&mut b, "9P2000.L");
        let (ty, _) = c.rpc(TVERSION, NOTAG, &b);
        assert_eq!(ty, RVERSION, "Tversion rejected");

        let mut b = Vec::new();
        b.extend_from_slice(&0u32.to_le_bytes()); // fid = 0 (root)
        b.extend_from_slice(&NOFID.to_le_bytes()); // afid
        put_str(&mut b, ""); // uname
        put_str(&mut b, "proxenos_share_0"); // aname
        b.extend_from_slice(&0u32.to_le_bytes()); // n_uname
        let (ty, rest) = c.rpc(TATTACH, 0, &b);
        assert_eq!(
            ty,
            RATTACH,
            "Tattach rejected (rlerror ecode {:?})",
            (ty == RLERROR).then(|| le_u32(&rest))
        );
    }

    /// Twalk `from` → `newfid` over `names`. Returns `(reply_type, body)`.
    fn walk(c: &mut Client, from: u32, newfid: u32, names: &[&str]) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&from.to_le_bytes());
        b.extend_from_slice(&newfid.to_le_bytes());
        b.extend_from_slice(&(names.len() as u16).to_le_bytes());
        for n in names {
            put_str(&mut b, n);
        }
        c.rpc(TWALK, 0, &b)
    }

    /// Tsymlink(dfid, name, target, gid=0). Returns `(reply_type, body)`.
    fn symlink(c: &mut Client, dfid: u32, name: &str, target: &str) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&dfid.to_le_bytes());
        put_str(&mut b, name);
        put_str(&mut b, target);
        b.extend_from_slice(&0u32.to_le_bytes()); // gid
        c.rpc(TSYMLINK, 0, &b)
    }

    /// Treadlink(fid). Returns `(reply_type, body)`.
    fn readlink(c: &mut Client, fid: u32) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&fid.to_le_bytes());
        c.rpc(TREADLINK, 0, &b)
    }

    /// Trenameat(olddirfid, oldname, newdirfid, newname). Returns
    /// `(reply_type, body)`.
    fn rename_at(
        c: &mut Client,
        olddirfid: u32,
        oldname: &str,
        newdirfid: u32,
        newname: &str,
    ) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&olddirfid.to_le_bytes());
        put_str(&mut b, oldname);
        b.extend_from_slice(&newdirfid.to_le_bytes());
        put_str(&mut b, newname);
        c.rpc(TRENAMEAT, 0, &b)
    }

    /// Read the P9String at the head of a reply body (`len[2] bytes`).
    fn get_str(body: &[u8]) -> String {
        let len = u16::from_le_bytes([body[0], body[1]]) as usize;
        String::from_utf8(body[2..2 + len].to_vec()).unwrap()
    }

    /// The names in the open folder `fid`, sorted, without `.` and `..`: Treaddir
    /// of at most `count` bytes a time until a reply is empty. `Err` is the
    /// server's error code.
    fn list(c: &mut Client, fid: u32, count: u32) -> Result<Vec<String>, u32> {
        let listed = list_with_qids(c, fid, count)?;
        Ok(listed.into_iter().map(|(name, _, _)| name).collect())
    }

    /// [`list`] with the type and the path of each entry's qid.
    fn list_with_qids(c: &mut Client, fid: u32, count: u32) -> Result<Vec<(String, u8, u64)>, u32> {
        let mut names = Vec::new();
        let mut offset = 0u64;
        loop {
            let mut b = Vec::new();
            b.extend_from_slice(&fid.to_le_bytes());
            b.extend_from_slice(&offset.to_le_bytes());
            b.extend_from_slice(&count.to_le_bytes());
            let (ty, body) = c.rpc(TREADDIR, 0, &b);
            if ty != RREADDIR {
                return Err(le_u32(&body));
            }
            // count[4], then per entry: qid[13] offset[8] type[1] name[s].
            let mut entries = &body[4..];
            if entries.is_empty() {
                names.sort();
                return Ok(names);
            }
            while !entries.is_empty() {
                offset = u64::from_le_bytes(entries[13..21].try_into().unwrap());
                let name = get_str(&entries[22..]);
                // qid: type[1] version[4] path[8].
                let (kind, path) = (entries[0], &entries[5..13]);
                let path = u64::from_le_bytes(path.try_into().unwrap());
                entries = &entries[24 + name.len()..];
                if name != "." && name != ".." {
                    names.push((name, kind, path));
                }
            }
        }
    }

    /// Tlopen(fid, O_RDONLY). Returns `(reply_type, body)`.
    fn lopen_rdonly(c: &mut Client, fid: u32) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&fid.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // O_RDONLY
        c.rpc(TLOPEN, 0, &b)
    }

    /// Tlopen(fid, flags). Returns `(reply_type, body)`.
    fn lopen(c: &mut Client, fid: u32, flags: u32) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&fid.to_le_bytes());
        b.extend_from_slice(&flags.to_le_bytes());
        c.rpc(TLOPEN, 0, &b)
    }

    /// Tlcreate(dfid, name, flags, 0o644, gid=0). Returns `(reply_type, body)`.
    fn lcreate(c: &mut Client, dfid: u32, name: &str, flags: u32) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&dfid.to_le_bytes());
        put_str(&mut b, name);
        b.extend_from_slice(&flags.to_le_bytes());
        b.extend_from_slice(&0o644u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // gid
        c.rpc(TLCREATE, 0, &b)
    }

    /// Tlink(dfid, fid, name). Returns `(reply_type, body)`.
    fn link(c: &mut Client, dfid: u32, fid: u32, name: &str) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&dfid.to_le_bytes());
        b.extend_from_slice(&fid.to_le_bytes());
        put_str(&mut b, name);
        c.rpc(TLINK, 0, &b)
    }

    /// Tmkdir(dfid, name, 0o755, gid=0). Returns `(reply_type, body)`.
    fn mkdir(c: &mut Client, dfid: u32, name: &str) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&dfid.to_le_bytes());
        put_str(&mut b, name);
        b.extend_from_slice(&0o755u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // gid
        c.rpc(TMKDIR, 0, &b)
    }

    /// Tunlinkat(dirfd, name, flags=0). Returns `(reply_type, body)`.
    fn unlink_at(c: &mut Client, dirfd: u32, name: &str) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&dirfd.to_le_bytes());
        put_str(&mut b, name);
        b.extend_from_slice(&0u32.to_le_bytes());
        c.rpc(TUNLINKAT, 0, &b)
    }

    /// The body of a Tgetattr(fid) for the basic attributes.
    fn getattr_body(fid: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&fid.to_le_bytes());
        b.extend_from_slice(&0x7ffu64.to_le_bytes()); // request_mask
        b
    }

    /// Tsetattr(fid) with `valid` naming which of `mode` and `mtime_sec`
    /// apply. Returns `(reply_type, body)`.
    fn setattr(c: &mut Client, fid: u32, valid: u32, mode: u32, mtime_sec: u64) -> (u8, Vec<u8>) {
        let mut b = Vec::new();
        b.extend_from_slice(&fid.to_le_bytes());
        b.extend_from_slice(&valid.to_le_bytes());
        b.extend_from_slice(&mode.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes()); // uid
        b.extend_from_slice(&0u32.to_le_bytes()); // gid
        b.extend_from_slice(&0u64.to_le_bytes()); // size
        b.extend_from_slice(&0u64.to_le_bytes()); // atime_sec
        b.extend_from_slice(&0u64.to_le_bytes()); // atime_nsec
        b.extend_from_slice(&mtime_sec.to_le_bytes());
        b.extend_from_slice(&0u64.to_le_bytes()); // mtime_nsec
        c.rpc(TSETATTR, 0, &b)
    }

    /// Permission bits of a host file.
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Drive a full 9P2000.L session against the REAL `p9::Server` over a
    /// socketpair: prove it serves in-root reads, refuses privilege
    /// escalation (chown), does not follow symlinks at walk, and — with
    /// landlock — opens nothing out of root (module doc). Deferred on a host
    /// without landlock, where the connection is closed unserved.
    #[test]
    fn p9_server_serves_in_root_and_confines_escapes() {
        if defer_without_landlock("p9_server_serves_in_root_and_confines_escapes") {
            return;
        }
        // `base/share` is the attach root; `base/victim.txt` is its sibling,
        // both inside one tempdir so nothing leaks.
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("hello.txt"), b"hi").unwrap();
        std::fs::write(root.join("moved.txt"), b"secret").unwrap();
        std::fs::write(base.path().join("victim.txt"), b"secret").unwrap();
        // A pre-created in-share symlink pointing OUTSIDE the root — the
        // realistic hostile artifact (created host-side so the test does not
        // depend on the crate's symlink-create path, only its open path).
        std::os::unix::fs::symlink("../victim.txt", root.join("escape")).unwrap();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));

        let mut c = Client::new(client_end);
        handshake(&mut c);

        // Positive control: walk + open + read an in-root file. Proves the
        // server actually serves (a deny-everything server would pass the
        // escape asserts trivially).
        let (ty, _) = walk(&mut c, 0, 1, &["hello.txt"]);
        assert_eq!(ty, RWALK, "in-root walk failed");
        let (ty, _) = lopen_rdonly(&mut c, 1);
        assert_eq!(ty, RLOPEN, "in-root open failed");
        let mut b = Vec::new();
        b.extend_from_slice(&1u32.to_le_bytes()); // fid
        b.extend_from_slice(&0u64.to_le_bytes()); // offset
        b.extend_from_slice(&64u32.to_le_bytes()); // count
        let (ty, rest) = c.rpc(TREAD, 0, &b);
        assert_eq!(ty, RREAD, "in-root read failed");
        let n = le_u32(&rest) as usize;
        assert_eq!(&rest[4..4 + n], b"hi", "in-root read returned wrong bytes");

        // chown-from-guest degrades to EPERM (privilege, not landlock —
        // the uid_map affects only getattr display, never chown authority).
        // Skip when the test runs as root (root CAN chown to 0).
        if rustix::process::geteuid().as_raw() != 0 {
            let mut b = Vec::new();
            b.extend_from_slice(&0u32.to_le_bytes()); // fid (root dir)
            b.extend_from_slice(&P9_SETATTR_UID.to_le_bytes()); // valid = UID
            b.extend_from_slice(&0u32.to_le_bytes()); // mode
            b.extend_from_slice(&0u32.to_le_bytes()); // uid = 0 (root)
            b.extend_from_slice(&0u32.to_le_bytes()); // gid
            b.extend_from_slice(&0u64.to_le_bytes()); // size
            b.extend_from_slice(&0u64.to_le_bytes()); // atime_sec
            b.extend_from_slice(&0u64.to_le_bytes()); // atime_nsec
            b.extend_from_slice(&0u64.to_le_bytes()); // mtime_sec
            b.extend_from_slice(&0u64.to_le_bytes()); // mtime_nsec
            let (ty, rest) = c.rpc(TSETATTR, 0, &b);
            assert_eq!(ty, RLERROR, "chown to uid 0 should be refused");
            assert_eq!(le_u32(&rest), libc::EPERM as u32, "chown should EPERM");
        }

        // Walking to the in-share symlink opens the symlink itself
        // (O_NOFOLLOW at lookup), so the walked qid is a symlink — a
        // server-layer property that holds regardless of landlock.
        let (ty, rest) = walk(&mut c, 0, 2, &["escape"]);
        assert_eq!(ty, RWALK, "walk to symlink failed");
        assert_eq!(
            u16::from_le_bytes([rest[0], rest[1]]),
            1,
            "expected one walked qid"
        );
        assert_eq!(
            rest[2], QTSYMLINK,
            "walked 'escape' should be a symlink qid"
        );

        // Opening the symlink would follow it out of root (open_fid clears
        // O_NOFOLLOW).
        assert_out_of_root_read_refused(&mut c, 0, 3, &["escape"]);

        // Landlock's own proof: a fid on a file that the host has moved out
        // of the share since. No link and no name is involved, so the open
        // reaches the file and landlock alone refuses it.
        let (ty, _) = walk(&mut c, 0, 4, &["moved.txt"]);
        assert_eq!(ty, RWALK, "in-root walk failed");
        std::fs::rename(root.join("moved.txt"), base.path().join("moved.txt")).unwrap();
        let (ty, rest) = lopen_rdonly(&mut c, 4);
        assert_eq!(ty, RLERROR, "an out-of-root open must be refused");
        assert_eq!(le_u32(&rest), libc::EACCES as u32);

        drop(c); // EOF → the server thread exits.
        server.join().unwrap();
    }

    /// Assert that reading `names` (a link that resolves OUTSIDE the share
    /// root) is refused — at the walk OR at the open (the reopen through
    /// `/proc/self/fd`) — never a successful `Rlopen`. The refusal is EACCES
    /// when landlock denies the resolved out-of-root target, or ELOOP when a
    /// hostile client `Tlopen`s a symlink fid directly through
    /// `/proc/self/fd` (the kernel's magic-symlink handling — a path the real
    /// v9fs client never takes, since it resolves symlinks client-side).
    /// Both block the out-of-root read; a successful `Rlopen` is the failure.
    fn assert_out_of_root_read_refused(c: &mut Client, from: u32, newfid: u32, names: &[&str]) {
        let is_blocked = |errno: u32| errno == libc::EACCES as u32 || errno == libc::ELOOP as u32;
        let (ty, rest) = walk(c, from, newfid, names);
        if ty == RLERROR {
            assert!(
                is_blocked(le_u32(&rest)),
                "walk refusal should be EACCES or ELOOP, got errno {}",
                le_u32(&rest)
            );
            return;
        }
        assert_eq!(ty, RWALK, "unexpected walk reply type {ty}");
        let (ty, rest) = lopen_rdonly(c, newfid);
        assert_eq!(
            ty, RLERROR,
            "out-of-root open must be refused (got type {ty})"
        );
        assert!(
            is_blocked(le_u32(&rest)),
            "open refusal should be EACCES or ELOOP, got errno {}",
            le_u32(&rest)
        );
    }

    /// Serve a real `p9::Server` with the PRODUCTION config but WITHOUT the
    /// landlock self-restriction.
    ///
    /// Only for asserting SERVER-LAYER properties — the vendored fid ceiling
    /// — which are the crate's, not landlock's, and so must be provable on
    /// every Linux lane rather than deferring on the host's LSM. Anything
    /// asserting CONFINEMENT must go through [`serve_p9_connection`], which
    /// is the landlocked path; that is the whole point of this file.
    fn serve_server_layer_only(stream: StdUnixStream, share_root: &File, readonly: bool) {
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        let root = share_root.try_clone().unwrap();
        let mut server = p9::Server::with_root(share_server_config(uid, gid, readonly), root)
            .expect("p9 Server::with_root");
        let mut reader = &stream;
        let mut writer = &stream;
        while server.handle_message(&mut reader, &mut writer).is_ok() {}
    }

    /// Every request is read to its stated end, so the one after it is answered
    /// whatever the first one held.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]).
    #[test]
    fn p9_share_answers_the_request_after_one_it_cannot_read() {
        // A symlink whose target is not UTF-8; the gid comes after it.
        let mut bad_target = Vec::new();
        bad_target.extend_from_slice(&0u32.to_le_bytes());
        put_str(&mut bad_target, "ln");
        put_bytes(&mut bad_target, &[0xff, 0xfe]);
        bad_target.extend_from_slice(&0u32.to_le_bytes());

        // A walk whose first of two names is not UTF-8.
        let mut bad_name = Vec::new();
        bad_name.extend_from_slice(&0u32.to_le_bytes());
        bad_name.extend_from_slice(&7u32.to_le_bytes());
        bad_name.extend_from_slice(&2u16.to_le_bytes());
        put_bytes(&mut bad_name, &[0xff, 0xfe]);
        put_str(&mut bad_name, "next");

        let mut too_long = getattr_body(0);
        too_long.extend_from_slice(&[0u8; 5]);
        let too_short = 0u32.to_le_bytes().to_vec();

        let cases = [
            (
                "a link target that is not UTF-8",
                TSYMLINK,
                bad_target,
                RLERROR,
            ),
            ("a file name that is not UTF-8", TWALK, bad_name, RLERROR),
            ("an unknown request type", 200, vec![0u8; 8], RLERROR),
            ("bytes after the last field", TGETATTR, too_long, RGETATTR),
            ("a missing last field", TGETATTR, too_short, RLERROR),
        ];
        let mut failures = Vec::new();
        for (what, ty, body, want) in cases {
            let root = tempfile::tempdir().unwrap();
            let (client_end, server_end) = StdUnixStream::pair().unwrap();
            let share_root = open_share_root(root.path()).unwrap();
            let server =
                std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
            let mut c = Client::new(client_end);
            handshake(&mut c);

            let first = c.try_rpc(ty, 1, &body).map(|(ty, _)| ty);
            if !matches!(first, Ok(got) if got == want) {
                failures.push(format!("{what}: want reply type {want}, got {first:?}"));
            }
            let next = c.try_rpc(TGETATTR, 2, &getattr_body(0)).map(|(ty, _)| ty);
            if !matches!(next, Ok(RGETATTR)) {
                failures.push(format!("{what}: the next request got {next:?}"));
            }
            drop(c);
            server.join().unwrap();
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// A listing leaves out a name that is not UTF-8 and gives the others, in one
    /// reply or in many. The caller hears of it once, however often it happens.
    #[test]
    fn p9_share_listing_leaves_out_a_name_that_is_not_utf8() {
        use std::os::unix::ffi::OsStrExt;
        use std::sync::atomic::{AtomicUsize, Ordering};
        if defer_without_landlock("p9_share_listing_leaves_out_a_name_that_is_not_utf8") {
            return;
        }
        let mut failures = Vec::new();
        for (good, bad, want_told) in [
            (&["a", "b", "c", "m", "w", "x", "y", "z"][..], 8u8, 1),
            (&[][..], 3, 1),
            (&["a.txt"][..], 0, 0),
        ] {
            let root = tempfile::tempdir().unwrap();
            // The first of the others is made before the good ones and the rest after
            // them: a folder can list by age, in either direction. For one that lists by
            // hash they are many: hardly all of the others come last.
            let mut names: Vec<Vec<u8>> = (0..bad).map(|i| vec![b'n', 0xff, b'0' + i]).collect();
            let at = names.len().min(1);
            names.splice(at..at, good.iter().map(|name| name.as_bytes().to_vec()));
            for name in names {
                std::fs::write(root.path().join(std::ffi::OsStr::from_bytes(&name)), b"x").unwrap();
            }
            let told = Arc::new(AtomicUsize::new(0));
            let (client_end, server_end) = StdUnixStream::pair().unwrap();
            let share_root = open_share_root(root.path()).unwrap();
            let server = std::thread::spawn({
                let told = Arc::clone(&told);
                move || {
                    serve_p9_connection(server_end, &share_root, false, || {
                        told.fetch_add(1, Ordering::SeqCst);
                    })
                }
            });
            let mut c = Client::new(client_end);
            handshake(&mut c);
            assert_eq!(walk(&mut c, 0, 1, &[]).0, RWALK);
            assert_eq!(lopen_rdonly(&mut c, 1).0, RLOPEN);
            let want: Vec<String> = good.iter().map(|name| name.to_string()).collect();
            // 64 bytes hold one or two entries, so a reply can end between a
            // name that is given and one that is not.
            for count in [8192, 64] {
                let got = list(&mut c, 1, count);
                if got.as_ref() != Ok(&want) {
                    failures.push(format!("{good:?} and {bad} others, {count} bytes: {got:?}"));
                }
            }
            drop(c);
            server.join().unwrap();
            let told = told.load(Ordering::SeqCst);
            if told != want_told {
                failures.push(format!("{good:?} and {bad} others: told {told} times"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// The warning names the sandbox and the share, and says what is missing.
    #[test]
    fn p9_share_warns_of_a_name_left_out() {
        let events = Arc::new(crate::test_support::SandboxEvents::for_tests_module(
            module_path!(),
        ));
        let sandbox_id = SandboxId(uuid::Uuid::new_v4());
        tracing::subscriber::with_default(Arc::clone(&events), || {
            warn_of_a_name_left_out(sandbox_id, 2);
        });
        let warned = events.fields_for(tracing::Level::WARN, &sandbox_id.to_string());
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert_eq!(warned[0]["share_index"], "2");
        assert_eq!(
            warned[0]["message"],
            "a file in this shared folder has a name that is not valid UTF-8; the sandbox does \
             not see it"
        );
    }

    /// A file that is gone by the time a listing looks at it is left out; a link
    /// that leads nowhere is still there. `stat_listed` gives any other failure as an
    /// error.
    #[test]
    fn p9_share_listing_leaves_out_a_file_that_is_gone() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("there"), b"x").unwrap();
        std::os::unix::fs::symlink("nowhere", root.path().join("link")).unwrap();
        let dir = File::open(root.path()).unwrap();
        assert!(p9::stat_listed(&dir, c"there").unwrap().is_some());
        assert!(p9::stat_listed(&dir, c"link").unwrap().is_some());
        assert!(p9::stat_listed(&dir, c"gone").unwrap().is_none());

        let no_folder = File::open(root.path().join("there")).unwrap();
        let error = p9::stat_listed(&no_folder, c"gone")
            .map(|_| ())
            .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotADirectory);
    }

    /// An error in reading the folder, here EINVAL, is the reply and is not taken for
    /// the end of the listing: the `net` folder of a process gives it once the process
    /// is gone. An error of an earlier request is not taken for one of the folder.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]).
    #[test]
    fn p9_share_listing_gives_the_error_of_the_folder() {
        // `cat` ends with its input, also when this test fails.
        let mut process = std::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let folder = PathBuf::from(format!("/proc/{}/net", process.id()));
        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&folder).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
        let mut c = Client::new(client_end);
        handshake(&mut c);
        assert_eq!(walk(&mut c, 0, 1, &[]).0, RWALK);
        assert_eq!(lopen_rdonly(&mut c, 1).0, RLOPEN);

        assert_eq!(walk(&mut c, 0, 2, &["absent"]).0, RLERROR);
        let names = list(&mut c, 1, 8192).unwrap();
        assert!(names.iter().any(|name| name == "dev"), "{names:?}");
        process.kill().unwrap();
        process.wait().unwrap();
        assert_eq!(list(&mut c, 1, 8192), Err(libc::EINVAL as u32));
        drop(c);
        server.join().unwrap();
    }

    /// An entry whose attributes the host does not give is listed all the same, with
    /// the number and the kind that the folder has for it.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]).
    #[test]
    fn p9_share_listing_gives_an_entry_without_its_attributes() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        const QTFILE: u8 = 0;
        const QTDIR: u8 = 0x80;
        let root = tempfile::tempdir().unwrap();
        let closed = root.path().join("closed");
        std::fs::create_dir_all(closed.join("folder")).unwrap();
        std::fs::write(closed.join("file.txt"), b"x").unwrap();
        let want: Vec<(String, u8, u64)> = [("file.txt", QTFILE), ("folder", QTDIR)]
            .map(|(name, kind)| {
                let number = std::fs::metadata(closed.join(name)).unwrap().ino();
                (name.to_string(), kind, number)
            })
            .into();
        let allow = |mode| {
            std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode)).unwrap();
        };

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(root.path()).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
        let mut c = Client::new(client_end);
        handshake(&mut c);
        assert_eq!(walk(&mut c, 0, 1, &["closed"]).0, RWALK);
        assert_eq!(lopen_rdonly(&mut c, 1).0, RLOPEN);
        // Its owner may read it and not enter it, so no attribute of an entry is given.
        allow(0o400);
        let got = list_with_qids(&mut c, 1, 8192);
        allow(0o700);
        assert_eq!(got, Ok(want));
        drop(c);
        server.join().unwrap();
    }

    /// What was read before an error of the folder is the reply. Without such entries
    /// the error is, so the next request meets it.
    #[test]
    fn p9_share_listing_gives_what_it_read_before_an_error() {
        let root = tempfile::tempdir().unwrap();
        // One below, so that `..` is this test's own: its time is in the reply too.
        let folder = root.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("file.txt"), b"x").unwrap();
        let dir = File::open(&folder).unwrap();
        let listing = |entries: bool, fails: bool| {
            let mut folder = p9::read_dir(&mut File::open(&folder).unwrap(), 0).unwrap();
            let mut error = fails.then(|| std::io::Error::from_raw_os_error(libc::EIO));
            p9::listing(&dir, 8192, &mut false, || {
                let entry = if entries { folder.next() } else { None };
                entry.or_else(|| error.take().map(Err))
            })
            .map_err(|error| error.raw_os_error())
        };

        let whole = listing(true, false).unwrap();
        assert!(!whole.is_empty());
        assert_eq!(listing(true, true), Ok(whole));
        assert_eq!(listing(false, true), Err(Some(libc::EIO)));
        assert_eq!(listing(false, false), Ok(Vec::new()));
    }

    /// A name is read up to its end, also one that is longer than the C library's
    /// type declares.
    #[test]
    fn p9_share_listing_reads_a_long_name_to_its_end() {
        let name = "n".repeat(300);
        let start = std::mem::offset_of!(libc::dirent64, d_name);
        let mut bytes = vec![0u8; 328];
        bytes[start..start + name.len()].copy_from_slice(name.as_bytes());
        let entry: Vec<u64> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|word| u64::from_ne_bytes(*word))
            .collect();
        // SAFETY: `entry` is aligned for the type and larger than it, and the name in
        // it ends with a NUL.
        let read = unsafe { p9::dirent_name(entry.as_ptr().cast()) }.unwrap();
        assert_eq!(read.as_bytes(), name.as_bytes());
    }

    /// A request larger than the agreed message size ends the connection: the
    /// server does not read past that size, so it cannot find the next request.
    #[test]
    fn p9_share_request_above_the_agreed_size_ends_the_connection() {
        let root = tempfile::tempdir().unwrap();
        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(root.path()).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
        let mut c = Client::new(client_end);
        handshake(&mut c); // agrees on 65536

        let mut body = getattr_body(0);
        body.resize(65536 - 7, 0);
        let (ty, _) = c.rpc(TGETATTR, 1, &body);
        assert_eq!(ty, RGETATTR, "a request of exactly the agreed size");

        body.push(0);
        let got = c.try_rpc(TGETATTR, 2, &body);
        assert!(got.is_err(), "one byte more must not be answered: {got:?}");
        drop(c);
        server.join().unwrap();
    }

    /// A name in a request is one component. Every request that carries one
    /// refuses the others with EINVAL, and nothing on disk changes.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]).
    #[test]
    fn p9_share_names_are_single_components() {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("file.txt"), b"in").unwrap();
        std::fs::write(root.join("sub").join("there.txt"), b"in").unwrap();
        std::fs::write(base.path().join("beside.txt"), b"out").unwrap();
        let tree = || {
            let mut names = Vec::new();
            for dir in [base.path().to_path_buf(), root.clone(), root.join("sub")] {
                for entry in std::fs::read_dir(&dir).unwrap() {
                    names.push(entry.unwrap().path());
                }
            }
            names.sort();
            names
        };
        let before = tree();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
        let mut c = Client::new(client_end);
        handshake(&mut c);
        let (ty, _) = walk(&mut c, 0, 1, &["file.txt"]);
        assert_eq!(ty, RWALK, "walk to file.txt failed");

        let absolute = base.path().join("beside.txt");
        let absolute = absolute.to_str().unwrap();
        let mut failures = Vec::new();
        let mut newfid = 100;
        for name in [
            "",
            ".",
            "..",
            "sub/there.txt",
            "sub/new",
            "../beside.txt",
            absolute,
        ] {
            newfid += 1;
            let replies = [
                ("walk", walk(&mut c, 0, newfid, &[name])),
                ("symlink", symlink(&mut c, 0, name, "file.txt")),
                ("mkdir", mkdir(&mut c, 0, name)),
                ("link", link(&mut c, 0, 1, name)),
                ("rename from", rename_at(&mut c, 0, name, 0, "renamed")),
                ("rename to", rename_at(&mut c, 0, "file.txt", 0, name)),
                ("unlink", unlink_at(&mut c, 0, name)),
            ];
            for (what, (ty, rest)) in replies {
                if ty != RLERROR || le_u32(&rest) != libc::EINVAL as u32 {
                    failures.push(format!("{what} {name:?}: type {ty}, body {rest:02x?}"));
                }
            }
            // A create turns its fid into the new file, so it gets its own.
            newfid += 1;
            let (ty, _) = walk(&mut c, 0, newfid, &[]);
            assert_eq!(ty, RWALK, "clone of the root fid failed");
            let (ty, rest) = lcreate(&mut c, newfid, name, 1);
            if ty != RLERROR || le_u32(&rest) != libc::EINVAL as u32 {
                failures.push(format!("create {name:?}: type {ty}, body {rest:02x?}"));
            }
        }
        let after = tree();
        drop(c);
        server.join().unwrap();
        assert!(failures.is_empty(), "{failures:#?}");
        assert_eq!(before, after, "a refused name must change nothing on disk");
    }

    /// Open and create take read, write or both. The fourth value of the access
    /// mode asks for neither, and is refused with EINVAL.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]).
    #[test]
    fn p9_share_open_and_create_ask_for_read_or_write() {
        const TRUNC: u32 = 0o1000;
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("file.txt"), b"kept").unwrap();
        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(root.path()).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
        let mut c = Client::new(client_end);
        handshake(&mut c);

        let mut failures = Vec::new();
        for (flags, allowed) in [
            (0, true),
            (1, true),
            (2, true),
            (3, false),
            (3 | TRUNC, false),
        ] {
            let (ty, _) = walk(&mut c, 0, 10 + flags, &["file.txt"]);
            assert_eq!(ty, RWALK, "walk to file.txt failed");
            let (ty, _) = walk(&mut c, 0, 2000 + flags, &[]);
            assert_eq!(ty, RWALK, "clone of the root fid failed");
            let created = format!("created-{flags}");
            let replies = [
                ("open", RLOPEN, lopen(&mut c, 10 + flags, flags)),
                (
                    "create",
                    RLCREATE,
                    lcreate(&mut c, 2000 + flags, &created, flags),
                ),
            ];
            for (what, ok, (ty, rest)) in replies {
                let refused = ty == RLERROR && le_u32(&rest) == libc::EINVAL as u32;
                if (allowed && ty != ok) || (!allowed && !refused) {
                    failures.push(format!("{what} with flags {flags:#o}: type {ty}"));
                }
            }
            if root.path().join(&created).exists() != allowed {
                failures.push(format!("{created}: exists is not {allowed}"));
            }
        }
        drop(c);
        server.join().unwrap();
        assert!(failures.is_empty(), "{failures:#?}");
        assert_eq!(
            std::fs::read(root.path().join("file.txt")).unwrap(),
            b"kept",
            "a refused open must not truncate"
        );
    }

    /// An open does not wait for the other end of a named pipe, so the serving
    /// thread comes back to its connection and ends with it. A file and a folder
    /// are opened without O_NONBLOCK.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]).
    #[test]
    fn p9_share_open_does_not_wait_for_the_other_end_of_a_pipe() {
        use rustix::fs::{CWD, FileType, Mode, OFlags, fcntl_getfl, mknodat};
        use std::os::fd::BorrowedFd;
        use std::os::unix::fs::OpenOptionsExt;

        let base = tempfile::tempdir().unwrap();
        let root = base.path().canonicalize().unwrap();
        std::fs::write(root.join("file"), b"").unwrap();
        std::fs::create_dir(root.join("folder")).unwrap();
        let pipe = root.join("pipe");
        mknodat(CWD, &pipe, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));
        let mut c = Client::new(client_end);
        handshake(&mut c);

        // The server runs in this process, so its descriptors are ours to look at.
        let opened = |path: &Path| -> Vec<OFlags> {
            std::fs::read_dir("/proc/self/fd")
                .unwrap()
                .map(|entry| entry.unwrap())
                .filter(|entry| std::fs::read_link(entry.path()).is_ok_and(|to| to == path))
                .map(|entry| {
                    let fd = entry.file_name().to_str().unwrap().parse().unwrap();
                    // SAFETY: the server keeps this descriptor until the client hangs up below.
                    fcntl_getfl(unsafe { BorrowedFd::borrow_raw(fd) }).unwrap()
                })
                .filter(|flags| !flags.contains(OFlags::PATH))
                .collect()
        };
        for (fid, name) in [(1, "file"), (2, "folder")] {
            assert_eq!(walk(&mut c, 0, fid, &[name]).0, RWALK, "walk to {name}");
            assert_eq!(lopen_rdonly(&mut c, fid).0, RLOPEN, "open of {name}");
            let flags = opened(&root.join(name));
            assert_eq!(flags.len(), 1, "{name}: {flags:?}");
            assert!(!flags[0].contains(OFlags::NONBLOCK), "{name}: {flags:?}");
        }

        assert_eq!(walk(&mut c, 0, 3, &["pipe"]).0, RWALK, "walk to pipe");
        let mut open = 3u32.to_le_bytes().to_vec();
        open.extend_from_slice(&0u32.to_le_bytes()); // O_RDONLY
        let answer = c.try_rpc(TLOPEN, 0, &open);
        drop(c);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !server.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let ended = server.is_finished();
        if !ended {
            // Let an open that waits go before any assert.
            std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&pipe)
                .unwrap();
        }
        server.join().unwrap();
        assert!(ended, "the serving thread ends with its connection");
        assert_eq!(answer.unwrap().0, RLOPEN, "open of the pipe");
    }

    /// No request reaches the attributes of a file outside the share: they are
    /// neither changed nor read, by whatever name the file is asked for.
    #[test]
    fn p9_share_attributes_outside_the_share_are_out_of_reach() {
        if defer_without_landlock("p9_share_attributes_outside_the_share_are_out_of_reach") {
            return;
        }
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir(&root).unwrap();
        let outside = base.path().join("outside.txt");
        std::fs::write(&outside, b"out").unwrap();
        set_mode(&outside, 0o644);
        let mtime = std::fs::metadata(&outside).unwrap().modified().unwrap();
        let outside_link = base.path().join("outside.link");
        std::os::unix::fs::symlink("outside.txt", &outside_link).unwrap();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));
        let mut c = Client::new(client_end);
        handshake(&mut c);

        let mut failures = Vec::new();
        let file_names: [&[&str]; 3] = [
            &["..", "outside.txt"],
            &["../outside.txt"],
            &[outside.to_str().unwrap()],
        ];
        for (i, names) in file_names.into_iter().enumerate() {
            let fid = 30 + i as u32;
            let replies = [
                ("walk", walk(&mut c, 0, fid, names)),
                ("mode", setattr(&mut c, fid, P9_SETATTR_MODE, 0o600, 0)),
                (
                    "mtime",
                    setattr(&mut c, fid, P9_SETATTR_MTIME | P9_SETATTR_MTIME_SET, 0, 1),
                ),
                ("getattr", c.rpc(TGETATTR, 0, &getattr_body(fid))),
                ("statfs", c.rpc(TSTATFS, 0, &fid.to_le_bytes())),
            ];
            for (what, (ty, _)) in replies {
                if ty != RLERROR {
                    failures.push(format!("{what} by {names:?}: type {ty}"));
                }
            }
        }
        let _ = walk(&mut c, 0, 40, &["..", "outside.link"]);
        let (ty, _) = readlink(&mut c, 40);
        if ty != RLERROR {
            failures.push(format!("readlink: type {ty}"));
        }
        drop(c);
        server.join().unwrap();

        if mode_of(&outside) != 0o644 {
            failures.push(format!("the mode is now {:o}", mode_of(&outside)));
        }
        if std::fs::metadata(&outside).unwrap().modified().unwrap() != mtime {
            failures.push("the modification time changed".to_string());
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// An attribute change follows the file, not the handle: it works in the
    /// share, also on a file that has been removed there, and is refused once
    /// the host has moved the file out.
    #[test]
    fn p9_share_attribute_change_is_refused_once_the_host_moved_the_file_out() {
        if defer_without_landlock(
            "p9_share_attribute_change_is_refused_once_the_host_moved_the_file_out",
        ) {
            return;
        }
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir(&root).unwrap();
        // A sibling whose path starts with the share's own.
        let beside = base.path().join("share-beside");
        std::fs::create_dir(&beside).unwrap();
        for name in ["held.txt", "removed.txt"] {
            std::fs::write(root.join(name), b"x").unwrap();
            set_mode(&root.join(name), 0o644);
        }

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));
        let mut c = Client::new(client_end);
        handshake(&mut c);
        for (fid, name) in [(1, "held.txt"), (2, "removed.txt")] {
            let (ty, _) = walk(&mut c, 0, fid, &[name]);
            assert_eq!(ty, RWALK, "walk to {name} failed");
        }

        let (ty, _) = setattr(&mut c, 1, P9_SETATTR_MODE, 0o640, 0);
        assert_eq!(ty, RSETATTR, "a change in the share must work");
        assert_eq!(mode_of(&root.join("held.txt")), 0o640);

        std::fs::remove_file(root.join("removed.txt")).unwrap();
        let (ty, _) = setattr(&mut c, 2, P9_SETATTR_MODE, 0o600, 0);
        assert_eq!(ty, RSETATTR, "a change to a removed, held file must work");

        std::fs::rename(root.join("held.txt"), beside.join("held.txt")).unwrap();
        let (ty, rest) = setattr(&mut c, 1, P9_SETATTR_MODE, 0o600, 0);
        assert_eq!(ty, RLERROR, "a file outside the share must be refused");
        assert_eq!(le_u32(&rest), libc::EACCES as u32);
        assert_eq!(mode_of(&beside.join("held.txt")), 0o640);

        drop(c);
        server.join().unwrap();
    }

    /// Landlock's part, in both directions: with a handle on a directory that
    /// the host has moved out of the share, no link and no rename crosses the
    /// share root, and nothing is created or removed out there.
    #[test]
    fn p9_share_no_link_or_rename_crosses_the_share_root() {
        if defer_without_landlock("p9_share_no_link_or_rename_crosses_the_share_root") {
            return;
        }
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir_all(root.join("dir")).unwrap();
        std::fs::write(root.join("in.txt"), b"in").unwrap();
        std::fs::write(root.join("dir").join("out.txt"), b"out").unwrap();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));
        let mut c = Client::new(client_end);
        handshake(&mut c);
        let fids: [(u32, &[&str]); 3] = [(1, &["dir"]), (2, &["in.txt"]), (3, &["dir", "out.txt"])];
        for (fid, names) in fids {
            let (ty, _) = walk(&mut c, 0, fid, names);
            assert_eq!(ty, RWALK, "walk to {names:?} failed");
        }
        let moved = base.path().join("moved");
        std::fs::rename(root.join("dir"), &moved).unwrap();

        let replies = [
            ("link out", link(&mut c, 1, 2, "in.txt")),
            ("link in", link(&mut c, 0, 3, "out.txt")),
            ("rename out", rename_at(&mut c, 0, "in.txt", 1, "in.txt")),
            ("rename in", rename_at(&mut c, 1, "out.txt", 0, "out.txt")),
            ("mkdir", mkdir(&mut c, 1, "new")),
            ("unlink", unlink_at(&mut c, 1, "out.txt")),
            ("symlink", symlink(&mut c, 1, "ln", "out.txt")),
        ];
        for (what, (ty, rest)) in replies {
            assert_eq!(ty, RLERROR, "{what} must be refused");
            let errno = le_u32(&rest);
            assert!(
                errno == libc::EACCES as u32 || errno == libc::EXDEV as u32,
                "{what}: errno {errno}"
            );
        }
        let names = |dir: &Path| {
            let mut names: Vec<_> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(&root), ["in.txt"]);
        assert_eq!(names(&moved), ["out.txt"]);

        drop(c);
        server.join().unwrap();
    }

    /// One request that would change something in the folder of [`shared_folder`].
    struct Change {
        what: &'static str,
        send: fn(&mut Client) -> (u8, Vec<u8>),
        /// The reply on a writable share: `RLERROR` for what the server never does.
        writable: u8,
        /// Whether landlock alone refuses it, on any kernel that has landlock.
        by_landlock: bool,
    }

    /// Every kind of request that would change something, each on its own fid:
    /// 0 is the folder, 1 its `file.txt`, 2 its `folder`, 3 `file.txt` opened.
    fn changes() -> Vec<Change> {
        fn change(
            what: &'static str,
            writable: u8,
            by_landlock: bool,
            send: fn(&mut Client) -> (u8, Vec<u8>),
        ) -> Change {
            Change {
                what,
                send,
                writable,
                by_landlock,
            }
        }
        vec![
            change("an open for writing", RLOPEN, true, |c| lopen(c, 1, 0o1)),
            change("an open for both", RLOPEN, true, |c| lopen(c, 1, 0o2)),
            // Landlock knows truncation from its ABI 3 on.
            change("an open that empties the file", RLOPEN, false, |c| {
                lopen(c, 1, 0o1000)
            }),
            // Landlock refuses the open that comes before it.
            change("a write", RWRITE, false, |c| {
                let mut b = 3u32.to_le_bytes().to_vec();
                b.extend_from_slice(&0u64.to_le_bytes()); // offset
                b.extend_from_slice(&5u32.to_le_bytes());
                b.extend_from_slice(b"after");
                c.rpc(TWRITE, 0, &b)
            }),
            change("a create", RLCREATE, true, |c| lcreate(c, 2, "new", 0o2)),
            change("a new folder", RMKDIR, true, |c| mkdir(c, 0, "new")),
            change("a new link", RSYMLINK, true, |c| {
                symlink(c, 0, "new", "file.txt")
            }),
            change("a second name", RLINK, true, |c| link(c, 0, 1, "new")),
            change("a move", RRENAMEAT, true, |c| {
                rename_at(c, 0, "file.txt", 0, "new")
            }),
            change("a removal", RUNLINKAT, true, |c| {
                unlink_at(c, 0, "file.txt")
            }),
            change("a new size", RSETATTR, true, |c| {
                setattr(c, 1, P9_SETATTR_SIZE, 0, 0)
            }),
            // Landlock has no right for these two.
            change("a new mode", RSETATTR, false, |c| {
                setattr(c, 1, P9_SETATTR_MODE, 0o600, 0)
            }),
            change("a new time", RSETATTR, false, |c| {
                setattr(c, 1, P9_SETATTR_MTIME | P9_SETATTR_MTIME_SET, 0, 1)
            }),
            change("a device node", RLERROR, false, |c| {
                let mut b = 0u32.to_le_bytes().to_vec();
                put_str(&mut b, "new");
                b.extend_from_slice(&[0u8; 16]); // mode, major, minor, gid
                c.rpc(TMKNOD, 0, &b)
            }),
            change("a move by handle", RLERROR, false, |c| {
                let mut b = 1u32.to_le_bytes().to_vec();
                b.extend_from_slice(&0u32.to_le_bytes()); // dfid
                put_str(&mut b, "new");
                c.rpc(TRENAME, 0, &b)
            }),
            change("a removal by handle", RLERROR, false, |c| {
                c.rpc(TREMOVE, 0, &1u32.to_le_bytes())
            }),
            change("a new extended attribute", RLERROR, false, |c| {
                let mut b = 1u32.to_le_bytes().to_vec();
                put_str(&mut b, "user.new");
                b.extend_from_slice(&[0u8; 12]); // size, flags
                c.rpc(TXATTRCREATE, 0, &b)
            }),
        ]
    }

    /// A folder with a file, a link to it and a folder in it.
    fn shared_folder() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("file.txt"), b"before").unwrap();
        set_mode(&root.path().join("file.txt"), 0o644);
        std::os::unix::fs::symlink("file.txt", root.path().join("link")).unwrap();
        std::fs::create_dir(root.path().join("folder")).unwrap();
        root
    }

    /// Each name at or below `root` with its mode, its number of names, its time of
    /// change and, for a file, its bytes.
    fn state_of(root: &Path) -> Vec<(PathBuf, u32, u64, i64, i64, Vec<u8>)> {
        use std::os::unix::fs::MetadataExt;
        let mut found = Vec::new();
        let mut left = vec![root.to_path_buf()];
        while let Some(path) = left.pop() {
            let meta = std::fs::symlink_metadata(&path).unwrap();
            let mut bytes = Vec::new();
            if meta.is_dir() {
                left.extend(
                    std::fs::read_dir(&path)
                        .unwrap()
                        .map(|entry| entry.unwrap().path()),
                );
            } else if meta.is_file() {
                bytes = std::fs::read(&path).unwrap();
            }
            found.push((
                path,
                meta.mode(),
                meta.nlink(),
                meta.mtime(),
                meta.mtime_nsec(),
                bytes,
            ));
        }
        found.sort();
        found
    }

    /// The fids that [`changes`] names; `flags` open the third.
    fn walk_to_the_fids(c: &mut Client, flags: u32) {
        handshake(c);
        for (fid, name) in [(1, "file.txt"), (2, "folder"), (3, "file.txt")] {
            assert_eq!(walk(c, 0, fid, &[name]).0, RWALK, "{name}");
        }
        assert_eq!(lopen(c, 3, flags).0, RLOPEN);
    }

    /// The server answers EROFS to every request that would change something in a
    /// read-only share, and the folder stays as it was. The same requests do their
    /// work on a writable one, so none is refused for another reason.
    ///
    /// A server-layer property (see [`serve_server_layer_only`]): no landlock here.
    #[test]
    fn p9_read_only_share_refuses_every_change() {
        let mut failures = Vec::new();
        for readonly in [true, false] {
            for change in changes() {
                let what = change.what;
                let root = shared_folder();
                let before = state_of(root.path());
                let (client_end, server_end) = StdUnixStream::pair().unwrap();
                let share_root = open_share_root(root.path()).unwrap();
                let server = std::thread::spawn(move || {
                    serve_server_layer_only(server_end, &share_root, readonly)
                });
                let mut c = Client::new(client_end);
                walk_to_the_fids(&mut c, if readonly { 0 } else { 0o2 });

                let (ty, body) = (change.send)(&mut c);
                let errno = (ty == RLERROR).then(|| le_u32(&body));
                drop(c);
                server.join().unwrap();
                let changed = state_of(root.path()) != before;
                if readonly {
                    if errno != Some(libc::EROFS as u32) || changed {
                        failures.push(format!(
                            "{what}, read-only: reply {ty}, errno {errno:?}, changed {changed}"
                        ));
                    }
                } else {
                    // An open by itself changes nothing yet.
                    let want_changed = ty != RLERROR
                        && !["an open for writing", "an open for both"].contains(&what);
                    if ty != change.writable
                        || errno == Some(libc::EROFS as u32)
                        || changed != want_changed
                    {
                        failures.push(format!(
                            "{what}, writable: reply {ty}, errno {errno:?}, changed {changed}"
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// The landlock layer of a read-only share by itself, with a server that would
    /// do the work: what changes a name or a file's bytes is refused all the same.
    #[test]
    fn landlock_alone_refuses_a_change_in_a_read_only_share() {
        if defer_without_landlock("landlock_alone_refuses_a_change_in_a_read_only_share") {
            return;
        }
        let uid = rustix::process::geteuid().as_raw();
        let gid = rustix::process::getegid().as_raw();
        let mut failures = Vec::new();
        for change in changes().into_iter().filter(|change| change.by_landlock) {
            let root = shared_folder();
            let before = state_of(root.path());
            let (client_end, server_end) = StdUnixStream::pair().unwrap();
            let share_root = open_share_root(root.path()).unwrap();
            let server = std::thread::spawn(move || {
                let config = share_server_config(uid, gid, false);
                serve_p9_connection_with(server_end, &share_root, config, true, || {})
            });
            let mut c = Client::new(client_end);
            walk_to_the_fids(&mut c, 0);

            let (ty, body) = (change.send)(&mut c);
            let errno = (ty == RLERROR).then(|| le_u32(&body));
            drop(c);
            server.join().unwrap();
            let changed = state_of(root.path()) != before;
            if errno != Some(libc::EACCES as u32) || changed {
                failures.push(format!(
                    "{}: reply {ty}, errno {errno:?}, changed {changed}",
                    change.what
                ));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// The thread that serves a share has the landlock rights of the share's mode,
    /// where production sets both layers. A thread keeps its rules, so what it may
    /// do in the folder after it has served shows them, without the server.
    #[test]
    fn a_share_is_served_with_the_landlock_rights_of_its_mode() {
        if defer_without_landlock("a_share_is_served_with_the_landlock_rights_of_its_mode") {
            return;
        }
        for (readonly, want) in [(false, Ok(())), (true, Err(Some(libc::EACCES)))] {
            let root = shared_folder();
            let new = root.path().join("new");
            let (client_end, server_end) = StdUnixStream::pair().unwrap();
            let share_root = open_share_root(root.path()).unwrap();
            drop(client_end);
            let made = std::thread::spawn(move || {
                serve_p9_connection(server_end, &share_root, readonly, || {});
                std::fs::write(new, b"x").map_err(|e| e.raw_os_error())
            })
            .join()
            .unwrap();
            assert_eq!(made, want, "readonly {readonly}");
        }
    }

    /// A read-only share is served for reading, through both layers: files,
    /// listings, attributes and links, also for a program that opens a file which is
    /// there with "create" in its flags.
    #[test]
    fn p9_read_only_share_can_be_read() {
        if defer_without_landlock("p9_read_only_share_can_be_read") {
            return;
        }
        let root = shared_folder();
        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(root.path()).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, true, || {}));
        let mut c = Client::new(client_end);
        walk_to_the_fids(&mut c, 0);

        let read = |c: &mut Client, fid: u32| {
            let mut b = fid.to_le_bytes().to_vec();
            b.extend_from_slice(&0u64.to_le_bytes()); // offset
            b.extend_from_slice(&64u32.to_le_bytes()); // count
            c.rpc(TREAD, 0, &b)
        };
        let (ty, body) = read(&mut c, 3);
        assert_eq!((ty, &body[4..]), (RREAD, &b"before"[..]));
        // O_CREAT, on a file that is there.
        assert_eq!(lopen(&mut c, 1, 0o100).0, RLOPEN);
        assert_eq!(read(&mut c, 1).0, RREAD);

        assert_eq!(walk(&mut c, 0, 4, &[]).0, RWALK);
        assert_eq!(lopen_rdonly(&mut c, 4).0, RLOPEN);
        assert_eq!(
            list(&mut c, 4, 8192).unwrap(),
            ["file.txt", "folder", "link"]
        );
        assert_eq!(walk(&mut c, 0, 5, &["link"]).0, RWALK);
        let (ty, body) = readlink(&mut c, 5);
        assert_eq!((ty, get_str(&body).as_str()), (RREADLINK, "file.txt"));

        let fid = 3u32.to_le_bytes();
        let mut lock = fid.to_vec();
        lock.extend_from_slice(&[0u8; 25]); // type, flags, start, length, proc_id
        put_str(&mut lock, "guest");
        let mut get_lock = fid.to_vec();
        get_lock.extend_from_slice(&[0u8; 21]); // type, start, length, proc_id
        put_str(&mut get_lock, "guest");
        for (what, ty, body, want) in [
            ("attributes", TGETATTR, getattr_body(3), RGETATTR),
            ("the file system", TSTATFS, fid.to_vec(), RSTATFS),
            ("a sync", TFSYNC, [fid, [0; 4]].concat(), RFSYNC),
            ("a lock", TLOCK, lock, RLOCK),
            ("a look at a lock", TGETLOCK, get_lock, RGETLOCK),
            ("a flush", TFLUSH, vec![0; 2], RFLUSH),
            ("a clunk", TCLUNK, fid.to_vec(), RCLUNK),
        ] {
            assert_eq!(c.rpc(ty, 0, &body).0, want, "{what}");
        }
        // As on a writable share: the server knows no extended attributes.
        let mut b = 1u32.to_le_bytes().to_vec();
        b.extend_from_slice(&6u32.to_le_bytes()); // newfid
        put_str(&mut b, "");
        let (ty, body) = c.rpc(TXATTRWALK, 0, &b);
        assert_eq!((ty, le_u32(&body)), (RLERROR, libc::EOPNOTSUPP as u32));

        drop(c);
        server.join().unwrap();
    }

    /// The accept loop serves a share in the mode that it was given.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn accept_loop_serves_a_share_in_its_mode() {
        if defer_without_landlock("accept_loop_serves_a_share_in_its_mode") {
            return;
        }
        for (readonly, want) in [(false, RMKDIR), (true, RLERROR)] {
            let root = shared_folder();
            let sockdir = tempfile::tempdir().unwrap();
            let sock = sockdir.path().join("v.sock_52003");
            let listener = UnixListener::bind(&sock).unwrap();
            let accept = tokio::spawn(run_p9_share_accept_loop(
                listener,
                open_share_root(root.path()).unwrap(),
                readonly,
                SandboxId(uuid::Uuid::new_v4()),
                0,
            ));
            let got = tokio::task::spawn_blocking(move || {
                let mut c = Client::new(StdUnixStream::connect(&sock).unwrap());
                handshake(&mut c);
                mkdir(&mut c, 0, "new").0
            })
            .await
            .unwrap();
            accept.abort();
            assert_eq!(got, want, "readonly {readonly}");
            assert_eq!(root.path().join("new").exists(), !readonly);
        }
    }

    /// The production share config opts out of exactly two crate defaults for a
    /// writable share and of a third for a read-only one, all security-relevant.
    /// Pinned structurally so a future edit to `share_server_config` that drops
    /// one is a red test rather than a silent loss of the ceiling.
    #[test]
    fn share_server_config_opts_into_the_ceiling_and_the_symlink_policy() {
        assert!(share_server_config(1000, 1000, true).read_only);
        assert!(!p9::Config::default().read_only);
        let cfg = share_server_config(1000, 1000, false);
        assert!(!cfg.read_only);
        assert_eq!(
            cfg.max_fids, P9_MAX_FIDS_PER_CONNECTION,
            "the served config must carry the fid ceiling, not the crate's unbounded default"
        );
        assert!(cfg.allow_symlinks, "ADR 0027 containment policy must be on");
        assert_eq!(
            p9::Config::default().max_fids,
            usize::MAX,
            "the vendored crate's DEFAULT must stay upstream-identical (unbounded)"
        );
    }

    /// The soft-limit policy, table-driven — the whole point is the
    /// clamping, which the syscall half cannot express.
    #[test]
    fn nofile_soft_target_raises_only_upward_and_never_past_the_hard_limit() {
        struct Case {
            soft: Option<u64>,
            hard: Option<u64>,
            want: Option<u64>,
            why: &'static str,
        }
        let cases = [
            Case {
                soft: Some(1024),
                hard: Some(524_288),
                want: Some(NOFILE_TARGET),
                why: "the common systemd shape: raise to the target",
            },
            Case {
                soft: Some(4096),
                hard: Some(524_288),
                want: Some(NOFILE_TARGET),
                why: "odin's session default: still below the target",
            },
            Case {
                soft: Some(1024),
                hard: Some(8192),
                want: Some(8192),
                why: "a low hard limit CLAMPS the request — never raise the hard limit",
            },
            Case {
                soft: Some(NOFILE_TARGET),
                hard: Some(524_288),
                want: None,
                why: "already at the target: leave it alone",
            },
            Case {
                soft: Some(200_000),
                hard: Some(524_288),
                want: Some(NOFILE_TARGET),
                why: "below the target: raise to the target",
            },
            Case {
                soft: Some(300_000),
                hard: Some(524_288),
                want: None,
                why: "already above the target: never lower it",
            },
            Case {
                soft: None,
                hard: Some(524_288),
                want: None,
                why: "soft already unlimited: nothing to do",
            },
            Case {
                soft: Some(1024),
                hard: None,
                want: Some(NOFILE_TARGET),
                why: "unlimited hard limit: ask for the target, NOT for infinity",
            },
        ];
        for c in cases {
            assert_eq!(
                nofile_soft_target(c.soft, c.hard),
                c.want,
                "soft={:?} hard={:?}: {}",
                c.soft,
                c.hard,
                c.why
            );
        }
    }

    #[test]
    fn p9_share_capacity_preserves_headroom_and_caps_the_intended_fleet() {
        assert_eq!(p9_share_capacity(None), MAX_RESERVED_P9_SHARES);
        assert_eq!(p9_share_capacity(Some(NOFILE_DAEMON_HEADROOM)), 0);
        assert_eq!(
            p9_share_capacity(Some(
                NOFILE_DAEMON_HEADROOM + 3 * P9_FD_RESERVATION_PER_SHARE
            )),
            3
        );
        assert_eq!(p9_share_capacity(Some(u64::MAX)), MAX_RESERVED_P9_SHARES);
    }

    #[tokio::test]
    async fn p9_share_reservations_are_atomic_and_release_on_drop() {
        let slots = Arc::new(tokio::sync::Semaphore::new(3));
        let held = Arc::clone(&slots).try_acquire_many_owned(2).unwrap();
        assert!(Arc::clone(&slots).try_acquire_many_owned(2).is_err());
        assert_eq!(slots.available_permits(), 1);
        drop(held);
        let all = Arc::clone(&slots).try_acquire_many_owned(3).unwrap();
        assert_eq!(all.num_permits(), 3);
    }

    /// A share takes one connection for the life of its VM: none beside it and
    /// none after it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn p9_share_takes_one_connection_for_the_life_of_a_vm() {
        if defer_without_landlock("p9_share_takes_one_connection_for_the_life_of_a_vm") {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let sockdir = tempfile::tempdir().unwrap();
        let sock = sockdir.path().join("v.sock_52003");
        let listener = UnixListener::bind(&sock).unwrap();
        let accept = tokio::spawn(run_p9_share_accept_loop(
            listener,
            open_share_root(root.path()).unwrap(),
            false,
            SandboxId(uuid::Uuid::new_v4()),
            0,
        ));

        tokio::task::spawn_blocking(move || {
            let mut version = 65536u32.to_le_bytes().to_vec();
            put_str(&mut version, "9P2000.L");
            let another_is_answered = || {
                StdUnixStream::connect(&sock)
                    .and_then(|s| Client::new(s).try_rpc(TVERSION, NOTAG, &version))
                    .is_ok()
            };

            let mut mount = Client::new(StdUnixStream::connect(&sock).unwrap());
            handshake(&mut mount);
            assert!(!another_is_answered(), "none beside the mount's");
            let (ty, _) = mount.rpc(TGETATTR, 0, &getattr_body(0));
            assert_eq!(ty, RGETATTR, "the mount's connection goes on");
            drop(mount);
            std::thread::sleep(Duration::from_millis(200));
            assert!(!another_is_answered(), "none after the mount's has ended");
        })
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(5), accept)
            .await
            .expect("the accept loop ends with its connection")
            .unwrap();
    }

    /// A connection that ends before its first byte was not the mount's: the
    /// share still waits for that one.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn p9_share_waits_past_a_connection_that_sent_nothing() {
        if defer_without_landlock("p9_share_waits_past_a_connection_that_sent_nothing") {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let sockdir = tempfile::tempdir().unwrap();
        let sock = sockdir.path().join("v.sock_52003");
        let listener = UnixListener::bind(&sock).unwrap();
        let accept = tokio::spawn(run_p9_share_accept_loop(
            listener,
            open_share_root(root.path()).unwrap(),
            false,
            SandboxId(uuid::Uuid::new_v4()),
            0,
        ));

        tokio::task::spawn_blocking(move || {
            for _ in 0..3 {
                drop(StdUnixStream::connect(&sock).expect("the share still waits"));
            }
            let mut mount = Client::new(StdUnixStream::connect(&sock).unwrap());
            handshake(&mut mount);
        })
        .await
        .unwrap();
        accept.abort();
    }

    /// A share whose sandbox ends before the guest has mounted lets go of its
    /// listener and of a connection that has sent nothing yet.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn p9_share_ended_before_the_mount_keeps_nothing() {
        let root = tempfile::tempdir().unwrap();
        let sockdir = tempfile::tempdir().unwrap();
        let sock = sockdir.path().join("v.sock_52003");
        let listener = UnixListener::bind(&sock).unwrap();
        let accept = tokio::spawn(run_p9_share_accept_loop(
            listener,
            open_share_root(root.path()).unwrap(),
            false,
            SandboxId(uuid::Uuid::new_v4()),
            0,
        ));
        let mut waiting = StdUnixStream::connect(&sock).unwrap();
        waiting
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        // Time to be accepted; a connection still in the queue ends in a reset.
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!accept.is_finished(), "the share waits for the first byte");

        accept.abort();
        assert!(accept.await.unwrap_err().is_cancelled());
        let ended = waiting.read(&mut [0u8; 1]);
        assert!(
            match &ended {
                Ok(read) => *read == 0,
                Err(e) => e.kind() == std::io::ErrorKind::ConnectionReset,
            },
            "the waiting connection is closed: {ended:?}"
        );
        assert!(StdUnixStream::connect(&sock).is_err(), "nobody listens");
    }

    /// The syscall half actually moves the process limit, and is
    /// idempotent. nextest gives each test its own process; under a plain
    /// `cargo test` fallback the raise is monotonic, so sharing is safe.
    #[test]
    fn raise_nofile_soft_limit_reaches_the_target_and_is_idempotent() {
        let hard = rustix::process::getrlimit(rustix::process::Resource::Nofile).maximum;
        let expected = match hard {
            Some(h) => NOFILE_TARGET.min(h),
            None => NOFILE_TARGET,
        };
        let after = raise_nofile_soft_limit();
        match after {
            None => {} // unlimited — nothing to assert
            Some(s) => assert!(
                s >= expected,
                "soft limit {s} should have reached {expected} (hard {hard:?})"
            ),
        }
        assert_eq!(
            after,
            raise_nofile_soft_limit(),
            "the raise must be idempotent"
        );
    }

    /// R3: the per-connection fid table is bounded, on BOTH insert paths.
    ///
    /// Pre-fix there was no ceiling anywhere: `Twalk(fid=0, newfid=k,
    /// nwname=0)` is a 17-byte message that costs one HOST descriptor
    /// (`do_walk`'s zero-name arm ends in `try_clone`, a `dup(2)` of the root
    /// `O_PATH` fd), the only removers are `Tclunk` and `Tversion`'s clear,
    /// and a hostile guest simply never clunks. `Tattach` is the second,
    /// equally unbounded path — the PRD named only `walk`.
    ///
    /// A server-layer property, so it runs on every Linux lane (see
    /// [`serve_server_layer_only`]).
    #[test]
    fn p9_share_fid_flood_refused_emfile() {
        // The flood opens every fid and therefore spends two host fds per fid;
        // the ceiling is 4096 — so
        // the TEST process needs the same descriptor budget the daemon gives
        // itself at startup. odin's session default is a 4096 soft limit
        // against a 524288 hard limit, which would make the kernel, not the
        // ceiling, refuse first.
        let limits = rustix::process::getrlimit(rustix::process::Resource::Nofile);
        let want = (P9_MAX_FIDS_PER_CONNECTION as u64 * P9_FDS_PER_FID) + 256;
        let hard = limits.maximum.unwrap_or(u64::MAX);
        if hard < want {
            eprintln!(
                "DEFERRED[nofile-budget]: p9_share_fid_flood_refused_emfile needs a \
                 RLIMIT_NOFILE hard limit of {want}, this host allows {hard}"
            );
            return;
        }
        rustix::process::setrlimit(
            rustix::process::Resource::Nofile,
            rustix::process::Rlimit {
                current: Some(hard),
                maximum: limits.maximum,
            },
        )
        .expect("raise RLIMIT_NOFILE soft to hard");

        let root = tempfile::tempdir().unwrap();
        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(root.path()).unwrap();
        let server =
            std::thread::spawn(move || serve_server_layer_only(server_end, &share_root, false));

        let mut c = Client::new(client_end);
        handshake(&mut c); // Tattach fid 0 = root — the table now holds 1.

        // Fill it to exactly the ceiling. Walk k brings the table to k+1, so
        // the last one that fits is newfid = ceiling - 1.
        for newfid in 1..P9_MAX_FIDS_PER_CONNECTION as u32 {
            let (ty, rest) = walk(&mut c, 0, newfid, &[]);
            assert_eq!(
                ty,
                RWALK,
                "walk to newfid {newfid} is below the ceiling and must succeed \
                 (rlerror {:?})",
                (ty == RLERROR).then(|| le_u32(&rest))
            );
        }

        // Exercise the worst-case descriptor shape the admission budget
        // reserves: the rooted O_PATH descriptor remains, and Tlopen stores a
        // second opened descriptor on every fid.
        for fid in 0..P9_MAX_FIDS_PER_CONNECTION as u32 {
            let (ty, rest) = lopen_rdonly(&mut c, fid);
            assert_eq!(
                ty,
                RLOPEN,
                "open of fid {fid} below the ceiling must succeed (rlerror {:?})",
                (ty == RLERROR).then(|| le_u32(&rest))
            );
        }

        // The next walk would GROW the table past the ceiling.
        let (ty, rest) = walk(&mut c, 0, P9_MAX_FIDS_PER_CONNECTION as u32, &[]);
        assert_eq!(
            ty, RLERROR,
            "the walk at the ceiling must be refused, got type {ty}"
        );
        assert_eq!(
            le_u32(&rest),
            libc::EMFILE as u32,
            "the walk refusal at the ceiling must be EMFILE"
        );

        // A same-fid walk REPLACES in place and must keep working at the
        // ceiling — that is how the kernel v9fs client re-uses a fid, so
        // refusing it would break a real mount rather than an attacker.
        let (ty, _) = walk(&mut c, 0, 0, &[]);
        assert_eq!(
            ty, RWALK,
            "a same-fid walk must not be refused at the ceiling"
        );

        // Tattach counts against the same ceiling — the second unbounded
        // insert path.
        let mut b = Vec::new();
        b.extend_from_slice(&(P9_MAX_FIDS_PER_CONNECTION as u32 + 1).to_le_bytes());
        b.extend_from_slice(&NOFID.to_le_bytes());
        put_str(&mut b, "");
        put_str(&mut b, "proxenos_share_0");
        b.extend_from_slice(&0u32.to_le_bytes());
        let (ty, rest) = c.rpc(TATTACH, 0, &b);
        assert_eq!(
            ty, RLERROR,
            "attach at the ceiling must be refused, got type {ty}"
        );
        assert_eq!(
            le_u32(&rest),
            libc::EMFILE as u32,
            "the attach refusal at the ceiling must be EMFILE"
        );

        drop(c);
        server.join().unwrap();
    }

    /// R1 acceptance, and the ONE test in this file that never defers: when
    /// the serving thread cannot arm its confinement, the connection is
    /// CLOSED — never served.
    ///
    /// The failure is forced through the `add_rule` arm (a share root handle
    /// that is a pipe, which names no place in a filesystem), so this
    /// runs and asserts on EVERY Linux lane including hosts where landlock
    /// works fine. That matters: every other confinement assertion here
    /// self-skips exactly where the fail-open was live, which is why the
    /// pre-fix suite was structurally incapable of catching it.
    ///
    /// Pre-fix, `restrict_thread_to_share_root` warned and fell through to
    /// `handle_message`, which answers `Tversion` happily — `version` never
    /// touches the share root — so the client got a full `Rversion` frame
    /// from a completely unconfined daemon-euid server.
    #[test]
    fn p9_share_closed_when_confinement_cannot_be_armed() {
        let (pipe, _writer) = std::io::pipe().unwrap();
        let no_root = File::from(std::os::fd::OwnedFd::from(pipe));

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &no_root, false, || {}));

        client_end
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();

        // A well-formed Tversion — the exact frame the pre-fix server
        // answered.
        let mut body = Vec::new();
        body.extend_from_slice(&65536u32.to_le_bytes());
        put_str(&mut body, "9P2000.L");
        let mut frame = Vec::with_capacity(7 + body.len());
        frame.extend_from_slice(&((7 + body.len()) as u32).to_le_bytes());
        frame.push(TVERSION);
        frame.extend_from_slice(&NOTAG.to_le_bytes());
        frame.extend_from_slice(&body);

        // Racy by nature: the server may already have dropped the socket, in
        // which case the WRITE fails (EPIPE) rather than the read returning
        // EOF. Both are the connection being closed unserved; a reply is not.
        let wrote = (&client_end).write_all(&frame);
        let mut buf = [0u8; 64];
        let read = if wrote.is_ok() {
            (&client_end).read(&mut buf)
        } else {
            Ok(0)
        };
        match read {
            Ok(0) | Err(_) => {}
            Ok(n) => panic!(
                "the 9p share server ANSWERED {n} bytes with no filesystem confinement \
                 armed (type {}, bytes {:02x?})",
                buf[4],
                &buf[..n]
            ),
        }

        server.join().unwrap();
    }

    /// The landlock layer in isolation: a self-restricted thread reads an
    /// in-root file but is refused an out-of-root path. Gated on the ABI
    /// probe.
    #[test]
    fn landlock_confines_the_serving_thread() {
        if defer_without_landlock("landlock_confines_the_serving_thread") {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("inside.txt"), b"ok").unwrap();
        let root_path = root.path().to_path_buf();
        let share_root = open_share_root(root.path()).unwrap();
        std::thread::spawn(move || {
            restrict_thread_to_share_root(&share_root, false)
                .expect("landlock is available here — the ruleset must arm");
            assert!(
                std::fs::File::open(root_path.join("inside.txt")).is_ok(),
                "in-root open should succeed under the ruleset"
            );
            // In-root file creation must work — the real npm-install write
            // case (`from_all` grants MakeReg + WriteFile on the share root).
            assert!(
                std::fs::write(root_path.join("created.txt"), b"data").is_ok(),
                "in-root file creation should succeed under the ruleset"
            );
            let out = std::fs::File::open("/etc/passwd").unwrap_err();
            assert_eq!(
                out.kind(),
                std::io::ErrorKind::PermissionDenied,
                "out-of-root open should be denied"
            );
        })
        .join()
        .unwrap();
    }

    /// future/0089 (T3): the 9p share mux loop survives descriptor
    /// exhaustion — the plane closest to the daemon's descriptor ceiling.
    /// Asserts loop LIVENESS, not a 9P session (an accepted peer is closed
    /// by the fail-closed serving thread on a landlock-less host and served
    /// on a landlock host, so peer semantics are host-dependent): the loop
    /// is still running after the squeeze, and once the limit is restored a
    /// fresh connect succeeds. Pre-fix the loop ended on the first EMFILE
    /// and dropped the listener, so the fresh connect was refused.
    #[tokio::test]
    async fn p9_share_accept_loop_survives_descriptor_exhaustion() {
        if std::env::var_os("NEXTEST").is_none() {
            eprintln!("skipping 9p share descriptor exhaustion: needs nextest process isolation");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let sockdir = tempfile::tempdir_in("/tmp").unwrap();
        let sock = sockdir.path().join("v.sock_52003");
        let listener = UnixListener::bind(&sock).unwrap();
        let task = tokio::spawn(run_p9_share_accept_loop(
            listener,
            open_share_root(root.path()).unwrap(),
            false,
            SandboxId(uuid::Uuid::new_v4()),
            0,
        ));
        tokio::task::yield_now().await;

        let _queued = StdUnixStream::connect(&sock).unwrap();
        let (hogs, restore) = crate::test_support::exhaust_descriptors();
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        assert!(
            !task.is_finished(),
            "EMFILE on the first accept must not end the 9p share accept loop"
        );
        drop(hogs);
        drop(restore);
        let _fresh = tokio::net::UnixStream::connect(&sock)
            .await
            .expect("the listener is still open after the descriptor squeeze");
        assert!(!task.is_finished());
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
    }

    /// End-to-end through [`run_p9_share_accept_loop`]: the tokio-accepted
    /// stream is handed to a std serving thread and answers a real 9P
    /// session (the async→blocking→thread handoff works). Multi-thread
    /// runtime: the client join below blocks its thread, so the accept loop
    /// needs a worker of its own.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn accept_loop_serves_a_connection() {
        // Needs a guard now: the serving thread is fail-closed, so on a
        // landlock-less host the connection closes and the handshake below
        // would fail for a CORRECT reason.
        if defer_without_landlock("accept_loop_serves_a_connection") {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("hello.txt"), b"hi").unwrap();
        let sockdir = tempfile::tempdir().unwrap();
        let sock = sockdir.path().join("v.sock_52003");
        let listener = UnixListener::bind(&sock).unwrap();

        let sandbox_id = SandboxId(uuid::Uuid::new_v4());
        let accept = tokio::spawn(run_p9_share_accept_loop(
            listener,
            open_share_root(root.path()).unwrap(),
            false,
            sandbox_id,
            0,
        ));

        // Drive a blocking 9P client on a std thread.
        let client = std::thread::spawn(move || {
            let s = StdUnixStream::connect(&sock).unwrap();
            let mut c = Client::new(s);
            handshake(&mut c);
            let (ty, _) = walk(&mut c, 0, 1, &["hello.txt"]);
            assert_eq!(ty, RWALK);
            let (ty, _) = lopen_rdonly(&mut c, 1);
            assert_eq!(ty, RLOPEN);
        });
        client.join().unwrap();
        accept.abort();
    }

    /// A share is the directory that create opened, whatever stands at its path
    /// by the time the guest connects.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn p9_share_serves_the_directory_that_create_opened() {
        if defer_without_landlock("p9_share_serves_the_directory_that_create_opened") {
            return;
        }
        let mut failures = Vec::new();
        for by_link in [false, true] {
            let base = tempfile::tempdir().unwrap();
            let root = base.path().join("share");
            std::fs::create_dir(&root).unwrap();
            std::fs::write(root.join("mine.txt"), b"mine").unwrap();
            let sock = base.path().join("v.sock_52003");
            let listener = UnixListener::bind(&sock).unwrap();
            let accept = tokio::spawn(run_p9_share_accept_loop(
                listener,
                open_share_root(&root).unwrap(),
                false,
                SandboxId(uuid::Uuid::new_v4()),
                0,
            ));

            std::fs::rename(&root, base.path().join("renamed")).unwrap();
            let other = if by_link {
                let other = base.path().join("other");
                std::fs::create_dir(&other).unwrap();
                std::os::unix::fs::symlink(&other, &root).unwrap();
                other
            } else {
                std::fs::create_dir(&root).unwrap();
                root.clone()
            };
            std::fs::write(other.join("theirs.txt"), b"theirs").unwrap();
            let theirs = other.join("theirs.txt").to_str().unwrap().to_string();

            let opened = tokio::task::spawn_blocking(move || {
                let mut c = Client::new(StdUnixStream::connect(&sock).unwrap());
                handshake(&mut c);
                let names = ["mine.txt", "theirs.txt", theirs.as_str()];
                let mut opened = Vec::new();
                for (fid, name) in (1..).zip(names) {
                    let _ = walk(&mut c, 0, fid, &[name]);
                    opened.push(lopen_rdonly(&mut c, fid).0 == RLOPEN);
                }
                opened
            })
            .await
            .unwrap();
            accept.abort();
            if opened != [true, false, false] {
                failures.push(format!("by_link {by_link}: opened {opened:?}"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// Only a folder is shared, and by a path without a link: what is refused says
    /// why, and a link, at the end or above it, says where it leads.
    #[test]
    fn open_share_root_takes_a_folder_by_its_own_name() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(base.path().join("file"), b"x").unwrap();
        std::os::unix::fs::symlink(&folder, base.path().join("link")).unwrap();
        std::os::unix::fs::symlink(base.path(), base.path().join("above")).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(base.path().join("socket")).unwrap();
        rustix::fs::mknodat(
            rustix::fs::CWD,
            base.path().join("pipe"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .unwrap();
        let closed = base.path().join("closed");
        std::fs::create_dir_all(closed.join("inner")).unwrap();
        let mode = |mode| {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o000);

        let leads_to =
            format!("it is a link to {folder:?}. Proxenos does not follow this link. If you made");
        let above = format!(
            "{:?} in it is a link to {:?}. ",
            base.path().join("above"),
            base.path()
        );
        let cases = [
            ("folder", None),
            ("folder/", None),
            ("above/folder", Some(above.as_str())),
            ("missing", Some("cannot be opened")),
            ("file", Some("is not a folder")),
            ("socket", Some("is not a folder")),
            ("pipe", Some("is not a folder")),
            ("/dev/null", Some("is not a folder")),
            ("closed/inner", Some("cannot be opened")),
            ("link", Some(leads_to.as_str())),
            ("link/", Some(leads_to.as_str())),
            ("link/.", Some(leads_to.as_str())),
        ];
        let got = cases.map(|(name, _)| open_share_root(&base.path().join(name)));
        mode(0o700);
        for ((name, refusal), got) in cases.into_iter().zip(got) {
            // The mode of a folder does not stop root.
            if name == "closed/inner" && rustix::process::geteuid().is_root() {
                continue;
            }
            match (refusal, got) {
                (None, Ok(_)) => {}
                (Some(why), Err(SandboxError::InvalidSpec(said))) => {
                    assert!(said.contains(why), "{name}: {said}");
                }
                (_, got) => panic!("{name}: {got:?}"),
            }
        }
    }

    /// A shared folder that gives no answer is refused at the limit, and its
    /// open keeps its place until it has ended. The pool here has ONE thread and
    /// it is taken, so the open cannot begin.
    #[test]
    fn open_share_root_within_refuses_at_its_limit() {
        let folder = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        let refused = runtime.block_on(async {
            // Dropping `release` frees the thread, on a panic too: dropping the
            // runtime waits for it.
            let (release, held) = std::sync::mpsc::channel::<()>();
            let occupied = tokio::task::spawn_blocking(move || {
                let _ = held.recv();
            });
            let refused = tokio::time::timeout(
                Duration::from_secs(5),
                open_share_root_within(folder.path().to_path_buf(), Duration::from_millis(50)),
            )
            .await
            .expect("an answer at the limit");
            let while_it_waits = OPENING.available_permits();
            drop(release);
            occupied.await.unwrap();
            // The pool's thread takes its jobs in order: this one is after the open.
            tokio::task::spawn_blocking(|| ()).await.unwrap();
            assert_eq!(while_it_waits, SHARED_PATH_PLACES - 1);
            assert_eq!(OPENING.available_permits(), SHARED_PATH_PLACES);
            refused
        });
        match refused {
            Err(SandboxError::InvalidSpec(said)) => {
                assert!(said.contains("no answer within 50ms"), "{said}");
            }
            got => panic!("{got:?}"),
        }
    }

    /// The vendored TSYMLINK containment policy (ADR 0027), driven against
    /// the REAL server: a contained relative target is created and reads
    /// back; absolute targets, root-escaping targets, out-of-root parent
    /// fids, and malformed names are all refused BEFORE the syscall. The
    /// POLICY is purely lexical, but the test drives the real server, which
    /// is now fail-closed — so it needs the landlock deferral even though
    /// the property it asserts does not.
    #[test]
    fn p9_share_symlink_policy_contains_targets() {
        if defer_without_landlock("p9_share_symlink_policy_contains_targets") {
            return;
        }
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.join("pkg")).unwrap();
        std::fs::write(root.join("pkg").join("cli.js"), b"#!/bin/echo").unwrap();
        std::fs::create_dir(root.join("app")).unwrap();
        // The escape lure — a sibling of the share root.
        std::fs::write(base.path().join("victim.txt"), b"secret").unwrap();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));

        let mut c = Client::new(client_end);
        handshake(&mut c);

        // fid 10 = share/app (the link's home; depth 1 below root).
        let (ty, _) = walk(&mut c, 0, 10, &["app"]);
        assert_eq!(ty, RWALK, "walk to app failed");

        // (a) Contained relative target succeeds; qid is a symlink.
        let (ty, rest) = symlink(&mut c, 10, "ln", "../pkg/cli.js");
        assert_eq!(
            ty,
            RSYMLINK,
            "contained symlink refused (rlerror ecode {:?})",
            (ty == RLERROR).then(|| le_u32(&rest))
        );
        assert_eq!(rest[0], QTSYMLINK, "created qid should be a symlink");
        // Host-side: it is a real symlink with the target verbatim, and it
        // resolves to the in-share file.
        assert_eq!(
            std::fs::read_link(root.join("app").join("ln")).unwrap(),
            std::path::Path::new("../pkg/cli.js"),
            "host-side target mismatch"
        );
        assert_eq!(
            std::fs::read(root.join("app").join("ln")).unwrap(),
            b"#!/bin/echo",
            "symlink does not resolve to the in-share file"
        );
        // Wire round-trip: readlink returns the same target.
        let (ty, _) = walk(&mut c, 0, 11, &["app", "ln"]);
        assert_eq!(ty, RWALK, "walk to the created link failed");
        let (ty, body) = readlink(&mut c, 11);
        assert_eq!(ty, RREADLINK, "readlink of the created link failed");
        assert_eq!(get_str(&body), "../pkg/cli.js", "readlink target mismatch");

        // (b) Positive boundary: a target that resolves exactly to the root
        // (depth 1 → 0) is allowed — only ascent PAST the root refuses.
        let (ty, _) = symlink(&mut c, 10, "toroot", "..");
        assert_eq!(ty, RSYMLINK, "a link resolving to the root itself refused");

        // A small refusal helper: assert EACCES and that nothing landed.
        let mut refuse = |dfid: u32, name: &str, target: &str, on_disk: &std::path::Path| {
            let (ty, rest) = symlink(&mut c, dfid, name, target);
            assert_eq!(ty, RLERROR, "{name}: expected refusal, got type {ty}");
            assert_eq!(
                le_u32(&rest),
                libc::EACCES as u32,
                "{name}: expected EACCES, got errno {}",
                le_u32(&rest)
            );
            assert!(
                on_disk.symlink_metadata().is_err(),
                "{name}: refused link must not exist on disk"
            );
        };

        // (c) Absolute target.
        refuse(0, "abs", "/etc/passwd", &root.join("abs"));
        // (d) Root-level `..` escape.
        refuse(0, "esc1", "../victim.txt", &root.join("esc1"));
        // (e) Deeper `..` escape from app (depth 1: `..`→0, `..`→-1).
        refuse(
            10,
            "esc2",
            "../../victim.txt",
            &root.join("app").join("esc2"),
        );
        // (f) A `..` after a name.
        refuse(0, "esc3", "x/../../victim.txt", &root.join("esc3"));

        // (g) Malformed name (contains '/') → EINVAL, not EACCES.
        let (ty, rest) = symlink(&mut c, 0, "a/b", "target");
        assert_eq!(ty, RLERROR, "slash-name should be refused");
        assert_eq!(
            le_u32(&rest),
            libc::EINVAL as u32,
            "slash-name should EINVAL"
        );

        // (h) Out-of-root parent fid: a directory the host has moved out of
        // the share. A symlink on it is refused because the parent is not
        // under the share root, and nothing lands there.
        std::fs::create_dir(root.join("leaving")).unwrap();
        let (ty, _) = walk(&mut c, 0, 20, &["leaving"]);
        assert_eq!(ty, RWALK, "walk to leaving/ failed");
        let left = base.path().join("left");
        std::fs::rename(root.join("leaving"), &left).unwrap();
        let (ty, rest) = symlink(&mut c, 20, "planted", "innocent");
        assert_eq!(
            ty, RLERROR,
            "symlink on an out-of-root parent should refuse"
        );
        assert_eq!(
            le_u32(&rest),
            libc::EACCES as u32,
            "out-of-root parent EACCES"
        );
        assert!(
            left.join("planted").symlink_metadata().is_err(),
            "nothing must land outside the share root"
        );

        drop(c);
        server.join().unwrap();
    }

    /// What a move on the HOST can still do (ADR 0027): a target that is
    /// CONTAINED at creation leads out once the user moves its parent
    /// directory nearer to the root — and the server's per-thread landlock
    /// still blocks the follow, so no out-of-root read succeeds through it.
    /// Gated on the landlock probe (the confinement is landlock's, like the
    /// other escape asserts).
    #[test]
    fn p9_share_symlink_rename_toctou_still_confined() {
        if defer_without_landlock("p9_share_symlink_rename_toctou_still_confined") {
            return;
        }
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("share");
        std::fs::create_dir_all(root.join("a").join("b")).unwrap();
        std::fs::write(base.path().join("victim.txt"), b"secret").unwrap();

        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(&root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));

        let mut c = Client::new(client_end);
        handshake(&mut c);

        // fid 10 = share/a/b (depth 2). Target `../../victim.txt` resolves to
        // share/victim.txt right now — inside the root, so CONTAINED and
        // admitted (currently dangling).
        let (ty, _) = walk(&mut c, 0, 10, &["a", "b"]);
        assert_eq!(ty, RWALK, "walk to a/b failed");
        let (ty, rest) = symlink(&mut c, 10, "l", "../../victim.txt");
        assert_eq!(
            ty,
            RSYMLINK,
            "contained (dangling) link refused (ecode {:?})",
            (ty == RLERROR).then(|| le_u32(&rest))
        );

        // The host moves share/a/b → share/b. Now share/b/l's
        // `../../victim.txt` resolves to base/victim.txt — OUTSIDE the root.
        std::fs::rename(root.join("a").join("b"), root.join("b")).unwrap();
        assert_eq!(std::fs::read(root.join("b").join("l")).unwrap(), b"secret");

        // The link now escapes — but the server follows nothing out of root:
        // walking-then-opening through it is refused (EACCES/ELOOP), never a
        // successful read of the secret.
        assert_out_of_root_read_refused(&mut c, 0, 12, &["b", "l"]);

        drop(c);
        server.join().unwrap();
    }

    /// A share of `root` with a client that has shaken hands.
    fn client_of(root: &Path) -> (Client, std::thread::JoinHandle<()>) {
        let (client_end, server_end) = StdUnixStream::pair().unwrap();
        let share_root = open_share_root(root).unwrap();
        let server =
            std::thread::spawn(move || serve_p9_connection(server_end, &share_root, false, || {}));
        let mut c = Client::new(client_end);
        handshake(&mut c);
        (c, server)
    }

    /// A share with the text "inside" in its file `marker`. Another `marker` with the
    /// text "outside" lies in each of the two folders above it, so that a link that
    /// leads out by one level or by two is seen to do so.
    fn share_beside_a_marker() -> (tempfile::TempDir, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("beside/share");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(base.path().join("marker"), "outside").unwrap();
        std::fs::write(base.path().join("beside/marker"), "outside").unwrap();
        std::fs::write(root.join("marker"), "inside").unwrap();
        (base, root)
    }

    /// What a program on the host reads at `path`, following links; `None` where
    /// nothing is.
    fn host_reads(path: PathBuf) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    /// `Ok` for a reply of type `done`, else the server's error code.
    fn answered(done: u8, (ty, body): (u8, Vec<u8>)) -> Result<(), i32> {
        if ty == RLERROR {
            return Err(le_u32(&body) as i32);
        }
        assert_eq!(ty, done, "a reply of another type");
        Ok(())
    }

    /// Walks to each folder, then renames.
    fn rename_in(
        c: &mut Client,
        (old, name): (&[&str], &str),
        (new, newname): (&[&str], &str),
    ) -> Result<(), i32> {
        for (fid, names) in [(90, old), (91, new)] {
            answered(RWALK, walk(c, 0, fid, names))?;
        }
        let done = answered(RRENAMEAT, rename_at(c, 90, name, 91, newname));
        for fid in [90u32, 91] {
            answered(RCLUNK, c.rpc(TCLUNK, 0, &fid.to_le_bytes())).unwrap();
        }
        done
    }

    /// The ".." parts of a link's target come first: a name before one may be a
    /// link itself, and then the way up starts elsewhere than its text says.
    #[test]
    fn a_link_through_another_link_does_not_lead_out() {
        if defer_without_landlock("a_link_through_another_link_does_not_lead_out") {
            return;
        }
        let (_base, root) = share_beside_a_marker();
        std::fs::create_dir(root.join("app")).unwrap();
        let (mut c, server) = client_of(&root);
        assert_eq!(walk(&mut c, 0, 10, &["app"]).0, RWALK);

        assert_eq!(
            answered(RSYMLINK, symlink(&mut c, 10, "up", "..")),
            Ok(()),
            "a link to the root itself"
        );
        assert_eq!(
            host_reads(root.join("app/up/marker")).as_deref(),
            Some("inside")
        );
        let made = answered(RSYMLINK, symlink(&mut c, 0, "out", "app/up/../marker"));
        assert_eq!(host_reads(root.join("out")), None);
        assert_eq!(made, Err(libc::EACCES));
        assert!(root.join("out").symlink_metadata().is_err());

        let targets = [
            ("../pkg/cli.js", Ok(())),
            ("./../x", Ok(())),
            ("..//x", Ok(())),
            ("../", Ok(())),
            ("x/y", Ok(())),
            ("./x", Ok(())),
            ("x/..", Err(libc::EACCES)),
            ("x/../y", Err(libc::EACCES)),
            ("../x/../y", Err(libc::EACCES)),
            ("../../x", Err(libc::EACCES)),
        ];
        for (n, (target, wanted)) in targets.into_iter().enumerate() {
            let made = answered(RSYMLINK, symlink(&mut c, 10, &format!("l{n}"), target));
            assert_eq!(made, wanted, "{target}");
        }

        drop(c);
        server.join().unwrap();
    }

    /// Neither a link nor a folder that holds one moves nearer to the root, where
    /// its ".." parts would lead further up.
    #[test]
    fn a_link_that_moves_nearer_to_the_root_does_not_lead_out() {
        if defer_without_landlock("a_link_that_moves_nearer_to_the_root_does_not_lead_out") {
            return;
        }
        let (_base, root) = share_beside_a_marker();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        let (mut c, server) = client_of(&root);
        assert_eq!(walk(&mut c, 0, 10, &["a", "b"]).0, RWALK);
        assert_eq!(
            answered(RSYMLINK, symlink(&mut c, 10, "l", "../../marker")),
            Ok(())
        );

        for (what, old, new, there) in [
            ("the link", (&["a", "b"][..], "l"), (&[][..], "l"), "l"),
            (
                "one level",
                (&["a", "b"][..], "l"),
                (&["a"][..], "l"),
                "a/l",
            ),
            ("its folder", (&["a"][..], "b"), (&[][..], "b"), "b/l"),
        ] {
            assert_eq!(
                host_reads(root.join("a/b/l")).as_deref(),
                Some("inside"),
                "{what}: at its first place"
            );
            let moved = rename_in(&mut c, old, new);
            assert_eq!(host_reads(root.join(there)), None, "{what}");
            assert_eq!(moved, Err(libc::EXDEV), "{what}");
        }
        assert_eq!(host_reads(root.join("a/b/l")).as_deref(), Some("inside"));

        drop(c);
        server.join().unwrap();
    }

    /// A second name of a link is a link too.
    #[test]
    fn a_second_name_of_a_link_does_not_lead_out() {
        if defer_without_landlock("a_second_name_of_a_link_does_not_lead_out") {
            return;
        }
        let (_base, root) = share_beside_a_marker();
        std::fs::create_dir_all(root.join("a/b/c")).unwrap();
        let (mut c, server) = client_of(&root);
        assert_eq!(walk(&mut c, 0, 10, &["a", "b"]).0, RWALK);
        assert_eq!(
            answered(RSYMLINK, symlink(&mut c, 10, "l", "../../marker")),
            Ok(())
        );
        assert_eq!(host_reads(root.join("a/b/l")).as_deref(), Some("inside"));

        assert_eq!(walk(&mut c, 0, 11, &["a", "b", "l"]).0, RWALK);
        assert_eq!(walk(&mut c, 0, 12, &["a", "b", "c"]).0, RWALK);
        let named = answered(RLINK, link(&mut c, 0, 11, "second"));
        assert_eq!(host_reads(root.join("second")), None);
        assert_eq!(named, Err(libc::EXDEV));
        assert!(root.join("second").symlink_metadata().is_err());
        assert_eq!(
            answered(RLINK, link(&mut c, 10, 11, "beside")),
            Ok(()),
            "in the same folder"
        );
        assert_eq!(
            host_reads(root.join("a/b/beside")).as_deref(),
            Some("inside")
        );
        assert_eq!(
            answered(RLINK, link(&mut c, 12, 11, "deeper")),
            Ok(()),
            "in a folder that lies deeper"
        );

        drop(c);
        server.join().unwrap();
    }

    /// What keeps its depth or gains some moves as before, and its links still lead
    /// to their files: also when the link comes from another share, whose root lies
    /// further up.
    #[test]
    fn a_folder_moves_to_the_same_depth_or_deeper() {
        if defer_without_landlock("a_folder_moves_to_the_same_depth_or_deeper") {
            return;
        }
        for inner in ["", "p/q"] {
            let (_base, outer) = share_beside_a_marker();
            let root = outer.join(inner);
            std::fs::create_dir_all(root.join("a/b")).unwrap();
            std::fs::create_dir_all(root.join("c/d")).unwrap();
            std::fs::write(root.join("marker"), "inside").unwrap();
            std::fs::write(root.join("a/marker"), "inside").unwrap();
            let (mut c, server) = client_of(&root);
            let (mut other, other_server) = client_of(&outer);
            let place: Vec<&str> = inner.split_terminator('/').chain(["a", "b"]).collect();
            assert_eq!(walk(&mut other, 0, 10, &place).0, RWALK);
            // As many ".." as there are folders above it in the inner share.
            assert_eq!(
                answered(RSYMLINK, symlink(&mut other, 10, "l", "../../marker")),
                Ok(())
            );

            let moves = [
                ("its own parent", (&["a"][..], "b"), (&["a"][..], "b2")),
                ("the same depth", (&["a"][..], "b2"), (&["c"][..], "b")),
                (
                    "the link alone",
                    (&["c", "b"][..], "l"),
                    (&["c", "d"][..], "l"),
                ),
                ("a folder deeper", (&[][..], "a"), (&["c", "b"][..], "a")),
            ];
            for (what, old, new) in moves {
                assert_eq!(rename_in(&mut c, old, new), Ok(()), "{what}, {inner:?}");
            }
            assert_eq!(
                host_reads(root.join("c/d/l")).as_deref(),
                Some("inside"),
                "{inner:?}"
            );
            assert!(root.join("c/b/a").is_dir());
            assert_eq!(
                rename_in(&mut c, (&["c", "d"], "l"), (&["c"], "l")),
                Err(libc::EXDEV),
                "nearer, {inner:?}"
            );

            // A move onto a link that stands there: the same rule, and the old one is gone.
            std::os::unix::fs::symlink("nowhere", root.join("c/b/l")).unwrap();
            assert_eq!(
                rename_in(&mut c, (&["c", "d"], "l"), (&["c", "b"], "l")),
                Ok(())
            );
            assert_eq!(
                host_reads(root.join("c/b/l")).as_deref(),
                Some("inside"),
                "{inner:?}"
            );

            drop((c, other));
            server.join().unwrap();
            other_server.join().unwrap();
        }
    }

    /// A plain file goes anywhere on the share, by a move and by a second name:
    /// git and cargo do both.
    #[test]
    fn a_plain_file_moves_up() {
        if defer_without_landlock("a_plain_file_moves_up") {
            return;
        }
        let (_base, root) = share_beside_a_marker();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/moved"), "one").unwrap();
        std::fs::write(root.join("a/b/named"), "two").unwrap();
        let (mut c, server) = client_of(&root);

        assert_eq!(
            rename_in(&mut c, (&["a", "b"], "moved"), (&[], "moved")),
            Ok(())
        );
        assert_eq!(host_reads(root.join("moved")).as_deref(), Some("one"));
        assert_eq!(host_reads(root.join("a/b/moved")), None);
        assert_eq!(walk(&mut c, 0, 10, &["a", "b", "named"]).0, RWALK);
        assert_eq!(answered(RLINK, link(&mut c, 0, 10, "second")), Ok(()));
        assert_eq!(host_reads(root.join("second")).as_deref(), Some("two"));

        drop(c);
        server.join().unwrap();
    }

    /// While the lock of the file system is held, what puts a link under a name or
    /// moves one waits, over every share of it, and what cannot do so goes on.
    #[test]
    fn a_share_puts_links_and_moves_names_one_at_a_time() {
        use std::os::unix::fs::MetadataExt;
        use std::sync::PoisonError;
        use std::sync::mpsc::RecvTimeoutError;

        if defer_without_landlock("a_share_puts_links_and_moves_names_one_at_a_time") {
            return;
        }
        type Act = fn(&mut Client) -> (u8, Vec<u8>);
        let (_base, root) = share_beside_a_marker();
        std::fs::write(root.join("old"), "old").unwrap();
        std::fs::write(root.join("gone"), "gone").unwrap();
        std::os::unix::fs::symlink("marker", root.join("to-marker")).unwrap();
        let lock = p9::names_lock(std::fs::metadata(&root).unwrap().dev());

        let waiting: [(&str, u8, Act); 3] = [
            ("symlink", RSYMLINK, |c| symlink(c, 0, "link", "marker")),
            ("a link's second name", RLINK, |c| link(c, 0, 1, "second")),
            ("rename", RRENAMEAT, |c| rename_at(c, 0, "old", 0, "new")),
        ];
        let going_on: [(&str, u8, Act); 4] = [
            ("a file's second name", RLINK, |c| link(c, 0, 3, "third")),
            ("create", RLCREATE, |c| lcreate(c, 2, "file", 1)),
            ("unlink", RUNLINKAT, |c| unlink_at(c, 0, "gone")),
            ("mkdir", RMKDIR, |c| mkdir(c, 0, "folder")),
        ];
        let ready = |(what, done, act): (&'static str, u8, Act)| {
            let (mut c, server) = client_of(&root);
            assert_eq!(walk(&mut c, 0, 1, &["to-marker"]).0, RWALK);
            assert_eq!(walk(&mut c, 0, 2, &[]).0, RWALK);
            assert_eq!(walk(&mut c, 0, 3, &["marker"]).0, RWALK);
            (what, done, act, c, server)
        };
        let waiting = waiting.map(ready);
        let going_on = going_on.map(ready);

        let held = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = waiting.map(|(what, done, act, mut c, server)| {
            let (tell, told) = std::sync::mpsc::channel();
            let asking = std::thread::spawn(move || {
                tell.send(answered(done, act(&mut c))).unwrap();
                drop(c);
                server.join().unwrap();
            });
            (what, told, asking)
        });
        for (what, done, act, mut c, server) in going_on {
            assert_eq!(answered(done, act(&mut c)), Ok(()), "{what} must not wait");
            drop(c);
            server.join().unwrap();
        }
        for (what, told, _) in &waiting {
            assert_eq!(
                told.recv_timeout(Duration::from_millis(200)),
                Err(RecvTimeoutError::Timeout),
                "{what} must wait"
            );
        }
        drop(held);
        for (what, told, asking) in waiting {
            assert_eq!(
                told.recv_timeout(Duration::from_secs(5)),
                Ok(Ok(())),
                "{what}"
            );
            asking.join().unwrap();
        }
    }

    /// What waits for the lock is judged by what it finds when its turn comes: what
    /// lies under the name, and how deep the folders are.
    #[test]
    fn a_waiting_request_is_judged_when_its_turn_comes() {
        use std::os::unix::fs::{MetadataExt, symlink as host_link};
        use std::sync::PoisonError;
        use std::sync::mpsc::RecvTimeoutError;

        if defer_without_landlock("a_waiting_request_is_judged_when_its_turn_comes") {
            return;
        }
        struct Case {
            what: &'static str,
            /// Where fids 1 and 2 stand before the request waits.
            fids: [&'static [&'static str]; 2],
            done: u8,
            ask: fn(&mut Client) -> (u8, Vec<u8>),
            meanwhile: fn(&Path),
            wanted: i32,
            /// What the request would have made.
            made: &'static str,
        }
        let cases = [
            Case {
                what: "a move of a file that is a link by then",
                fids: [&["a", "b"], &[]],
                done: RRENAMEAT,
                ask: |c| rename_at(c, 1, "file", 2, "new"),
                meanwhile: |root| {
                    // In one step, so that the name is never empty.
                    std::fs::rename(root.join("a/b/link"), root.join("a/b/file")).unwrap();
                },
                wanted: libc::EXDEV,
                made: "new",
            },
            Case {
                what: "a move from a folder that lies deeper by then",
                fids: [&["a", "b"], &["c", "d"]],
                done: RRENAMEAT,
                ask: |c| rename_at(c, 1, "link", 2, "new"),
                meanwhile: |root| {
                    std::fs::create_dir(root.join("a/e")).unwrap();
                    std::fs::rename(root.join("a/b"), root.join("a/e/b")).unwrap();
                },
                wanted: libc::EXDEV,
                made: "c/d/new",
            },
            Case {
                what: "a move to a folder that lies nearer to the root by then",
                fids: [&["a", "b"], &["c", "d"]],
                done: RRENAMEAT,
                ask: |c| rename_at(c, 1, "link", 2, "new"),
                meanwhile: |root| std::fs::rename(root.join("c/d"), root.join("d")).unwrap(),
                wanted: libc::EXDEV,
                made: "d/new",
            },
            Case {
                what: "a link in a folder that lies nearer to the root by then",
                fids: [&["a", "b"], &[]],
                done: RSYMLINK,
                ask: |c| symlink(c, 1, "new", "../../marker"),
                meanwhile: |root| std::fs::rename(root.join("a/b"), root.join("b")).unwrap(),
                wanted: libc::EACCES,
                made: "b/new",
            },
            Case {
                what: "a link's second name in a folder that lies nearer to the root by then",
                fids: [&["a", "b", "link"], &["c", "d"]],
                done: RLINK,
                ask: |c| link(c, 2, 1, "new"),
                meanwhile: |root| std::fs::rename(root.join("c/d"), root.join("d")).unwrap(),
                wanted: libc::EXDEV,
                made: "d/new",
            },
            Case {
                what: "a second name of a link that lies deeper by then",
                fids: [&["a", "b", "link"], &["c", "d"]],
                done: RLINK,
                ask: |c| link(c, 2, 1, "new"),
                meanwhile: |root| {
                    std::fs::create_dir(root.join("a/e")).unwrap();
                    std::fs::rename(root.join("a/b"), root.join("a/e/b")).unwrap();
                },
                wanted: libc::EXDEV,
                made: "c/d/new",
            },
        ];
        for case in cases {
            let what = case.what;
            let (_base, root) = share_beside_a_marker();
            std::fs::create_dir_all(root.join("a/b")).unwrap();
            std::fs::create_dir_all(root.join("c/d")).unwrap();
            std::fs::write(root.join("a/b/file"), "file").unwrap();
            host_link("../../marker", root.join("a/b/link")).unwrap();
            let lock = p9::names_lock(std::fs::metadata(&root).unwrap().dev());
            let (mut c, server) = client_of(&root);
            for (fid, names) in [(1, case.fids[0]), (2, case.fids[1])] {
                assert_eq!(walk(&mut c, 0, fid, names).0, RWALK, "{what}");
            }

            let held = lock.lock().unwrap_or_else(PoisonError::into_inner);
            let (tell, told) = std::sync::mpsc::channel();
            let asking = std::thread::spawn(move || {
                tell.send(answered(case.done, (case.ask)(&mut c))).unwrap();
                drop(c);
                server.join().unwrap();
            });
            assert_eq!(
                told.recv_timeout(Duration::from_millis(200)),
                Err(RecvTimeoutError::Timeout),
                "{what}: it must wait"
            );
            (case.meanwhile)(&root);
            drop(held);
            let answer = told.recv_timeout(Duration::from_secs(5)).unwrap();
            asking.join().unwrap();
            assert_ne!(
                host_reads(root.join(case.made)).as_deref(),
                Some("outside"),
                "{what}"
            );
            assert_eq!(answer, Err(case.wanted), "{what}");
            let made = root.join(case.made).symlink_metadata();
            assert!(made.is_err(), "{what}");
        }
    }

    /// One lock for each device number; between two there is no move.
    #[test]
    fn the_lock_of_names_is_one_for_each_file_system() {
        // Numbers that no real file system has here.
        let (one, other) = (u64::MAX, u64::MAX - 1);
        let lock = p9::names_lock(one);
        assert!(Arc::ptr_eq(&lock, &p9::names_lock(one)));
        assert!(Arc::ptr_eq(
            &lock,
            &p9::names_lock_of_both(one, one).unwrap()
        ));
        let _held = lock.lock().unwrap();
        assert!(p9::names_lock(one).try_lock().is_err());
        assert!(p9::names_lock(other).try_lock().is_ok());
        for (old, new) in [(one, other), (other, one)] {
            let error = p9::names_lock_of_both(old, new).unwrap_err();
            assert_eq!(error.raw_os_error(), Some(libc::EXDEV));
        }
    }
}
