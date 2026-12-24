// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Embedded Windows HCS guest image: hash + unpack at daemon startup.
//!
//! The Windows daemon embeds `proxenos-windows-guest.tar.zst` (built by
//! `assets/windows-guest/build.sh` and the `build.rs` of this crate) and
//! unpacks it to `${state_dir}/windows-guest/` on first run, or re-unpacks
//! whenever the on-disk `.hash` sentinel diverges from the embedded
//! archive's SHA-256. This is the structural twin of
//! [`crate::macos_guest_image`]. The archive carries `bzImage` plus the
//! `rootdisk.vhdx` boot medium (byzantion/9.9; the fat initramfs arm was retired
//! at byzantion/9.10, `docs/future/0037`):
//!
//! - `bzImage` — the Linux kernel HCS loads via
//!   `VirtualMachine.Chipset.LinuxKernelDirect.KernelFilePath` (built with the
//!   `hv_sock` + storage config delta; see `assets/windows-guest/`).
//! - `rootdisk.vhdx` — a read-only ext4-in-VHDX rootdisk attached over SCSI
//!   (`Devices.Scsi`) so the guest enumerates it as `/dev/sda` and boots
//!   `root=/dev/sda ro` (initrd-less). Demand-paged over storvsc with a shared
//!   host page cache — the read-only-root posture, no fat-initramfs memory floor.
//!
//! After [`unpack_if_needed`] returns, [`guest_image_paths`] hands back
//! deterministic paths the HCS backend wires into
//! `NativeWindowsVmBackend::create`.
//!
//! On non-Windows targets, [`WINDOWS_GUEST_IMAGE_TARBALL`] is empty and
//! [`unpack_if_needed`] returns
//! [`crate::base_image::UnpackOutcome::NotApplicable`].
//!
//! **Permissions discipline (Windows ACLs, not Unix modes).** Unlike the
//! macOS module's `chmod` block, the unpacked kernel + `rootdisk.vhdx` are read
//! by the per-UVM HCS worker virtual account
//! (`NT VIRTUAL MACHINE\Virtual Machines`, `S-1-5-83-0`), not the daemon user —
//! the files land under the daemon's own `%LOCALAPPDATA%`, whose default DACL
//! excludes that account. So after unpacking, [`unpack_if_needed`] grants
//! `S-1-5-83-0` read+execute on each present file via `icacls` (the same grant
//! the M12.4 live test performed by hand on the staged artifacts) — the
//! socket-side complement of the scoped HvSocket service descriptors. RX (not
//! write) is correct even for the VHDX: it is attached read-only.
//! (Bypass-traverse-checking, held by Everyone by default, covers directory
//! traversal, so only the file-level grant is needed.)

use crate::base_image::UnpackOutcome;
use crate::error::SandboxError;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The raw `.tar.zst` bytes embedded into the daemon binary.
///
/// On Windows: produced by `build.rs` via the
/// `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE` hatch. The hosted Linux producer
/// builds the kernel + rootdisk for the hosted Windows bundle job; supported
/// manual Linux builds use the same hatch because those artifacts cannot be
/// built at cargo time on a Windows host. On other platforms: an empty
/// placeholder; [`unpack_if_needed`] short-circuits before touching the byte
/// slice.
#[cfg(target_os = "windows")]
pub const WINDOWS_GUEST_IMAGE_TARBALL: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/proxenos-windows-guest.tar.zst"));

/// Empty placeholder for non-Windows targets. The Windows daemon's
/// `unpack_if_needed` is the only consumer, and it's gated on
/// `target_os = "windows"`; this keeps the const visible to docs without
/// requiring the image build on every platform.
#[cfg(not(target_os = "windows"))]
pub const WINDOWS_GUEST_IMAGE_TARBALL: &[u8] = &[];

/// Deterministic paths to the files the HCS backend wires into a UVM at create
/// time. Returned by [`guest_image_paths`]; stable for the lifetime of a
/// state-dir. The archive ships `bzImage` plus the `rootdisk.vhdx` boot medium
/// (byzantion/9.9).
#[derive(Debug, Clone)]
pub struct WindowsGuestPaths {
    /// Linux kernel binary (`bzImage`), loaded via `LinuxKernelDirect`. Always
    /// present.
    pub kernel: PathBuf,
    /// The read-only ext4-in-VHDX rootdisk (`rootdisk.vhdx`), attached over SCSI
    /// (`Devices.Scsi`) so the guest boots `root=/dev/sda ro`. `Some` iff the
    /// archive shipped it (byzantion/9.9).
    pub rootdisk: Option<PathBuf>,
}

/// Compute the SHA-256 of the embedded archive. Cheap (one hash-pass per
/// startup), so we don't memoize.
pub fn embedded_hash() -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(WINDOWS_GUEST_IMAGE_TARBALL);
    let mut out = [0u8; 32];
    out.copy_from_slice(&h.finalize());
    out
}

#[cfg(target_os = "windows")]
use proxenos_types::hex;

/// Read the on-disk `.hash` sentinel, if present. Returns `None` for "file
/// missing or unreadable"; the caller treats that the same as a hash mismatch
/// (force unpack).
#[cfg(target_os = "windows")]
fn read_disk_hash(state_dir: &Path) -> Option<String> {
    let path = state_dir.join("windows-guest").join(".hash");
    let raw = std::fs::read_to_string(&path).ok()?;
    Some(raw.trim().to_string())
}

/// Unpack the embedded guest image to `${state_dir}/windows-guest/` if the
/// embedded archive's hash differs from the on-disk `.hash`. Idempotent
/// across calls; safe to call on every daemon startup.
///
/// On non-Windows platforms returns [`UnpackOutcome::NotApplicable`] without
/// touching the filesystem.
#[cfg(not(target_os = "windows"))]
pub fn unpack_if_needed(_state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    Ok(UnpackOutcome::NotApplicable)
}

/// Unpack the embedded guest image to `${state_dir}/windows-guest/` if the
/// embedded archive's hash differs from the on-disk `.hash`.
///
/// Returns [`UnpackOutcome::NotApplicable`] when the embedded archive is empty
/// (e.g. a build with no `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE`); the caller
/// emits a user-facing warn and leaves the Windows sandbox backend disabled,
/// exactly as the macOS path does.
#[cfg(target_os = "windows")]
pub fn unpack_if_needed(state_dir: &Path) -> Result<UnpackOutcome, SandboxError> {
    if WINDOWS_GUEST_IMAGE_TARBALL.is_empty() {
        return Ok(UnpackOutcome::NotApplicable);
    }

    let want = hex(&embedded_hash());
    if let Some(current) = read_disk_hash(state_dir)
        && current == want
    {
        return Ok(UnpackOutcome::AlreadyCurrent);
    }

    let dir = state_dir.join("windows-guest");
    // Wipe-and-recreate semantics: same as base_image / macos_guest_image. We
    // never partially merge a new image over an old one — HCS always sees a
    // coherent kernel + rootdisk.vhdx pair (never stale image files). The wipe is
    // best-effort (ENOENT is fine).
    if dir.exists() {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| SandboxError::Backend(format!("wipe {}: {e}", dir.display())))?;
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| SandboxError::Backend(format!("create {}: {e}", dir.display())))?;

    // Stream-decode through zstd then tar; the decoder does not need the whole
    // archive in memory. Same shape as base_image / macos_guest_image.
    let zstd_decoder = zstd::Decoder::new(WINDOWS_GUEST_IMAGE_TARBALL)
        .map_err(|e| SandboxError::Backend(format!("zstd decoder init: {e}")))?;
    let mut archive = tar::Archive::new(zstd_decoder);
    archive.set_preserve_permissions(false);
    archive.set_preserve_mtime(true);
    archive
        .unpack(&dir)
        .map_err(|e| SandboxError::Backend(format!("tar unpack into {}: {e}", dir.display())))?;

    let paths = guest_image_paths(state_dir);
    // Every archive ships bzImage + rootdisk.vhdx; both must be present
    // (byzantion/9.9; the fat-initramfs arm was retired at 9.10).
    if !paths.kernel.exists() {
        return Err(SandboxError::Backend(format!(
            "Windows guest image archive unpacked but bzImage is missing at {} -- \
             archive layout drift; rebuild the image",
            paths.kernel.display()
        )));
    }
    if paths.rootdisk.is_none() {
        return Err(SandboxError::Backend(format!(
            "Windows guest image archive unpacked but rootdisk.vhdx is missing \
             under {} -- archive layout drift; rebuild the image",
            dir.display()
        )));
    }

    // Grant the per-UVM HCS worker virtual account read+execute on each artifact.
    // Without this the VM worker process (running as
    // `NT VIRTUAL MACHINE\Virtual Machines`) cannot open the files under the
    // daemon's `%LOCALAPPDATA%` and the UVM fails to boot. See the module doc.
    // The rootdisk is attached read-only, so RX (not write) is correct.
    grant_vm_worker_read(&paths.kernel)?;
    if let Some(rootdisk) = &paths.rootdisk {
        grant_vm_worker_read(rootdisk)?;
    }

    let hash_path = dir.join(".hash");
    std::fs::write(&hash_path, &want)
        .map_err(|e| SandboxError::Backend(format!("write {}: {e}", hash_path.display())))?;

    Ok(UnpackOutcome::Unpacked { hash: want })
}

/// Grant `NT VIRTUAL MACHINE\Virtual Machines` (`S-1-5-83-0`) read+execute on
/// `path` via `icacls`. The `*` prefix tells `icacls` the principal is a raw
/// SID, not an account name (the account is not resolvable to a friendly name
/// on every host). Idempotent — re-granting the same ACE is a no-op.
#[cfg(target_os = "windows")]
fn grant_vm_worker_read(path: &Path) -> Result<(), SandboxError> {
    let output = grant_vm_worker_read_command(path)?
        .output()
        .map_err(|e| SandboxError::Backend(format!("spawn icacls for {}: {e}", path.display())))?;
    if !output.status.success() {
        return Err(SandboxError::Backend(format!(
            "icacls grant S-1-5-83-0 RX on {} failed: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

/// `icacls` by its full path: for a bare name Rust looks beside this exe first
/// (owed release-readiness/t9/168).
#[cfg(target_os = "windows")]
fn grant_vm_worker_read_command(path: &Path) -> Result<std::process::Command, SandboxError> {
    let system = proxenos_ipc::system_dir()
        .map_err(|e| SandboxError::Backend(format!("find the Windows system folder: {e}")))?;
    let mut icacls = std::process::Command::new(system.join("icacls.exe"));
    icacls.arg(path).arg("/grant").arg("*S-1-5-83-0:(RX)");
    Ok(icacls)
}

/// Deterministic paths to the image files inside `${state_dir}/windows-guest/`.
/// `kernel` is fixed; `rootdisk` is `Some` iff `rootdisk.vhdx` exists on disk.
/// Call AFTER [`unpack_if_needed`] so the probe is meaningful (before unpack the
/// dir is empty and `rootdisk` is `None`).
pub fn guest_image_paths(state_dir: &Path) -> WindowsGuestPaths {
    let dir = state_dir.join("windows-guest");
    let rootdisk = dir.join("rootdisk.vhdx");
    WindowsGuestPaths {
        kernel: dir.join("bzImage"),
        rootdisk: rootdisk.exists().then_some(rootdisk),
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    /// Owed release-readiness/t9/168: a bare `icacls` is looked for beside this
    /// exe first.
    #[test]
    fn icacls_is_started_from_the_system_folder() {
        let icacls = grant_vm_worker_read_command(Path::new("bzImage")).unwrap();
        let program = Path::new(icacls.get_program());
        assert_eq!(
            program,
            proxenos_ipc::system_dir().unwrap().join("icacls.exe")
        );
        assert!(program.is_file(), "{program:?}");
    }
}
