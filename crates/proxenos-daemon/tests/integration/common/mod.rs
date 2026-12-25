// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Backend-neutral harness for the live daemon-tier e2e tests. Shared by
//! both `sandbox_live_e2e.rs` (Linux libcontainer) and
//! `sandbox_live_e2e_macos.rs` (macOS AVF) via `mod common;` + `use common::*`.
//!
//! Everything here drives a real `proxd` subprocess over its IPC and is
//! identical regardless of which sandbox backend the daemon composes
//! (`cfg`-selected: native-Linux libcontainer vs macOS AVF). The
//! platform-specific bits — kernel/feature gating, the seccomp-probe
//! fixture, `/proc` liveness checks — stay in each test file.
//!
//! `#![allow(dead_code)]`: not every consumer uses every helper (e.g. the
//! macOS suite ports a subset), and an unused `pub` item in one test binary
//! would otherwise trip `-D warnings`.
#![allow(dead_code)]

use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery, SqliteAuditLog};
use proxenos_capabilities::{
    AllowedDestination, CapabilityGrant, DnsHostPattern, NetworkPolicy, Protocol, encode_grant,
};
use proxenos_ipc::Connection;
use proxenos_proto::audit as audit_proto;
use proxenos_proto::capabilities as cap_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::recipes as recipes_proto;
use proxenos_proto::sandbox as sbx;
use proxenos_store::Store;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Pool, Row, Sqlite};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Once;
use std::time::Duration;
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::time::Instant;
use uuid::Uuid;

/// The env var name the credential is injected under, inside the sandbox.
pub const SECRET_ENV: &str = "SECRET";

// =============================================================================
// Serialization
// =============================================================================

/// Bounds how many live `proxd` daemons run concurrently within one test binary.
/// The ceiling is a semaphore, not a single mutex, because the constraint
/// differs by platform:
///
/// - **Linux: 1.** The live-sandbox tests create real rootless containers, and
///   concurrent transient-scope creation over the systemd-user dbus wedges
///   ~1-in-6 runs; only fully-serial creation is wedge-free (`docs/future/0009`).
///   A hard correctness lock. The memory-backend e2e binaries don't create
///   sandboxes but share this guard and simply inherit the serial bound
///   (harmless — they're fast).
/// - **macOS: 4 by default** (override `PROXENOS_TEST_VM_CONCURRENCY`). AVF VMs
///   are independent — each `proxd` has a process-local CID allocator and each VM
///   owns its own vsock device — so the only ceiling is host RAM, and the macOS
///   suite has no memory-stress tests. macOS is the primary dev env; raising this
///   on a high-RAM Mac parallelizes further.
///
/// The shared-proxd codesign hazard is handled separately by `flock` in
/// `ensure_proxd_signed`, NOT by this guard — so it stays correct even at
/// `>1` permits. `tokio`'s `Semaphore` does NOT poison on panic, so a failing
/// test still releases its permit. nextest additionally serializes the Linux
/// sandbox binaries *across* binaries via the `serial-sandboxes` group
/// (`.config/nextest.toml`); this semaphore is the within-binary bound and the
/// correctness path for plain `cargo test`.
static SERIAL: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(vm_test_concurrency()));

fn vm_test_concurrency() -> usize {
    if cfg!(target_os = "linux") {
        1
    } else {
        std::env::var("PROXENOS_TEST_VM_CONCURRENCY")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n >= 1)
            .unwrap_or(4)
    }
}

pub async fn serial_guard() -> tokio::sync::SemaphorePermit<'static> {
    SERIAL.acquire().await.expect("semaphore is never closed")
}

// =============================================================================
// Live `proxd` harness
// =============================================================================

/// The session-bus address to hand a spawned `proxd`, when the caller's own
/// would be lost to the per-test `XDG_RUNTIME_DIR` (see `spawn_on`). The
/// rootless cgroup driver (libcgroups' systemd manager) reads
/// `DBUS_SESSION_BUS_ADDRESS` when it is set and otherwise looks for
/// `$XDG_RUNTIME_DIR/bus`, which the override moves into the tempdir. A host
/// that exports the variable (the CI guests' runner unit) needs nothing; a
/// host with only the socket (GitHub's hosted runner) gets its address
/// spelled out. `None` when there is nothing to carry.
fn session_bus_address() -> Option<String> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
        return None; // inherited unchanged
    }
    let bus = Path::new(&std::env::var_os("XDG_RUNTIME_DIR")?).join("bus");
    bus.exists().then(|| dbus_unix_path_address(&bus))
}

/// `unix:path=<path>` as a D-Bus address: every byte outside the spec's
/// optionally-escaped set `[-0-9A-Za-z_/.\*]` is written `%xx`, so a runtime
/// dir with a comma, a space or a non-UTF-8 byte still names the same socket.
fn dbus_unix_path_address(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt as _;
    let mut address = String::from("unix:path=");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_/.\\*".contains(&b) {
            address.push(char::from(b));
        } else {
            address.push_str(&format!("%{b:02x}"));
        }
    }
    address
}

#[test]
fn dbus_unix_path_address_escapes_what_the_spec_requires() {
    for (path, want) in [
        ("/run/user/1001/bus", "unix:path=/run/user/1001/bus"),
        ("/tmp/a b,c;d=e/bus", "unix:path=/tmp/a%20b%2cc%3bd%3de/bus"),
        ("/tmp/x-y_z.\\*/bus", "unix:path=/tmp/x-y_z.\\*/bus"),
    ] {
        assert_eq!(dbus_unix_path_address(Path::new(path)), want, "{path}");
    }
    use std::os::unix::ffi::OsStrExt as _;
    let non_utf8 = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff/bus"));
    assert_eq!(dbus_unix_path_address(non_utf8), "unix:path=/tmp/%ff/bus");
}

/// Give a test daemon's state dir the embedded images from ONE shared unpack
/// each, as links ([`link_shared_firecracker_guest`],
/// [`link_shared_base_image`]) or as its own copy ([`clone_shared_macos_guest`]),
/// so the daemon unpacks none. Call it before every `proxd` spawn.
pub fn link_shared_images(state_dir: &Path) -> Result<()> {
    link_shared_firecracker_guest(state_dir)?;
    link_shared_base_image(state_dir)?;
    clone_shared_macos_guest(state_dir)
}

/// A shared unpack's directory, `<private>/<hash>`, and the held lock that
/// keeps every other test from evicting or re-unpacking it until the links
/// are made (dropping it unlocks).
struct SharedUnpack {
    root: PathBuf,
    _lock: std::fs::File,
}

/// The part every shared unpack has in common: find (or create) this user's
/// private directory `<base>/<prefix>-u<uid>/`, lock it, and make sure
/// `<private>/<hash>` holds a complete unpack, evicting every other hash's.
///
/// `<base>` is the caller's. The two Linux images take theirs from an
/// environment variable when it is set (CI points it at the runner's disk: the
/// guests' `/tmp` is a small tmpfs with a per-user quota) and use the temp dir
/// otherwise. Symlinks, unlike hard links, reach another filesystem. The
/// private directory is created 0700. The uid in its name only keeps users
/// apart: anyone can create that name in a shared `/tmp`, so it is used only
/// when it is a real directory (not a symlink), owned by this uid and writable
/// by nobody else, inside an absolute base that no one else can write without
/// the sticky bit. Otherwise this returns `None` after one line on stderr, and
/// the daemon unpacks its own copy. Inside it, the lock and the per-hash
/// unpacks are this user's alone. A run with a different image evicts the
/// copy that running daemons link to, so two runs with different images must
/// not share a `<base>` at once. On the CI guests `<base>` is in the runner's
/// tool cache, and each guest has one runner, which runs one job at a time.
///
/// `complete(root)` says whether `root` holds a whole unpack; when it does
/// not, `unpack(root)` makes one.
fn shared_unpack(
    who: &str,
    state_dir: &Path,
    base: PathBuf,
    prefix: &str,
    hash: &str,
    complete: impl Fn(&Path) -> bool,
    unpack: impl FnOnce(&Path) -> Result<()>,
) -> Result<Option<SharedUnpack>> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};
    let fall_back = |why: String| {
        eprintln!("{who}: {why}; proxd unpacks its own copy");
        Ok(None)
    };

    let uid = std::fs::metadata(state_dir)
        .with_context(|| format!("stat {}", state_dir.display()))?
        .uid();
    // Relative symlink targets would resolve against the state dir.
    if !base.is_absolute() {
        return fall_back(format!("{} is not an absolute path", base.display()));
    }
    if let Err(e) = std::fs::create_dir_all(&base) {
        return fall_back(format!("cannot create {}: {e}", base.display()));
    }
    match std::fs::metadata(&base) {
        // Writable by others without the sticky bit: another user could
        // swap the private directory below after the checks.
        Ok(m) if m.mode() & 0o022 != 0 && m.mode() & 0o1000 == 0 => {
            return fall_back(format!(
                "{} is writable by others without the sticky bit",
                base.display()
            ));
        }
        Ok(_) => {}
        Err(e) => return fall_back(format!("cannot stat {}: {e}", base.display())),
    }
    let private = base.join(format!("{prefix}-u{uid}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&private) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
            return fall_back(format!("cannot create {}: {e}", private.display()));
        }
        _ => {}
    }
    match std::fs::symlink_metadata(&private) {
        Ok(m) if m.is_dir() && m.uid() == uid && m.mode() & 0o022 == 0 => {}
        Ok(m) => {
            return fall_back(format!(
                "{} is not a private directory of uid {uid} (owner {}, mode {:o})",
                private.display(),
                m.uid(),
                m.mode() & 0o7777
            ));
        }
        Err(e) => return fall_back(format!("cannot stat {}: {e}", private.display())),
    }
    let lock_path = private.join(".lock");
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("open {}", lock_path.display()))?;
    // Held through the caller's links, so no other test evicts or re-unpacks
    // the files between the check and the link; a dead holder releases it.
    lock.lock()
        .with_context(|| format!("lock {}", lock_path.display()))?;

    // Every call, before the check, removes the `.evicting-*` trees a run
    // killed mid-eviction left: a call whose hash is complete evicts nothing,
    // so without this sweep they would stay until the image changes. Safe
    // because an eviction in progress holds the lock. Best effort, as the
    // eviction below.
    match std::fs::read_dir(&private) {
        Ok(entries) => {
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) => {
                        eprintln!("{who}: cannot read {}: {e}", private.display());
                        continue;
                    }
                };
                if !entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".evicting-")
                {
                    continue;
                }
                let path = entry.path();
                if let Err(e) = std::fs::remove_dir_all(&path) {
                    eprintln!("{who}: could not remove {}: {e}", path.display());
                }
            }
        }
        Err(e) => eprintln!("{who}: cannot list {}: {e}", private.display()),
    }

    let root = private.join(hash);
    if !complete(&root) {
        // Keep one image: evict every other hash's unpack. Best effort: a
        // failure is printed and never fails a spawn.
        match std::fs::read_dir(&private) {
            Ok(entries) => {
                for entry in entries {
                    let entry = match entry {
                        Ok(entry) => entry,
                        Err(e) => {
                            eprintln!("{who}: cannot read {}: {e}", private.display());
                            continue;
                        }
                    };
                    let path = entry.path();
                    if path == root || path == lock_path {
                        continue;
                    }
                    // A directory leaves its hash's name (one rename) before
                    // the removal: a run killed mid-removal must not leave a
                    // part-tree there that `complete` could pass as whole
                    // (for the base image, `complete` reads only the `.hash` and one file).
                    // The next call's sweep above removes the leftover.
                    let removed = match entry.file_type() {
                        Ok(t) if t.is_dir() => {
                            let name = entry.file_name();
                            let doomed = private.join(format!(
                                ".evicting-{}-{}",
                                name.to_string_lossy(),
                                std::process::id()
                            ));
                            std::fs::rename(&path, &doomed)
                                .and_then(|()| std::fs::remove_dir_all(&doomed))
                        }
                        _ => std::fs::remove_file(&path),
                    };
                    if let Err(e) = removed {
                        eprintln!("{who}: could not evict {}: {e}", path.display());
                    }
                }
            }
            Err(e) => eprintln!("{who}: cannot list {}: {e}", private.display()),
        }
        unpack(&root)?;
    }
    Ok(Some(SharedUnpack { root, _lock: lock }))
}

/// Give a test daemon's state dir the embedded Firecracker guest as
/// symlinks into ONE shared unpack (see [`shared_unpack`]), so the daemon
/// does not unpack its own copy.
///
/// A `proxd` built with `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` unpacks
/// the ~540 MB guest into `${state_dir}/firecracker-guest/` at startup unless
/// the `.hash` there matches the embedded archive. Each test daemon gets a
/// fresh tempdir state dir, so at gate concurrency those copies filled a
/// 16 GiB `/tmp` tmpfs (24 ENOSPC failures, byzantion/8.5). Here the
/// product's own `unpack_if_needed` runs once per guest hash into
/// `<base>/proxenos-test-fc-guest-u<uid>/<hash>/` (`<base>`:
/// `PROXENOS_TEST_FC_GUEST_DIR`), and each daemon then finds a matching
/// `.hash` and keeps the links. Sharing is safe because nothing writes the
/// files after the unpack: the backend attaches the rootdisk `is_read_only`
/// and only reads the kernel.
///
/// A no-op when the embedded archive is empty: every non-Linux build, and a
/// Linux build without the hatch (the hosted CI lane).
pub fn link_shared_firecracker_guest(state_dir: &Path) -> Result<()> {
    use proxenos_sandbox::firecracker_guest_image as guest;
    use std::os::unix::fs::DirBuilderExt as _;
    if guest::FIRECRACKER_GUEST_IMAGE_TARBALL.is_empty() {
        return Ok(());
    }
    // One hash pass over the ~115 MB archive per test process: nextest runs
    // each test in its own process, so the cache spares only a second spawn
    // in that process (a restart, or a test with two daemons). Measured ~50
    // ms a pass on Odin (median of 59 spawns), so it stays rather than
    // become a build-time constant.
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let hash = HASH.get_or_init(|| proxenos_types::hex(&guest::embedded_hash()));
    let linked = guest::guest_image_paths(state_dir);
    let dest = state_dir.join("firecracker-guest");
    if std::fs::read_to_string(dest.join(".hash")).is_ok_and(|h| h.trim() == hash) {
        return Ok(()); // a restart on the same state dir
    }

    let complete = |root: &Path| {
        let shared = guest::guest_image_paths(root);
        std::fs::read_to_string(root.join("firecracker-guest").join(".hash"))
            .is_ok_and(|h| h.trim() == hash)
            && shared.kernel.is_file()
            && shared.rootdisk.is_file()
    };
    let unpack = |root: &Path| -> Result<()> {
        // `unpack_if_needed` trusts a matching `.hash` alone, so a copy that
        // lost a file to a /tmp cleaner must go before it runs.
        let shared_dir = root.join("firecracker-guest");
        match std::fs::remove_dir_all(&shared_dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("clear {}", shared_dir.display()));
            }
            _ => {}
        }
        guest::unpack_if_needed(root)
            .with_context(|| format!("unpack the guest into {}", root.display()))?;
        Ok(())
    };
    let Some(shared) = shared_unpack(
        "link_shared_firecracker_guest",
        state_dir,
        std::env::var_os("PROXENOS_TEST_FC_GUEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir),
        "proxenos-test-fc-guest",
        hash,
        complete,
        unpack,
    )?
    else {
        return Ok(());
    };
    let from = guest::guest_image_paths(&shared.root);
    let shared_dir = shared.root.join("firecracker-guest");

    // Cleared first: an earlier call on this state dir that failed mid-link
    // left links without a `.hash`, and linking over them would hit EEXIST.
    match std::fs::remove_dir_all(&dest) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e).with_context(|| format!("clear {}", dest.display()));
        }
        _ => {}
    }
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dest)
        .with_context(|| format!("create {}", dest.display()))?;
    // `.hash` last, so only a complete set carries the sentinel the fast
    // path above and the daemon's own unpack trust.
    for (from, to) in [
        (from.kernel, linked.kernel),
        (from.rootdisk, linked.rootdisk),
        (shared_dir.join(".hash"), dest.join(".hash")),
    ] {
        std::os::unix::fs::symlink(&from, &to)
            .with_context(|| format!("symlink {} -> {}", to.display(), from.display()))?;
    }
    Ok(())
}

/// Give a test daemon's state dir the embedded base image as ONE symlink,
/// `${state_dir}/base-image` -> `<base>/proxenos-test-base-image-u<uid>/<hash>/base-image`,
/// into a shared unpack (see [`shared_unpack`]; `<base>`:
/// `PROXENOS_TEST_BASE_IMAGE_DIR`), so the daemon does not unpack its own
/// copy (owed/release-readiness/t13/144).
///
/// A Linux `proxd` unpacks the ~0.9 GB base image into
/// `${state_dir}/base-image/` at startup unless the `.hash` there matches the
/// embedded archive. At gate concurrency on the CI guests those per-daemon
/// unpacks overran the runner's share of the `/tmp` tmpfs. proxd reads the
/// `.hash` through the link and skips its unpack; on a mismatch, while the
/// link's target exists, it removes the link, never the shared tree, and
/// unpacks its own copy (`proxenos_sandbox::unpack_if_needed`). A dangling
/// link (its unpack evicted by a run with another image) makes proxd refuse
/// to start; only this fixture makes such a link. Sharing is safe because
/// no sandbox writes the tree: it is the rootfs every native sandbox mounts
/// read-only, already shared by all of one daemon's sandboxes. Only youki's
/// mount-point creation, before that read-only mount, adds empty directories
/// and files there, as it does in a daemon's own copy. Here those leftovers
/// persist across tests, and across runs until the image hash changes, so a
/// guest mount path must keep one kind (file or directory) in every test.
///
/// A no-op when the embedded archive is empty: every non-Linux build.
pub fn link_shared_base_image(state_dir: &Path) -> Result<()> {
    if proxenos_sandbox::BASE_IMAGE_TARBALL.is_empty() {
        return Ok(());
    }
    // One hash pass per test process, as the guest's above. Its cost for
    // this archive is unmeasured: the ~50 ms above is the guest's.
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let hash = HASH.get_or_init(|| proxenos_types::hex(&proxenos_sandbox::embedded_hash()));
    let dest = proxenos_sandbox::rootfs_path(state_dir);
    if std::fs::read_to_string(dest.join(".hash")).is_ok_and(|h| h.trim() == hash) {
        return Ok(()); // a restart on the same state dir
    }
    // A real directory is proxd's own copy, from an earlier fall-back. It is
    // left to proxd, whose `unpack_if_needed` restores owner access before
    // it wipes a stale tree.
    if std::fs::symlink_metadata(&dest).is_ok_and(|m| m.is_dir()) {
        eprintln!(
            "link_shared_base_image: {} is proxd's own copy; left to proxd",
            dest.display()
        );
        return Ok(());
    }

    let complete = |root: &Path| {
        let image = proxenos_sandbox::rootfs_path(root);
        std::fs::read_to_string(image.join(".hash")).is_ok_and(|h| h.trim() == hash)
            && image
                .join("usr/local/bin/proxenos-agent-entrypoint")
                .is_file()
    };
    let unpack = |root: &Path| -> Result<()> {
        // `unpack_if_needed` trusts a matching `.hash` alone; without it, it
        // restores owner access, wipes and unpacks a whole tree.
        let sentinel = proxenos_sandbox::rootfs_path(root).join(".hash");
        match std::fs::remove_file(&sentinel) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("remove {}", sentinel.display()));
            }
            _ => {}
        }
        proxenos_sandbox::unpack_if_needed(root)
            .with_context(|| format!("unpack the base image into {}", root.display()))?;
        Ok(())
    };
    let Some(shared) = shared_unpack(
        "link_shared_base_image",
        state_dir,
        std::env::var_os("PROXENOS_TEST_BASE_IMAGE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir),
        "proxenos-test-base-image",
        hash,
        complete,
        unpack,
    )?
    else {
        return Ok(());
    };

    // Cleared first: a stale link (or a file).
    match std::fs::symlink_metadata(&dest) {
        Ok(_) => std::fs::remove_file(&dest),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
    .with_context(|| format!("clear {}", dest.display()))?;
    let image = proxenos_sandbox::rootfs_path(&shared.root);
    std::os::unix::fs::symlink(&image, &dest)
        .with_context(|| format!("symlink {} -> {}", dest.display(), image.display()))?;
    Ok(())
}

/// Give a test daemon's state dir its OWN copy of the embedded macOS guest,
/// from one shared unpack in this target dir's `tmp` (see
/// [`shared_unpack`]), so the daemon does not unpack the ~670 MB itself. With
/// 17 daemons starting at once those unpacks were nearly all of each start
/// (owed/release-readiness/t9/144).
///
/// A copy, not a link: `std::fs::copy` clones the file when both paths are on
/// one APFS volume (no data is written; otherwise it is a full copy), and a
/// run with another image can then evict the shared unpack without harming a
/// running daemon. `target/tmp`, not the temp dir: each target dir has its own
/// lock and image, and macOS's daily cleaner of old temp files does not reach
/// it.
///
/// The unpack runs here, in the test process, BEFORE the daemon's discovery
/// wait starts; only nextest's slow-timeout bounds it and the wait for the lock.
///
/// A no-op when the embedded archive is empty: every non-macOS build, and CI's
/// macOS job.
pub fn clone_shared_macos_guest(state_dir: &Path) -> Result<()> {
    clone_shared_macos_guest_from(PathBuf::from(env!("CARGO_TARGET_TMPDIR")), state_dir)
}

/// [`clone_shared_macos_guest`] with the shared unpack's base folder named, so
/// a test that damages the shared unpack does it to one of its own.
pub fn clone_shared_macos_guest_from(base: PathBuf, state_dir: &Path) -> Result<()> {
    use proxenos_sandbox::macos_guest_image as guest;
    use std::os::unix::fs::DirBuilderExt as _;
    if guest::MACOS_GUEST_IMAGE_TARBALL.is_empty() {
        return Ok(());
    }
    // One hash pass per test process, as the Firecracker guest's above.
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let hash = HASH.get_or_init(|| proxenos_types::hex(&guest::embedded_hash()));
    let dest = state_dir.join("macos-guest");
    if std::fs::read_to_string(dest.join(".hash")).is_ok_and(|h| h.trim() == hash) {
        return Ok(()); // a restart on the same state dir
    }

    // The three files' sizes as one string, compared whole and never parsed;
    // `None` when a file is missing.
    let sizes = |root: &Path| -> Option<String> {
        let shared = guest::guest_image_paths(root);
        let len = |path: &Path| {
            let meta = std::fs::symlink_metadata(path).ok()?;
            meta.is_file().then_some(meta.len())
        };
        Some(format!(
            "{} {} {}",
            len(&shared.kernel)?,
            len(&shared.initrd)?,
            len(&shared.rootdisk)?
        ))
    };
    let complete = |root: &Path| {
        let shared_dir = root.join("macos-guest");
        std::fs::read_to_string(shared_dir.join(".hash")).is_ok_and(|h| h.trim() == hash)
            && sizes(root).is_some_and(|now| {
                std::fs::read_to_string(shared_dir.join(".sizes")).is_ok_and(|then| then == now)
            })
    };
    let unpack = |root: &Path| -> Result<()> {
        // `unpack_if_needed` trusts a matching `.hash` alone, so an incomplete
        // copy must go before it runs.
        let shared_dir = root.join("macos-guest");
        match std::fs::remove_dir_all(&shared_dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("clear {}", shared_dir.display()));
            }
            _ => {}
        }
        guest::unpack_if_needed(root)
            .with_context(|| format!("unpack the macOS guest into {}", root.display()))?;
        // Last: an unpack that did not get this far is not complete.
        let sizes = sizes(root).context("the unpacked macOS guest lacks a file")?;
        std::fs::write(shared_dir.join(".sizes"), sizes)
            .with_context(|| format!("record the sizes in {}", shared_dir.display()))
    };
    let Some(shared) = shared_unpack(
        "clone_shared_macos_guest",
        state_dir,
        base,
        "proxenos-test-macos-guest",
        hash,
        complete,
        unpack,
    )?
    else {
        return Ok(());
    };
    let from = guest::guest_image_paths(&shared.root);
    let to = guest::guest_image_paths(state_dir);

    // Cleared first: an earlier call that failed midway left files without a
    // `.hash`, and an existing file is overwritten, not cloned.
    match std::fs::remove_dir_all(&dest) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(e).with_context(|| format!("clear {}", dest.display()));
        }
        _ => {}
    }
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dest)
        .with_context(|| format!("create {}", dest.display()))?;
    // `.hash` last, so only a complete copy carries the sentinel the fast
    // path above and the daemon's own unpack trust.
    for (from, to) in [
        (from.kernel, to.kernel),
        (from.initrd, to.initrd),
        (from.rootdisk, to.rootdisk),
        (
            shared.root.join("macos-guest").join(".hash"),
            dest.join(".hash"),
        ),
    ] {
        std::fs::copy(&from, &to)
            .with_context(|| format!("copy {} to {}", from.display(), to.display()))?;
    }
    Ok(())
}

/// Opt `state_dir` into the Linux container tier (release-readiness T7f) by
/// APPENDING `[sandbox] allow_container = true` to its `config.toml`: a
/// trailing table is valid after anything a `spawn_prepared` caller already
/// wrote, provided it wrote no `[sandbox]` table itself.
pub fn write_container_opt_in(state_dir: &Path) -> Result<()> {
    use std::io::Write as _;
    let path = state_dir.join("config.toml");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("open {}", path.display()))?;
    file.write_all(b"\n[sandbox]\nallow_container = true\n")
        .with_context(|| format!("append the container opt-in to {}", path.display()))
}

use crate::isolated::ReapOnDrop;
pub use crate::isolated::state_tempdir;

/// A spawned `proxd` subprocess plus a connected client. Dropping it SIGKILLs
/// and reaps the daemon ([`ReapOnDrop`]), so a panicking test never leaks it.
pub struct LiveDaemon {
    /// First, so it drops, and proxd is gone, before the dirs below.
    child: ReapOnDrop,
    pid: u32,
    pub state_dir: TempDir,
    /// The temp dir `state_dir` is made INSIDE ([`state_tempdir`]): the
    /// daemon's early lock (`<parent>/.<name>.proxd-lock`, the join
    /// ceremony's exclusion) lands here and goes with it, instead of beside a
    /// bare temp dir in `$TMPDIR` (rr-j2-rig-1, rr-j2-rig-4). Declared after
    /// `state_dir` so it drops after it.
    _state_parent: TempDir,
    /// The daemon's HOME: a temp dir BESIDE the state dir, never inside it (a
    /// harness collection under the state or runtime dir is refused at
    /// launch), kept across [`restart`](Self::restart).
    home: TempDir,
    /// The spawn's extra env, re-applied by [`restart`](Self::restart) after
    /// the rig's own (so a test's HOME override survives a restart too).
    extra_env: Vec<(String, String)>,
    pub conn: Connection,
    next_req: u64,
}

impl LiveDaemon {
    pub async fn spawn() -> Result<Self> {
        // Pin the v1.0/phase-2 pool-probe loop far out (1 day). The pool
        // e2e tests register a backend at a dead endpoint and drive its
        // reachability by hand via a side registry; a background probe pass
        // would race those manual writes. The immediate first tick still
        // fires, but no backend is registered yet, so it is a no-op.
        Self::spawn_with_probe_interval(86_400).await
    }

    /// Spawn with a custom pool-probe interval. The v1.0/7.4 broker
    /// flagship needs the daemon's OWN probe loop to discover the live
    /// oMLX's pools shortly after the test registers the backend (pools
    /// are created only by the probe write surface), so it spawns with a
    /// short interval instead of the default far-out pin.
    pub async fn spawn_with_probe_interval(probe_interval_secs: u64) -> Result<Self> {
        Self::spawn_inner(probe_interval_secs, &[]).await
    }

    /// Spawn with extra environment on the daemon process — for tests
    /// exercising a daemon env hatch (e.g. the ADR 0012
    /// `PROXENOS_ALLOW_NONLOCAL_BACKENDS` loopback-guard override).
    pub async fn spawn_with_env(extra_env: &[(&str, &str)]) -> Result<Self> {
        Self::spawn_inner(86_400, extra_env).await
    }

    /// Spawn on a state dir the caller has ALREADY populated (gortyn/2.2:
    /// the two-`proxd` ssh e2e pre-writes `config.toml` and
    /// `mesh/transport.key` so the snapshot can bind the endpoint id
    /// before the daemon exists). Probe interval pinned far out, as
    /// [`spawn`](Self::spawn).
    ///
    /// The state dir is the pair [`state_tempdir`] returns (parent first),
    /// and the daemon keeps the parent, so the early lock beside the state
    /// dir goes with it instead of staying in `$TMPDIR` (rr-j2-rig-4).
    pub async fn spawn_prepared(
        dirs: (TempDir, TempDir),
        extra_env: &[(&str, &str)],
    ) -> Result<Self> {
        let (parent, state_dir) = dirs;
        Self::spawn_on(state_dir, parent, 86_400, extra_env).await
    }

    /// Spawn with the Linux container tier opted in (release-readiness T7f):
    /// `[sandbox] allow_container = true` in the state dir's `config.toml`.
    /// For the tests that need the container tier; every other spawn runs the
    /// shipped default, where a container create refuses.
    /// The probe interval is [`spawn_with_probe_interval`](Self::spawn_with_probe_interval)'s.
    pub async fn spawn_with_container_opt_in(probe_interval_secs: u64) -> Result<Self> {
        let (parent, state_dir) = state_tempdir()?;
        write_container_opt_in(state_dir.path())?;
        Self::spawn_on(state_dir, parent, probe_interval_secs, &[]).await
    }

    /// Spawn for a live drive that expects sandboxes of `expected_kind`: the
    /// container opt-in iff that kind is `native_linux` (the youki lane), so a
    /// VM-lane drive that strays onto the container tier still refuses.
    pub async fn spawn_for_kind(expected_kind: &str, probe_interval_secs: u64) -> Result<Self> {
        if expected_kind == "native_linux" {
            Self::spawn_with_container_opt_in(probe_interval_secs).await
        } else {
            Self::spawn_with_probe_interval(probe_interval_secs).await
        }
    }

    async fn spawn_inner(probe_interval_secs: u64, extra_env: &[(&str, &str)]) -> Result<Self> {
        let (parent, state_dir) = state_tempdir()?;
        Self::spawn_on(state_dir, parent, probe_interval_secs, extra_env).await
    }

    async fn spawn_on(
        state_dir: TempDir,
        state_parent: TempDir,
        probe_interval_secs: u64,
        extra_env: &[(&str, &str)],
    ) -> Result<Self> {
        let daemon_bin = env!("CARGO_BIN_EXE_proxd");
        // macOS AVF `create()` needs the `com.apple.security.virtualization`
        // entitlement; ad-hoc sign the proxd binary before spawn (idempotent).
        // No-op on Linux.
        #[cfg(target_os = "macos")]
        ensure_proxd_signed(Path::new(daemon_bin))?;
        link_shared_images(state_dir.path())?;
        let home = TempDir::new().context("create the daemon's home tempdir")?;
        let child = Command::new(daemon_bin)
            .arg("--state-dir")
            .arg(state_dir.path())
            .arg("--log-level")
            // Overridable for live-suite debugging: at `info` the AVF
            // console drainer surfaces the guest's boot + entrypoint
            // stderr ("guest console: ..."), which is the only window
            // into an in-VM failure.
            .arg(
                std::env::var("PROXENOS_TEST_PROXD_LOG")
                    .as_deref()
                    .unwrap_or("warn"),
            )
            .arg("--backend")
            .arg("memory")
            .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
            .env(
                "PROXENOS_POOL_PROBE_INTERVAL",
                probe_interval_secs.to_string(),
            )
            // Isolate the daemon's socket so concurrent test daemons (and any
            // live dev daemon) never share one per-uid path and steal it from
            // each other (AddrInUse -> unlink -> rebind -> deleted on exit;
            // observed v1.0/8.4, docs/future/0020). `default_socket_path`
            // resolves `${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/proxenos-${uid}.sock`
            // — XDG_RUNTIME_DIR takes PRECEDENCE over TMPDIR, so BOTH must point
            // at the per-test state dir or the isolation is silently bypassed on
            // any host where XDG_RUNTIME_DIR is set (this devbox + the GitHub
            // ubuntu-latest runner — the original incomplete fix isolated only
            // TMPDIR and flaked hard under nextest's concurrent daemon spawns).
            // The rootless systemd-user bus stays reachable for container
            // creates: an inherited DBUS_SESSION_BUS_ADDRESS passes through, and
            // without one the caller's `$XDG_RUNTIME_DIR/bus` is spelled out
            // (`session_bus_address`). The discovery file keeps client wiring
            // transparent.
            .env("TMPDIR", state_dir.path())
            .env("XDG_RUNTIME_DIR", state_dir.path())
            .envs(session_bus_address().map(|a| ("DBUS_SESSION_BUS_ADDRESS", a)))
            // A recipe launch on Linux's VM tier prepares the recipe's
            // harness-image directory under `$HOME/.proxenos/recipes` before
            // the tier check, so the daemon's HOME is the test's own, never
            // the real home of whoever runs the suite (on macOS an omitted
            // harness path realizes the managed folder there instead).
            .env("HOME", home.path())
            .envs(extra_env.iter().copied())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .context("spawn proxd")?;
        let mut child = ReapOnDrop(child);
        let pid = child.id().context("daemon child has no pid")?;
        let discovery = state_dir.path().join("socket-path");
        let conn = attach_spawned(&mut child, &discovery, Duration::from_secs(30)).await?;
        Ok(Self {
            child,
            pid,
            state_dir,
            _state_parent: state_parent,
            home,
            extra_env: extra_env
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            conn,
            next_req: 1,
        })
    }

    pub fn req_id(&mut self) -> u64 {
        let id = self.next_req;
        self.next_req += 1;
        id
    }

    /// Graceful shutdown: SIGTERM proxd, await exit, then re-open the store +
    /// audit log read-only for assertions. Takes `&mut self` so the harness
    /// (and its `state_dir` `TempDir`) stays alive while the caller asserts.
    pub async fn shutdown_and_open_audit(&mut self) -> Result<(Store, SqliteAuditLog)> {
        self.shutdown_and_open_audit_within(Duration::from_secs(10))
            .await
    }

    /// [`Self::shutdown_and_open_audit`] with the exit deadline named: a
    /// daemon whose shutdown runs its drain to the end needs longer.
    pub async fn shutdown_and_open_audit_within(
        &mut self,
        deadline: Duration,
    ) -> Result<(Store, SqliteAuditLog)> {
        // A second call (a failure's diagnostics, after the test's own) finds
        // proxd reaped: its pid may be another process's by now, so nothing is
        // signalled, and `wait` gives the first call's status again.
        if self.child.id().is_some() {
            let status = std::process::Command::new("kill")
                .args(["-TERM", &self.pid.to_string()])
                .status()
                .context("kill -TERM proxd")?;
            anyhow::ensure!(status.success(), "kill -TERM failed");
        }
        let exit = tokio::time::timeout(deadline, self.child.wait())
            .await
            .with_context(|| format!("proxd did not exit within {deadline:?}"))?
            .context("await proxd exit")?;
        anyhow::ensure!(exit.success(), "proxd exited non-zero: {exit:?}");
        let store = Store::open(self.state_dir.path())
            .await
            .context("re-open store")?;
        let audit = SqliteAuditLog::open(store.pool().clone())
            .await
            .context("open audit log post-shutdown")?;
        Ok((store, audit))
    }

    /// Hard restart: SIGKILL the current `proxd`, then spawn a fresh `proxd` on
    /// the SAME state dir and reconnect. The fresh daemon runs
    /// `reconcile_at_startup` BEFORE binding its IPC listener, so by the time
    /// the reconnect succeeds any survivors have already been reconciled.
    pub async fn restart(&mut self) -> Result<()> {
        self.kill().await?;
        self.start_again().await
    }

    /// SIGKILL proxd and reap it. [`Self::start_again`] is the other half of
    /// [`Self::restart`], for a test that looks at what is left in between.
    pub async fn kill(&mut self) -> Result<()> {
        let status = std::process::Command::new("kill")
            .args(["-KILL", &self.pid.to_string()])
            .status()
            .context("kill -KILL proxd")?;
        anyhow::ensure!(status.success(), "kill -KILL failed");
        let _ = self.child.wait().await; // reap the killed child
        Ok(())
    }

    /// A fresh proxd on the state dir of one that [`Self::kill`] ended.
    pub async fn start_again(&mut self) -> Result<()> {
        let discovery = self.state_dir.path().join("socket-path");
        let _ = std::fs::remove_file(&discovery);

        let daemon_bin = env!("CARGO_BIN_EXE_proxd");
        link_shared_images(self.state_dir.path())?;
        let child = Command::new(daemon_bin)
            .arg("--state-dir")
            .arg(self.state_dir.path())
            .arg("--log-level")
            // The first daemon's override, see spawn_on.
            .arg(
                std::env::var("PROXENOS_TEST_PROXD_LOG")
                    .as_deref()
                    .unwrap_or("warn"),
            )
            .arg("--backend")
            .arg("memory")
            .env("PROXENOS_SKIP_BACKEND_DOCTOR", "1")
            // Pin the v1.0/phase-2 pool-probe loop far out (1 day). The pool
            // e2e tests register a backend at a dead endpoint and drive its
            // reachability by hand via a side registry; a background probe pass
            // would race those manual writes. The immediate first tick still
            // fires, but no backend is registered yet, so it is a no-op.
            .env("PROXENOS_POOL_PROBE_INTERVAL", "86400")
            // Socket isolation (TMPDIR + the higher-precedence XDG_RUNTIME_DIR)
            // and the session bus carried past it — see spawn_on.
            .env("TMPDIR", self.state_dir.path())
            .env("XDG_RUNTIME_DIR", self.state_dir.path())
            .envs(session_bus_address().map(|a| ("DBUS_SESSION_BUS_ADDRESS", a)))
            .env("HOME", self.home.path())
            .envs(self.extra_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .context("respawn proxd")?;
        let mut child = ReapOnDrop(child);
        let pid = child.id().context("respawned proxd has no pid")?;
        let conn = attach_spawned(&mut child, &discovery, Duration::from_secs(30)).await?;
        self.child = child;
        self.pid = pid;
        self.conn = conn;
        self.next_req = 1;
        Ok(())
    }
}

/// Locate the `proxenos-test-client` binary as a sibling of the `proxd` test
/// binary in `target/<profile>/`. `cargo test --workspace` (the project gate)
/// builds every workspace bin before any test runs, so it is present there;
/// under a narrow `cargo test -p proxenos-daemon` it may be absent, in which
/// case the CLI e2e self-skips (the AVF/youki-skip idiom). `Cargo` only sets
/// `CARGO_BIN_EXE_*` for the package's own bins, so the test-client path can't
/// be an `env!` — it is derived from `proxd`'s.
pub fn locate_test_client_bin() -> Option<PathBuf> {
    let proxd = PathBuf::from(env!("CARGO_BIN_EXE_proxd"));
    let bin = proxd.parent()?.join("proxenos-test-client");
    bin.exists().then_some(bin)
}

/// Run the CLI against the live daemon's state dir (it discovers the socket
/// from `<state_dir>/socket-path`), returning the raw process output. Shared
/// by the CLI e2e legs and the gortyn/3.4 exec-driver smoke.
pub fn run_cli(state_dir: &Path, args: &[&str]) -> std::process::Output {
    let bin = locate_test_client_bin().expect("test-client bin located by the caller");
    std::process::Command::new(&bin)
        .arg("--state-dir")
        .arg(state_dir)
        .args(args)
        .output()
        .expect("spawn proxenos-test-client")
}

pub fn cli_ok(out: &std::process::Output) -> serde_json::Value {
    assert!(
        out.status.success(),
        "expected success; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("parse CLI stdout as JSON")
}

/// The `proxenos-ssh` ProxyCommand client (gortyn/2.2), located exactly as
/// [`locate_test_client_bin`] — a sibling of `proxd` in `target/<profile>/`,
/// present under the workspace gate, absent under a narrow `-p` run (the
/// ssh e2e self-skips then).
pub fn locate_proxenos_ssh_bin() -> Option<PathBuf> {
    let proxd = PathBuf::from(env!("CARGO_BIN_EXE_proxd"));
    let bin = proxd.parent()?.join("proxenos-ssh");
    bin.exists().then_some(bin)
}

/// macOS: ad-hoc sign `proxd` with the virtualization entitlement so AVF
/// `create()` can validate/start a VM. Idempotent (`--force`); the entitlements
/// plist is located relative to the workspace root.
///
/// The sign is serialized ACROSS PROCESSES by an exclusive `flock`. Every
/// daemon-spawning test binary ad-hoc-signs the SAME `target/debug/proxd`, and
/// under cargo-nextest those binaries run in parallel; concurrent
/// `codesign --force` invocations clobber each other's temp file (the symptom is
/// `replacing existing signature` -> `No such file or directory`). The lock is
/// held only for the ~tens-of-ms sign, so the tests themselves stay parallel.
/// (Plain `cargo test` runs binaries one-at-a-time, so the lock is simply
/// uncontended there.) flock releases when `lock` drops.
#[cfg(target_os = "macos")]
pub fn ensure_proxd_signed(proxd: &Path) -> Result<()> {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !root.join("Cargo.lock").exists() {
        if !root.pop() {
            return Err(anyhow!("workspace root not found"));
        }
    }
    let entitlements = root.join("crates/proxenos-daemon/proxd.entitlements");

    let lock_path = proxd.with_extension("codesign.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| format!("open codesign lock {}", lock_path.display()))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
        .context("acquire codesign lock")?;

    let status = std::process::Command::new("codesign")
        .args([
            "--sign",
            "-",
            "--force",
            "--options",
            "runtime",
            "--entitlements",
        ])
        .arg(&entitlements)
        .arg(proxd)
        .status()
        .context("run codesign on proxd")?;
    anyhow::ensure!(status.success(), "codesign proxd failed");
    Ok(())
}

// =============================================================================
// IPC helpers
// =============================================================================

/// Wait for a just-spawned proxd's discovery file, then connect to the socket
/// it names. On ANY failure the child is killed AND reaped (within a bound)
/// before the error returns: the caller's `?` then drops the state dir's
/// `TempDir`s, and a proxd still running under them would go on writing into
/// deleted paths (owed/release-readiness/t13/122). A child that exits during
/// the wait fails the attach at once with its status, not at the deadline.
///
/// A wait that times out also says how long it really waited, the free space
/// beside the discovery file, and which images were in place there (a folder
/// with a `.hash`): most of these daemons log at `warn`, so their own output
/// does not show how far the start got (owed/release-readiness/t9/144).
pub async fn attach_spawned(
    child: &mut Child,
    discovery: &Path,
    timeout: Duration,
) -> Result<Connection> {
    let attached = async {
        let started = Instant::now();
        let deadline = started + timeout;
        let socket_path = loop {
            if let Some(status) = child.try_wait().context("poll proxd")? {
                return Err(anyhow!(
                    "proxd exited before its discovery file appeared: {status}"
                ));
            }
            if discovery.exists() {
                break PathBuf::from(std::fs::read_to_string(discovery)?.trim());
            }
            if Instant::now() >= deadline {
                let waited = started.elapsed();
                // Nothing below may fail in place of the timeout itself.
                let state_dir = discovery.parent().unwrap_or(discovery);
                let free = match rustix::fs::statvfs(state_dir) {
                    Ok(v) => format!("{} MiB", v.f_bavail * v.f_frsize / (1024 * 1024)),
                    Err(e) => format!("unknown ({e})"),
                };
                let images = match std::fs::read_dir(state_dir) {
                    Ok(entries) => {
                        let mut names: Vec<_> = entries
                            .flatten()
                            .filter(|entry| entry.path().join(".hash").exists())
                            .map(|entry| entry.file_name())
                            .collect();
                        names.sort();
                        format!("{names:?}")
                    }
                    Err(e) => format!("unknown ({e})"),
                };
                return Err(anyhow!(
                    "discovery file did not appear in {timeout:?} (waited {waited:?}; \
                     free space: {free}; images in place: {images})"
                ));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        Connection::connect(&socket_path)
            .await
            .with_context(|| format!("connect to {}", socket_path.display()))
    }
    .await;
    let Err(e) = attached else {
        return attached;
    };
    // `kill` is SIGKILL then an awaited `wait`; on a child already reaped
    // above it is a no-op `Ok`. The wait is bounded: a proxd SIGKILL cannot
    // end (stuck in an uninterruptible sleep) must not hang the test, so past
    // the bound the error says the child was left unreaped.
    const KILL_REAP_BOUND: Duration = Duration::from_secs(10);
    match tokio::time::timeout(KILL_REAP_BOUND, child.kill()).await {
        Ok(Ok(())) => Err(e),
        Ok(Err(kill)) => Err(e.context(format!("and killing or reaping proxd failed: {kill}"))),
        Err(_) => Err(e.context(format!(
            "and proxd was not reaped within {KILL_REAP_BOUND:?} of its SIGKILL"
        ))),
    }
}

pub async fn wait_for_discovery_file(path: &Path, timeout: Duration) -> Result<PathBuf> {
    let deadline = Instant::now() + timeout;
    loop {
        if path.exists() {
            let raw = std::fs::read_to_string(path)?;
            return Ok(PathBuf::from(raw.trim()));
        }
        if Instant::now() >= deadline {
            return Err(anyhow!("discovery file did not appear in {timeout:?}"));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub async fn round_trip(
    conn: &mut Connection,
    request_id: u64,
    body: proto::client_frame::Body,
) -> Result<proto::server_frame::Body> {
    conn.send(&proto::ClientFrame {
        request_id,
        body: Some(body),
    })
    .await?;
    let frame: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("daemon closed connection"))?;
    anyhow::ensure!(
        frame.request_id == request_id,
        "request_id mismatch: expected {request_id}, got {}",
        frame.request_id
    );
    frame.body.ok_or_else(|| anyhow!("empty response body"))
}

pub fn expect_ok<T>(
    body: proto::server_frame::Body,
    f: impl FnOnce(proto::server_frame::Body) -> Option<T>,
) -> Result<T> {
    if let proto::server_frame::Body::Error(e) = &body {
        return Err(anyhow!("expected ok, got error {}: {}", e.code, e.message));
    }
    let dbg = format!("{body:?}");
    f(body).ok_or_else(|| anyhow!("unexpected response body: {dbg}"))
}

pub async fn open_session(d: &mut LiveDaemon) -> Result<proto::OpenSessionResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
            client_name: "sandbox-live-e2e".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            client_host: "test".into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::OpenSession(r) => Some(r),
        _ => None,
    })
}

pub async fn list_capabilities(
    d: &mut LiveDaemon,
    scope: &str,
) -> Result<proto::ListCapabilitiesResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::ListCapabilities(proto::ListCapabilitiesRequest {
            scope: scope.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::ListCapabilities(r) => Some(r),
        _ => None,
    })
}

pub fn find_cap(resp: &proto::ListCapabilitiesResponse, grant_kind: &str) -> Result<String> {
    resp.capabilities
        .iter()
        .find(|c| c.grant_kind == grant_kind)
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session caps missing {grant_kind}: {resp:?}"))
}

pub async fn issue_capability(
    d: &mut LiveDaemon,
    grant_payload: &[u8],
    label: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: grant_payload.to_vec(),
            binding: "session".into(),
            expires_at: String::new(),
            label: label.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::IssueCapability(r) => Some(r.capability_id),
        _ => None,
    })
}

/// Revoke `cap_id` through the IPC door as the owning session; returns the
/// response (its `cascade_count` counts the revoked descendants).
pub async fn revoke_capability(
    d: &mut LiveDaemon,
    cap_id: &str,
    reason: &str,
) -> Result<proto::RevokeCapabilityResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RevokeCapability(proto::RevokeCapabilityRequest {
            capability_id: cap_id.to_string(),
            reason: reason.to_string(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::RevokeCapability(r) => Some(r),
        _ => None,
    })
}

pub async fn enroll_credential(
    d: &mut LiveDaemon,
    secret: &[u8],
    manage_capability_id: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::EnrollCredential(proto::EnrollCredentialRequest {
            provider: "test".into(),
            kind: "api_key".into(),
            label: "live-e2e secret".into(),
            scopes: vec![],
            secret: secret.to_vec(),
            expires_at: String::new(),
            manage_capability_id: manage_capability_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::EnrollCredential(r) => Some(r.credential_id),
        _ => None,
    })
}

pub async fn issue_handle(
    d: &mut LiveDaemon,
    credential_id: &str,
    allowed_operations: Vec<String>,
    use_capability_id: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::IssueHandle(proto::IssueHandleRequest {
            credential_id: credential_id.into(),
            granted_to_task: String::new(),
            allowed_operations,
            ttl_seconds: 300,
            use_count_limit: 0,
            use_capability_id: use_capability_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::IssueHandle(r) => Some(r.handle_id),
        _ => None,
    })
}

// =============================================================================
// Network-policy egress test helpers (v1.0/3.7)
// =============================================================================

/// A single-destination HTTPS [`NetworkPolicy`] for `host:port`, returned
/// both as the Rust type (for the capability grant the gate checks and the
/// egress proxy re-checks) and as its proto form (for the sandbox spec's
/// `policy` field). One source of truth so the issued capability and the
/// spec policy can never drift.
pub fn https_policy(host: &str, port: u16) -> (NetworkPolicy, cap_proto::NetworkPolicyProto) {
    let policy = NetworkPolicy::new(
        vec![
            AllowedDestination::new(
                DnsHostPattern::parse(host).unwrap(),
                vec![port],
                vec![Protocol::Https],
            )
            .unwrap(),
        ],
        false,
        false,
        None,
    )
    .unwrap();
    let proto = proxenos_capabilities::network_policy_to_proto(&policy);
    (policy, proto)
}

/// [`https_policy`] with the destination's private-address opt-in set
/// (future/0158): the policy for an upstream bound on
/// [`primary_dialable_ipv4`], which is a private address on a LAN host
/// (on a host whose address is public the opt-in is inert).
pub fn lan_https_policy(host: &str, port: u16) -> (NetworkPolicy, cap_proto::NetworkPolicyProto) {
    let (mut policy, _) = https_policy(host, port);
    for destination in &mut policy.allowed_destinations {
        destination.allow_private_addresses = true;
    }
    let proto = proxenos_capabilities::network_policy_to_proto(&policy);
    (policy, proto)
}

/// This host's primary non-loopback IPv4 address, or `None` when it has
/// none (future/0158). The egress proxy refuses a loopback upstream with no
/// override, so a daemon-tier test whose sandbox must reach a host-side
/// upstream binds it here instead, with the destination's private-address
/// opt-in. Found as the source address the kernel picks for a route to a
/// documentation address (RFC 5737): a UDP `connect` sends nothing. An
/// address the floor forbids (link-local APIPA, `0/8`, loopback) is `None`
/// too: the proxy would refuse it, so such a host skips rather than failing
/// as if the product were broken.
pub fn primary_dialable_ipv4() -> Option<std::net::Ipv4Addr> {
    use proxenos_capabilities::address::{AddressClass, classify};
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if classify(v4.into()) != AddressClass::Forbidden => Some(v4),
        _ => None,
    }
}

/// Issue a session-bound `NetworkPolicy` capability granting `policy`,
/// returning its id for `sandbox_create`'s `network_policy_capability_id`.
pub async fn issue_network_policy(
    d: &mut LiveDaemon,
    policy: NetworkPolicy,
    label: &str,
) -> Result<String> {
    issue_capability(
        d,
        &encode_grant(&CapabilityGrant::NetworkPolicy(policy)),
        label,
    )
    .await
}

/// A TCP echo server bound on `ip` at an ephemeral port. Each accepted
/// connection echoes bytes until the peer half-closes. The daemon's egress
/// proxy `connect`s here host-side (the sandbox's empty netns / NIC-less
/// guest cannot reach it directly), so it is a reachable, deterministic
/// in-policy destination on both backends. Used by the allow-path E2E, on
/// [`primary_dialable_ipv4`]: the egress proxy refuses a loopback
/// upstream (future/0158). That address is reachable from the LAN, so the
/// echo serves only a peer connecting FROM `ip` itself (the #786 review's
/// F9): the proxy's host-side dial to this host's own address arrives from
/// it; any other peer is closed unread.
pub async fn spawn_echo_server(ip: std::net::Ipv4Addr) -> u16 {
    let listener = tokio::net::TcpListener::bind((ip, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, peer)) = listener.accept().await else {
                return;
            };
            if peer.ip() != std::net::IpAddr::V4(ip) {
                continue;
            }
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
            });
        }
    });
    port
}

// =============================================================================
// Real-internet egress test helpers (v1.0/3.8 — the deferred manual gate)
//
// These drive a REAL `git clone` over verified HTTPS through the egress proxy
// (no `-k`), so they need outbound internet AND a host that can reach
// github.com. They are opt-in behind `PROXENOS_LIVE_INTERNET_TESTS` so CI,
// offline devboxes, and the default `cargo test` stay green; the live egress
// allow/deny paths themselves are already covered deterministically by the
// echo-server tests, so this pair adds the real-TLS / real-DNS proof on top.
// =============================================================================

/// A tiny, stable, no-auth public repo (a single `README`); shallow-cloned by
/// the allow-path real-internet E2E. Swap to the project's own repo once it is
/// public.
pub const HELLO_WORLD_REPO: &str = "https://github.com/octocat/Hello-World.git";

/// A real, resolvable host that is NOT in the allow policy; the deny-path E2E
/// attempts to clone it and asserts the proxy 403s the CONNECT (so no real
/// gitlab traffic ever leaves the host).
pub const GITLAB_OUT_OF_POLICY_REPO: &str = "https://gitlab.com/gitlab-org/gitlab-test.git";

/// `Some(reason)` unless `PROXENOS_LIVE_INTERNET_TESTS` is set non-empty.
/// Layered on top of each suite's per-OS kernel/arch skip so the real-internet
/// tests only run when explicitly opted in.
pub fn real_internet_skip_reason() -> Option<&'static str> {
    match std::env::var_os("PROXENOS_LIVE_INTERNET_TESTS") {
        Some(v) if !v.is_empty() => None,
        _ => Some("PROXENOS_LIVE_INTERNET_TESTS not set (opt-in real-internet test)"),
    }
}

/// `Some(reason)` unless `PROXENOS_LIVE_PTY_TESTS` is set non-empty — the opt-in
/// gate for the live interactive-PTY attach drive ([`drive_live_pty_attach`]),
/// mirroring [`real_internet_skip_reason`].
///
/// Unlike the other live drives, this one self-skips on a host where the sandbox
/// *creates* fine but the in-container PTY substrate cannot stand up. The
/// hosted `ubuntu-latest` rootless runner is exactly that host: the create
/// succeeds (the unprivileged-userns container boots), but the in-guest PTY
/// allocation fails on that kernel's rootless devpts/landlock substrate — the
/// agent dies during PTY setup ("peer closed"). It is NOT reproducible on the
/// kernel-7.0 / landlock-ABI-5 devbox, where the same drive PASSES even with no
/// controlling terminal in the process tree, so it cannot be debugged or fixed
/// blind. Left opt-in, hosted CI skips cleanly and the devbox (which exports the
/// var) exercises the full attach. See `docs/future/0052` for the gap and the
/// rootless-operationalization follow-up it belongs to.
pub fn live_pty_skip_reason() -> Option<&'static str> {
    match std::env::var_os("PROXENOS_LIVE_PTY_TESTS") {
        Some(v) if !v.is_empty() => None,
        _ => Some(
            "PROXENOS_LIVE_PTY_TESTS not set (opt-in live PTY attach; \
             hosted rootless CI cannot stand up the in-container PTY \
             substrate — see docs/future/0052)",
        ),
    }
}

/// Cheap host pre-check for the youki path (mirrors
/// `native_linux.rs::should_skip`): the first refusal the backend's `create`
/// would return on this host (`host_posture::classify`, the ONE predicate:
/// cgroup v2, the userns sysctls, Landlock, systemd, the session bus,
/// `busctl`). The base-image availability is probed by the first live
/// create instead (`create_live` / `recipe_launch_or_skip` self-skip on a
/// failed create). Shared by the sandbox, recipe and gortyn/3.2 G1 live suites.
///
/// Not a pure predicate: under `PROXENOS_REQUIRE_LIVE_SANDBOX` a missing
/// prerequisite fails the calling test (`require_live_sandbox`), and the
/// panic points at the caller's line.
#[cfg(target_os = "linux")]
#[track_caller]
pub fn kernel_skip_reason() -> Option<&'static str> {
    use proxenos_sandbox::backend::host_posture::{classify, probe};
    let root = rustix::process::getuid().is_root();
    let reason = classify(&probe::host_facts(root))
        .refusals
        .first()
        .map(|r| r.describe());
    if let Some(why) = reason {
        require_live_sandbox("a live-sandbox test", why);
    }
    reason
}

/// Fails the calling test where `PROXENOS_REQUIRE_LIVE_SANDBOX` is set
/// (ci.yml's `linux` job, on the guests and hosted alike), so a host that
/// cannot run the live sandbox suites never passes them by skipping. Every
/// container-tier give-up runs through here: the kernel prerequisites above,
/// and through [`defer_live_sandbox`] a failed `SandboxCreate` or a
/// `LaunchRecipe` refused for missing live prerequisites. The Firecracker
/// tier has its own gate, [`defer_firecracker_tier`], whose variable CI sets
/// only on the self-hosted guests, which have KVM and embed this commit's
/// guest (a hosted runner has neither, so there a tier-less answer skips).
/// Only that `unavailable` answer, and a guest without tmux, go there. A
/// Firecracker launch answered `internal`, or a Firecracker create in the
/// attach drives failing any other way, is a fault on any host and is gated
/// here, through [`defer_live_sandbox`]; other launch codes fail the test
/// directly. On GitHub's hosted runner the daemon once could not reach the
/// session bus, so creates failed across these suites, and only the two
/// tests behind `PROXENOS_REQUIRE_SECCOMP_PROBE` went red.
#[track_caller]
pub fn require_live_sandbox(test_name: &str, why: &str) {
    assert!(
        std::env::var_os("PROXENOS_REQUIRE_LIVE_SANDBOX").is_none(),
        "PROXENOS_REQUIRE_LIVE_SANDBOX is set, but {test_name} could not run: {why}"
    );
}

/// The head of the daemon's container opt-in refusal (release-readiness T7f,
/// `registry_impl::container_gate`).
pub const CONTAINER_OPT_IN_REFUSAL: &str = "the container tier is off on this daemon";

/// The opt-in refusal is never a missing host prerequisite: it means the test
/// asked for the container tier from a daemon spawned without
/// `spawn_with_container_opt_in`. Failing here on every lane, whatever the
/// `PROXENOS_REQUIRE_*` gates say, keeps a container test from skipping
/// forever on a lane that does not set them.
#[track_caller]
pub fn refuse_opt_in_skip(test_name: &str, why: &str) {
    assert!(
        !why.contains(CONTAINER_OPT_IN_REFUSAL),
        "{test_name} asked for the container tier from a daemon without the opt-in \
         (spawn it with `LiveDaemon::spawn_with_container_opt_in`): {why}"
    );
}

/// A container-tier live test gives up here: a failure under
/// `PROXENOS_REQUIRE_LIVE_SANDBOX`, else a `skipping <test>:
/// DEFERRED[live-sandbox]: <why>` line on stderr. The `skipping <test>` head
/// is what the evidence runners match (`skipping <test>` in m85/m96,
/// `^skipping g1_` in gortyn-m33/m34 and g1-criteria.mjs), so it stays. One
/// call, so a new give-up cannot print its skip line and miss the gate.
#[track_caller]
pub fn defer_live_sandbox(test_name: &str, why: &str) {
    refuse_opt_in_skip(test_name, why);
    require_live_sandbox(test_name, why);
    eprintln!("skipping {test_name}: DEFERRED[live-sandbox]: {why}");
}

/// A Firecracker-tier live test gives up here: a failure where
/// `PROXENOS_REQUIRE_FIRECRACKER_TIER` is set, else a skip line. ci.yml sets
/// it only on the self-hosted guests, which have KVM and build proxd with
/// this commit's guest embedded; a hosted runner has no KVM, so there the
/// tier is absent by design and its tests skip. One call, so a new give-up
/// cannot print its skip line and miss the gate.
///
/// The line keeps the `skipping <test>:` head the evidence runners match
/// (`tools/m85/run-odin.sh`, `tools/gortyn-evidence/g1-criteria.mjs`), with
/// the `DEFERRED[...]` tag after it.
#[track_caller]
pub fn defer_firecracker_tier(test_name: &str, why: &str) {
    refuse_opt_in_skip(test_name, why);
    assert!(
        std::env::var_os("PROXENOS_REQUIRE_FIRECRACKER_TIER").is_none(),
        "PROXENOS_REQUIRE_FIRECRACKER_TIER is set, but {test_name} could not run on the \
         Firecracker tier: {why}"
    );
    eprintln!("skipping {test_name}: DEFERRED[firecracker-tier]: {why}");
}

/// An HTTPS [`NetworkPolicy`] allowing `github.com` — both the apex (what git's
/// smart-HTTP refs/upload-pack hits for `https://github.com/...`) AND
/// `*.github.com` (codeload and friends). `DnsHostPattern::parse("*.github.com")`
/// is a `SubdomainGlob`, which does NOT match the bare apex, so the `Exact`
/// entry is load-bearing for an apex clone. Returned as the Rust type (the
/// capability grant the gate checks + the proxy's per-connection re-check) and
/// proto (the spec's `policy` field) from one source of truth, like
/// [`https_policy`].
pub fn github_clone_policy() -> (NetworkPolicy, cap_proto::NetworkPolicyProto) {
    let dest = |host: &str| {
        AllowedDestination::new(
            DnsHostPattern::parse(host).unwrap(),
            vec![443],
            vec![Protocol::Https],
        )
        .unwrap()
    };
    let policy = NetworkPolicy::new(
        vec![dest("github.com"), dest("*.github.com")],
        false,
        false,
        None,
    )
    .unwrap();
    let proto = proxenos_capabilities::network_policy_to_proto(&policy);
    (policy, proto)
}

/// A `git clone --depth 1 <url> <dest>` exec routed through the in-guest egress
/// relay. Unlike the per-suite `curl_via_proxy` helper this sets BOTH
/// `https_proxy` (git/libcurl's canonical lowercase form) and `HTTPS_PROXY`,
/// and uses NO `-k` — the clone performs real TLS verification against the
/// guest's CA bundle, so a non-zero exit on the allow path means the cert path
/// is broken. 60s wall for a network clone.
pub fn git_clone_cmd(url: &str, dest: &str) -> sbx::ExecCommandProto {
    let proxy_env = |name: &str| sbx::EnvEntryProto {
        name: name.into(),
        value: Some(sbx::EnvValueProto {
            value: Some(sbx::env_value_proto::Value::Literal(
                "http://127.0.0.2:3128".into(),
            )),
        }),
    };
    sbx::ExecCommandProto {
        argv: vec![
            "/usr/bin/git".into(),
            "clone".into(),
            "--depth".into(),
            "1".into(),
            url.into(),
            dest.into(),
        ],
        env: vec![proxy_env("https_proxy"), proxy_env("HTTPS_PROXY")],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 60_000,
    }
}

/// A `/bin/sh -c <script>` exec (10s wall, capture stderr) — used by the
/// real-internet allow test to assert the cloned tree really materialized
/// (`test -f <repo>/README`), not just that `git` exited 0.
pub fn sh_check(script: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: false,
        capture_stderr: true,
        wall_time_ms: 10_000,
    }
}

pub async fn sandbox_create(
    d: &mut LiveDaemon,
    spec_payload: &[u8],
    lifecycle_capability_id: &str,
    network_policy_capability_id: &str,
) -> Result<proto::SandboxCreateResponse> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxCreate(proto::SandboxCreateRequest {
            spec_payload: spec_payload.to_vec(),
            owning_task: String::new(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
            network_policy_capability_id: network_policy_capability_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxCreate(r) => Ok(r),
        proto::server_frame::Body::Error(e) => {
            Err(anyhow!("SandboxCreate error {}: {}", e.code, e.message))
        }
        other => Err(anyhow!("unexpected SandboxCreate response: {other:?}")),
    }
}

/// Run a command in the sandbox. Returns the decoded report, or an error
/// (e.g. `not_found` while the control-channel handshake is still pending).
pub async fn sandbox_exec(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    command: &sbx::ExecCommandProto,
    exec_capability_id: &str,
) -> Result<sbx::ExecutionReportProto> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: sandbox_id.into(),
            command_payload: command.encode_to_vec(),
            exec_capability_id: exec_capability_id.into(),
        }),
    )
    .await?;
    match body {
        proto::server_frame::Body::SandboxExec(r) => {
            sbx::ExecutionReportProto::decode(&r.report_payload[..])
                .context("decode ExecutionReportProto")
        }
        proto::server_frame::Body::Error(e) => {
            Err(anyhow!("SandboxExec error {}: {}", e.code, e.message))
        }
        other => Err(anyhow!("unexpected SandboxExec response: {other:?}")),
    }
}

/// Exec with a bounded retry: the entrypoint must complete its control-channel
/// handshake before exec works (it returns `not_found` until then). The wait is
/// 120 s because a Firecracker guest on the nested CI machines can need 45 s and
/// the cause is not known (owed/release-readiness/t13/199). So a pass does not
/// show a fast start: the printed time does, for the first answer of a test
/// process and for every one that took over 15 s.
pub async fn sandbox_exec_when_ready(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    command: &sbx::ExecCommandProto,
    exec_capability_id: &str,
) -> Result<sbx::ExecutionReportProto> {
    static PRINTED: Once = Once::new();
    let start = Instant::now();
    let deadline = start + Duration::from_secs(120);
    loop {
        let asked = start.elapsed();
        match sandbox_exec(d, sandbox_id, command, exec_capability_id).await {
            Ok(report) => {
                let slow = asked > Duration::from_secs(15);
                let mut print = slow;
                PRINTED.call_once(|| print = true);
                if print {
                    eprintln!(
                        "the sandbox answered its first exec after {} ms{}",
                        asked.as_millis(),
                        if slow { ": SLOW, over 15 s" } else { "" }
                    );
                }
                return Ok(report);
            }
            Err(e) if e.to_string().contains("not_found") && Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Err(e) => return Err(e),
        }
    }
}

pub async fn sandbox_get(d: &mut LiveDaemon, sandbox_id: &str) -> Result<proto::SandboxSummary> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: sandbox_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::SandboxGet(r) => r.sandbox,
        _ => None,
    })
}

pub async fn sandbox_destroy(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    lifecycle_capability_id: &str,
) -> Result<()> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
            sandbox_id: sandbox_id.into(),
            reason: "live-e2e cleanup".into(),
            lifecycle_capability_id: lifecycle_capability_id.into(),
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::SandboxDestroy(_) => Some(()),
        _ => None,
    })
}

/// Poll until `/proc/<pid>` disappears (or timeout). Used to confirm a
/// reconcile's scoped kill actually reaped the sandbox process — the youki
/// container init (cgroup-scoped SIGKILL) and, as of byzantion/8.5, the
/// surviving Firecracker VMM (identity-checked `killpg`).
pub async fn wait_pid_gone(pid: i64, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let proc = format!("/proc/{pid}");
    loop {
        if !Path::new(&proc).exists() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// =============================================================================
// Spec builders
// =============================================================================

/// The kind that names this host's own live tier: the container on Linux,
/// the VM on macOS and Windows, which have no container tier.
const HOST_KIND: sbx::SandboxKindRequestProto = if cfg!(target_os = "linux") {
    sbx::SandboxKindRequestProto::SandboxKindRequestNative
} else {
    sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm
};

pub fn minimal_limits() -> sbx::ResourceLimitsProto {
    sbx::ResourceLimitsProto {
        memory_bytes: 256 * 1024 * 1024,
        cpu_millicores: 1000,
        pids_max: 64,
        wall_time_ms: 60_000,
        wasm_fuel: 0,
        wasm_epoch_deadline_ms: 0,
    }
}

pub fn bind_mount(host: &Path, guest: &str, readonly: bool) -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::Bind(sbx::BindMountProto {
            host: host.to_string_lossy().into_owned(),
            guest: guest.into(),
            readonly,
        })),
    }
}

pub fn daemon_socket_mount() -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::DaemonSocket(
            sbx::DaemonSocketMountProto {},
        )),
    }
}

pub fn tmpfs_mount(guest: &str, size_bytes: u64) -> sbx::MountProto {
    sbx::MountProto {
        mount: Some(sbx::mount_proto::Mount::Tmpfs(sbx::TmpfsMountProto {
            guest: guest.into(),
            size_bytes,
        })),
    }
}

/// A long-lived native sandbox spec: a read-only workspace bind mount, the
/// daemon-socket mount (so the entrypoint can park and serve exec), and a
/// credential env var resolved post-handshake.
pub fn live_spec_with_credential(workspace: &Path, handle_id: &str) -> Vec<u8> {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32,
        limits: Some(minimal_limits()),
        mounts: vec![
            daemon_socket_mount(),
            bind_mount(workspace, "/workspace", true),
        ],
        env: vec![sbx::EnvEntryProto {
            name: SECRET_ENV.into(),
            value: Some(sbx::EnvValueProto {
                value: Some(sbx::env_value_proto::Value::Credential(
                    sbx::EnvCredentialProto {
                        handle_id: handle_id.into(),
                        operation: Some(cap_proto::CredentialOperationProto {
                            op: Some(cap_proto::credential_operation_proto::Op::EnvInject(
                                SECRET_ENV.into(),
                            )),
                        }),
                    },
                )),
            }),
        }],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: "live-e2e happy path".into(),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: "live-happy".into(),
        policy: None,
    }
    .encode_to_vec()
}

/// SHA-256 of `bytes`, lowercase hex (matches `sha256sum`'s digest).
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// OpenSession (owner) and return the session's `SandboxLifecycle` cap id.
pub async fn open_owner_lifecycle(d: &mut LiveDaemon) -> Result<String> {
    let open = open_session(d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(d, "session").await?;
    find_cap(&caps, "sandbox_lifecycle")
}

/// Create a live native sandbox with the given mounts/env/limits and a
/// `name_hint`, then mint a matching `SandboxExec` cap. Returns `None` if
/// `SandboxCreate` self-skips (no embedded image / backend unavailable).
pub async fn create_live(
    d: &mut LiveDaemon,
    lifecycle_cap: &str,
    mounts: Vec<sbx::MountProto>,
    env: Vec<sbx::EnvEntryProto>,
    limits: sbx::ResourceLimitsProto,
    name_hint: &str,
    test_name: &str,
) -> Result<Option<(String, String)>> {
    create_live_of(
        d,
        HOST_KIND,
        lifecycle_cap,
        mounts,
        env,
        limits,
        name_hint,
        test_name,
    )
    .await
}

/// [`create_live`] on a named tier. A Linux host without the Firecracker tier
/// gives up through [`defer_firecracker_tier`].
#[allow(clippy::too_many_arguments)]
async fn create_live_of(
    d: &mut LiveDaemon,
    kind_requested: sbx::SandboxKindRequestProto,
    lifecycle_cap: &str,
    mounts: Vec<sbx::MountProto>,
    env: Vec<sbx::EnvEntryProto>,
    limits: sbx::ResourceLimitsProto,
    name_hint: &str,
    test_name: &str,
) -> Result<Option<(String, String)>> {
    let spec = sbx::SandboxSpecProto {
        kind_requested: kind_requested as i32,
        limits: Some(limits),
        mounts,
        env,
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: format!("live-e2e {name_hint}"),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: name_hint.into(),
        policy: None,
    }
    .encode_to_vec();
    let created = match sandbox_create(d, &spec, lifecycle_cap, "").await {
        Ok(c) => c,
        Err(e) => {
            let why = format!("SandboxCreate failed (no image / backend unavailable): {e}");
            if kind_requested != HOST_KIND
                && e.to_string()
                    .starts_with("SandboxCreate error unavailable:")
            {
                defer_firecracker_tier(test_name, &why);
            } else {
                defer_live_sandbox(test_name, &why);
            }
            return Ok(None);
        }
    };
    let summary = sandbox_get(d, &created.sandbox_id).await?;
    let exec_grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name.clone()],
    };
    let exec_cap = issue_capability(d, &encode_grant(&exec_grant), "live-exec").await?;
    Ok(Some((created.sandbox_id, exec_cap)))
}

// =============================================================================
// Side-channel DB helpers (for multi-user isolation)
// =============================================================================

/// Read the `network_connections` rows the daemon-side egress proxy wrote
/// for `sandbox_id` (v1.0/3.8), as `(decision, reason, bytes_uploaded,
/// closed)` tuples. Used by the live egress E2E to assert the queryable
/// mirror reflects the real sandbox's egress; feed it `store.pool()` from
/// `shutdown_and_open_audit` (or an `open_side_pool`).
pub async fn network_connection_rows(
    pool: &Pool<Sqlite>,
    sandbox_id: &str,
) -> Result<Vec<(String, Option<String>, i64, bool)>> {
    let rows = sqlx::query(
        "SELECT decision, reason, bytes_uploaded, ended_at \
         FROM network_connections WHERE sandbox_id = ?",
    )
    .bind(sandbox_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.get::<String, _>("decision"),
                r.get::<Option<String>, _>("reason"),
                r.get::<i64, _>("bytes_uploaded"),
                r.get::<Option<String>, _>("ended_at").is_some(),
            )
        })
        .collect())
}

/// Open a second sqlx pool on the daemon's live DB (WAL allows a concurrent
/// reader/writer).
pub async fn open_side_pool(state_dir: &Path) -> Result<Pool<Sqlite>> {
    let opts = SqliteConnectOptions::new()
        .filename(state_dir.join("state.db"))
        .create_if_missing(false)
        .foreign_keys(true);
    sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .context("open side-channel sqlx pool")
}

/// Seed an independent user B (+ auth_method + session) so a sandbox row can be
/// reassigned to them (FKs must resolve). Returns user B's id.
pub async fn seed_user_b(pool: &Pool<Sqlite>) -> Result<String> {
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;
    let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    let user_b = Uuid::new_v4().to_string();
    let auth_b = Uuid::new_v4().to_string();
    let session_b = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO users (id, handle, display_name, status, created_at, updated_at) \
         VALUES (?, ?, ?, 'active', ?, ?)",
    )
    .bind(&user_b)
    .bind("user-b-live-iso")
    .bind("User B (live iso)")
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) \
         VALUES (?, ?, 'local_os', ?, ?)",
    )
    .bind(&auth_b)
    .bind(&user_b)
    .bind(r#"{"uid_or_sid":"99999998"}"#)
    .bind(&now)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, \
            client_host, sandbox_id, opened_at, expires_at, closed_at, close_reason) \
         VALUES (?, ?, ?, 'b-live', '0', 'test', NULL, ?, ?, NULL, NULL)",
    )
    .bind(&session_b)
    .bind(&user_b)
    .bind(&auth_b)
    .bind(&now)
    .bind("2999-01-01T00:00:00Z")
    .execute(pool)
    .await?;
    Ok(user_b)
}

/// Reassign a sandbox row's `owner_user` via the side-channel pool.
pub async fn reassign_owner(pool: &Pool<Sqlite>, sandbox_id: &str, owner_user: &str) -> Result<()> {
    sqlx::query("UPDATE sandboxes SET owner_user = ? WHERE id = ?")
        .bind(owner_user)
        .bind(sandbox_id)
        .execute(pool)
        .await
        .context("reassign owner_user")?;
    Ok(())
}

// =============================================================================
// v1.0/phase-4 (4.7): live recipe-launch drivers
// =============================================================================
//
// The full launch path — register → tag-84 launch (pre-issuance + create +
// setup exec) → in-guest asserts via the RETURNED capabilities → tag-60 →
// destroy → audit — is backend-neutral, so the whole drive lives here and the
// per-OS suites (`recipes_live_e2e.rs` / `recipes_live_e2e_macos.rs`) are thin
// wrappers contributing only their platform gate and expected backend kind.

/// The never-contacted endpoint of [`no_internet_launch_recipe_proto`].
pub const NO_INTERNET_BASE_URL: &str = "http://inference.example:8000";

/// The seeded Claude Code descriptor reshaped into a NO-INTERNET
/// launch-validation variant: renamed, with `setup_command` swapped to
/// `node --version` — which doubles as the in-VM proof of the 4.4 Node guest
/// payload. Everything else (mounts, policy, endpoint env, the npm-prefix
/// `extra_env`) stays the seeded shape, so the resolution under test is the
/// shipping one.
pub fn no_internet_launch_recipe_proto(name: &str) -> recipes_proto::HarnessRecipeProto {
    // A DIRECT-endpoint variant (not broker-targeted, so no inference-socket
    // mount): a no-internet node-version launch never does inference, and the
    // placeholder endpoint is never contacted — it just mirrors the shipping
    // recipe's mounts/env/policy shape. Not a loopback address: the direct
    // variant derives an egress destination from it, and the write doors
    // refuse a loopback one (future/0158).
    let mut r = proxenos_recipes::claude_code_variant(name, Some(NO_INTERNET_BASE_URL), None, None)
        .expect("the no-internet launch recipe must build");
    r.setup_command = Some(vec!["node".into(), "--version".into()]);
    // On Linux the CONTAINER-tier launch recipe (its VM twin is below): pinned,
    // since the builder requests the VM floor (release-readiness T7f), and a
    // daemon launching it needs the opt-in (`spawn_with_container_opt_in`).
    // Elsewhere the builder's VM floor stands.
    if cfg!(target_os = "linux") {
        r.kind_requested = proxenos_recipes::SandboxKindRequest::Native;
    }
    proxenos_recipes::codec::recipe_to_proto(&r)
}

/// The no-internet launch-validation variant at the VM FLOOR
/// (byzantion/8.5): the same descriptor with `kind_requested` flipped to
/// `NativeVm`, for the Firecracker twins of the coexistence + orphan
/// drives — launched with no host paths (the roles realize as guest
/// tmpfs). The `node --version` setup doubles as the in-micro-VM proof of
/// the guest Node payload.
pub fn no_internet_vm_launch_recipe_proto(name: &str) -> recipes_proto::HarnessRecipeProto {
    let mut r = no_internet_launch_recipe_proto(name);
    r.kind_requested = sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32;
    r
}

/// Register a recipe through tag 80, returning the server-assigned id.
pub async fn recipe_register(
    d: &mut LiveDaemon,
    cap: &str,
    recipe: recipes_proto::HarnessRecipeProto,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RegisterRecipe(proto::RegisterRecipeRequest {
            capability_id: cap.into(),
            recipe: Some(recipe),
        }),
    )
    .await?;
    let resp = expect_ok(body, |b| match b {
        proto::server_frame::Body::RegisterRecipe(r) => Some(r),
        _ => None,
    })?;
    Ok(resp.recipe_id)
}

/// Launch through tag 84 with one host dir per mount role. Returns `Ok(None)`
/// when the launch errors: the live backends' prerequisites (signed proxd +
/// entitlement / non-empty embedded image on macOS; youki-able kernel + base
/// image on Linux) surface as the create failing inside the launch, and the
/// caller self-skips — the `sandbox_create` skip contract, launch-shaped.
pub async fn recipe_launch_or_skip(
    d: &mut LiveDaemon,
    cap: &str,
    recipe_id: &str,
    project: &Path,
    work: &Path,
    test_name: &str,
) -> Result<Option<proto::LaunchRecipeResponse>> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: cap.into(),
            recipe_id: recipe_id.into(),
            mounts: vec![
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                    host_path: project.display().to_string(),
                },
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleHarness as i32,
                    host_path: work.display().to_string(),
                },
            ],
        }),
    )
    .await?;
    launch_body_or_skip(body, test_name, LiveTier::Container)
}

/// The tier a launch-or-skip helper drives, which decides whether its
/// give-up is gated (see [`launch_body_or_skip`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LiveTier {
    /// The rootless container tier: every give-up is gated.
    Container,
    /// The Firecracker tier: an `unavailable` (a tier-less host) goes through
    /// [`defer_firecracker_tier`]; an `internal` is gated as a fault, as on
    /// the container tier.
    Firecracker,
}

/// The shared `LaunchRecipe` response tail for the launch-or-skip helpers
/// (extracted at byzantion/8.5 so the host-path and no-host-paths variants
/// cannot drift).
///
/// `#[track_caller]` reaches only as far as the async launch helper that
/// calls this (an async fn cannot forward the location), so a gated failure
/// points into this file; its message names the test.
#[track_caller]
fn launch_body_or_skip(
    body: proto::server_frame::Body,
    test_name: &str,
    tier: LiveTier,
) -> Result<Option<proto::LaunchRecipeResponse>> {
    match body {
        proto::server_frame::Body::LaunchRecipe(r) => Ok(Some(r)),
        // ONLY backend-trouble codes self-skip: missing live prerequisites
        // (unsigned proxd / no virtualization entitlement / empty embedded
        // image / no youki-able kernel / a tier-less Firecracker host)
        // surface from the create as `internal` or `unavailable`. Anything
        // else (`not_found`, `bad_request`, `permission_denied`) is a
        // launch-path LOGIC error and must fail the test loudly — an
        // earlier broader skip masked a real exec-before-handshake bug.
        // Of these two, only a Firecracker `unavailable` is a tier-less
        // host: it goes through `defer_firecracker_tier`, a failure where
        // the lane embeds a guest (the self-hosted guests) and a skip
        // elsewhere. A Firecracker `internal` is a fault on any host and,
        // like both codes on the container tier, goes through
        // `defer_live_sandbox`.
        proto::server_frame::Body::Error(e) if e.code == "internal" || e.code == "unavailable" => {
            let why = format!(
                "LaunchRecipe failed (live-backend prerequisites missing): {} {}",
                e.code, e.message
            );
            if tier == LiveTier::Firecracker && e.code == "unavailable" {
                defer_firecracker_tier(test_name, &why);
            } else {
                defer_live_sandbox(test_name, &why);
            }
            Ok(None)
        }
        proto::server_frame::Body::Error(e) => Err(anyhow!(
            "LaunchRecipe failed with a non-prerequisite error: {} {}",
            e.code,
            e.message
        )),
        other => Err(anyhow!("unexpected LaunchRecipe response: {other:?}")),
    }
}

/// Destroy every live micro-VM this daemon holds. A VMM can outlive a killed
/// daemon, and the next test's daemon has its own state dir, so a VM a
/// failed test leaves is never reaped. The Firecracker launch helpers call
/// this on every error a launch answers, before it gives up or fails: a
/// launch whose setup command fails keeps the sandbox up for the caller to
/// inspect (`recipe_launch`'s `SetupCommandFailed`), and the wire error does
/// not always name it. The
/// long Firecracker drives call it when they fail before their own
/// destroy. Best effort: a cleanup failure is printed and never replaces
/// the test's own error.
pub async fn destroy_live_vms(d: &mut LiveDaemon) {
    let cleaned = async {
        let caps = list_capabilities(d, "session").await?;
        let lifecycle = find_cap(&caps, "sandbox_lifecycle")?;
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::SandboxList(proto::SandboxListRequest {
                include_terminated: false,
            }),
        )
        .await?;
        let listed = expect_ok(body, |b| match b {
            proto::server_frame::Body::SandboxList(r) => Some(r),
            _ => None,
        })?;
        for vm in listed
            .sandboxes
            .iter()
            .filter(|s| s.kind == "native_linux_vm")
        {
            match sandbox_destroy(d, &vm.id, &lifecycle).await {
                Ok(()) => eprintln!("destroyed micro-VM {} that a failure left running", vm.id),
                Err(e) => eprintln!("could not destroy micro-VM {}: {e:#}", vm.id),
            }
        }
        Ok::<(), anyhow::Error>(())
    };
    // Bounded: a daemon that stopped answering must not turn a test's own
    // error into a slow-timeout kill.
    match tokio::time::timeout(Duration::from_secs(60), cleaned).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => eprintln!(
            "could not ask this daemon for micro-VMs to destroy (it may already be shut \
             down): {e:#}"
        ),
        Err(_) => eprintln!("gave up destroying this daemon's micro-VMs after 60 s"),
    }
}

/// Launch through tag 84 with NO mounts — the Linux × `NativeVm`
/// (Firecracker) lane's zero-config scratch arm. Submitting an empty mount
/// list is what SELECTS guest-tmpfs realization (byzantion/9.5 made that a
/// per-launch decision; supplying paths would instead bind them as 9p
/// shares), so the daemon realizes the roles as VM-private scratch — the
/// same shape the app pane submits when its pickers are left empty.
/// A tier-less host (no firecracker binary / no KVM / empty embedded guest
/// image) surfaces `unavailable` from the create and gives up through
/// [`defer_firecracker_tier`]: a skip on the hosted no-KVM lanes, a failure
/// on the self-hosted guests. `bad_request` here would mean a host path
/// leaked into the request and stays a loud failure.
pub async fn recipe_launch_no_host_paths_or_skip(
    d: &mut LiveDaemon,
    cap: &str,
    recipe_id: &str,
    test_name: &str,
) -> Result<Option<proto::LaunchRecipeResponse>> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: cap.into(),
            recipe_id: recipe_id.into(),
            mounts: vec![],
        }),
    )
    .await?;
    if matches!(body, proto::server_frame::Body::Error(_)) {
        destroy_live_vms(d).await;
    }
    launch_body_or_skip(body, test_name, LiveTier::Firecracker)
}

/// Launch through tag 84 with ONLY a workspace host path — the byzantion/9.6
/// FC-tier writable-workspace shape. On linux × `NativeVm` the 9.5 per-role
/// seam realizes the workspace role as a 9p SHARE (a supplied path ⇒ HostBind)
/// while the harness role stays guest tmpfs ALWAYS; submitting a harness path
/// too would be a typed `bad_request` (the `fc_vm_floor_launch_refusals_*`
/// hermetic pin), so the harness mount is deliberately omitted. Same
/// give-up as [`recipe_launch_no_host_paths_or_skip`]: a tier-less host's
/// `unavailable` goes through [`defer_firecracker_tier`].
pub async fn recipe_launch_workspace_share_or_skip(
    d: &mut LiveDaemon,
    cap: &str,
    recipe_id: &str,
    workspace: &Path,
    test_name: &str,
) -> Result<Option<proto::LaunchRecipeResponse>> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: cap.into(),
            recipe_id: recipe_id.into(),
            mounts: vec![proto::RecipeLaunchMount {
                role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                host_path: workspace.display().to_string(),
            }],
        }),
    )
    .await?;
    if matches!(body, proto::server_frame::Body::Error(_)) {
        destroy_live_vms(d).await;
    }
    launch_body_or_skip(body, test_name, LiveTier::Firecracker)
}

/// Kind-dispatched launch for the shared drivers (byzantion/8.5): the
/// Firecracker lane (`native_linux_vm`) must launch with NO host paths
/// (GuestTmpfs realization — see [`launchable_recipe_id`]); every other
/// lane keeps the two-host-dir launch (Bind realization).
pub async fn recipe_launch_for_kind_or_skip(
    d: &mut LiveDaemon,
    cap: &str,
    recipe_id: &str,
    expected_kind: &str,
    project: &Path,
    work: &Path,
    test_name: &str,
) -> Result<Option<proto::LaunchRecipeResponse>> {
    if expected_kind == "native_linux_vm" {
        recipe_launch_no_host_paths_or_skip(d, cap, recipe_id, test_name).await
    } else {
        recipe_launch_or_skip(d, cap, recipe_id, project, work, test_name).await
    }
}

/// A `/bin/sh -c <script>` exec capturing BOTH streams (the recipe drives
/// assert on stdout bytes), with a caller-chosen wall clock.
pub fn recipe_sh(script: &str, wall_time_ms: u64) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms,
    }
}

/// The launch-provisions-sandbox drive (the 4.7 PRD integration test), shared
/// verbatim by the Linux and macOS live suites: a registered no-internet
/// variant of the seeded recipe launches into a REAL sandbox; the setup report
/// proves Node in-guest; the returned exec capability proves the resolved
/// mounts + injected env; tag-60 resolves the policy; the returned lifecycle
/// capability destroys; the audit trail links recipe → sandbox → capabilities.
pub async fn drive_live_recipe_launch(expected_kind: &str, test_name: &str) -> Result<()> {
    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;
    let marker = b"proxenos recipe project marker\n";
    std::fs::write(project.path().join("marker.txt"), marker).context("write marker.txt")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 86_400).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    let recipe_proto = no_internet_launch_recipe_proto("claude-code-live");
    let expected_policy = recipe_proto.network_policy.clone();
    let recipe_id = recipe_register(&mut d, &cap, recipe_proto).await?;

    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };

    // ---- response shape: the sandbox + the three pre-issued capabilities ----
    anyhow::ensure!(
        launched.kind == expected_kind,
        "kind should be {expected_kind}: {}",
        launched.kind
    );
    anyhow::ensure!(!launched.sandbox_id.is_empty(), "sandbox_id empty");
    let cap_ids = [
        ("lifecycle", &launched.lifecycle_capability_id),
        ("network-policy", &launched.network_policy_capability_id),
        ("exec", &launched.exec_capability_id),
    ];
    for (label, id) in &cap_ids {
        anyhow::ensure!(!id.is_empty(), "{label} capability id empty");
    }
    anyhow::ensure!(
        cap_ids
            .iter()
            .map(|(_, id)| id)
            .collect::<std::collections::HashSet<_>>()
            .len()
            == 3,
        "the three issued capability ids must be distinct: {cap_ids:?}"
    );
    anyhow::ensure!(
        launched.entrypoint == vec!["claude".to_string()],
        "entrypoint: {:?}",
        launched.entrypoint
    );

    // ---- the setup report IS the in-VM Node proof (4.4's guest payload) ----
    anyhow::ensure!(
        !launched.setup_report_payload.is_empty(),
        "setup_report_payload empty though the recipe declares a setup_command"
    );
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    let setup_stderr = String::from_utf8_lossy(&setup.stderr).into_owned();
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "setup `node --version` failed (exit {}): {setup_stderr}",
        setup.exit_code
    );
    let node_version = String::from_utf8_lossy(&setup.stdout).trim().to_string();
    anyhow::ensure!(
        node_version.starts_with('v'),
        "unexpected `node --version` output: {node_version}"
    );
    eprintln!("{test_name}: in-guest node {node_version}");

    // ---- in-guest: resolved mounts + injected env, via the RETURNED exec cap ----
    // Assert against the SAME recipe the test launches: the DIRECT (non-broker)
    // variant from `no_internet_launch_recipe_proto`, whose literal endpoint is
    // injected verbatim — there is no `proxenos://broker` sentinel to translate.
    // (Reading expectations from the broker seed was a latent bug after the
    // 0.10.5 claude-code-local drop: it expected the rewritten in-guest pump
    // address, never the direct endpoint the launch actually injects. Both read
    // `NO_INTERNET_BASE_URL`.)
    let expected_recipe = proxenos_recipes::claude_code_variant(
        "claude-code-live",
        Some(NO_INTERNET_BASE_URL),
        None,
        None,
    )
    .expect("the no-internet launch recipe must build");
    let npm_prefix = expected_recipe
        .extra_env
        .iter()
        .find(|e| e.name == "npm_config_prefix")
        .map(|e| e.value.clone())
        .expect("the launch recipe declares npm_config_prefix");
    let script = format!(
        "cat /workspace/marker.txt && \
         echo rw-probe > /harness/probe.txt && \
         test \"$ANTHROPIC_BASE_URL\" = \"{base}\" && \
         test \"$npm_config_prefix\" = \"{npm_prefix}\"",
        base = expected_recipe.endpoint_config.base_url,
    );
    let report = sandbox_exec_when_ready(
        &mut d,
        &launched.sandbox_id,
        &recipe_sh(&script, 15_000),
        &launched.exec_capability_id,
    )
    .await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "in-guest assertions failed (exit {}): {stderr}",
        report.exit_code
    );
    anyhow::ensure!(
        report.stdout == marker,
        "stdout should be the project marker bytes (Project mount resolved)"
    );

    // ---- tag-60 returns the registered recipe's policy verbatim ----
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::GetNetworkPolicyForRecipe(
            proto::GetNetworkPolicyForRecipeRequest {
                recipe_id: recipe_id.clone(),
                capability_id: cap.clone(),
            },
        ),
    )
    .await?;
    let policy = expect_ok(body, |b| match b {
        proto::server_frame::Body::GetNetworkPolicyForRecipe(r) => r.policy,
        _ => None,
    })?;
    anyhow::ensure!(
        Some(policy) == expected_policy,
        "tag-60 should return the recipe's policy verbatim"
    );

    // ---- destroy via the returned lifecycle capability ----
    sandbox_destroy(
        &mut d,
        &launched.sandbox_id,
        &launched.lifecycle_capability_id,
    )
    .await?;

    // ---- audit: the trail links recipe → sandbox → the issued capabilities ----
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    for k in [
        "recipe.registered",
        "recipe.launched",
        "capability.issued",
        "sandbox.created",
        "sandbox.exec_started",
        "sandbox.exec_completed",
        "sandbox.destroyed",
    ] {
        anyhow::ensure!(
            kinds.contains(k),
            "missing audit kind {k}; present: {kinds:?}"
        );
    }
    let launched_payload = entries
        .iter()
        .filter(|e| e.event_kind == "recipe.launched")
        .filter_map(|e| audit_proto::RecipeLaunchedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == launched.sandbox_id)
        .ok_or_else(|| {
            anyhow!(
                "no recipe.launched payload for sandbox {}",
                launched.sandbox_id
            )
        })?;
    anyhow::ensure!(
        launched_payload.recipe_id == recipe_id
            && launched_payload.lifecycle_capability_id == launched.lifecycle_capability_id
            && launched_payload.network_policy_capability_id
                == launched.network_policy_capability_id
            && launched_payload.exec_capability_id == launched.exec_capability_id,
        "recipe.launched must link recipe → sandbox → the issued capability ids"
    );
    store.close().await;
    Ok(())
}

/// The opt-in REAL-INTERNET drive (`PROXENOS_LIVE_INTERNET_TESTS`, layered on
/// the live-backend skips like the git-clone E2Es): launch the daemon-SEEDED
/// `claude-code` recipe so its real `npm install -g @anthropic-ai/claude-code`
/// setup runs in-guest through the egress proxy (registry.npmjs.org is in the
/// recipe's policy; npm lands in the Work mount via the seeded
/// `npm_config_prefix`), then the installed harness answers `claude --version`
/// through the returned exec capability. Running Claude Code against a live
/// oMLX is the manual validation beyond this (`docs/architecture/
/// harness-recipes.md` runbook).
pub async fn drive_live_seeded_claude_code_install(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 86_400).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let cap = find_cap(&caps, "recipe_manage")?;

    // The daemon seeded the brokered `claude-code` at first boot; launch THAT
    // one. (This is an install / `claude --version` smoke test — no inference —
    // so the brokered recipe exercises the same setup path; the direct
    // `claude-code-local` is no longer seeded as of v1.0/0.10.5. On the youki
    // lane the seed's VM floor means a container-tier copy is launched — see
    // `launchable_recipe_id`.)
    let recipe_id = launchable_recipe_id(&mut d, &cap, "claude-code", expected_kind).await?;

    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        launched.kind == expected_kind,
        "kind should be {expected_kind}: {}",
        launched.kind
    );

    // The setup report is the REAL `npm install -g` through the egress proxy.
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    let setup_stderr = String::from_utf8_lossy(&setup.stderr).into_owned();
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "seeded setup `npm install -g @anthropic-ai/claude-code` failed (exit {}): {setup_stderr}",
        setup.exit_code
    );
    eprintln!("{test_name}: npm install -g @anthropic-ai/claude-code OK");

    // The installed harness answers --version via the returned exec capability
    // (PATH carries the seeded npm prefix's bin dir). Generous wall clock: a
    // first `claude` invocation cold-starts node against the Work mount.
    let report = sandbox_exec_when_ready(
        &mut d,
        &launched.sandbox_id,
        &recipe_sh("claude --version", 60_000),
        &launched.exec_capability_id,
    )
    .await?;
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "`claude --version` failed (exit {}): {stderr}",
        report.exit_code
    );
    let version = String::from_utf8_lossy(&report.stdout).trim().to_string();
    anyhow::ensure!(!version.is_empty(), "`claude --version` printed nothing");
    eprintln!("{test_name}: in-guest claude {version}");

    // The guest's kernel command line, printed whole: the source a VM
    // backend's pinned seeded-shape line is refreshed from when the
    // injected env changes (`the_macos_vm_line_is_the_one_a_live_guest_booted`).
    let cmdline = sandbox_exec(
        &mut d,
        &launched.sandbox_id,
        &recipe_sh("cat /proc/cmdline", 10_000),
        &launched.exec_capability_id,
    )
    .await?;
    eprintln!(
        "{test_name}: GUEST-CMDLINE {}",
        String::from_utf8_lossy(&cmdline.stdout).trim_end()
    );

    sandbox_destroy(
        &mut d,
        &launched.sandbox_id,
        &launched.lifecycle_capability_id,
    )
    .await?;
    Ok(())
}

// =============================================================================
// v1.0/phase-5 milestone 5.5 — the flagship claude-code-api live drive
// =============================================================================

/// The real Anthropic API key for the flagship live run, from
/// `PROXENOS_LIVE_ANTHROPIC_API_KEY`; `Err(reason)` self-skips. Layered on
/// the per-OS skip + [`real_internet_skip_reason`] — this run spends real
/// (tiny: haiku, one-sentence prompt) money.
pub fn live_anthropic_api_key() -> Result<String, &'static str> {
    match std::env::var("PROXENOS_LIVE_ANTHROPIC_API_KEY") {
        Ok(k) if !k.is_empty() => Ok(k),
        _ => Err("PROXENOS_LIVE_ANTHROPIC_API_KEY not set (opt-in live Anthropic test)"),
    }
}

/// The v1.0/phase-5 FLAGSHIP live validation (milestone 5.5): the first
/// fully-working in-sandbox harness round-trip. Registers the documented
/// `claude-code-api` recipe PROGRAMMATICALLY (design-notes decision 3: a
/// UUID `CredentialHandleRef` cannot live in a seed row): enroll a real
/// Anthropic key → [`proxenos_recipes::claude_code_variant`] (base-url
/// `api.anthropic.com`, the derived egress destination, `claude-haiku-4-5`
/// pinned, the credential slot) → launch (the real `npm install -g` through
/// the CONNECT egress) → the 5.4 LIVE assertion (in-guest
/// `$ANTHROPIC_API_KEY` equals the enrolled key EXACTLY, compared by sha256
/// so the secret is never echoed — the supervisor resolved the
/// launch-issued handle post-handshake) → a real `claude -p` against
/// `api.anthropic.com` THROUGH the CONNECT egress with the brokered key
/// (HTTPS rides the tunnel; the `docs/future/0016` plain-http limitation
/// does not apply) → destroy → audit (chain; `recipe.launched`;
/// `handle.issued`; `handle.used` attributed to the sandbox).
pub async fn drive_live_claude_code_api_flagship(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let api_key = match live_anthropic_api_key() {
        Ok(k) => k,
        Err(reason) => {
            eprintln!("skipping {test_name}: {reason}");
            return Ok(());
        }
    };
    let key_hash = sha256_hex(api_key.as_bytes());

    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 86_400).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let manage_cap = find_cap(&caps, "credential_manage")?;

    // Enroll the real key (`sk-ant-api*` passes the broker's `sk-ant-oat*`
    // subscription refusal by design) and register the api recipe with the
    // handle REF — the recipe row carries the credential's UUID, never bytes.
    let credential_id = enroll_credential(&mut d, api_key.as_bytes(), &manage_cap).await?;
    let cred_uuid = Uuid::parse_str(&credential_id).context("credential_id is a UUID")?;
    let mut recipe = proxenos_recipes::claude_code_variant(
        "claude-code-api",
        Some("https://api.anthropic.com"),
        Some("claude-haiku-4-5"),
        Some(proxenos_recipes::CredentialId(cred_uuid)),
    )
    .context("build the claude-code-api variant")?;
    // On Linux a container-tier drive: pinned, since the builder requests the
    // VM floor (release-readiness T7f); the daemon above holds the opt-in.
    // Elsewhere the builder's VM floor stands.
    if cfg!(target_os = "linux") {
        recipe.kind_requested = proxenos_recipes::SandboxKindRequest::Native;
    }
    let recipe_id = recipe_register(
        &mut d,
        &recipe_cap,
        proxenos_recipes::codec::recipe_to_proto(&recipe),
    )
    .await?;

    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        launched.kind == expected_kind,
        "kind should be {expected_kind}: {}",
        launched.kind
    );
    let sandbox_id = launched.sandbox_id.clone();

    // The setup report is the REAL `npm install -g` through the egress proxy.
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "setup `npm install -g @anthropic-ai/claude-code` failed (exit {}): {}",
        setup.exit_code,
        String::from_utf8_lossy(&setup.stderr)
    );
    eprintln!("{test_name}: npm install -g @anthropic-ai/claude-code OK");

    // ---- the 5.4 live assertion: exact-value injected env ------------------
    // The launch-issued handle resolved post-handshake into the spec env: the
    // key var carries the enrolled key's EXACT bytes (sha256 compare, never
    // echoed) and the endpoint-controlled vars are untouched by the handle.
    let env_script = format!(
        "test \"$(printf %s \"$ANTHROPIC_API_KEY\" | sha256sum | cut -d' ' -f1)\" = \"{key_hash}\" \
         && test \"$ANTHROPIC_BASE_URL\" = \"https://api.anthropic.com\" \
         && test \"$ANTHROPIC_MODEL\" = \"claude-haiku-4-5\""
    );
    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(&env_script, 15_000),
        &launched.exec_capability_id,
    )
    .await?;
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "in-guest credential-env assertion failed (exit {}): stderr: {}",
        report.exit_code,
        String::from_utf8_lossy(&report.stderr)
    );
    eprintln!("{test_name}: in-guest $ANTHROPIC_API_KEY matches the enrolled key (sha256)");

    // ---- the flagship round-trip --------------------------------------------
    // A one-sentence prompt against the pinned haiku model. Claude swallows
    // some failures into a silent zero-exit (4.7-proven), so the debug-log
    // tail + the daemon-side egress decisions ride the failure message.
    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(
            "claude --debug -p 'Reply with exactly the single word: proxenos' \
             --output-format text 2>/harness/claude-stderr.txt; rc=$?; \
             cat /harness/claude-stderr.txt >&2; \
             tail -8 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" >&2 || true; \
             exit $rc",
            180_000,
        ),
        &launched.exec_capability_id,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    let events = {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::ListRecentNetworkEvents(
                proto::ListRecentNetworkEventsRequest {
                    sandbox_id: sandbox_id.clone(),
                    limit: 16,
                    after_event_id: String::new(),
                },
            ),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::ListRecentNetworkEvents(r) => Some(r),
            _ => None,
        })?
    };
    let egress: Vec<String> = events
        .events
        .iter()
        .map(|e| {
            format!(
                "{} {}:{} {}",
                e.decision, e.destination_host, e.destination_port, e.reason
            )
        })
        .collect();
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "claude -p against api.anthropic.com failed (exit {}): stderr: {stderr}; \
         stdout: {stdout}; egress: {egress:?}",
        report.exit_code
    );
    anyhow::ensure!(
        !stdout.trim().is_empty(),
        "claude -p printed nothing; stderr: {stderr}; egress: {egress:?}"
    );
    // The inference hop itself went through the CONNECT egress, authorized by
    // the recipe-derived destination.
    anyhow::ensure!(
        events.events.iter().any(|e| e.decision == "allowed"
            && e.destination_host == "api.anthropic.com"
            && e.destination_port == 443),
        "expected an allowed CONNECT to api.anthropic.com:443; egress: {egress:?}"
    );
    eprintln!("{test_name}: claude replied: {}", stdout.trim());

    sandbox_destroy(&mut d, &sandbox_id, &launched.lifecycle_capability_id).await?;

    // ---- audit ---------------------------------------------------------------
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let kinds: std::collections::HashSet<&str> =
        entries.iter().map(|e| e.event_kind.as_str()).collect();
    for k in ["recipe.launched", "handle.issued", "handle.used"] {
        anyhow::ensure!(
            kinds.contains(k),
            "missing audit kind {k}; present: {kinds:?}"
        );
    }
    // The supervisor's post-handshake resolution attributed the use to THIS
    // sandbox — the 5.4 `handle.used` half of the live assertion.
    let used = entries
        .iter()
        .filter(|e| e.event_kind == "handle.used")
        .filter_map(|e| audit_proto::HandleUsedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.calling_sandbox == sandbox_id);
    anyhow::ensure!(
        used.is_some(),
        "expected a handle.used audit with calling_sandbox == {sandbox_id}"
    );
    Ok(())
}

// =============================================================================
// v1.0/phase-7 milestone 7.4 — the flagship brokered-inference live drive
// =============================================================================

/// Register a local backend (tag 70) with the live-test defaults: demand-paged,
/// `Local` sovereignty, keyless. The endpoint URL follows the stored
/// `http://host:port/v1` convention (the adapter derives its probe origin from
/// it). Used by both the oMLX and the v1.0/phase-9 LM Studio live drives — the
/// genuine second caller that justifies the shared helper.
pub async fn register_local_backend(
    d: &mut LiveDaemon,
    pool_cap: &str,
    kind: proxenos_pools::BackendKind,
    endpoint_url: &str,
) -> Result<String> {
    use proxenos_pools::{
        BackendConfig, BackendManagement, BatchBehavior, ConcurrencyProfile, NodeId, PagingPolicy,
        SovereigntyClass, TrustClassIsolation,
    };
    let cfg = BackendConfig {
        // The daemon stamps its own node identity; this field is ignored.
        node: NodeId::local(),
        kind,
        paging_policy: PagingPolicy::DemandPaged,
        endpoint_url: endpoint_url.to_string(),
        memory_ceiling_bytes: None,
        concurrency_budget: 4,
        concurrency_profile: ConcurrencyProfile::ConcurrentOk,
        batch_behavior: BatchBehavior::Neutral,
        sovereignty_default: SovereigntyClass::Local,
        trust_class_isolation: TrustClassIsolation::Shared,
        backend_management: BackendManagement::External,
        credential: None,
        model_filter: vec![],
    };
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::RegisterBackend(proto::RegisterBackendRequest {
            capability_id: pool_cap.into(),
            config: Some(proxenos_pools::codec::backend_config_to_proto(&cfg)),
        }),
    )
    .await?;
    let resp = expect_ok(body, |b| match b {
        proto::server_frame::Body::RegisterBackend(r) => Some(r),
        _ => None,
    })?;
    Ok(resp.backend_id)
}

/// Poll `list_pools` (tag 74) until a pool for exactly `model` exists,
/// returning its pool id. The daemon's own probe loop populates the registry
/// (pools are created only by the probe write surface), so this is bounded by
/// the spawn-time probe interval plus the backend's status round-trip.
pub async fn wait_for_pool(
    d: &mut LiveDaemon,
    pool_cap: &str,
    model: &str,
    timeout: Duration,
) -> Result<String> {
    let (pool_id, _) = wait_for_pool_matching(d, pool_cap, model, str::eq, timeout).await?;
    Ok(pool_id)
}

/// Like [`wait_for_pool`] but matches on a model-id PREFIX, returning
/// `(pool_id, model_variant_id)`. The hosted drive needs this: the live
/// Anthropic catalog serves DATED ids (`claude-haiku-4-5-20251001`,
/// live-found at the first hosted run), so the test discovers the concrete
/// id rather than pinning one that drifts with the catalog.
pub async fn wait_for_pool_with_prefix(
    d: &mut LiveDaemon,
    pool_cap: &str,
    prefix: &str,
    timeout: Duration,
) -> Result<(String, String)> {
    wait_for_pool_matching(d, pool_cap, prefix, |id, p| id.starts_with(p), timeout).await
}

async fn wait_for_pool_matching(
    d: &mut LiveDaemon,
    pool_cap: &str,
    wanted: &str,
    matches: fn(&str, &str) -> bool,
    timeout: Duration,
) -> Result<(String, String)> {
    let deadline = Instant::now() + timeout;
    loop {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::ListPools(proto::ListPoolsRequest {
                capability_id: pool_cap.into(),
                include_disabled: true,
            }),
        )
        .await?;
        let pools = expect_ok(body, |b| match b {
            proto::server_frame::Body::ListPools(r) => Some(r),
            _ => None,
        })?;
        if let Some(p) = pools
            .pools
            .iter()
            .find(|p| matches(&p.model_variant_id, wanted))
        {
            return Ok((p.id.clone(), p.model_variant_id.clone()));
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "no pool matching {wanted:?} appeared within {timeout:?}; the daemon's probe loop \
             should have discovered it from the live backend (pools present: {:?})",
            pools
                .pools
                .iter()
                .map(|p| p.model_variant_id.clone())
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Set a model's capability-class override (tag 79) — the phase-6 designed
/// classification mechanism (`derive.rs`: real classification flows through
/// the override table; the oMLX status API reports no parameter counts, so
/// probed pools are unclassified until the operator labels them). The
/// runbook's one-time per-model step.
pub async fn set_class_override(
    d: &mut LiveDaemon,
    pool_cap: &str,
    model: &str,
    class: proxenos_proto::pools::CapabilityClassProto,
) -> Result<()> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::SetClassOverride(proto::SetClassOverrideRequest {
            capability_id: pool_cap.into(),
            model_variant_id: model.into(),
            clear: false,
            class: class as i32,
        }),
    )
    .await?;
    expect_ok(body, |b| match b {
        proto::server_frame::Body::SetClassOverride(r) => Some(r),
        _ => None,
    })?;
    Ok(())
}

/// The recipe id a container-lane live driver should LAUNCH for a seeded
/// harness (byzantion/8.3). The seeded brokered recipes request the VM
/// floor (ledger 12), so on the youki lane (`expected_kind ==
/// "native_linux"`) launching the seed would not reach youki: it refuses
/// `unavailable` where there is no Firecracker tier, and boots a micro-VM
/// where there is (the self-hosted guests). These drivers instead register a
/// container-tier copy of the seed — ledger 12's recorded remedy
/// (`recipe register --tier container`), exercised for real — and launch
/// that. The macOS lane launches the seed unedited (`NativeVm` resolves to
/// AVF; role mounts bind the drivers' host paths as virtio-fs shares).
/// CAUTION for the FC lane: a Linux `native_linux_vm` driver ALSO gets the
/// seed unedited from this helper, but it must NOT use
/// `recipe_launch_or_skip` — that helper supplies BOTH role paths, and on
/// this tier the harness role is always guest scratch (byzantion/9.5), so a
/// supplied harness path is a `bad_request`. Use
/// `recipe_launch_no_host_paths_or_skip` for the scratch launch; a
/// workspace-sharing FC driver supplies the workspace path ALONE.
pub async fn launchable_recipe_id(
    d: &mut LiveDaemon,
    recipe_cap: &str,
    name: &str,
    expected_kind: &str,
) -> Result<String> {
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::ListRecipes(proto::ListRecipesRequest {
            capability_id: recipe_cap.into(),
            include_disabled: false,
        }),
    )
    .await?;
    let list = expect_ok(body, |b| match b {
        proto::server_frame::Body::ListRecipes(r) => Some(r),
        _ => None,
    })?;
    let seed = list
        .recipes
        .iter()
        .find(|r| r.name == name)
        .ok_or_else(|| anyhow!("the seeded {name:?} recipe is missing"))?;
    let vm_floor =
        seed.kind_requested == sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32;
    if expected_kind != "native_linux" || !vm_floor {
        return Ok(seed.id.clone());
    }
    let mut copy = seed.clone();
    copy.id = String::new(); // server-assigned on register
    copy.name = format!("{name}-container");
    copy.kind_requested = sbx::SandboxKindRequestProto::SandboxKindRequestNative as i32;
    let copy_id = recipe_register(d, recipe_cap, copy).await?;
    eprintln!(
        "launchable_recipe_id: seeded {name:?} requests the VM floor; registered the \
         container-tier copy {copy_id} (the `--tier container` remedy path) for the youki lane"
    );
    Ok(copy_id)
}

/// The v1.0/phase-7 FLAGSHIP live validation (milestone 7.4, acceptance #8):
/// **in-sandbox Claude Code → the daemon's brokered endpoint → local oMLX**
/// — the project's founding goal, end to end:
///
/// 1. Register the operator's live oMLX as a backend; the daemon's own probe
///    loop discovers its pools (spawned with a short probe interval). The
///    pool stays UNCLASSIFIED — oMLX reports no parameter counts, and the
///    zero-operator-action promise is the point: no `set_class_override`,
///    no edits of any kind (the `proxenos/<class>` floors are the
///    graduation path, not the starting requirement).
/// 2. Launch the **daemon-seeded `claude-code` recipe** — broker sentinel
///    base URL, `model_override: "proxenos/default"` (the seeded
///    `AliasTarget::Any` alias: "my best available", no class floor — so
///    the unclassified pool routes; the 4.7 friction retired with zero
///    setup). The real `npm install -g` rides the CONNECT egress. On the
///    macOS lane the seed launches unedited; on the youki lane the seed's
///    byzantion/8.3 VM floor means a container-tier copy is registered
///    and launched instead (`launchable_recipe_id` — the `--tier
///    container` remedy path, exercised for real).
/// 3. In-guest env assertion: `$ANTHROPIC_BASE_URL` is the TRANSLATED pump
///    address (`http://127.0.0.1:52002`, no `/v1` — the suffix convention)
///    and `$ANTHROPIC_MODEL` is the alias — the sentinel never reached the
///    guest.
/// 4. A real `claude -p` round-trip: harness → in-guest pump → channel →
///    daemon endpoint → routed to the local oMLX pool (the keyless
///    placeholder key dies at ingress; oMLX serves keyless).
/// 5. Audit: `route.decided` with `requestor_context == sandbox:<id>`
///    (structural attribution), `target == proxenos/default`,
///    `resolution == alias`, and `selected_pool_id` == the discovered local
///    pool — the response provably came THROUGH the daemon. Chain verifies.
///
/// Gates (layered on the per-OS skips): `PROXENOS_LIVE_INTERNET_TESTS`
/// (npm), `PROXENOS_LIVE_OMLX_TESTS` (a live oMLX at the default
/// `http://127.0.0.1:8000`, or `PROXENOS_LIVE_OMLX_BASE_URL`), and
/// `PROXENOS_LIVE_OMLX_MODEL` (a model id it serves; prefer one already
/// loaded).
async fn drive_live_claude_code_broker_local_engine(
    expected_kind: &str,
    test_name: &str,
    engine: LocalEngineLive,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    if std::env::var(engine.tests_env).is_err() {
        eprintln!(
            "skipping {test_name}: {} not set (opt-in {} test)",
            engine.tests_env, engine.engine_label
        );
        return Ok(());
    }
    let Ok(model) = std::env::var(engine.model_env) else {
        eprintln!(
            "skipping {test_name}: {} not set (a model id the local {} serves)",
            engine.model_env, engine.engine_label
        );
        return Ok(());
    };
    // The stored endpoint convention is `http://host:port/v1`. Unlike the 4.7
    // direct-egress test, loopback is FINE here: the DAEMON dials the backend
    // (host-side), not the guest — no nip.io workaround needed.
    let base_url =
        std::env::var(engine.base_url_env).unwrap_or_else(|_| engine.default_base_url.to_string());

    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;

    // A short probe interval so the just-registered backend's pools appear
    // promptly (the immediate first tick fires pre-registration, a no-op).
    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 2).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let pool_cap = find_cap(&caps, "pool_manage")?;

    // ---- the local inference substrate: backend → probed pool, NOTHING else
    // (no classification — the zero-operator-action proof).
    register_local_backend(&mut d, &pool_cap, engine.kind, &base_url).await?;
    let pool_id = wait_for_pool(&mut d, &pool_cap, &model, Duration::from_secs(30)).await?;
    eprintln!(
        "{test_name}: {} pool {pool_id} for {model} discovered (left unclassified)",
        engine.engine_label
    );

    // ---- the daemon-seeded broker recipe (youki lane: its container-tier
    // copy — byzantion/8.3; FC lane: the seed UNEDITED, launched with no
    // host paths — byzantion/8.5; see launchable_recipe_id) --------------
    let recipe_id = launchable_recipe_id(&mut d, &recipe_cap, "claude-code", expected_kind).await?;
    let Some(launched) = recipe_launch_for_kind_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        expected_kind,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    let sandbox_id = launched.sandbox_id.clone();
    // Destroy on EVERY exit after the launch, a failed assertion included:
    // on the Firecracker lane the VMM can outlive a killed daemon.
    let outcome: Result<()> = async {
        anyhow::ensure!(
            launched.kind == expected_kind,
            "kind should be {expected_kind}: {}",
            launched.kind
        );
        eprintln!(
            "{test_name}: launched sandbox {sandbox_id} (kind {})",
            launched.kind
        );

        let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
            .context("decode setup ExecutionReportProto")?;
        anyhow::ensure!(
            setup.has_exit_code && setup.exit_code == 0,
            "setup `npm install -g @anthropic-ai/claude-code` failed (exit {}): {}",
            setup.exit_code,
            String::from_utf8_lossy(&setup.stderr)
        );
        eprintln!("{test_name}: npm install -g @anthropic-ai/claude-code OK");

        // Pin the installed Claude Code version in the transcript (the setup
        // installs latest; the Anthropic-surface churn risk — e.g. vLLM's
        // upstream #44000 — makes the exact CLI version a load-bearing fact of
        // any recorded flagship run).
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh("claude --version", 60_000),
            &launched.exec_capability_id,
        )
        .await?;
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "`claude --version` failed (exit {}): {}",
            report.exit_code,
            String::from_utf8_lossy(&report.stderr)
        );
        let cc_version = String::from_utf8_lossy(&report.stdout).trim().to_string();
        eprintln!("{test_name}: in-guest claude {cc_version}");

        // ---- the broker translation, asserted in-guest -------------------------
        // The sentinel never reaches the guest: the base var carries the pump's
        // loopback address (anthropic flavor ⇒ host root, no /v1) and the model
        // var carries the alias.
        let env_script = "test \"$ANTHROPIC_BASE_URL\" = \"http://127.0.0.1:52002\" \
         && test \"$ANTHROPIC_MODEL\" = \"proxenos/default\" \
         && test \"$ANTHROPIC_API_KEY\" = \"proxenos-keyless-local\"";
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh(env_script, 15_000),
            &launched.exec_capability_id,
        )
        .await?;
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "in-guest broker-translation env assertion failed (exit {}): stderr: {}",
            report.exit_code,
            String::from_utf8_lossy(&report.stderr)
        );
        eprintln!("{test_name}: in-guest env carries the translated pump address + the alias");

        // ---- the flagship round-trip: claude → pump → channel → daemon → oMLX --
        // Generous wall: local time-to-first-token + completion. The debug-log
        // tail rides the failure message (claude swallows some failures into a
        // silent zero-exit, 4.7-proven).
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh(
                "claude --debug -p 'Reply with exactly the single word: proxenos' \
             --output-format text 2>/harness/claude-stderr.txt; rc=$?; \
             cat /harness/claude-stderr.txt >&2; \
             tail -8 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" >&2 || true; \
             exit $rc",
                300_000,
            ),
            &launched.exec_capability_id,
        )
        .await?;
        let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "claude -p through the broker failed (exit {}): stderr: {stderr}; stdout: {stdout}",
            report.exit_code
        );
        anyhow::ensure!(
            !stdout.trim().is_empty(),
            "claude -p printed nothing; stderr: {stderr}"
        );
        eprintln!(
            "{test_name}: claude (brokered, local {}) replied: {}",
            engine.engine_label,
            stdout.trim()
        );

        Ok(())
    }
    .await;
    let destroyed = sandbox_destroy(&mut d, &sandbox_id, &launched.lifecycle_capability_id).await;
    outcome?;
    destroyed?;

    // ---- audit: the response provably came THROUGH the daemon ---------------
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let decided: Vec<audit_proto::RouteDecidedPayload> = entries
        .iter()
        .filter(|e| e.event_kind == "route.decided")
        .filter_map(|e| audit_proto::RouteDecidedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.requestor_context == format!("sandbox:{sandbox_id}"))
        .collect();
    anyhow::ensure!(
        !decided.is_empty(),
        "no route.decided with requestor_context sandbox:{sandbox_id} — the inference \
         did not go through the brokered channel"
    );
    let hit = decided
        .iter()
        .find(|p| p.outcome == "decided" && p.selected_pool_id == pool_id)
        .ok_or_else(|| {
            anyhow!(
                "no sandbox-attributed route.decided selected the local {} pool {pool_id}; \
                 got: {decided:?}",
                engine.engine_label
            )
        })?;
    anyhow::ensure!(
        hit.target == "proxenos/default" && hit.resolution == "alias",
        "the request should have routed via the seeded Any alias: {hit:?}"
    );
    eprintln!(
        "{test_name}: route.decided sandbox:{sandbox_id} → alias proxenos/default → pool {pool_id} ✓"
    );
    Ok(())
}

/// Per-engine knobs for [`drive_live_claude_code_broker_local_engine`] — the only
/// things that differ between the oMLX and the v1.0/phase-9 LM Studio brokered
/// flagships (the seeded recipe, the broker channel, and the assertions are
/// identical because LM Studio is a dual-flavor local peer).
struct LocalEngineLive {
    /// Human label for skip / success lines (`oMLX`, `LM Studio`).
    engine_label: &'static str,
    /// The opt-in gate env var.
    tests_env: &'static str,
    /// The model-id env var (a model the engine serves).
    model_env: &'static str,
    /// The base-URL override env var.
    base_url_env: &'static str,
    /// The `http://host:port/v1` default if the override is unset.
    default_base_url: &'static str,
    /// The backend kind to register.
    kind: proxenos_pools::BackendKind,
}

/// The v1.0/7.4 brokered flagship against a local **oMLX** backend (the founding
/// loop). Gated on `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_OMLX_TESTS` +
/// `PROXENOS_LIVE_OMLX_MODEL` (`PROXENOS_LIVE_OMLX_BASE_URL` overrides the
/// `http://127.0.0.1:8000/v1` default).
pub async fn drive_live_claude_code_broker_flagship(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    drive_live_claude_code_broker_local_engine(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "oMLX",
            tests_env: "PROXENOS_LIVE_OMLX_TESTS",
            model_env: "PROXENOS_LIVE_OMLX_MODEL",
            base_url_env: "PROXENOS_LIVE_OMLX_BASE_URL",
            default_base_url: "http://127.0.0.1:8000/v1",
            kind: proxenos_pools::BackendKind::Mlx,
        },
    )
    .await
}

/// The v1.0/phase-9 brokered flagship against a local **LM Studio** backend —
/// the same founding loop, proving LM Studio is a dual-flavor local peer Claude
/// Code reaches with no translation (the macOS half of decision 9; the Linux
/// half is the next phase's hard gate). The seeded `claude-code` recipe is
/// launched via `launchable_recipe_id` (macOS: the seed unedited; youki
/// lane: its container-tier copy — byzantion/8.3): the Anthropic
/// `/v1/messages` flavor passes through to LM
/// Studio byte-for-byte. Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_LMSTUDIO_TESTS` + `PROXENOS_LIVE_LMSTUDIO_MODEL`
/// (`PROXENOS_LIVE_LMSTUDIO_BASE_URL` overrides the `http://127.0.0.1:1234/v1`
/// default).
pub async fn drive_live_claude_code_broker_lmstudio(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    drive_live_claude_code_broker_local_engine(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "LM Studio",
            tests_env: "PROXENOS_LIVE_LMSTUDIO_TESTS",
            model_env: "PROXENOS_LIVE_LMSTUDIO_MODEL",
            base_url_env: "PROXENOS_LIVE_LMSTUDIO_BASE_URL",
            default_base_url: "http://127.0.0.1:1234/v1",
            kind: proxenos_pools::BackendKind::LmStudio,
        },
    )
    .await
}

/// The byzantion-arc vLLM patch item's brokered flagship (`vllm/M3`) against a
/// local **vLLM** backend — the same founding loop, proving vLLM is a
/// dual-flavor local peer Claude Code reaches with no translation (its native
/// Anthropic `/v1/messages` ships on the default server since v0.11.1). The
/// seeded `claude-code` recipe is launched via `launchable_recipe_id`
/// (macOS: unedited; youki lane: its container-tier copy — byzantion/8.3).
/// The serving side needs the
/// tool flags (`--enable-auto-tool-choice --tool-call-parser <parser>`) for
/// Claude Code's tool calls — a launch-flag matter, not a Proxenos one. Gated on
/// `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_VLLM_TESTS` +
/// `PROXENOS_LIVE_VLLM_MODEL` (`PROXENOS_LIVE_VLLM_BASE_URL` overrides the
/// `http://127.0.0.1:8000/v1` default).
pub async fn drive_live_claude_code_broker_vllm(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    drive_live_claude_code_broker_local_engine(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "vLLM",
            tests_env: "PROXENOS_LIVE_VLLM_TESTS",
            model_env: "PROXENOS_LIVE_VLLM_MODEL",
            base_url_env: "PROXENOS_LIVE_VLLM_BASE_URL",
            default_base_url: "http://127.0.0.1:8000/v1",
            kind: proxenos_pools::BackendKind::Vllm,
        },
    )
    .await
}

// =============================================================================
// byzantion/9.6 — the writable-workspace FLAGSHIP (Firecracker 9p share)
// =============================================================================

/// The byzantion/9.6 FLAGSHIP — the seeded VM-floor `claude-code` recipe
/// launched WITH a workspace 9p share, proving the writable-workspace headline
/// end-to-end on the Firecracker tier:
///
/// 1. **In-sandbox Claude Code EDITS the shared `/workspace`** — a `claude -p`
///    task (model-driven, `--dangerously-skip-permissions`) writes a file, and
///    the write is observed HOST-SIDE through the 9p plane (the
///    `live_fc_writable_bind_roundtrip` guest→host idiom, now driven by the
///    agent through a real recipe launch). This is PRD §9.6 acceptance #1.
/// 2. **`npm install` runs to completion ON the share** — the ADR-0027
///    headline: a package with a `bin` installs, its
///    `node_modules/.bin/<x>` SYMLINK is admitted by the target-containment
///    policy, executes in-guest, and is host-visible. Exec-driven (not
///    model-dependent) so the merge gate records the capability deterministically.
/// 3. **`route.decided` is sandbox-attributed** — the edit's inference
///    round-trip routed THROUGH the daemon to the local pool (the same
///    brokered-loop proof as the m85 flagship; the edit IS the round-trip, so
///    no separate reply exec is needed).
///
/// The launch is WORKSPACE-ONLY: on linux × NativeVm the 9.5 seam realizes the
/// harness role as guest tmpfs ALWAYS (a supplied harness path is a typed
/// `bad_request`), so only the workspace mount is submitted — the shape the
/// hermetic `fc_vm_floor_launch_refusals_*` test pins. Same gates as the m85
/// brokered flagship (`PROXENOS_LIVE_INTERNET_TESTS` + the engine's
/// `*_TESTS`/`*_MODEL`), plus the FC-tier self-skip via the launch's
/// `unavailable`.
async fn drive_live_claude_code_workspace_share(
    expected_kind: &str,
    test_name: &str,
    engine: LocalEngineLive,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    if std::env::var(engine.tests_env).is_err() {
        eprintln!(
            "skipping {test_name}: {} not set (opt-in {} test)",
            engine.tests_env, engine.engine_label
        );
        return Ok(());
    }
    let Ok(model) = std::env::var(engine.model_env) else {
        eprintln!(
            "skipping {test_name}: {} not set (a model id the local {} serves)",
            engine.model_env, engine.engine_label
        );
        return Ok(());
    };
    let base_url =
        std::env::var(engine.base_url_env).unwrap_or_else(|_| engine.default_base_url.to_string());

    // The marker the model must write into the shared workspace, and the file
    // it writes it to — both verified host-side after the run through the 9p
    // backing dir.
    const EDIT_FILE: &str = "flagship.txt";
    const EDIT_MARKER: &str = "PROXENOS-9P-FLAGSHIP-OK";

    // The host dir the daemon serves as the guest's `/workspace` 9p share; the
    // guest's writes land here directly (the host reads the backing dir, not
    // through 9p).
    let workspace = TempDir::new().context("workspace share tempdir")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 2).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let pool_cap = find_cap(&caps, "pool_manage")?;

    register_local_backend(&mut d, &pool_cap, engine.kind, &base_url).await?;
    let pool_id = wait_for_pool(&mut d, &pool_cap, &model, Duration::from_secs(30)).await?;
    eprintln!(
        "{test_name}: {} pool {pool_id} for {model} discovered (left unclassified)",
        engine.engine_label
    );

    // The seeded broker recipe UNEDITED (VM floor), launched WORKSPACE-ONLY so
    // /workspace is a 9p share and /harness stays guest tmpfs.
    let recipe_id = launchable_recipe_id(&mut d, &recipe_cap, "claude-code", expected_kind).await?;
    let Some(launched) = recipe_launch_workspace_share_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        workspace.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    let sandbox_id = launched.sandbox_id.clone();
    // Destroy on EVERY exit after the launch, a failed assertion included:
    // on the Firecracker lane the VMM can outlive a killed daemon.
    let outcome: Result<()> = async {
        anyhow::ensure!(
            launched.kind == expected_kind,
            "kind should be {expected_kind}: {}",
            launched.kind
        );
        eprintln!(
            "{test_name}: launched sandbox {sandbox_id} (kind {}) with a 9p /workspace share",
            launched.kind
        );

        let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
            .context("decode setup ExecutionReportProto")?;
        anyhow::ensure!(
            setup.has_exit_code && setup.exit_code == 0,
            "setup `npm install -g @anthropic-ai/claude-code` failed (exit {}): {}",
            setup.exit_code,
            String::from_utf8_lossy(&setup.stderr)
        );
        eprintln!("{test_name}: npm install -g @anthropic-ai/claude-code OK");

        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh("claude --version", 60_000),
            &launched.exec_capability_id,
        )
        .await?;
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "`claude --version` failed (exit {}): {}",
            report.exit_code,
            String::from_utf8_lossy(&report.stderr)
        );
        eprintln!(
            "{test_name}: in-guest claude {}",
            String::from_utf8_lossy(&report.stdout).trim()
        );

        // ---- the broker translation, asserted in-guest -------------------------
        let env_script = "test \"$ANTHROPIC_BASE_URL\" = \"http://127.0.0.1:52002\" \
         && test \"$ANTHROPIC_MODEL\" = \"proxenos/default\" \
         && test \"$ANTHROPIC_API_KEY\" = \"proxenos-keyless-local\"";
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh(env_script, 15_000),
            &launched.exec_capability_id,
        )
        .await?;
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "in-guest broker-translation env assertion failed (exit {}): stderr: {}",
            report.exit_code,
            String::from_utf8_lossy(&report.stderr)
        );

        // ---- (1) the flagship edit: Claude Code writes a file in the 9p share ---
        // Model-driven (the spec proof). `--permission-mode acceptEdits`
        // auto-accepts file edits headlessly — `--dangerously-skip-permissions` is
        // REFUSED as root ("cannot be used with root/sudo privileges") and the FC
        // guest runs as root. The debug tail rides the failure message (claude
        // swallows some failures into a silent zero-exit, 4.7-proven); the `sync`
        // flushes the 9p write through before the host reads the backing dir.
        let edit_script = format!(
            "cd /workspace && claude --debug --permission-mode acceptEdits \
         -p 'Create a file at /workspace/{file} whose entire contents are exactly \
         the single line {marker} and nothing else. Use your file-writing tool.' \
         --output-format text 2>/harness/claude-stderr.txt; rc=$?; sync; \
         cat /harness/claude-stderr.txt >&2; \
         tail -8 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" >&2 || true; \
         exit $rc",
            file = EDIT_FILE,
            marker = EDIT_MARKER,
        );
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh(&edit_script, 300_000),
            &launched.exec_capability_id,
        )
        .await?;
        let edit_stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0,
            "claude -p (the workspace edit) failed (exit {}): stderr: {edit_stderr}",
            report.exit_code
        );

        // ---- observe the edit HOST-SIDE through the 9p backing dir --------------
        // The host reads the real backing directory; the guest `sync` has flushed
        // the 9p write. A short bounded retry absorbs any writeback lag.
        let host_edit_path = workspace.path().join(EDIT_FILE);
        let mut observed = None;
        for _ in 0..25 {
            if let Ok(contents) = std::fs::read_to_string(&host_edit_path)
                && contents.contains(EDIT_MARKER)
            {
                observed = Some(contents);
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        anyhow::ensure!(
            observed.is_some(),
            "WORKSPACE-RW: the guest's Claude Code edit did not appear host-side at \
         {host_edit_path:?} carrying {EDIT_MARKER} — the 9p workspace share did not \
         carry the write through; claude stderr: {edit_stderr}"
        );
        eprintln!(
            "{test_name}: WORKSPACE-RW: host observed edit — Claude Code wrote {EDIT_MARKER} \
         to /workspace/{EDIT_FILE}, visible in the host backing dir"
        );

        // ---- (2) the ADR-0027 headline: `npm install` (with a bin) on the share -
        // Exec-driven so the merge gate does not hinge on the model choosing to run
        // npm. `cowsay` declares a `bin`, so npm realizes `node_modules/.bin/cowsay`
        // as a SYMLINK — exactly the op upstream `p9` refused before ADR 0027. The
        // install fetches from registry.npmjs.org through the CONNECT egress (the
        // seed's policy admits it); the cache lives on the `/harness` tmpfs (HOME),
        // node_modules on the 9p share.
        let npm_script = "cd /workspace && \
         npm install --no-audit --no-fund --loglevel=error cowsay && \
         test -L node_modules/.bin/cowsay && \
         node_modules/.bin/cowsay proxenos >/dev/null && \
         sync && echo NPM_ON_SHARE_OK";
        let report = sandbox_exec_when_ready(
            &mut d,
            &sandbox_id,
            &recipe_sh(npm_script, 180_000),
            &launched.exec_capability_id,
        )
        .await?;
        let npm_stdout = String::from_utf8_lossy(&report.stdout).into_owned();
        anyhow::ensure!(
            report.has_exit_code && report.exit_code == 0 && npm_stdout.contains("NPM_ON_SHARE_OK"),
            "npm install on the 9p share failed (exit {}): stdout: {npm_stdout}; stderr: {}",
            report.exit_code,
            String::from_utf8_lossy(&report.stderr)
        );
        // Host-side: the `.bin` symlink is real on the backing dir.
        let host_bin = workspace.path().join("node_modules/.bin/cowsay");
        let bin_meta = std::fs::symlink_metadata(&host_bin).with_context(|| {
            format!("the npm-created .bin symlink is not visible host-side at {host_bin:?}")
        })?;
        anyhow::ensure!(
            bin_meta.file_type().is_symlink(),
            "node_modules/.bin/cowsay should be a symlink host-side (ADR 0027 target-containment): \
         {host_bin:?}"
        );
        eprintln!(
            "{test_name}: WORKSPACE-RW: npm install on the share OK — node_modules/.bin/cowsay \
         is a host-visible symlink that executes in-guest"
        );

        Ok(())
    }
    .await;
    let destroyed = sandbox_destroy(&mut d, &sandbox_id, &launched.lifecycle_capability_id).await;
    outcome?;
    destroyed?;

    // ---- (3) audit: the edit's inference provably came THROUGH the daemon ---
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let decided: Vec<audit_proto::RouteDecidedPayload> = entries
        .iter()
        .filter(|e| e.event_kind == "route.decided")
        .filter_map(|e| audit_proto::RouteDecidedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.requestor_context == format!("sandbox:{sandbox_id}"))
        .collect();
    anyhow::ensure!(
        !decided.is_empty(),
        "no route.decided with requestor_context sandbox:{sandbox_id} — the edit's \
         inference did not go through the brokered channel"
    );
    let hit = decided
        .iter()
        .find(|p| p.outcome == "decided" && p.selected_pool_id == pool_id)
        .ok_or_else(|| {
            anyhow!(
                "no sandbox-attributed route.decided selected the local {} pool {pool_id}; \
                 got: {decided:?}",
                engine.engine_label
            )
        })?;
    anyhow::ensure!(
        hit.target == "proxenos/default" && hit.resolution == "alias",
        "the request should have routed via the seeded Any alias: {hit:?}"
    );
    eprintln!(
        "{test_name}: route.decided sandbox:{sandbox_id} → alias proxenos/default → pool {pool_id} ✓"
    );
    Ok(())
}

/// The byzantion/9.6 writable-workspace flagship against a local **vLLM**
/// backend (the Odin engine). Gated on `PROXENOS_LIVE_INTERNET_TESTS` +
/// `PROXENOS_LIVE_VLLM_TESTS` + `PROXENOS_LIVE_VLLM_MODEL`
/// (`PROXENOS_LIVE_VLLM_BASE_URL` overrides the `http://127.0.0.1:8000/v1`
/// default).
pub async fn drive_live_claude_code_workspace_share_vllm(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    drive_live_claude_code_workspace_share(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "vLLM",
            tests_env: "PROXENOS_LIVE_VLLM_TESTS",
            model_env: "PROXENOS_LIVE_VLLM_MODEL",
            base_url_env: "PROXENOS_LIVE_VLLM_BASE_URL",
            default_base_url: "http://127.0.0.1:8000/v1",
            kind: proxenos_pools::BackendKind::Vllm,
        },
    )
    .await
}

// =============================================================================
// v1.0/phase-11 — Pi / OpenCode brokered in-sandbox flagships
// =============================================================================

/// Per-harness knobs for [`drive_live_harness_broker_local_engine`] — the
/// OpenAI-flavor analogue of the Claude Code brokered flagship, for the
/// v1.0/phase-11 config-file-driven harnesses (Pi, OpenCode).
struct HarnessBrokerLive {
    /// The harness label / seeded recipe name (`pi`, `opencode`).
    name: &'static str,
    /// The in-guest config path the `setup_command` heredoc writes — asserted to
    /// contain the launch-resolved pump address (the phase-11 novel mechanism:
    /// the harness's endpoint comes from a config file written FROM the injected
    /// `$OPENAI_BASE_URL`, since neither harness honors that env var directly).
    config_guest_path: &'static str,
    /// A shell snippet (run via `recipe_sh`) that execs the harness
    /// non-interactively on a read-the-magic-word task in `/workspace` and
    /// prints the reply to stdout — exercises a real TOOL CALL + the brokered
    /// round-trip in one shot.
    tool_task_script: &'static str,
}

/// The phase-11 in-sandbox flagship for an OpenAI-flavor harness (Pi/OpenCode)
/// over the brokered per-sandbox channel — the analogue of
/// [`drive_live_claude_code_broker_local_engine`], with two extra assertions for
/// the phase-11 novel mechanism:
///
/// 1. The `setup_command` heredoc ran in-guest: the setup report is exit 0 (it
///    mkdir'd the config dir, wrote the harness config FROM `$OPENAI_BASE_URL`,
///    and npm-installed the harness through the CONNECT egress).
/// 2. The written config carries the **translated pump address**
///    (`127.0.0.1:52002`) — proof the heredoc resolved the injected env, so the
///    file and the env can't diverge and the `proxenos://broker` sentinel never
///    reached the guest as a literal.
///
/// Then the OpenAI env trio is asserted in-guest, a real harness tool-call reads
/// a planted magic word and replies via brokered inference, and `route.decided`
/// proves the inference routed THROUGH the daemon to the local pool
/// (sandbox-attributed). Same gates as the Claude flagship
/// (`PROXENOS_LIVE_INTERNET_TESTS` + the engine's `*_TESTS`/`*_MODEL`).
async fn drive_live_harness_broker_local_engine(
    expected_kind: &str,
    test_name: &str,
    engine: LocalEngineLive,
    harness: HarnessBrokerLive,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    if std::env::var(engine.tests_env).is_err() {
        eprintln!(
            "skipping {test_name}: {} not set (opt-in {} test)",
            engine.tests_env, engine.engine_label
        );
        return Ok(());
    }
    let Ok(model) = std::env::var(engine.model_env) else {
        eprintln!(
            "skipping {test_name}: {} not set (a model id the local {} serves)",
            engine.model_env, engine.engine_label
        );
        return Ok(());
    };
    let base_url =
        std::env::var(engine.base_url_env).unwrap_or_else(|_| engine.default_base_url.to_string());

    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;
    // A planted magic word the harness must READ via a tool to answer.
    const MAGIC: &str = "FLITTERMOUSE";
    std::fs::write(
        project.path().join("README.md"),
        format!("# demo\n\nThe single magic word in this project is {MAGIC}.\n"),
    )
    .context("seed the project README")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 2).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let pool_cap = find_cap(&caps, "pool_manage")?;

    register_local_backend(&mut d, &pool_cap, engine.kind, &base_url).await?;
    let pool_id = wait_for_pool(&mut d, &pool_cap, &model, Duration::from_secs(30)).await?;
    eprintln!(
        "{test_name}: {} pool {pool_id} for {model} discovered (unclassified)",
        engine.engine_label
    );

    // Both phase-11 harnesses are seeded defaults — the daemon seeds claude-code
    // + pi + opencode on first boot, so launch the seeded recipe by name.
    let recipe_id = launchable_recipe_id(&mut d, &recipe_cap, harness.name, expected_kind).await?;
    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        launched.kind == expected_kind,
        "kind should be {expected_kind}: {}",
        launched.kind
    );
    let sandbox_id = launched.sandbox_id.clone();

    // (1) The heredoc ran: write-config + npm-install the harness succeeded.
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "{} setup_command (write config + npm install) failed (exit {}): {}",
        harness.name,
        setup.exit_code,
        String::from_utf8_lossy(&setup.stderr)
    );
    eprintln!("{test_name}: in-guest setup (config write + install) OK");

    // (2) The config was written FROM the injected env — it carries the
    // translated in-guest pump address, never the `proxenos://broker` sentinel.
    let cfg_script = format!(
        "grep -q '127.0.0.1:52002' '{}' && ! grep -q 'proxenos://broker' '{}'",
        harness.config_guest_path, harness.config_guest_path
    );
    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(&cfg_script, 15_000),
        &launched.exec_capability_id,
    )
    .await?;
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "{}'s config at {} must contain the translated pump address (127.0.0.1:52002) \
         and NOT the broker sentinel (exit {}): {}",
        harness.name,
        harness.config_guest_path,
        report.exit_code,
        String::from_utf8_lossy(&report.stderr)
    );
    eprintln!("{test_name}: in-guest config written from $OPENAI_BASE_URL (pump address) ✓");

    // The OpenAI env trio carries the translated pump (/v1 base) + the alias.
    let env_script = "test \"$OPENAI_BASE_URL\" = \"http://127.0.0.1:52002/v1\" \
         && test \"$OPENAI_MODEL\" = \"proxenos/default\" \
         && test \"$OPENAI_API_KEY\" = \"proxenos-keyless-local\"";
    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(env_script, 15_000),
        &launched.exec_capability_id,
    )
    .await?;
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "in-guest OpenAI env assertion failed (exit {}): {}",
        report.exit_code,
        String::from_utf8_lossy(&report.stderr)
    );

    // The flagship: harness reads the magic word via a TOOL + replies through
    // the broker channel to the local pool.
    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(harness.tool_task_script, 300_000),
        &launched.exec_capability_id,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "{} brokered tool-task failed (exit {}): stderr: {stderr}; stdout: {stdout}",
        harness.name,
        report.exit_code
    );
    anyhow::ensure!(
        stdout.contains(MAGIC),
        "{} did not read + report the magic word {MAGIC} (the tool-call round-trip \
         failed); stdout: {stdout}; stderr: {stderr}",
        harness.name
    );
    eprintln!(
        "{test_name}: {} (brokered, local {}) read the magic word via a tool ✓",
        harness.name, engine.engine_label
    );

    // ---- egress containment: a cloud inference host is DENIED --------------
    // The recipe's `harness_egress_policy` allows npm + github only — NO
    // inference destination (brokered inference rides the per-sandbox channel,
    // not egress). Prove that containment end-to-end, not just by composition:
    // a CONNECT to a cloud endpoint (api.openai.com) through the in-guest egress
    // proxy must be refused at the policy gate. The proxy denies on the CONNECT
    // host:port BEFORE any DNS, so it is deterministic; the daemon-side
    // `network.connection_denied` audit (below) is the unambiguous proof, not the
    // in-guest tool's exit. (git inherits the platform-injected `https_proxy`.)
    let denied = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &git_clone_cmd(
            "https://api.openai.com/proxenos-egress-deny-probe",
            "/harness/egress-deny-probe",
        ),
        &launched.exec_capability_id,
    )
    .await?;
    eprintln!(
        "{test_name}: cloud egress probe (api.openai.com) exit={} (expected non-zero — denied)",
        denied.exit_code
    );

    sandbox_destroy(&mut d, &sandbox_id, &launched.lifecycle_capability_id).await?;

    // route.decided proves the inference went THROUGH the daemon to the pool.
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(chain.valid, "audit chain invalid");
    let entries = audit.query(AuditQuery::default()).await?;
    // The Any alias (proxenos/default) routes to the scorer's best of the
    // backend's pools — with a multi-model oMLX that need NOT be the specific
    // model we waited for, so assert a decided alias route to SOME local pool
    // (only oMLX is registered, so any selected pool is local), not a specific
    // pool id. `pool_id` above already proved the backend's pools are
    // discoverable; this proves the in-guest inference went THROUGH the daemon.
    let hit = entries
        .iter()
        .filter(|e| e.event_kind == "route.decided")
        .filter_map(|e| audit_proto::RouteDecidedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.requestor_context == format!("sandbox:{sandbox_id}"))
        .find(|p| {
            p.outcome == "decided"
                && p.resolution == "alias"
                && p.target == "proxenos/default"
                && !p.selected_pool_id.is_empty()
        })
        .ok_or_else(|| {
            anyhow!(
                "no sandbox-attributed route.decided resolved the proxenos/default alias to a \
                 local pool — the inference did not go through the brokered channel"
            )
        })?;
    eprintln!(
        "{test_name}: route.decided sandbox:{sandbox_id} → alias proxenos/default → local pool {} ✓",
        hit.selected_pool_id
    );

    // Egress containment, proven daemon-side: the cloud CONNECT was DENIED at the
    // policy gate — the recipe's policy carries no inference destination, so cloud
    // inference is structurally impossible (the per-sandbox channel is the path).
    let denied_reasons: Vec<String> = entries
        .iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();
    anyhow::ensure!(
        denied_reasons
            .iter()
            .any(|r| r == "destination_not_in_policy"),
        "the cloud egress probe (api.openai.com) must be DENIED at the policy gate — \
         egress containment: the recipe's policy has no inference destination; \
         reasons seen: {denied_reasons:?}"
    );
    eprintln!("{test_name}: cloud egress (api.openai.com) DENIED at the policy gate ✓");
    Ok(())
}

/// The v1.0/phase-11 **Pi** brokered in-sandbox flagship against a local oMLX.
/// Launches the daemon-SEEDED `pi` recipe; the setup heredoc writes
/// `~/.pi/agent/models.json` from `$OPENAI_BASE_URL` and installs Pi; `pi -p`
/// reads a planted magic word via a tool and replies through the broker.
pub async fn drive_live_pi_broker_flagship(expected_kind: &str, test_name: &str) -> Result<()> {
    drive_live_harness_broker_local_engine(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "oMLX",
            tests_env: "PROXENOS_LIVE_OMLX_TESTS",
            model_env: "PROXENOS_LIVE_OMLX_MODEL",
            base_url_env: "PROXENOS_LIVE_OMLX_BASE_URL",
            default_base_url: "http://127.0.0.1:8000/v1",
            kind: proxenos_pools::BackendKind::Mlx,
        },
        HarnessBrokerLive {
            name: "pi",
            config_guest_path: "/harness/.pi/agent/models.json",
            tool_task_script: "cd /workspace && pi --provider proxenos --model proxenos/default \
                 -p 'Read the file README.md in the current directory and reply with ONLY the \
                 single magic word it contains, nothing else.'",
        },
    )
    .await
}

/// The byzantion-arc vLLM patch item's OpenAI-flavor arm (`vllm/M3`): the
/// **Pi** brokered in-sandbox flagship against a local **vLLM** backend —
/// `/v1/chat/completions` against the same pool the Claude Code flagship
/// reaches over `/v1/messages` (the phase-9 dual-flavor pairing). Same gates
/// as [`drive_live_claude_code_broker_vllm`].
pub async fn drive_live_pi_broker_vllm(expected_kind: &str, test_name: &str) -> Result<()> {
    drive_live_harness_broker_local_engine(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "vLLM",
            tests_env: "PROXENOS_LIVE_VLLM_TESTS",
            model_env: "PROXENOS_LIVE_VLLM_MODEL",
            base_url_env: "PROXENOS_LIVE_VLLM_BASE_URL",
            default_base_url: "http://127.0.0.1:8000/v1",
            kind: proxenos_pools::BackendKind::Vllm,
        },
        HarnessBrokerLive {
            name: "pi",
            config_guest_path: "/harness/.pi/agent/models.json",
            tool_task_script: "cd /workspace && pi --provider proxenos --model proxenos/default \
                 -p 'Read the file README.md in the current directory and reply with ONLY the \
                 single magic word it contains, nothing else.'",
        },
    )
    .await
}

/// The v1.0/phase-11 **OpenCode** brokered in-sandbox flagship against a local
/// oMLX. Launches the daemon-SEEDED `opencode` recipe; the setup heredoc writes
/// `~/.config/opencode/opencode.json` from `$OPENAI_BASE_URL` and installs the
/// `opencode-ai` native binary; `opencode run` reads a planted magic word via a
/// tool and replies through the broker (the load-bearing AI-SDK tool-calling
/// gate, in-sandbox).
pub async fn drive_live_opencode_broker_flagship(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    drive_live_harness_broker_local_engine(
        expected_kind,
        test_name,
        LocalEngineLive {
            engine_label: "oMLX",
            tests_env: "PROXENOS_LIVE_OMLX_TESTS",
            model_env: "PROXENOS_LIVE_OMLX_MODEL",
            base_url_env: "PROXENOS_LIVE_OMLX_BASE_URL",
            default_base_url: "http://127.0.0.1:8000/v1",
            kind: proxenos_pools::BackendKind::Mlx,
        },
        HarnessBrokerLive {
            name: "opencode",
            config_guest_path: "/harness/.config/opencode/opencode.json",
            tool_task_script: "cd /workspace && opencode run --dangerously-skip-permissions \
                 -m proxenos/proxenos/default 'Read README.md in this directory and reply with \
                 ONLY the single magic word it contains, nothing else.'",
        },
    )
    .await
}

/// The hosted-bound brokered variant (v1.0/7.4, the PRD's "when a key is
/// present" arm): the same in-sandbox brokered path, but the alias opts
/// into hosted routing — enroll a real Anthropic key, register the hosted
/// backend (bind-time credential), let the probe discover its pools, set an
/// **`allow_hosted` alias** pinned to `claude-haiku-4-5` (aliases are the
/// only hosted-widening surface; the seeded class aliases never opt in),
/// register a broker variant whose `model_override` is that alias, and run
/// `claude -p` — harness → pump → channel → daemon → `api.anthropic.com`,
/// with the backend's bind-time key attached by the resolver (consumer
/// `endpoint_dispatch`) and the guest's keyless placeholder dead at
/// ingress. Asserted via `route.decided` (sandbox-attributed, alias
/// resolution, the hosted pool) like the local flagship.
///
/// Gated on `PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_ANTHROPIC_API_KEY`
/// (haiku-pinned; a fraction of a cent per run).
pub async fn drive_live_claude_code_broker_hosted(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let api_key = match live_anthropic_api_key() {
        Ok(k) => k,
        Err(reason) => {
            eprintln!("skipping {test_name}: {reason}");
            return Ok(());
        }
    };
    const HOSTED_MODEL: &str = "claude-haiku-4-5";
    // The alias NAME is harness-visible (it rides `$ANTHROPIC_MODEL`), and
    // Claude Code derives request feature flags from the model name —
    // live-found: an opaque alias name (`live/hosted-haiku`) made claude
    // send the `effort` parameter, which the strict hosted API 400s for
    // haiku. So the alias is named the bare family id (the realistic
    // operator pattern), targeting the dated catalog id — which also
    // exercises the documented alias ▸ exact-model shadowing order.
    const HOSTED_ALIAS: &str = "claude-haiku-4-5";

    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 2).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let pool_cap = find_cap(&caps, "pool_manage")?;
    let manage_cap = find_cap(&caps, "credential_manage")?;

    // ---- hosted substrate: key → backend (bind-time credential) → pools ----
    let credential_id = enroll_credential(&mut d, api_key.as_bytes(), &manage_cap).await?;
    {
        use proxenos_pools::{
            BackendConfig, BackendKind, BackendManagement, BatchBehavior, ConcurrencyProfile,
            NodeId, PagingPolicy, SovereigntyClass, TrustClassIsolation,
        };
        let cfg = BackendConfig {
            node: NodeId::local(),
            kind: BackendKind::Anthropic,
            paging_policy: PagingPolicy::Hosted,
            endpoint_url: "https://api.anthropic.com".to_string(),
            memory_ceiling_bytes: None,
            concurrency_budget: 4,
            concurrency_profile: ConcurrencyProfile::ConcurrentOk,
            batch_behavior: BatchBehavior::Neutral,
            sovereignty_default: SovereigntyClass::HostedTrusted,
            trust_class_isolation: TrustClassIsolation::Shared,
            backend_management: BackendManagement::External,
            credential: Some(proxenos_types::CredentialId(
                Uuid::parse_str(&credential_id).context("credential_id is a UUID")?,
            )),
            // Keep the probe's pool set tiny + deterministic.
            model_filter: vec![HOSTED_MODEL.to_string()],
        };
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::RegisterBackend(proto::RegisterBackendRequest {
                capability_id: pool_cap.clone(),
                config: Some(proxenos_pools::codec::backend_config_to_proto(&cfg)),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::RegisterBackend(r) => Some(r),
            _ => None,
        })?;
    }
    // The live catalog serves DATED ids (e.g. `claude-haiku-4-5-20251001`,
    // live-found at the first hosted run) — discover the concrete id behind
    // the pinned prefix and alias THAT, rather than pinning an id that
    // would drift with the catalog.
    let (pool_id, hosted_model_id) =
        wait_for_pool_with_prefix(&mut d, &pool_cap, HOSTED_MODEL, Duration::from_secs(45)).await?;

    // ---- the allow_hosted alias: the ONLY hosted-widening surface ----------
    {
        let id = d.req_id();
        let body = round_trip(
            &mut d.conn,
            id,
            proto::client_frame::Body::SetRouteAlias(proto::SetRouteAliasRequest {
                capability_id: pool_cap.clone(),
                alias: Some(proxenos_proto::routing::RouteAliasProto {
                    name: HOSTED_ALIAS.into(),
                    target_kind: "model".into(),
                    target_value: hosted_model_id.clone(),
                    policy: 0,
                    allow_hosted: true,
                }),
            }),
        )
        .await?;
        expect_ok(body, |b| match b {
            proto::server_frame::Body::SetRouteAlias(r) => Some(r),
            _ => None,
        })?;
    }
    eprintln!("{test_name}: hosted pool {pool_id} + allow_hosted alias {HOSTED_ALIAS} ready");

    // ---- a broker variant pinned to the hosted alias ------------------------
    let mut recipe = proxenos_recipes::claude_code_variant(
        "claude-code-broker-hosted",
        Some(proxenos_recipes::BROKER_BASE_URL),
        Some(HOSTED_ALIAS),
        None,
    )
    .context("build the brokered hosted variant")?;
    // On Linux a container-tier drive: pinned, since the builder requests the
    // VM floor (release-readiness T7f); the daemon above holds the opt-in.
    // Elsewhere the builder's VM floor stands.
    if cfg!(target_os = "linux") {
        recipe.kind_requested = proxenos_recipes::SandboxKindRequest::Native;
    }
    let recipe_id = recipe_register(
        &mut d,
        &recipe_cap,
        proxenos_recipes::codec::recipe_to_proto(&recipe),
    )
    .await?;

    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        launched.kind == expected_kind,
        "kind should be {expected_kind}: {}",
        launched.kind
    );
    let sandbox_id = launched.sandbox_id.clone();
    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "setup npm install failed (exit {}): {}",
        setup.exit_code,
        String::from_utf8_lossy(&setup.stderr)
    );

    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(
            "claude --debug -p 'Reply with exactly the single word: proxenos' \
             --output-format text 2>/harness/claude-stderr.txt; rc=$?; \
             cat /harness/claude-stderr.txt >&2; \
             tail -8 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" >&2 || true; \
             exit $rc",
            180_000,
        ),
        &launched.exec_capability_id,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&report.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "brokered hosted claude -p failed (exit {}): stderr: {stderr}; stdout: {stdout}",
        report.exit_code
    );
    anyhow::ensure!(
        !stdout.trim().is_empty(),
        "claude -p printed nothing; stderr: {stderr}"
    );
    eprintln!(
        "{test_name}: claude (brokered, hosted) replied: {}",
        stdout.trim()
    );

    sandbox_destroy(&mut d, &sandbox_id, &launched.lifecycle_capability_id).await?;

    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(chain.valid, "audit chain invalid");
    let entries = audit.query(AuditQuery::default()).await?;
    let hit = entries
        .iter()
        .filter(|e| e.event_kind == "route.decided")
        .filter_map(|e| audit_proto::RouteDecidedPayload::decode(&e.payload[..]).ok())
        .find(|p| {
            p.requestor_context == format!("sandbox:{sandbox_id}")
                && p.outcome == "decided"
                && p.selected_pool_id == pool_id
        })
        .ok_or_else(|| {
            anyhow!("no sandbox-attributed route.decided selected the hosted pool {pool_id}")
        })?;
    anyhow::ensure!(
        hit.target == HOSTED_ALIAS && hit.resolution == "alias",
        "the request should have routed via the allow_hosted alias: {hit:?}"
    );
    eprintln!(
        "{test_name}: route.decided sandbox:{sandbox_id} → alias {HOSTED_ALIAS} → hosted pool ✓"
    );
    Ok(())
}

// =============================================================================
// v1.0/8.1: PTY attach live drive (shared by attach_live_e2e{,_macos}.rs)
// =============================================================================

/// Open a SECOND daemon connection with its own session, returning
/// `(conn, next_request_id)`. An attach consumes its connection (the
/// tag-91 mode switch never returns to RPC mode), so the live drive
/// keeps `LiveDaemon::conn` for management ops and attaches on these.
pub async fn open_attach_session(socket_path: &Path) -> Result<(Connection, u64)> {
    let mut conn = Connection::connect(socket_path)
        .await
        .context("connect attach session")?;
    conn.send(&proto::ClientFrame {
        request_id: 1,
        body: Some(proto::client_frame::Body::OpenSession(
            proto::OpenSessionRequest {
                client_name: "pty-attach-live".into(),
                client_version: env!("CARGO_PKG_VERSION").into(),
                client_host: "test".into(),
            },
        )),
    })
    .await?;
    let resp: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("eof on attach-session OpenSession"))?;
    match resp.body {
        Some(proto::server_frame::Body::OpenSession(_)) => Ok((conn, 2)),
        other => Err(anyhow!("attach-session OpenSession: {other:?}")),
    }
}

/// `IssueCapability` over an attach-session connection (capabilities
/// are session-bound, so the attach session mints its own).
pub async fn issue_capability_on(
    conn: &mut Connection,
    rid: &mut u64,
    grant_payload: &[u8],
    label: &str,
) -> Result<String> {
    let id = *rid;
    *rid += 1;
    conn.send(&proto::ClientFrame {
        request_id: id,
        body: Some(proto::client_frame::Body::IssueCapability(
            proto::IssueCapabilityRequest {
                grant_payload: grant_payload.to_vec(),
                binding: "session".into(),
                expires_at: String::new(),
                label: label.into(),
            },
        )),
    })
    .await?;
    let resp: proto::ServerFrame = conn
        .recv()
        .await?
        .ok_or_else(|| anyhow!("eof on IssueCapability"))?;
    match resp.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => Ok(r.capability_id),
        other => Err(anyhow!("IssueCapability: {other:?}")),
    }
}

/// Send the tag-91 attach and retry through the control channel's
/// startup window: post-create, `not_found` means "channel not ready
/// yet", never "gone" (the recipe setup-exec precedent). Each refusal
/// deliberately leaves the connection in RPC mode — the retry itself
/// live-proves that property. Returns once the OK mode-switches the
/// connection.
pub async fn attach_until_ready(
    conn: &mut Connection,
    rid: &mut u64,
    sandbox_id: &str,
    exec_capability_id: &str,
    argv: &[&str],
    rows: u32,
    cols: u32,
) -> Result<()> {
    let request = proto::SandboxAttachRequest {
        sandbox_id: sandbox_id.into(),
        exec_capability_id: exec_capability_id.into(),
        argv: argv.iter().map(|s| s.to_string()).collect(),
        env: vec![],
        working_dir: String::new(),
        rows,
        cols,
        term: "xterm".into(),
    };
    attach_until_ready_with(conn, rid, &request).await
}

/// [`attach_until_ready`] for a caller that sets the whole request (an env,
/// a term): the shape `proxenos-test-client sandbox attach` sends.
pub async fn attach_until_ready_with(
    conn: &mut Connection,
    rid: &mut u64,
    request: &proto::SandboxAttachRequest,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let id = *rid;
        *rid += 1;
        conn.send(&proto::ClientFrame {
            request_id: id,
            body: Some(proto::client_frame::Body::SandboxAttach(request.clone())),
        })
        .await?;
        let resp: proto::ServerFrame = conn
            .recv()
            .await?
            .ok_or_else(|| anyhow!("eof on SandboxAttach"))?;
        match resp.body {
            Some(proto::server_frame::Body::SandboxAttach(_)) => return Ok(()),
            Some(proto::server_frame::Body::Error(e))
                if e.code == "not_found" && Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            other => return Err(anyhow!("SandboxAttach: {other:?}")),
        }
    }
}

/// Post-switch: write terminal input.
pub async fn attach_stdin(conn: &mut Connection, bytes: &[u8]) -> Result<()> {
    conn.send(&proto::AttachClientFrame {
        body: Some(proto::attach_client_frame::Body::StdinChunk(bytes.to_vec())),
    })
    .await
    .context("attach stdin")
}

/// Post-switch: propagate a resize.
pub async fn attach_resize(conn: &mut Connection, rows: u32, cols: u32) -> Result<()> {
    conn.send(&proto::AttachClientFrame {
        body: Some(proto::attach_client_frame::Body::Resize(
            proto::AttachResize { rows, cols },
        )),
    })
    .await
    .context("attach resize")
}

/// Accumulate PTY output until `needle` appears; an exit frame or the
/// deadline first is an error (the accumulated transcript rides the
/// message for diagnosis).
pub async fn attach_read_until(
    conn: &mut Connection,
    needle: &str,
    timeout: Duration,
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    let mut acc: Vec<u8> = Vec::new();
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| {
                anyhow!(
                    "timed out waiting for {needle:?}; transcript: {:?}",
                    String::from_utf8_lossy(&acc)
                )
            })?;
        let frame = tokio::time::timeout(remaining, conn.recv::<proto::AttachServerFrame>())
            .await
            .map_err(|_| {
                anyhow!(
                    "timed out waiting for {needle:?}; transcript: {:?}",
                    String::from_utf8_lossy(&acc)
                )
            })??
            .ok_or_else(|| anyhow!("connection closed waiting for {needle:?}"))?;
        match frame.body {
            Some(proto::attach_server_frame::Body::OutputChunk(chunk)) => {
                acc.extend_from_slice(&chunk);
                let text = String::from_utf8_lossy(&acc);
                if text.contains(needle) {
                    return Ok(text.into_owned());
                }
            }
            Some(proto::attach_server_frame::Body::Exit(e)) => {
                return Err(anyhow!(
                    "exit before {needle:?}: {e:?}; transcript: {:?}",
                    String::from_utf8_lossy(&acc)
                ));
            }
            None => {}
        }
    }
}

/// Drain output until the exit frame arrives; returns it.
pub async fn attach_read_exit(
    conn: &mut Connection,
    timeout: Duration,
) -> Result<proto::AttachExit> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| anyhow!("timed out waiting for the exit frame"))?;
        let frame = tokio::time::timeout(remaining, conn.recv::<proto::AttachServerFrame>())
            .await
            .map_err(|_| anyhow!("timed out waiting for the exit frame"))??
            .ok_or_else(|| anyhow!("connection closed before the exit frame"))?;
        if let Some(proto::attach_server_frame::Body::Exit(e)) = frame.body {
            return Ok(e);
        }
    }
}

/// What `proxenos-test-client sandbox attach --tmux=t` sends on a tier
/// whose server is named by `socket`, the two tmux arguments the client's
/// `tmux_socket_args` gives that tier (`-S <path>` or `-L <label>`; its
/// `attach_argv` and `attach_env`): `-u` and `LANG=C.UTF-8`, so tmux draws
/// UTF-8.
pub fn tmux_attach_request(
    sandbox_id: &str,
    exec_capability_id: &str,
    socket: [&str; 2],
) -> proto::SandboxAttachRequest {
    proto::SandboxAttachRequest {
        sandbox_id: sandbox_id.into(),
        exec_capability_id: exec_capability_id.into(),
        argv: vec![
            "tmux".into(),
            "-u".into(),
            socket[0].into(),
            socket[1].into(),
            "new-session".into(),
            "-A".into(),
            "-s".into(),
            "t".into(),
        ],
        env: vec!["LANG=C.UTF-8".into()],
        working_dir: String::new(),
        rows: 24,
        cols: 80,
        term: "xterm-256color".into(),
    }
}

/// The `sandbox attach --tmux` reattach drive, backend-neutral like
/// [`drive_live_pty_attach`]; each tier's file contributes its gate, the
/// kind it requests and expects, and the tier's two socket arguments.
///
/// Attach into a tmux session, set a variable in the pane's shell and print
/// a UTF-8 needle, DROP the connection (the entrypoint hangs the tmux client
/// up, exactly as closing a terminal does), attach again with the same
/// request, and read the variable back. Only the SAME shell in the SAME tmux
/// server has it: a hangup that took the server down would make
/// `new-session -A` start a fresh one, where the variable is unset. (A
/// background process is no marker: it can outlive a dead server.) The
/// rejoined session must have exactly one client: the first was hung up,
/// not left attached. Under `-L` the server's directory is tmux's own
/// `/tmp/tmux-<uid>/`, mode 0700 and owned by the caller (root). A guest
/// image without tmux, or a tier this host cannot create, skips with the
/// reason; on the Firecracker tier both go through
/// [`defer_firecracker_tier`].
pub async fn drive_live_tmux_reattach(
    kind_requested: sbx::SandboxKindRequestProto,
    expected_kind: &str,
    socket: [&str; 2],
    test_name: &str,
) -> Result<()> {
    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 86_400).await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 180_000;
    let spec = sbx::SandboxSpecProto {
        kind_requested: kind_requested as i32,
        limits: Some(limits),
        mounts: vec![daemon_socket_mount()],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: format!("live-e2e {test_name}"),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: "tmux-reattach".into(),
        policy: None,
    }
    .encode_to_vec();
    let sandbox_id = match sandbox_create(&mut d, &spec, &lifecycle_cap, "").await {
        Ok(c) => c.sandbox_id,
        Err(e) => {
            // Only a Firecracker `unavailable` (`sandbox_create`'s
            // "SandboxCreate error unavailable:") is a tier-less host, gated
            // by PROXENOS_REQUIRE_FIRECRACKER_TIER (the self-hosted guests).
            // Any other failure, on any tier, is gated as a fault.
            let why = format!("sandbox create failed: {e}");
            if expected_kind == "native_linux_vm"
                && e.to_string()
                    .starts_with("SandboxCreate error unavailable:")
            {
                defer_firecracker_tier(test_name, &why);
            } else {
                defer_live_sandbox(test_name, &why);
            }
            return Ok(());
        }
    };
    // Destroy on EVERY exit after the create, a failed assertion included: a
    // Firecracker VM can outlive a killed daemon, so an early `?` could orphan it.
    let outcome: Result<bool> = async {
        let summary = sandbox_get(&mut d, &sandbox_id).await?;
        anyhow::ensure!(
            summary.kind == expected_kind,
            "expected {expected_kind}, got {}",
            summary.kind
        );
        let socket_path = wait_for_discovery_file(
            &d.state_dir.path().join("socket-path"),
            Duration::from_secs(5),
        )
        .await?;
        let exec_grant = encode_grant(&CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        });
        tmux_reattach_steps(&socket_path, &sandbox_id, &exec_grant, socket).await
    }
    .await;
    let destroyed = sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await;
    let tmux_present = outcome?;
    destroyed?;
    if tmux_present {
        eprintln!(
            "{test_name}: PASS on {expected_kind} — the pane's shell outlived a dropped attach and \
             was rejoined; the dropped client was hung up; UTF-8 drawn"
        );
    } else if expected_kind == "native_linux_vm" {
        // The guest is this commit's (the embed hatch), and it ships tmux.
        defer_firecracker_tier(test_name, "the guest image has no tmux");
    } else {
        eprintln!(
            "skipping {test_name}: the guest image has no tmux (an image from before it \
             shipped? rebuild it, or unset the prebuilt-image env to rebuild)"
        );
    }
    Ok(())
}

/// The steps of [`drive_live_tmux_reattach`] once the sandbox exists.
/// `Ok(false)`: the guest has no tmux (a skip, not a failure).
async fn tmux_reattach_steps(
    socket_path: &Path,
    sandbox_id: &str,
    exec_grant: &[u8],
    socket: [&str; 2],
) -> Result<bool> {
    // 0. Is tmux in this guest image at all? An image from before it
    //    shipped skips here rather than failing below.
    let (mut p, mut prid) = open_attach_session(socket_path).await?;
    let pcap = issue_capability_on(&mut p, &mut prid, exec_grant, "tmux-probe").await?;
    attach_until_ready(
        &mut p,
        &mut prid,
        sandbox_id,
        &pcap,
        &[
            "sh",
            "-c",
            "command -v tmux >/dev/null && r=yes || r=no; echo \"probe:$r:end\"",
        ],
        24,
        80,
    )
    .await?;
    let probe = attach_read_until(&mut p, ":end", Duration::from_secs(30)).await?;
    drop(p);
    if !probe.contains("probe:yes:end") {
        return Ok(false);
    }

    // 1. First attach: start the session, set the marker in the pane's
    //    shell. The quotes split every needle, so the line discipline's
    //    echo of OUR input can never satisfy a read.
    let (mut a, mut arid) = open_attach_session(socket_path).await?;
    let acap = issue_capability_on(&mut a, &mut arid, exec_grant, "tmux-1").await?;
    let request = tmux_attach_request(sandbox_id, &acap, socket);
    attach_until_ready_with(&mut a, &mut arid, &request).await?;
    attach_stdin(&mut a, b"PM=alive$((40+2)); echo \"RE\"\"ADY1\"\n").await?;
    attach_read_until(&mut a, "READY1", Duration::from_secs(60)).await?;
    // tmux draws UTF-8 only for a client it knows is UTF-8 (`-u`,
    // `LANG=C.UTF-8`); otherwise each character becomes `_`. Printed from
    // octal escapes, so the echo of the command cannot match.
    attach_stdin(&mut a, b"printf 'U8:\\303\\251\\346\\274\\242:8U\\n'\n").await?;
    attach_read_until(&mut a, "U8:\u{e9}\u{6f22}:8U", Duration::from_secs(30)).await?;
    // Closing a terminal: the connection goes, the daemon hangs the guest
    // PTY up, and the tmux CLIENT dies of it.
    drop(a);

    // 2. Second attach, same request: `-A` joins the surviving session.
    let (mut b, mut brid) = open_attach_session(socket_path).await?;
    let bcap = issue_capability_on(&mut b, &mut brid, exec_grant, "tmux-2").await?;
    let request = tmux_attach_request(sandbox_id, &bcap, socket);
    attach_until_ready_with(&mut b, &mut brid, &request).await?;
    attach_stdin(&mut b, b"echo \"$PM\"\n").await?;
    attach_read_until(&mut b, "alive42", Duration::from_secs(60)).await?;
    // The first client is gone: hung up, not merely detached from view.
    // Polled, since the hangup races this attach.
    let [flag, name] = socket;
    let clients = format!(
        "for i in 1 2 3 4 5 6 7 8 9 10; do n=$(tmux {flag} {name} \
         list-clients | wc -l); [ \"$n\" -eq 1 ] && break; sleep 1; done; \
         echo \"CL\"\"IENTS=$n;\"\n"
    );
    attach_stdin(&mut b, clients.as_bytes()).await?;
    let count = attach_read_field(&mut b, "CLIENTS").await?;
    anyhow::ensure!(
        count == "1",
        "the first tmux client was not hung up (want exactly one client): {count:?}"
    );
    if flag == "-L" {
        // tmux's own socket directory: created by tmux, 0700, root's, and
        // the server's socket inside it.
        let dir = format!(
            "d=${{TMUX_TMPDIR:-/tmp}}/tmux-$(id -u); \
             echo \"SOCK\"\"DIR=$(stat -c %a:%u \"$d\"):$(test -S \"$d/{name}\" && echo sock);\"\n"
        );
        attach_stdin(&mut b, dir.as_bytes()).await?;
        let seen = attach_read_field(&mut b, "SOCKDIR").await?;
        anyhow::ensure!(
            seen == "700:0:sock",
            "want tmux's own 0700 root-owned socket directory holding {name}: {seen:?}"
        );
    }
    drop(b);
    Ok(true)
}

/// Read PTY output until `KEY=<value>;` has fully arrived and return
/// `<value>` (the last occurrence). Callers print `KEY` split by quotes
/// (`"KE""Y=..."`), so the line discipline's echo of the command can never
/// satisfy the read.
async fn attach_read_field(conn: &mut Connection, key: &str) -> Result<String> {
    let needle = format!("{key}=");
    let mut transcript = attach_read_until(conn, &needle, Duration::from_secs(60)).await?;
    while !transcript
        .rsplit(needle.as_str())
        .next()
        .is_some_and(|rest| rest.contains(';'))
    {
        transcript += &attach_read_until(conn, ";", Duration::from_secs(10)).await?;
    }
    let rest = transcript
        .rsplit(needle.as_str())
        .next()
        .unwrap_or_default();
    Ok(rest.split(';').next().unwrap_or_default().to_string())
}

/// What [`drive_live_pty_tty_hardening`] read in the guest.
struct TtyHardening {
    dev_tty: String,
    tmp_options: String,
    pts_options: String,
    /// `TIOCSTI`, `TIOCCONS`, `TIOCLINUX`: 0 or the errno.
    tty_ioctls: String,
}

/// The PTY hardening drive (#459's review fixes), backend-neutral like
/// [`drive_live_pty_attach`]. In an attached `/bin/sh`:
/// - `/dev/tty` opens read-write and answers a terminal ioctl, which is
///   what ssh, git and less do for a prompt;
/// - the guest's `/tmp` is `nosuid,nodev` and sized at half the sandbox's
///   memory (`minimal_limits`: 256 MiB, so 128 MiB);
/// - the devpts instance is `nosuid,noexec`, and on the container tier
///   capped (`max=`);
/// - where `tty_ioctls_denied` (the Firecracker in-guest seccomp filter),
///   `TIOCSTI`, `TIOCCONS` and `TIOCLINUX` return EPERM. Elsewhere their
///   outcome is printed, not asserted.
///
/// A tier this host cannot create skips with the reason (on the Firecracker
/// tier through [`defer_firecracker_tier`]).
pub async fn drive_live_pty_tty_hardening(
    kind_requested: sbx::SandboxKindRequestProto,
    expected_kind: &str,
    tty_ioctls_denied: bool,
    test_name: &str,
) -> Result<()> {
    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 86_400).await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 180_000;
    let spec = sbx::SandboxSpecProto {
        kind_requested: kind_requested as i32,
        limits: Some(limits),
        mounts: vec![daemon_socket_mount()],
        env: vec![],
        networking: sbx::NetworkingModeProto::NetworkingModeNone as i32,
        wasm_module_id: String::new(),
        wasi_features: None,
        label: format!("live-e2e {test_name}"),
        recipe_content_hash: String::new(),
        recipe_id: String::new(),
        name_hint: "tty-hardening".into(),
        policy: None,
    }
    .encode_to_vec();
    let sandbox_id = match sandbox_create(&mut d, &spec, &lifecycle_cap, "").await {
        Ok(c) => c.sandbox_id,
        Err(e) => {
            // Only a Firecracker `unavailable` (`sandbox_create`'s
            // "SandboxCreate error unavailable:") is a tier-less host, gated
            // by PROXENOS_REQUIRE_FIRECRACKER_TIER (the self-hosted guests).
            // Any other failure, on any tier, is gated as a fault.
            let why = format!("sandbox create failed: {e}");
            if expected_kind == "native_linux_vm"
                && e.to_string()
                    .starts_with("SandboxCreate error unavailable:")
            {
                defer_firecracker_tier(test_name, &why);
            } else {
                defer_live_sandbox(test_name, &why);
            }
            return Ok(());
        }
    };
    // Destroy on EVERY exit after the create, as the tmux drive does: a
    // Firecracker VM can outlive a killed daemon.
    let outcome: Result<TtyHardening> = async {
        let summary = sandbox_get(&mut d, &sandbox_id).await?;
        anyhow::ensure!(
            summary.kind == expected_kind,
            "expected {expected_kind}, got {}",
            summary.kind
        );
        let socket_path = wait_for_discovery_file(
            &d.state_dir.path().join("socket-path"),
            Duration::from_secs(5),
        )
        .await?;
        let exec_grant = encode_grant(&CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![summary.name.clone()],
        });
        tty_hardening_steps(&socket_path, &sandbox_id, &exec_grant).await
    }
    .await;
    let destroyed = sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await;
    let seen = outcome?;
    destroyed?;
    eprintln!(
        "{test_name}: /dev/tty {:?}; /tmp {:?}; /dev/pts {:?}; TIOCSTI,TIOCCONS,TIOCLINUX errno {:?}",
        seen.dev_tty, seen.tmp_options, seen.pts_options, seen.tty_ioctls
    );
    anyhow::ensure!(
        seen.dev_tty == "ok",
        "/dev/tty did not open read-write with a working terminal ioctl: {:?}",
        seen.dev_tty
    );
    let tmp: Vec<&str> = seen.tmp_options.split(',').collect();
    for want in ["nosuid", "nodev", "size=131072k"] {
        anyhow::ensure!(
            tmp.contains(&want),
            "/tmp lacks {want}: {:?}",
            seen.tmp_options
        );
    }
    let pts: Vec<&str> = seen.pts_options.split(',').collect();
    for want in ["nosuid", "noexec"] {
        anyhow::ensure!(
            pts.contains(&want),
            "/dev/pts lacks {want}: {:?}",
            seen.pts_options
        );
    }
    if expected_kind == "native_linux" {
        anyhow::ensure!(
            pts.iter().any(|o| o.starts_with("max=")),
            "the container devpts has no max=: {:?}",
            seen.pts_options
        );
    }
    if tty_ioctls_denied {
        anyhow::ensure!(
            seen.tty_ioctls == "1,1,1",
            "TIOCSTI, TIOCCONS and TIOCLINUX must each return EPERM (1): {:?}",
            seen.tty_ioctls
        );
    }
    eprintln!("{test_name}: PASS on {expected_kind}");
    Ok(())
}

/// The steps of [`drive_live_pty_tty_hardening`] once the sandbox exists.
async fn tty_hardening_steps(
    socket_path: &Path,
    sandbox_id: &str,
    exec_grant: &[u8],
) -> Result<TtyHardening> {
    let (mut a, mut arid) = open_attach_session(socket_path).await?;
    let cap = issue_capability_on(&mut a, &mut arid, exec_grant, "tty-hardening").await?;
    attach_until_ready(&mut a, &mut arid, sandbox_id, &cap, &["/bin/sh"], 24, 80).await?;
    // `stty -g` reads the terminal's settings through the /dev/tty
    // descriptor: an ioctl (TCGETS), which landlock ABI 5 gates. In a
    // subshell: a failed redirection on `exec` abandons the whole line.
    attach_stdin(
        &mut a,
        b"if (exec 3<>/dev/tty && stty -g <&3 >/dev/null); then r=ok; else r=fail; fi; \
          echo \"DEV\"\"TTY=$r;\"\n",
    )
    .await?;
    let dev_tty = attach_read_field(&mut a, "DEVTTY").await?;
    attach_stdin(
        &mut a,
        b"echo \"TMP\"\"OPTS=$(awk '$2==\"/tmp\"{print $4}' /proc/mounts);\"\n",
    )
    .await?;
    let tmp_options = attach_read_field(&mut a, "TMPOPTS").await?;
    attach_stdin(
        &mut a,
        b"echo \"PTS\"\"OPTS=$(awk '$2==\"/dev/pts\"{print $4}' /proc/mounts);\"\n",
    )
    .await?;
    let pts_options = attach_read_field(&mut a, "PTSOPTS").await?;
    // On the attach's own terminal (stdin): TIOCSTI injects a newline (an
    // empty command line if it lands), TIOCCONS, TIOCLINUX. Errno 0 means
    // the ioctl succeeded. perl is in every Debian image (perl-base).
    attach_stdin(
        &mut a,
        b"perl -e '@e = map { $c = \"\\n\"; ioctl(STDIN, $_, $c) ? 0 : $!+0 } \
          (0x5412, 0x541D, 0x541C); print \"IOC\", \"TLS=\", join(\",\", @e), \";\\n\"'\n",
    )
    .await?;
    let tty_ioctls = attach_read_field(&mut a, "IOCTLS").await?;
    attach_stdin(&mut a, b"exit 0\n").await?;
    let _ = attach_read_exit(&mut a, Duration::from_secs(30)).await;
    Ok(TtyHardening {
        dev_tty,
        tmp_options,
        pts_options,
        tty_ioctls,
    })
}

/// The 8.1 live drive (acceptance #1): a real interactive PTY session
/// against a real guest on whichever backend the wrapper names —
/// attach a shell, prove the echo round trip, the initial winsize, a
/// live resize, the 0x03 interrupt (the byte IS the interface; the
/// guest line discipline raises SIGINT), in-guest exit-code
/// propagation, and SIGHUP-on-client-disconnect; then the audit story
/// (exec_started{tty=true} ×2, the exit_code=7 and signal=1 outcomes,
/// chain verify).
pub async fn drive_live_pty_attach(expected_kind: &str, test_name: &str) -> Result<()> {
    // Opt-in: the live interactive-PTY attach needs a host whose rootless
    // in-container PTY substrate stands up (the devbox; not hosted CI). The
    // sandbox-create skip below only catches "no image / backend unavailable" —
    // on the hosted rootless runner the create succeeds but the PTY setup dies,
    // so this drive needs its own gate (mirrors `real_internet_skip_reason`).
    // A micro-VM has its PTYs from its own kernel: only its tier's gate applies.
    let micro_vm = expected_kind == "native_linux_vm";
    if !micro_vm && let Some(reason) = live_pty_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 86_400).await?;
    // (open_owner_lifecycle opens the session itself.)
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;

    // Long-ish sandbox wall clock: the interactive script runs well
    // under it, but a slow image boot must not eat the budget.
    let mut limits = minimal_limits();
    limits.wall_time_ms = 180_000;
    let kind_requested = if micro_vm {
        sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm
    } else {
        HOST_KIND
    };
    let created = create_live_of(
        &mut d,
        kind_requested,
        &lifecycle_cap,
        vec![daemon_socket_mount()],
        vec![],
        limits,
        "pty-attach",
        test_name,
    )
    .await;
    // Destroy on EVERY exit after the create, a failed assertion included: a
    // Firecracker VM can outlive a killed daemon.
    if created.is_err() {
        destroy_live_vms(&mut d).await;
    }
    let Some((sandbox_id, _exec_cap)) = created? else {
        return Ok(());
    };
    let outcome = drive_pty_script(&mut d, &sandbox_id, expected_kind, test_name).await;
    let destroyed = sandbox_destroy(&mut d, &sandbox_id, &lifecycle_cap).await;
    outcome?;
    destroyed?;
    check_pty_audit(d, expected_kind, test_name).await
}

/// Steps 1 to 6 of [`drive_live_pty_attach`].
async fn drive_pty_script(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    let summary = sandbox_get(d, sandbox_id).await?;
    anyhow::ensure!(
        summary.kind == expected_kind,
        "expected backend {expected_kind}, got {}",
        summary.kind
    );

    // The attach rides its own connection + session (the mode switch
    // consumes it); capabilities are session-bound, so it mints its
    // own SandboxExec for the sandbox's name.
    let socket_path = wait_for_discovery_file(
        &d.state_dir.path().join("socket-path"),
        Duration::from_secs(5),
    )
    .await?;
    let exec_grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name.clone()],
    };

    let (mut aconn, mut arid) = open_attach_session(&socket_path).await?;
    let acap =
        issue_capability_on(&mut aconn, &mut arid, &encode_grant(&exec_grant), "pty").await?;
    attach_until_ready(
        &mut aconn,
        &mut arid,
        sandbox_id,
        &acap,
        &["/bin/sh"],
        24,
        80,
    )
    .await?;
    eprintln!("{test_name}: attached /bin/sh; driving the interactive script");

    // 1. Echo round trip. The $(...) keeps the assertable marker out
    //    of the line-discipline's echo of our INPUT, so a match can
    //    only come from the shell's output.
    let marker = format!("pty-roundtrip-{}", Uuid::new_v4().simple());
    let (head, tail) = marker.split_at(8);
    attach_stdin(
        &mut aconn,
        format!("echo {head}$(echo {tail})\n").as_bytes(),
    )
    .await?;
    attach_read_until(&mut aconn, &marker, Duration::from_secs(30)).await?;

    // 2. The create-time winsize reached the PTY.
    attach_stdin(&mut aconn, b"stty size\n").await?;
    attach_read_until(&mut aconn, "24 80", Duration::from_secs(15)).await?;

    // 3. A live resize lands as TIOCSWINSZ in-guest.
    attach_resize(&mut aconn, 40, 100).await?;
    attach_stdin(&mut aconn, b"stty size\n").await?;
    attach_read_until(&mut aconn, "40 100", Duration::from_secs(15)).await?;

    // 4. Ctrl-C is byte 0x03: it interrupts the foreground sleep and
    //    the shell answers the next command — no signal plumbing.
    attach_stdin(&mut aconn, b"sleep 300\n").await?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    attach_stdin(&mut aconn, &[0x03]).await?;
    let marker2 = format!("after-int-{}", Uuid::new_v4().simple());
    let (h2, t2) = marker2.split_at(8);
    attach_stdin(&mut aconn, format!("echo {h2}$(echo {t2})\n").as_bytes()).await?;
    attach_read_until(&mut aconn, &marker2, Duration::from_secs(30)).await?;

    // 5. The in-guest exit code rides the final frame; the daemon
    //    closes the connection after it.
    attach_stdin(&mut aconn, b"exit 7\n").await?;
    let exit = attach_read_exit(&mut aconn, Duration::from_secs(30)).await?;
    anyhow::ensure!(
        (exit.exit_code, exit.signal) == (7, 0),
        "unexpected exit: {exit:?}"
    );
    let eof: Option<proto::AttachServerFrame> = aconn.recv().await?;
    anyhow::ensure!(eof.is_none(), "connection must close after the exit frame");
    drop(aconn);
    eprintln!("{test_name}: echo + winsize + resize + 0x03 + exit-code propagation OK");

    // 6. Client-disconnect: attach `sleep 60` directly, vanish, and
    //    let PtyClose -> master close -> SIGHUP kill it (the PTY-native
    //    hangup; reattach is deferred in v1.0).
    let (mut bconn, mut brid) = open_attach_session(&socket_path).await?;
    let bcap =
        issue_capability_on(&mut bconn, &mut brid, &encode_grant(&exec_grant), "pty-hup").await?;
    attach_until_ready(
        &mut bconn,
        &mut brid,
        sandbox_id,
        &bcap,
        &["sleep", "60"],
        24,
        80,
    )
    .await?;
    drop(bconn);
    tokio::time::sleep(Duration::from_secs(2)).await;
    Ok(())
}

/// Step 7 of [`drive_live_pty_attach`]: the audit story.
async fn check_pty_audit(mut d: LiveDaemon, expected_kind: &str, test_name: &str) -> Result<()> {
    let (_store, audit) = d.shutdown_and_open_audit().await?;
    let started = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.exec_started".into()),
            ..Default::default()
        })
        .await?;
    let tty_started = started
        .iter()
        .filter_map(|e| audit_proto::SandboxExecStartedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.tty)
        .count();
    anyhow::ensure!(
        tty_started == 2,
        "expected 2 tty exec_started entries, got {tty_started}"
    );
    let failed = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.exec_failed".into()),
            ..Default::default()
        })
        .await?;
    let details: Vec<String> = failed
        .iter()
        .filter_map(|e| audit_proto::SandboxExecFailedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.detail)
        .collect();
    anyhow::ensure!(
        details.iter().any(|x| x == "exit_code=7"),
        "missing the exit_code=7 outcome; got {details:?}"
    );
    anyhow::ensure!(
        details.iter().any(|x| x == "signal=1"),
        "missing the signal=1 (SIGHUP-on-disconnect) outcome; got {details:?}"
    );
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    eprintln!(
        "{test_name}: PASS — interactive PTY live on {expected_kind} \
         (echo, winsize, resize, 0x03, exit 7, SIGHUP-on-disconnect, audit + chain)"
    );
    Ok(())
}

// =============================================================================
// v1.0/0.10.5 Item 1 (future/0030) — the interactive-broker live drive
// =============================================================================

/// Read `network_connections` for `sandbox_id` (host, port, protocol, decision,
/// reason) — the egress proxy's record of exactly what the guest reached and the
/// allow/deny outcome. Diagnostic output for the interactive-broker drive.
async fn network_connection_targets(
    pool: &Pool<Sqlite>,
    sandbox_id: &str,
) -> Result<Vec<(String, i64, String, String, Option<String>)>> {
    let rows = sqlx::query(
        "SELECT destination_host, destination_port, protocol, decision, reason \
         FROM network_connections WHERE sandbox_id = ? ORDER BY started_at",
    )
    .bind(sandbox_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.get::<String, _>("destination_host"),
                r.get::<i64, _>("destination_port"),
                r.get::<String, _>("protocol"),
                r.get::<String, _>("decision"),
                r.get::<Option<String>, _>("reason"),
            )
        })
        .collect())
}

/// Drain attach output for `dur`, appending to `transcript`; returns `Some(exit)`
/// if the guest exec exited within the window.
async fn drain_attach(
    conn: &mut Connection,
    transcript: &mut Vec<u8>,
    dur: Duration,
) -> Option<(i32, i32)> {
    let deadline = Instant::now() + dur;
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(remaining, conn.recv::<proto::AttachServerFrame>()).await {
            Ok(Ok(Some(frame))) => match frame.body {
                Some(proto::attach_server_frame::Body::OutputChunk(chunk)) => {
                    transcript.extend_from_slice(&chunk)
                }
                Some(proto::attach_server_frame::Body::Exit(e)) => {
                    return Some((e.exit_code, e.signal));
                }
                _ => {}
            },
            Ok(Ok(None)) | Ok(Err(_)) | Err(_) => return None,
        }
    }
    None
}

/// Mask any `sk-ant-…` token in a string before printing (key-safety: claude can
/// echo a key suffix in an approve-key dialog). Keeps the `sk-ant-` prefix, drops
/// the rest of the token (alnum / `-` / `_`).
fn redact_sk_ant(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find("sk-ant") {
        out.push_str(&rest[..pos]);
        out.push_str("sk-ant-REDACTED");
        let after = &rest[pos + 6..];
        let end = after
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// The v1.0/0.10.5 Item 1 live VERIFICATION (`docs/future/0030`): interactive
/// `claude` (the TUI / terminal-pane path) brokered to a LOCAL pool via the
/// **interactive-broker** recipe ([`proxenos_recipes::claude_code_interactive_broker_variant`]
/// / `recipe register --interactive`).
///
/// This is the product realization of the diagnostics that overturned the PRD's
/// original "thread broker env into the attach" direction: the PTY exec already
/// inherits the broker env; the real blockers were interactive claude's
/// hardcoded `api.anthropic.com`/`platform.claude.com` startup preflight + its
/// `ANTHROPIC_API_KEY` auth gate, both of which ignore `ANTHROPIC_BASE_URL`. The
/// interactive-broker recipe satisfies both (the two preflight egress hosts + a
/// launch-issued `sk-ant-api` handle) WITHOUT touching the inference hop, which
/// still routes to a local pool.
///
/// The drive: register an LM Studio backend → enroll the real key → build the
/// interactive recipe with its handle → launch → assert the in-guest env carries
/// the BROKER pump address + the alias AND the real key (sha256 — proving the
/// credential handle injected on a brokered recipe, the Item-1 exception) →
/// seed claude's `~/.claude.json` (onboarding + the `customApiKeyResponses.approved`
/// gate, the last-20-char key identifier — never printed) → PTY-attach `claude`,
/// clear startup, submit a prompt → assert a sandbox-attributed `route.decided`
/// selected the LOCAL pool via the `proxenos/default` alias (the main inference
/// brokered locally; auxiliary "unresolved" calls to Anthropic are expected and
/// not asserted on).
///
/// Heavily gated (this drives a real interactive TUI and spends a fraction of a
/// cent validating the key): `PROXENOS_LIVE_INTERNET_TESTS` (npm setup +
/// preflight) + `PROXENOS_LIVE_PTY_TESTS` (the opt-in PTY drive) +
/// `PROXENOS_LIVE_ANTHROPIC_API_KEY` (a REAL `sk-ant-api` key — fake keys 401 at
/// claude's auth gate) + `PROXENOS_LIVE_LMSTUDIO_TESTS` +
/// `PROXENOS_LIVE_LMSTUDIO_MODEL`. Devbox-only by construction; never CI. Note
/// TUI automation is timing-fragile and claude-version-sensitive — when it fails,
/// the transcript tail + `network_connections` rows ride the error.
pub async fn drive_live_claude_code_interactive_broker(
    expected_kind: &str,
    test_name: &str,
) -> Result<()> {
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    if let Some(reason) = live_pty_skip_reason() {
        eprintln!("skipping {test_name}: {reason}");
        return Ok(());
    }
    let api_key = match live_anthropic_api_key() {
        Ok(k) => k,
        Err(reason) => {
            eprintln!("skipping {test_name}: {reason}");
            return Ok(());
        }
    };
    if std::env::var("PROXENOS_LIVE_LMSTUDIO_TESTS").is_err() {
        eprintln!("skipping {test_name}: PROXENOS_LIVE_LMSTUDIO_TESTS not set");
        return Ok(());
    }
    let Ok(model) = std::env::var("PROXENOS_LIVE_LMSTUDIO_MODEL") else {
        eprintln!("skipping {test_name}: PROXENOS_LIVE_LMSTUDIO_MODEL not set");
        return Ok(());
    };
    let base_url = std::env::var("PROXENOS_LIVE_LMSTUDIO_BASE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:1234/v1".to_string());
    let key_hash = sha256_hex(api_key.as_bytes());

    let project = TempDir::new().context("project tempdir")?;
    let work = TempDir::new().context("work tempdir")?;

    let mut d = LiveDaemon::spawn_for_kind(expected_kind, 2).await?;
    let open = open_session(&mut d).await?;
    anyhow::ensure!(open.bindings[0].role_id == "owner", "expected owner role");
    let caps = list_capabilities(&mut d, "session").await?;
    let recipe_cap = find_cap(&caps, "recipe_manage")?;
    let pool_cap = find_cap(&caps, "pool_manage")?;
    let manage_cap = find_cap(&caps, "credential_manage")?;

    // ---- the local inference substrate -------------------------------------
    register_local_backend(
        &mut d,
        &pool_cap,
        proxenos_pools::BackendKind::LmStudio,
        &base_url,
    )
    .await?;
    let pool_id = wait_for_pool(&mut d, &pool_cap, &model, Duration::from_secs(30)).await?;
    eprintln!("{test_name}: LM Studio pool {pool_id} for {model} discovered");

    // ---- the interactive-broker recipe (the Item-1 builder) ----------------
    let credential_id = enroll_credential(&mut d, api_key.as_bytes(), &manage_cap).await?;
    let cred_uuid = Uuid::parse_str(&credential_id).context("credential_id is a UUID")?;
    let mut recipe = proxenos_recipes::claude_code_interactive_broker_variant(
        "claude-code-interactive",
        None,
        proxenos_recipes::CredentialId(cred_uuid),
    )
    .context("build the interactive-broker variant")?;
    // A container-tier drive: pinned, since the builder now requests the VM
    // floor (release-readiness T7f); the daemon above holds the opt-in.
    recipe.kind_requested = proxenos_recipes::SandboxKindRequest::Native;
    let recipe_id = recipe_register(
        &mut d,
        &recipe_cap,
        proxenos_recipes::codec::recipe_to_proto(&recipe),
    )
    .await?;

    let Some(launched) = recipe_launch_or_skip(
        &mut d,
        &recipe_cap,
        &recipe_id,
        project.path(),
        work.path(),
        test_name,
    )
    .await?
    else {
        return Ok(());
    };
    anyhow::ensure!(
        launched.kind == expected_kind,
        "kind should be {expected_kind}: {}",
        launched.kind
    );
    let sandbox_id = launched.sandbox_id.clone();
    let summary = sandbox_get(&mut d, &sandbox_id).await?;

    let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
        .context("decode setup ExecutionReportProto")?;
    anyhow::ensure!(
        setup.has_exit_code && setup.exit_code == 0,
        "setup `npm install -g @anthropic-ai/claude-code` failed (exit {}): {}",
        setup.exit_code,
        String::from_utf8_lossy(&setup.stderr)
    );

    // ---- the Item-1 exception, asserted in-guest ---------------------------
    // The base var carries the BROKER pump (still brokered → local), the alias
    // is the model, AND the credential handle injected the REAL key (sha256
    // compare, never echoed) — a credential on a brokered recipe, the one
    // scoped exception to `claude_code_variant`'s broker-no-credential rule.
    let env_script = format!(
        "test \"$ANTHROPIC_BASE_URL\" = \"http://127.0.0.1:52002\" \
         && test \"$ANTHROPIC_MODEL\" = \"proxenos/default\" \
         && test \"$(printf %s \"$ANTHROPIC_API_KEY\" | sha256sum | cut -d' ' -f1)\" = \"{key_hash}\""
    );
    let report = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(&env_script, 15_000),
        &launched.exec_capability_id,
    )
    .await?;
    anyhow::ensure!(
        report.has_exit_code && report.exit_code == 0,
        "in-guest env assertion failed (exit {}): stderr: {}",
        report.exit_code,
        String::from_utf8_lossy(&report.stderr)
    );
    eprintln!(
        "{test_name}: in-guest env = broker pump + proxenos/default + the real key (sha256) ✓"
    );

    // ---- seed claude's config: onboarding + the API-key approval gate -------
    // Claude Code gates an env-supplied key behind `customApiKeyResponses.approved`
    // (the last-20-char key identifier); pre-seed it so the automated run clears
    // the "use this API key?" approval a human would otherwise click. The suffix
    // is key material → NEVER printed.
    let approved = if api_key.len() >= 20 {
        api_key[api_key.len() - 20..].to_string()
    } else {
        api_key.clone()
    };
    let cfg_json = format!(
        "{{\"hasCompletedOnboarding\":true,\"theme\":\"dark\",\"hasTrustDialogAccepted\":true,\
         \"bypassPermissionsModeAccepted\":true,\
         \"customApiKeyResponses\":{{\"approved\":[\"{approved}\"],\"rejected\":[]}},\
         \"projects\":{{}}}}"
    );
    let seed = sandbox_exec_when_ready(
        &mut d,
        &sandbox_id,
        &recipe_sh(
            &format!(
                "mkdir -p /harness && printf '%s' '{cfg_json}' > /harness/.claude.json && echo seeded"
            ),
            15_000,
        ),
        &launched.exec_capability_id,
    )
    .await?;
    anyhow::ensure!(
        seed.has_exit_code && seed.exit_code == 0,
        "seed of /harness/.claude.json failed (exit {}): {}",
        seed.exit_code,
        String::from_utf8_lossy(&seed.stderr)
    );

    // ---- PTY-attach interactive `claude` (the terminal-pane path) ----------
    let socket_path = wait_for_discovery_file(
        &d.state_dir.path().join("socket-path"),
        Duration::from_secs(5),
    )
    .await?;
    let exec_grant = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec![summary.name.clone()],
    };
    let (mut aconn, mut arid) = open_attach_session(&socket_path).await?;
    let acap = issue_capability_on(
        &mut aconn,
        &mut arid,
        &encode_grant(&exec_grant),
        "pty-interactive",
    )
    .await?;
    // No attach env overlay: the key is already on PID 1 (the credential handle),
    // and the PTY exec inherits it — the whole point of the recipe.
    attach_until_ready(
        &mut aconn,
        &mut arid,
        &sandbox_id,
        &acap,
        &["claude"],
        40,
        120,
    )
    .await?;
    eprintln!("{test_name}: attached interactive `claude`; letting startup settle (~15s)");

    let mut transcript: Vec<u8> = Vec::new();
    let exit_early = drain_attach(&mut aconn, &mut transcript, Duration::from_secs(15)).await;
    let after_startup = String::from_utf8_lossy(&transcript).into_owned();
    let preflight_failed = after_startup.contains("Unable to connect to Anthropic")
        || after_startup.contains("Failed to connect to api.anthropic.com");
    anyhow::ensure!(
        !preflight_failed && exit_early.is_none(),
        "interactive claude failed at startup (preflight_failed={preflight_failed}, exit={exit_early:?}) \
         — the preflight egress or the key approval did not clear"
    );

    // Dismiss any residual prompt, submit a one-word prompt, drive inference.
    for _ in 0..2 {
        attach_stdin(&mut aconn, b"\r").await?;
        let _ = drain_attach(&mut aconn, &mut transcript, Duration::from_secs(2)).await;
    }
    attach_stdin(&mut aconn, b"Reply with exactly the single word: proxenos").await?;
    let _ = drain_attach(&mut aconn, &mut transcript, Duration::from_secs(2)).await;
    attach_stdin(&mut aconn, b"\r").await?;
    let _ = drain_attach(&mut aconn, &mut transcript, Duration::from_secs(90)).await;
    // Byte-slice first (char-boundary-safe via lossy), then redact any key suffix.
    let tail_bytes = &transcript[transcript.len().saturating_sub(1600)..];
    let tail = redact_sk_ant(&String::from_utf8_lossy(tail_bytes));
    eprintln!(
        "{test_name}: ---- transcript tail (last 1600 bytes, redacted) ----\n{tail}\n---- end ----"
    );
    attach_stdin(&mut aconn, &[0x03]).await.ok();
    drop(aconn);

    sandbox_destroy(&mut d, &sandbox_id, &launched.lifecycle_capability_id).await?;

    // ---- audit: the main inference provably brokered to the LOCAL pool ------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    let targets = network_connection_targets(store.pool(), &sandbox_id).await?;
    eprintln!(
        "{test_name}: ---- network_connections ({} rows) ----",
        targets.len()
    );
    for (host, port, proto_s, decision, reason) in &targets {
        eprintln!("  {decision:>7}  {host}:{port} ({proto_s})  reason={reason:?}");
    }
    let chain = audit.verify_chain(false).await.context("verify chain")?;
    anyhow::ensure!(
        chain.valid,
        "audit chain invalid at {:?}",
        chain.first_invalid_sequence
    );
    let decided: Vec<audit_proto::RouteDecidedPayload> = audit
        .query(AuditQuery::default())
        .await?
        .iter()
        .filter(|e| e.event_kind == "route.decided")
        .filter_map(|e| audit_proto::RouteDecidedPayload::decode(&e.payload[..]).ok())
        .filter(|p| p.requestor_context == format!("sandbox:{sandbox_id}"))
        .collect();
    let hit = decided
        .iter()
        .find(|p| p.outcome == "decided" && p.selected_pool_id == pool_id)
        .ok_or_else(|| {
            anyhow!(
                "no sandbox-attributed route.decided selected the local pool {pool_id} — \
                 interactive claude did not broker its main inference to local; got: {decided:?}"
            )
        })?;
    anyhow::ensure!(
        hit.target == "proxenos/default" && hit.resolution == "alias",
        "the request should have routed via the seeded Any alias: {hit:?}"
    );
    eprintln!(
        "{test_name}: PASS — interactive claude on {expected_kind} brokered main inference \
         to local pool {pool_id} via proxenos/default ✓"
    );
    Ok(())
}

/// owed/release-readiness/t13/03 end to end: the shipped CLI runs a sync
/// `sandbox exec` of `sleep 120` (no per-exec wall time) in `sandbox_id`
/// and is KILLED mid-exec. Asserts the CLI's session closes
/// `client_disconnect` well before the command's own end (within 15 s of
/// the kill: two 5 s stop graces plus slack), and that the trail is
/// `sandbox.exec_failed{client_disconnected}`, then `capability.revoked`,
/// then that `session.closed`. Prints `{tier}-E2E-DEAD-CLI: ...`.
pub async fn assert_killed_cli_closes_its_session(
    d: &mut LiveDaemon,
    sandbox_id: &str,
    tier: &str,
) -> Result<()> {
    let cli = locate_test_client_bin()
        .context("proxenos-test-client is not built beside proxd (build the workspace)")?;
    // Each CLI invocation is its own session, so the exec grant must be
    // user-bound to reach it (the CLI's own `--exec-cap` contract).
    let id = d.req_id();
    let body = round_trip(
        &mut d.conn,
        id,
        proto::client_frame::Body::IssueCapability(proto::IssueCapabilityRequest {
            grant_payload: encode_grant(&CapabilityGrant::SandboxExec {
                sandbox_patterns: vec!["*".into()],
            }),
            binding: "user".into(),
            expires_at: String::new(),
            label: "t13-03-e2e".into(),
        }),
    )
    .await?;
    let exec_cap = expect_ok(body, |b| match b {
        proto::server_frame::Body::IssueCapability(r) => Some(r.capability_id),
        _ => None,
    })?;
    let pool = open_side_pool(d.state_dir.path()).await?;
    let count = |kind: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM audit_entries WHERE event_kind = ?")
                .bind(kind)
                .fetch_one(&pool)
                .await
        }
    };
    let started_before = count("sandbox.exec_started").await?;
    // The sessions open before the CLI connects (the harness's own): the
    // CLI's is the one open session not among them.
    let open_before: Vec<String> =
        sqlx::query_scalar("SELECT id FROM sessions WHERE closed_at IS NULL")
            .fetch_all(&pool)
            .await?;

    let mut child = Command::new(&cli)
        .arg("--state-dir")
        .arg(d.state_dir.path())
        .args([
            "sandbox",
            "exec",
            sandbox_id,
            "--exec-cap",
            &exec_cap,
            "--arg=sh",
            "--arg=-c",
            "--arg=sleep 120",
            "--wall-time-ms",
            "0",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("spawn proxenos-test-client")?;
    let deadline = Instant::now() + Duration::from_secs(60);
    while count("sandbox.exec_started").await? == started_before {
        if let Some(status) = child.try_wait()? {
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                use tokio::io::AsyncReadExt as _;
                let _ = pipe.read_to_string(&mut stderr).await;
            }
            anyhow::bail!("{tier}: the CLI exited before its exec started ({status}): {stderr}");
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "{tier}: the CLI's exec never started"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let cli_sessions: Vec<String> =
        sqlx::query_scalar::<_, String>("SELECT id FROM sessions WHERE closed_at IS NULL")
            .fetch_all(&pool)
            .await?
            .into_iter()
            .filter(|id| !open_before.contains(id))
            .collect();
    let [cli_session] = cli_sessions.as_slice() else {
        anyhow::bail!("{tier}: expected exactly one new open session, got {cli_sessions:?}");
    };
    let cli_session = cli_session.clone();
    child.kill().await.context("kill the CLI")?;
    let killed_at = Instant::now();
    let (close_reason, took) = loop {
        let row: (Option<String>, Option<String>) =
            sqlx::query_as("SELECT closed_at, close_reason FROM sessions WHERE id = ?")
                .bind(&cli_session)
                .fetch_one(&pool)
                .await?;
        if row.0.is_some() {
            break (row.1, killed_at.elapsed());
        }
        anyhow::ensure!(
            killed_at.elapsed() < Duration::from_secs(60),
            "{tier}: the killed CLI's session is still open 60 s later"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    eprintln!("{tier}-E2E-DEAD-CLI: kill -> session.closed in {took:?} (exec: sleep 120, no wall)");
    anyhow::ensure!(
        close_reason.as_deref() == Some("client_disconnect"),
        "{tier}: close reason {close_reason:?}"
    );
    anyhow::ensure!(
        took < Duration::from_secs(15),
        "{tier}: the session closed {took:?} after the kill, not well before the command's end"
    );

    // The trail after the kill, in order. The daemon commits `closed_at` first
    // and appends `session.closed` after it, so the row can still be missing.
    let row_deadline = Instant::now() + Duration::from_secs(15);
    let rows = loop {
        let rows: Vec<(i64, String, Vec<u8>, Option<String>)> = sqlx::query_as(
            "SELECT sequence, event_kind, payload, actor_session FROM audit_entries \
             WHERE event_kind IN ('sandbox.exec_failed', 'capability.revoked', 'session.closed') \
             ORDER BY sequence",
        )
        .fetch_all(&pool)
        .await?;
        let closed = rows
            .iter()
            .any(|(_, k, _, actor)| k == "session.closed" && actor.as_ref() == Some(&cli_session));
        if closed || Instant::now() >= row_deadline {
            break rows;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let failed = rows
        .iter()
        .filter(|(_, k, _, _)| k == "sandbox.exec_failed")
        .map(|(seq, _, p, _)| {
            (
                *seq,
                audit_proto::SandboxExecFailedPayload::decode(p.as_slice()),
            )
        })
        .filter_map(|(seq, p)| p.ok().map(|p| (seq, p)))
        .find(|(_, p)| p.reason == "client_disconnected")
        .with_context(|| format!("{tier}: no exec_failed{{client_disconnected}} row"))?;
    let closed_seq = rows
        .iter()
        .find(|(_, k, _, actor)| {
            k == "session.closed" && actor.as_deref() == Some(cli_session.as_str())
        })
        .map(|(seq, _, _, _)| *seq)
        .with_context(|| format!("{tier}: no session.closed row for the CLI's session"))?;
    let revoked_between = rows
        .iter()
        .filter(|(seq, k, _, _)| k == "capability.revoked" && *seq > failed.0 && *seq < closed_seq)
        .count();
    anyhow::ensure!(
        failed.0 < closed_seq && revoked_between > 0,
        "{tier}: expected exec_failed (#{}) < capability.revoked x N ({revoked_between}) < \
         session.closed (#{closed_seq})",
        failed.0
    );
    Ok(())
}
