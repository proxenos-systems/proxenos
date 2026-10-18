// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Embedded base-image rootfs: hash + unpack at daemon startup.
//!
//! The Linux daemon embeds `proxenos-base-image.tar.zst` (built by
//! `assets/base-image/build.sh` and the `build.rs` of this crate)
//! and unpacks it to `${state_dir}/base-image/` on first run, or
//! re-unpacks whenever the on-disk `.hash` sentinel diverges from
//! the embedded archive's SHA-256.
//!
//! The unpacked tree is bind-mounted read-only into every native
//! sandbox the daemon spawns (PRD § "Native sandbox backend (Linux
//! / WSL)"), so it lives once and serves all sandboxes.
//!
//! On non-Linux targets, [`BASE_IMAGE_TARBALL`] is empty and
//! [`unpack_if_needed`] is a no-op that returns
//! `UnpackOutcome::NotApplicable`. The macOS daemon uses Apple
//! Virtualization Framework (4.5) with a separate guest image.
//!
//! Permissions discipline:
//! - `${state_dir}/base-image/` directory: `0o700` (matches the
//!   state-dir convention from `proxenos-store`).
//! - Directories inside the rootfs: `0o755` (kernel + bind-mount
//!   discoverable by sandbox processes).
//! - Files: `0o644`, except the entrypoint binary which keeps its
//!   `0o755` from the tar.
//! - `.hash`: `0o600` (only the daemon needs to read it).

use crate::error::SandboxError;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The raw `.tar.zst` bytes embedded into the daemon binary.
///
/// On Linux: produced by `build.rs` via the OCI build pipeline.
/// On other platforms: an empty placeholder; [`unpack_if_needed`]
/// short-circuits before touching the byte slice.
#[cfg(target_os = "linux")]
pub const BASE_IMAGE_TARBALL: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/proxenos-base-image.tar.zst"));

/// Empty placeholder for non-Linux targets. The Linux daemon's
/// `unpack_if_needed` is the only consumer, and it's gated on
/// `target_os = "linux"` already; this keeps the const visible to
/// docs without requiring the rootfs build on every platform.
#[cfg(not(target_os = "linux"))]
pub const BASE_IMAGE_TARBALL: &[u8] = &[];

/// What [`unpack_if_needed`] did this call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnpackOutcome {
    /// No-op: on-disk `.hash` matches the embedded archive's hash.
    AlreadyCurrent,
    /// Wiped and re-unpacked. The embedded archive's hex-encoded
    /// SHA-256 is returned for log attribution.
    Unpacked {
        /// Hex-encoded SHA-256 of the embedded archive bytes.
        hash: String,
    },
    /// This platform does not consume a base image (non-Linux).
    /// The daemon's calling code should silently skip the unpack
    /// step; the macOS AVF backend in 4.5 handles its own image.
    NotApplicable,
}

/// Compute the SHA-256 of the embedded archive. Cheap (one
/// hash-pass per startup), so we don't memoize.
pub fn embedded_hash() -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(BASE_IMAGE_TARBALL);
    let mut out = [0u8; 32];
    out.copy_from_slice(&h.finalize());
    out
}

#[cfg(target_os = "linux")]
use proxenos_types::hex;

/// Read the on-disk `.hash` sentinel, if present. Returns `None`
/// for "file missing or unreadable"; the caller treats that the
/// same as a hash mismatch (force unpack).
#[cfg(target_os = "linux")]
fn read_disk_hash(state_dir: &Path) -> Option<String> {
    let path = state_dir.join("base-image").join(".hash");
    let raw = std::fs::read_to_string(&path).ok()?;
    Some(raw.trim().to_string())
}

/// Unpack the embedded rootfs to `${state_dir}/base-image/` if the
/// embedded archive's hash differs from the on-disk `.hash`. Idempotent
/// across calls; safe to call on every daemon startup.
///
/// On non-Linux platforms returns [`UnpackOutcome::NotApplicable`]
/// without touching the filesystem.
#[cfg(not(target_os = "linux"))]
pub fn unpack_if_needed(_state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    Ok(UnpackOutcome::NotApplicable)
}

/// Unpack the embedded rootfs to `${state_dir}/base-image/` if the
/// embedded archive's hash differs from the on-disk `.hash`.
#[cfg(target_os = "linux")]
pub fn unpack_if_needed(state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    if BASE_IMAGE_TARBALL.is_empty() {
        // Defensive: the build.rs placeholder would only end up here
        // on a misconfigured Linux build. Log and bail rather than
        // produce an empty rootfs.
        return Err(SandboxError::Backend(
            "embedded base-image archive is empty -- build.rs may have skipped \
             the rootfs build (check podman/docker availability)"
                .into(),
        ));
    }

    let want = hex(&embedded_hash());
    if let Some(current) = read_disk_hash(state_dir)
        && current == want
    {
        return Ok(UnpackOutcome::AlreadyCurrent);
    }

    let dir = state_dir.join("base-image");
    // Wipe-and-recreate semantics: we never partially merge a new
    // rootfs over an old one. Old files stale, new files appear,
    // and the bind-mount inside containers always sees a coherent
    // tree. A missing tree is simply created; any error inside the
    // repair walk or the wipe is fatal.
    if dir.exists() {
        // Before the read-only rootfs mount (future/0277) a sandbox could
        // chmod the shared image, and a directory it left without owner
        // access makes `remove_dir_all` fail with EACCES, which stops proxd
        // starting. This is the daemon's own state, so restore owner access
        // first (owed/release-readiness/t7/02).
        restore_owner_dir_access(&dir)?;
        std::fs::remove_dir_all(&dir)
            .map_err(|e| SandboxError::Backend(format!("wipe {}: {e}", dir.display())))?;
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| SandboxError::Backend(format!("create {}: {e}", dir.display())))?;
    set_mode(&dir, 0o700)?;

    // Stream-decode through zstd then tar; the decoder does not
    // need the whole archive in memory.
    let zstd_decoder = zstd::Decoder::new(BASE_IMAGE_TARBALL)
        .map_err(|e| SandboxError::Backend(format!("zstd decoder init: {e}")))?;
    let mut archive = tar::Archive::new(zstd_decoder);
    archive.set_preserve_permissions(true);
    archive.set_preserve_mtime(true);
    archive
        .unpack(&dir)
        .map_err(|e| SandboxError::Backend(format!("tar unpack into {}: {e}", dir.display())))?;

    // Normalize permissions on the tree (defense-in-depth: even with
    // preserve_permissions=true, a tar from the OCI export might carry
    // permissions we don't want for tenant-readable mounts).
    enforce_perms(&dir)?;

    let hash_path = dir.join(".hash");
    std::fs::write(&hash_path, &want)
        .map_err(|e| SandboxError::Backend(format!("write {}: {e}", hash_path.display())))?;
    set_mode(&hash_path, 0o600)?;

    Ok(UnpackOutcome::Unpacked { hash: want })
}

/// Walk the unpacked tree and apply `0o755` to directories and
/// `0o644` to non-executable files. Files with the executable bit
/// set anywhere in the user/group/other class keep `0o755` (so the
/// statically-linked entrypoint binary stays runnable).
#[cfg(target_os = "linux")]
fn enforce_perms(root: &Path) -> Result<(), SandboxError> {
    use std::os::unix::fs::PermissionsExt;
    fn walk(dir: &Path) -> Result<(), SandboxError> {
        for entry in std::fs::read_dir(dir)
            .map_err(|e| SandboxError::Backend(format!("readdir {}: {e}", dir.display())))?
        {
            let entry = entry.map_err(|e| SandboxError::Backend(format!("readdir entry: {e}")))?;
            let path = entry.path();
            let metadata = entry
                .metadata()
                .map_err(|e| SandboxError::Backend(format!("stat {}: {e}", path.display())))?;
            // Symlinks have meaningless mode bits — the kernel uses
            // the target's perms — and chmod on a symlink modifies
            // the target on Linux, which we don't want. Skip them.
            let file_type = metadata.file_type();
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                set_mode(&path, 0o755)?;
                walk(&path)?;
            } else {
                let mode = metadata.permissions().mode();
                let target = if mode & 0o111 != 0 { 0o755 } else { 0o644 };
                set_mode(&path, target)?;
            }
        }
        Ok(())
    }
    walk(root)
}

/// Give `root` and every directory beneath it owner `rwx`, so the wipe can
/// read and unlink. A directory's mode is restored before it is read, so a
/// `000` directory can be descended.
///
/// Never follows a symlink: the image's symlinks are absolute and would
/// resolve to host paths. `set_mode` follows, so it is only ever handed a
/// path `lstat` just saw as a directory. No sandbox can swap one for a
/// symlink in between, killed or not: a pre-T7e rootless entrypoint refused to
/// run with Landlock `NotEnforced` on its writable rootfs, and Landlock's
/// read-only rule on `/` denies making links and removing entries there; from
/// T7e the rootless rootfs is a read-only mount. Root mode is unsupported.
#[cfg(target_os = "linux")]
fn restore_owner_dir_access(root: &Path) -> Result<(), SandboxError> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = std::fs::symlink_metadata(root)
        .map_err(|e| SandboxError::Backend(format!("lstat {}: {e}", root.display())))?;
    if !metadata.file_type().is_dir() {
        return Ok(());
    }
    let mode = metadata.permissions().mode() & 0o7777;
    if mode & 0o700 != 0o700 {
        set_mode(root, mode | 0o700)?;
    }
    for entry in std::fs::read_dir(root)
        .map_err(|e| SandboxError::Backend(format!("readdir {}: {e}", root.display())))?
    {
        let entry = entry.map_err(|e| SandboxError::Backend(format!("readdir entry: {e}")))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| SandboxError::Backend(format!("lstat {}: {e}", path.display())))?;
        if file_type.is_dir() {
            restore_owner_dir_access(&path)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn set_mode(path: &Path, mode: u32) -> Result<(), SandboxError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| SandboxError::Backend(format!("chmod {} -> {mode:o}: {e}", path.display())))
}

/// Path the daemon hands to youki / OCI runtime as the `rootfs`
/// directory at sandbox-create time. Stable across milestones.
pub fn rootfs_path(state_dir: &Path) -> PathBuf {
    state_dir.join("base-image")
}
