//! Embedded macOS AVF guest image: hash + unpack at daemon startup.
//!
//! The macOS daemon embeds `solenoid-macos-guest.tar.zst` (built by
//! `assets/macos-guest/build.sh` and the `build.rs` of this crate)
//! and unpacks it to `${state_dir}/macos-guest/` on first run, or
//! re-unpacks whenever the on-disk `.hash` sentinel diverges from
//! the embedded archive's SHA-256.
//!
//! The archive contains three files at predictable names:
//!
//! - `vmlinuz` — the Linux kernel binary the AVF `LinuxBootLoader`
//!   loads.
//! - `initrd.img` — the initial ramdisk passed to
//!   `LinuxBootLoader::set_initial_ramdisk`.
//! - `rootdisk.raw` — the read-only ext4 rootdisk image attached as
//!   `/dev/vda`. Inside it: a minimal Debian rootfs whose `init` is
//!   `/sbin/solenoid-agent-entrypoint` (cross-compiled to
//!   aarch64-unknown-linux-musl).
//!
//! After [`unpack_if_needed`] returns, [`guest_image_paths`] hands
//! back deterministic paths the AVF backend wires into
//! `NativeMacOsVmBackend::build_vm_config`.
//!
//! On non-macOS targets, [`MACOS_GUEST_IMAGE_TARBALL`] is empty and
//! [`unpack_if_needed`] returns
//! [`crate::base_image::UnpackOutcome::NotApplicable`]. The Linux
//! daemon uses the libcontainer base image (see [`crate::base_image`])
//! and never consumes this archive.
//!
//! Permissions discipline mirrors [`crate::base_image`]:
//!
//! - `${state_dir}/macos-guest/` directory: `0o700`.
//! - Files inside: `0o644` (the kernel, initrd, and rootdisk are
//!   read-only inputs to AVF; AVF reads them as the daemon user).
//! - `.hash`: `0o600`.

use crate::base_image::UnpackOutcome;
use crate::error::SandboxError;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The raw `.tar.zst` bytes embedded into the daemon binary.
///
/// On macOS: produced by `build.rs` via `assets/macos-guest/build.sh`.
/// On other platforms: an empty placeholder; [`unpack_if_needed`]
/// short-circuits before touching the byte slice.
#[cfg(target_os = "macos")]
pub const MACOS_GUEST_IMAGE_TARBALL: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/solenoid-macos-guest.tar.zst"));

/// Empty placeholder for non-macOS targets. The macOS daemon's
/// `unpack_if_needed` is the only consumer, and it's gated on
/// `target_os = "macos"`; this keeps the const visible to docs
/// without requiring the image build on every platform.
#[cfg(not(target_os = "macos"))]
pub const MACOS_GUEST_IMAGE_TARBALL: &[u8] = &[];

/// Deterministic paths to the three files the AVF backend wires
/// into a VM at create time. Returned by [`guest_image_paths`];
/// stable for the lifetime of a state-dir.
#[derive(Debug, Clone)]
pub struct MacosGuestPaths {
    /// Linux kernel binary (`vmlinuz`).
    pub kernel: PathBuf,
    /// Initial ramdisk (`initrd.img`).
    pub initrd: PathBuf,
    /// Read-only ext4 rootdisk image (`rootdisk.raw`).
    pub rootdisk: PathBuf,
}

/// Compute the SHA-256 of the embedded archive. Cheap (one
/// hash-pass per startup), so we don't memoize.
pub fn embedded_hash() -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(MACOS_GUEST_IMAGE_TARBALL);
    let mut out = [0u8; 32];
    out.copy_from_slice(&h.finalize());
    out
}

/// Hex-encode a byte slice. Mirrors the convention used by
/// `solenoid-audit` for human-readable hash display.
#[cfg(target_os = "macos")]
fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        std::fmt::Write::write_fmt(&mut s, format_args!("{b:02x}")).expect("write to String");
    }
    s
}

/// Read the on-disk `.hash` sentinel, if present. Returns `None`
/// for "file missing or unreadable"; the caller treats that the
/// same as a hash mismatch (force unpack).
#[cfg(target_os = "macos")]
fn read_disk_hash(state_dir: &Path) -> Option<String> {
    let path = state_dir.join("macos-guest").join(".hash");
    let raw = std::fs::read_to_string(&path).ok()?;
    Some(raw.trim().to_string())
}

/// Unpack the embedded guest image to `${state_dir}/macos-guest/`
/// if the embedded archive's hash differs from the on-disk
/// `.hash`. Idempotent across calls; safe to call on every daemon
/// startup.
///
/// On non-macOS platforms returns [`UnpackOutcome::NotApplicable`]
/// without touching the filesystem.
#[cfg(not(target_os = "macos"))]
pub fn unpack_if_needed(_state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    Ok(UnpackOutcome::NotApplicable)
}

/// Unpack the embedded guest image to `${state_dir}/macos-guest/`
/// if the embedded archive's hash differs from the on-disk `.hash`.
///
/// Returns [`UnpackOutcome::NotApplicable`] (with a warn log) when
/// the embedded archive is empty — that's the build.rs placeholder
/// path for milestones where the image-build pipeline isn't wired
/// yet, or for build hosts where Colima/Docker Desktop wasn't
/// available. The caller should treat NotApplicable as "macOS AVF
/// backend is non-functional" and skip backend construction.
#[cfg(target_os = "macos")]
pub fn unpack_if_needed(state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    if MACOS_GUEST_IMAGE_TARBALL.is_empty() {
        // The build.rs placeholder ended up here. On a configured
        // macOS build this means `assets/macos-guest/build.sh`
        // didn't produce an artifact — typically because Colima or
        // Docker Desktop isn't reachable, OR the pipeline simply
        // hasn't been wired yet (pre-4.5d-W1 dev state). Either way
        // the daemon can start; the macOS AVF backend just won't
        // accept create() calls. Caller emits the user-facing warn
        // when wiring sandbox_supervisor (where tracing is set up).
        return Ok(UnpackOutcome::NotApplicable);
    }

    let want = hex(&embedded_hash());
    if let Some(current) = read_disk_hash(state_dir) {
        if current == want {
            return Ok(UnpackOutcome::AlreadyCurrent);
        }
    }

    let dir = state_dir.join("macos-guest");
    // Wipe-and-recreate semantics: same as base_image. We never
    // partially merge a new image over an old one — old files
    // stale, new files appear, and AVF always sees a coherent
    // triple. The wipe is best-effort (ENOENT is fine).
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| SandboxError::Backend(format!("wipe {}: {e}", dir.display())))?;
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| SandboxError::Backend(format!("create {}: {e}", dir.display())))?;
    set_mode(&dir, 0o700)?;

    // Stream-decode through zstd then tar; the decoder does not
    // need the whole archive in memory. Same shape as
    // base_image::unpack_if_needed.
    let zstd_decoder = zstd::Decoder::new(MACOS_GUEST_IMAGE_TARBALL)
        .map_err(|e| SandboxError::Backend(format!("zstd decoder init: {e}")))?;
    let mut archive = tar::Archive::new(zstd_decoder);
    archive.set_preserve_permissions(true);
    archive.set_preserve_mtime(true);
    archive
        .unpack(&dir)
        .map_err(|e| SandboxError::Backend(format!("tar unpack into {}: {e}", dir.display())))?;

    // Normalize file modes: AVF needs read access on all three
    // files. We don't enforce subdirectories here because the
    // archive is expected to be flat — three files at the root.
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
        ("vmlinuz", &paths.kernel),
        ("initrd.img", &paths.initrd),
        ("rootdisk.raw", &paths.rootdisk),
    ] {
        if !p.exists() {
            return Err(SandboxError::Backend(format!(
                "macOS guest image archive unpacked but {} is missing at {} -- \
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

#[cfg(target_os = "macos")]
fn set_mode(path: &Path, mode: u32) -> Result<(), SandboxError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| SandboxError::Backend(format!("chmod {} -> {mode:o}: {e}", path.display())))
}

/// Deterministic paths to the three image files inside
/// `${state_dir}/macos-guest/`. Callable before [`unpack_if_needed`]
/// runs; the paths exist on disk only after a successful unpack.
pub fn guest_image_paths(state_dir: &Path) -> MacosGuestPaths {
    let dir = state_dir.join("macos-guest");
    MacosGuestPaths {
        kernel: dir.join("vmlinuz"),
        initrd: dir.join("initrd.img"),
        rootdisk: dir.join("rootdisk.raw"),
    }
}
