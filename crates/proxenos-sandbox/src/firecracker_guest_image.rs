// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Embedded Firecracker micro-VM guest image: hash + unpack at daemon
//! startup (byzantion/8.2, ADR 0023 decision 3).
//!
//! The Linux daemon embeds `proxenos-firecracker-guest.tar.zst` (built by
//! `assets/firecracker-guest/build.sh` — CI's `guest-image-firecracker` job
//! for the bundles, or by hand on Odin — and supplied to the crate's
//! `build.rs` via the `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` hatch — the
//! kernel compile does not run at cargo time) and unpacks it to
//! `${state_dir}/firecracker-guest/` on first run, or re-unpacks whenever the
//! on-disk `.hash` sentinel diverges from the embedded archive's SHA-256. This
//! is the structural twin of [`crate::macos_guest_image`], swapping AVF's
//! three-file (kernel/initrd/rootdisk) layout for Firecracker's two-file pair
//! (kernel + rootdisk, NO initrd — Firecracker loads the kernel and the
//! rootdisk as two separate files):
//!
//! - `vmlinux` — the uncompressed ELF Linux kernel the Firecracker backend
//!   PUTs to `/boot-source` (`kernel_image_path`); built with the virtio +
//!   in-guest-MAC config delta (see `assets/firecracker-guest/build-kernel.sh`).
//! - `rootdisk.ext4` — the read-only ext4 rootdisk PUT to `/drives/rootfs`
//!   (`is_read_only = true`); a Debian-trixie userland whose `init=` trampoline
//!   is `/sbin/proxenos-init` → the x86_64-musl `proxenos-agent-entrypoint`.
//!   `EROFS`-enforced at the mount layer; writable guest space is tmpfs.
//!
//! After [`unpack_if_needed`] returns, [`guest_image_paths`] hands back
//! deterministic paths the Firecracker backend wires into
//! `FirecrackerBackend` (the daemon reads them and passes `guest_kernel` /
//! `guest_rootdisk`).
//!
//! On non-Linux targets, [`FIRECRACKER_GUEST_IMAGE_TARBALL`] is empty and
//! [`unpack_if_needed`] returns [`UnpackOutcome::NotApplicable`] without
//! touching the filesystem (the daemon then leaves the micro-VM tier absent,
//! exactly as the macOS/Windows empty-image paths do for their backends).
//!
//! Permissions discipline mirrors [`crate::macos_guest_image`]:
//!
//! - `${state_dir}/firecracker-guest/` directory: `0o700`.
//! - Files inside: `0o644` (the kernel + rootdisk are read-only inputs the
//!   daemon hands to the external `firecracker` process, which runs as the
//!   same rootless user — ADR 0008; no privileged VM-worker account exists,
//!   unlike the Windows `icacls` grant).
//! - `.hash`: `0o600`.

use crate::error::SandboxError;
use crate::unpack::UnpackOutcome;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The raw `.tar.zst` bytes embedded into the daemon binary.
///
/// On Linux: produced by `build.rs` via the
/// `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` hatch (the out-of-band
/// `build.sh` run, since the guest kernel cannot be built at cargo time). On
/// other platforms: an empty placeholder; [`unpack_if_needed`] short-circuits
/// before touching the byte slice.
#[cfg(target_os = "linux")]
pub const FIRECRACKER_GUEST_IMAGE_TARBALL: &[u8] = include_bytes!(concat!(
    env!("OUT_DIR"),
    "/proxenos-firecracker-guest.tar.zst"
));

/// Empty placeholder for non-Linux targets. Keeps the const visible to docs
/// without requiring the image build on every platform.
#[cfg(not(target_os = "linux"))]
pub const FIRECRACKER_GUEST_IMAGE_TARBALL: &[u8] = &[];

/// The archive filenames the pair unpacks to (also the on-disk names under
/// `${state_dir}/firecracker-guest/`). Shared by the unpack layout check and
/// [`guest_image_paths`] so the two can't drift.
const KERNEL_NAME: &str = "vmlinux";
const ROOTDISK_NAME: &str = "rootdisk.ext4";

/// Deterministic paths to the two files the Firecracker backend wires into a
/// VM at create time. Returned by [`guest_image_paths`]; stable for the
/// lifetime of a state-dir.
#[derive(Debug, Clone)]
pub struct FirecrackerGuestPaths {
    /// The ELF kernel (`vmlinux`), PUT to `/boot-source`.
    pub kernel: PathBuf,
    /// The read-only ext4 rootdisk (`rootdisk.ext4`), PUT to `/drives/rootfs`.
    pub rootdisk: PathBuf,
}

/// Compute the SHA-256 of the embedded archive. Cheap (one hash-pass per
/// startup), so we don't memoize.
pub fn embedded_hash() -> [u8; 32] {
    hash_of(FIRECRACKER_GUEST_IMAGE_TARBALL)
}

fn hash_of(archive: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(archive);
    let mut out = [0u8; 32];
    out.copy_from_slice(&h.finalize());
    out
}

/// Read the on-disk `.hash` sentinel, if present. Returns `None` for "file
/// missing or unreadable"; the caller treats that the same as a hash mismatch
/// (force unpack).
fn read_disk_hash(state_dir: &Path) -> Option<String> {
    let path = state_dir.join("firecracker-guest").join(".hash");
    let raw = std::fs::read_to_string(&path).ok()?;
    Some(raw.trim().to_string())
}

/// Unpack the embedded guest image to `${state_dir}/firecracker-guest/` if the
/// embedded archive's hash differs from the on-disk `.hash`. Idempotent across
/// calls; safe to call on every daemon startup.
///
/// On non-Linux platforms returns [`UnpackOutcome::NotApplicable`] without
/// touching the filesystem (the embedded const is empty there).
pub fn unpack_if_needed(state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    unpack_archive(state_dir, FIRECRACKER_GUEST_IMAGE_TARBALL)
}

/// The testable core of [`unpack_if_needed`], parameterized on the archive
/// bytes so unit tests can drive it with a synthetic `.tar.zst` on any host
/// (the fs + tar/zstd path is platform-agnostic; only the embedded const is
/// Linux-gated).
fn unpack_archive(state_dir: &Path, archive: &[u8]) -> Result<UnpackOutcome, SandboxError> {
    use proxenos_types::hex;

    if archive.is_empty() {
        return Ok(UnpackOutcome::NotApplicable);
    }

    let want = hex(&hash_of(archive));
    if let Some(current) = read_disk_hash(state_dir)
        && current == want
    {
        return Ok(UnpackOutcome::AlreadyCurrent);
    }

    let dir = state_dir.join("firecracker-guest");
    // Wipe-and-recreate: same as macos_guest_image. We never
    // partially merge a new image over an old one — the backend always sees a
    // coherent kernel+rootdisk pair. The wipe is best-effort (ENOENT is fine).
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| SandboxError::Backend(format!("wipe {}: {e}", dir.display())))?;
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| SandboxError::Backend(format!("create {}: {e}", dir.display())))?;
    set_mode(&dir, 0o700)?;

    // Stream-decode through zstd then tar; the decoder does not need the whole
    // archive in memory. Same shape as macos_guest_image.
    let zstd_decoder = zstd::Decoder::new(archive)
        .map_err(|e| SandboxError::Backend(format!("zstd decoder init: {e}")))?;
    let mut tar_archive = tar::Archive::new(zstd_decoder);
    tar_archive.set_preserve_permissions(true);
    tar_archive.set_preserve_mtime(true);
    tar_archive
        .unpack(&dir)
        .map_err(|e| SandboxError::Backend(format!("tar unpack into {}: {e}", dir.display())))?;

    // Normalize file modes: the daemon (and the firecracker child it spawns as
    // the same user) needs read access on both files. The archive is expected
    // flat — two files at the root.
    for entry in std::fs::read_dir(&dir)
        .map_err(|e| SandboxError::Backend(format!("readdir {}: {e}", dir.display())))?
    {
        let entry = entry.map_err(|e| SandboxError::Backend(format!("readdir entry: {e}")))?;
        let path = entry.path();
        if path.file_name().and_then(|n| n.to_str()) == Some(".hash") {
            continue;
        }
        set_mode(&path, 0o644)?;
    }

    let paths = guest_image_paths(state_dir);
    for (name, p) in [
        (KERNEL_NAME, &paths.kernel),
        (ROOTDISK_NAME, &paths.rootdisk),
    ] {
        if !p.exists() {
            return Err(SandboxError::Backend(format!(
                "Firecracker guest image archive unpacked but {} is missing at {} -- \
                 archive layout drift; rebuild the image",
                name,
                p.display()
            )));
        }
    }

    let hash_path = dir.join(".hash");
    std::fs::write(&hash_path, &want)
        .map_err(|e| SandboxError::Backend(format!("write {}: {e}", hash_path.display())))?;
    set_mode(&hash_path, 0o600)?;

    Ok(UnpackOutcome::Unpacked { hash: want })
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), SandboxError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| SandboxError::Backend(format!("chmod {} -> {mode:o}: {e}", path.display())))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), SandboxError> {
    // The Firecracker tier is Linux-only; the mode-normalize step is a no-op
    // on non-unix (this arm exists only so the testable core compiles there).
    Ok(())
}

/// Deterministic paths to the two image files inside
/// `${state_dir}/firecracker-guest/`. Callable before [`unpack_if_needed`]
/// runs; the paths exist on disk only after a successful unpack.
pub fn guest_image_paths(state_dir: &Path) -> FirecrackerGuestPaths {
    let dir = state_dir.join("firecracker-guest");
    FirecrackerGuestPaths {
        kernel: dir.join(KERNEL_NAME),
        rootdisk: dir.join(ROOTDISK_NAME),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Build a synthetic `.tar.zst` with the given top-level `(name, bytes)`
    /// entries — enough to drive the unpack core without the real (huge,
    /// Odin-built) guest image.
    fn synthetic_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        archive_with_mode(entries, 0o644)
    }

    fn archive_with_mode(entries: &[(&str, &[u8])], mode: u32) -> Vec<u8> {
        let mut tar_buf = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_buf);
            for (name, bytes) in entries {
                let mut header = tar::Header::new_gnu();
                header.set_size(bytes.len() as u64);
                header.set_mode(mode);
                header.set_cksum();
                builder.append_data(&mut header, name, *bytes).unwrap();
            }
            builder.finish().unwrap();
        }
        zstd::encode_all(&tar_buf[..], 0).unwrap()
    }

    fn good_archive() -> Vec<u8> {
        synthetic_archive(&[
            (KERNEL_NAME, b"fake-vmlinux"),
            (ROOTDISK_NAME, b"fake-rootdisk"),
        ])
    }

    #[test]
    fn empty_archive_is_not_applicable() {
        let tmp = TempDir::new().unwrap();
        let outcome = unpack_archive(tmp.path(), &[]).unwrap();
        assert!(matches!(outcome, UnpackOutcome::NotApplicable));
        assert!(!tmp.path().join("firecracker-guest").exists());
    }

    #[test]
    fn first_unpack_then_idempotent() {
        let tmp = TempDir::new().unwrap();
        let archive = good_archive();

        let first = unpack_archive(tmp.path(), &archive).unwrap();
        assert!(matches!(first, UnpackOutcome::Unpacked { .. }));
        let paths = guest_image_paths(tmp.path());
        assert!(paths.kernel.exists() && paths.rootdisk.exists());

        // Second call with the same archive: the .hash sentinel matches.
        let second = unpack_archive(tmp.path(), &archive).unwrap();
        assert!(matches!(second, UnpackOutcome::AlreadyCurrent));
    }

    #[test]
    fn drift_forces_reunpack() {
        let tmp = TempDir::new().unwrap();
        unpack_archive(tmp.path(), &good_archive()).unwrap();

        // A different archive (different bytes -> different hash) re-unpacks.
        let other = synthetic_archive(&[
            (KERNEL_NAME, b"fake-vmlinux-v2"),
            (ROOTDISK_NAME, b"fake-rootdisk-v2"),
        ]);
        let outcome = unpack_archive(tmp.path(), &other).unwrap();
        assert!(matches!(outcome, UnpackOutcome::Unpacked { .. }));
        let kernel = std::fs::read(guest_image_paths(tmp.path()).kernel).unwrap();
        assert_eq!(kernel, b"fake-vmlinux-v2");
    }

    /// An unpack that was cut short leaves files and no `.hash`: it is done again.
    #[test]
    fn a_missing_hash_unpacks_again() {
        let tmp = TempDir::new().unwrap();
        unpack_archive(tmp.path(), &good_archive()).unwrap();
        let kernel = guest_image_paths(tmp.path()).kernel;
        let hash = tmp.path().join("firecracker-guest/.hash");
        std::fs::remove_file(&hash).unwrap();
        std::fs::write(&kernel, b"half a ker").unwrap();

        let outcome = unpack_archive(tmp.path(), &good_archive()).unwrap();
        assert!(matches!(outcome, UnpackOutcome::Unpacked { .. }));
        assert_eq!(std::fs::read(&kernel).unwrap(), b"fake-vmlinux");
        assert!(hash.exists());
    }

    /// The modes are the module's, whatever the archive says: the folder is the
    /// daemon's alone, and the VMM's process can read both files.
    #[cfg(unix)]
    #[test]
    fn the_unpacked_image_has_its_own_modes() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = TempDir::new().unwrap();
        let entries: [(&str, &[u8]); 2] = [(KERNEL_NAME, b"k"), (ROOTDISK_NAME, b"r")];
        unpack_archive(tmp.path(), &archive_with_mode(&entries, 0o600)).unwrap();
        let dir = tmp.path().join("firecracker-guest");
        let paths = guest_image_paths(tmp.path());
        for (path, want) in [
            (dir.clone(), 0o700),
            (paths.kernel, 0o644),
            (paths.rootdisk, 0o644),
            (dir.join(".hash"), 0o600),
        ] {
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, want, "{}", path.display());
        }
    }

    #[test]
    fn missing_layout_member_is_an_error() {
        let tmp = TempDir::new().unwrap();
        // An archive missing the rootdisk is layout drift -> hard error.
        let bad = synthetic_archive(&[(KERNEL_NAME, b"only-kernel")]);
        let err = unpack_archive(tmp.path(), &bad).unwrap_err();
        assert!(
            format!("{err}").contains(ROOTDISK_NAME),
            "error should name the missing member: {err}"
        );
    }
}
