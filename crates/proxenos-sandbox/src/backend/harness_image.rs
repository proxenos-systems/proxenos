// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The recipe's harness image, host side (release-readiness harness image).
//!
//! One file per recipe, `<collection>/<recipe id>/harness_image`, attached
//! as the guest's second writable block device and formatted/mounted ext4 by
//! the guest entrypoint. The host creates, checks, locks and attaches the
//! file and NOTHING else: no host code mounts, parses, fscks or
//! format-probes its contents, except AVF's framework, which picks the
//! container format from the file's bytes at attach (owed
//! release-readiness/t4/15; the AVF attach is off). Whether a launch formats it is decided here,
//! from the host's own facts (it created the file now, or the file has no
//! allocated block), never from the bytes.
//!
//! The open discipline (the design's Review 2 M2): open no-follow; create
//! exclusive and no-follow at 0600; the opened file must be a regular file
//! owned by this uid with one link and mode 0600, so a planted link or a
//! swapped name lands on a refusal, never on another file. The backend then
//! attaches THROUGH the descriptor where it can (Firecracker's
//! `/proc/self/fd/<n>`), so the attach and the lock name the same inode.

#[cfg(unix)]
use crate::error::SandboxError;
#[cfg(unix)]
use crate::spec::HARNESS_IMAGE_BYTES;
use std::path::Path;
use uuid::Uuid;

/// What a `new` image's format takes from the host: the filesystem UUID and
/// the directory hash seed, minted here so the guest's `mke2fs` needs no
/// early-boot entropy (4.2 s → 29 ms on AVF, R2's finding) and so the guest
/// can recognize its own format after an in-place reboot (D18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImageFormat {
    pub(crate) fs_uuid: Uuid,
    pub(crate) hash_seed: Uuid,
}

impl ImageFormat {
    pub(crate) fn fresh() -> Self {
        Self {
            fs_uuid: Uuid::new_v4(),
            hash_seed: Uuid::new_v4(),
        }
    }
}

/// The guest's mount instruction for one image:
/// `proxenos.disk.<i>=<dev>:<guest>:old` or `…:new:<fs-uuid>:<hash-seed>`.
/// `dev` is the node the host's attach order gives the device (the guest
/// never probes for one); the guest path carries no `:` (the create doors'
/// guest-path validation), and a UUID is hex and `-`, so the token is one
/// kernel-cmdline word.
pub(crate) fn disk_token(
    index: usize,
    dev: &str,
    guest: &Path,
    format: Option<&ImageFormat>,
) -> String {
    match format {
        None => format!("proxenos.disk.{index}={dev}:{}:old", guest.display()),
        Some(f) => format!(
            "proxenos.disk.{index}={dev}:{}:new:{}:{}",
            guest.display(),
            f.fs_uuid.hyphenated(),
            f.hash_seed.hyphenated()
        ),
    }
}

/// How Firecracker attaches the harness image: a virtio-blk drive, or a
/// virtio-pmem device mounted DAX. The operator ruled the drive form for
/// this release (2026-10-20) and keeps pmem, perhaps as a configuration
/// option, to consider with R2's full results; the pmem form also needs the
/// guest kernel's pmem/DAX options, which this build does not set. One
/// constant, so the switch is a one-line change and its pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) enum FirecrackerAttach {
    Block,
    #[allow(dead_code, reason = "the drive form is ruled for this release")]
    Pmem,
}

/// This build's Firecracker attach: the virtio-blk drive (B2a+B1b).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const FIRECRACKER_ATTACH: FirecrackerAttach = FirecrackerAttach::Block;

impl FirecrackerAttach {
    /// The guest device node the attach order gives the image: the second
    /// virtio-blk drive after the root's `/dev/vda`, or the first pmem
    /// device.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn guest_device(self) -> &'static str {
        match self {
            Self::Block => "/dev/vdb",
            Self::Pmem => "/dev/pmem0",
        }
    }
}

/// The guest device node of AVF's harness image: the second virtio-blk
/// device, after the read-only root disk's `/dev/vda` (the AVF build, off
/// behind [`crate::spec::AVF_HARNESS_IMAGE`]).
pub(crate) const AVF_IMAGE_DEVICE: &str = "/dev/vdb";

/// An opened, checked and locked harness image (Firecracker and AVF).
#[cfg(unix)]
#[derive(Debug)]
pub(crate) struct OpenedImage {
    /// The descriptor holding the exclusive `flock`. Closing it — never
    /// `LOCK_UN`, which would also drop a copy a child inherited — is the
    /// only release, with one exception: AVF unlocks it so the framework's
    /// own lock can be taken, then keeps it open to check that lock after
    /// the start (`O_CLOEXEC`, never shared, so no inherited copy exists).
    pub(crate) fd: std::os::fd::OwnedFd,
    /// `Some` when this launch must format: the file was created now, or
    /// it has no allocated block (a create that crashed before the guest's
    /// format). Decided after the lock, so no other holder can race it.
    pub(crate) format: Option<ImageFormat>,
}

/// Open `path` (or create it), check it and take `flock(LOCK_EX | LOCK_NB)`.
/// A held lock is `ResourceUnavailable` ("in use by another sandbox or
/// another proxd"); a file that is not this daemon's image to adopt is
/// `InvalidSpec`, naming the path and "delete it to reset".
#[cfg(unix)]
pub(crate) fn open_and_lock(path: &Path) -> Result<OpenedImage, SandboxError> {
    use rustix::fs::{FileType, FlockOperation, Mode, OFlags};
    let not_adoptable = |why: &str| {
        SandboxError::InvalidSpec(format!(
            "the harness image {} cannot be used: {why}; delete it to reset",
            path.display()
        ))
    };
    let io = |what: &str, e: rustix::io::Errno| {
        SandboxError::Backend(format!("harness image {}: {what}: {e}", path.display()))
    };
    let flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let (fd, created) = match rustix::fs::open(path, flags, Mode::empty()) {
        Ok(fd) => (fd, false),
        Err(rustix::io::Errno::NOENT) => (
            rustix::fs::open(
                path,
                flags | OFlags::CREATE | OFlags::EXCL,
                Mode::from_raw_mode(0o600),
            )
            .map_err(|e| io("create", e))?,
            true,
        ),
        // `O_NOFOLLOW` on a symbolic link.
        Err(rustix::io::Errno::LOOP) => return Err(not_adoptable("it is a symbolic link")),
        Err(e) => return Err(io("open", e)),
    };
    // Every check below reads one `fstat` taken under the lock: before it, a
    // previous holder could still be writing, linking or chmodding the file.
    match rustix::fs::flock(&fd, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => {
            return Err(SandboxError::ResourceUnavailable(format!(
                "the harness image {} is in use by another sandbox or another proxd",
                path.display()
            )));
        }
        Err(e) => return Err(io("flock", e)),
    }
    let stat = rustix::fs::fstat(&fd).map_err(|e| io("fstat", e))?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(not_adoptable("it is not a regular file"));
    }
    if stat.st_uid != rustix::process::geteuid().as_raw() {
        return Err(not_adoptable("another user owns it"));
    }
    if stat.st_nlink != 1 {
        return Err(not_adoptable("it has more than one link"));
    }
    if stat.st_mode & 0o7777 != 0o600 {
        return Err(not_adoptable("its mode is not 0600"));
    }
    // From the host's own facts: created now, or never written (no
    // allocated block). A zero-block file is (re)sized to the image's
    // logical size; any other file must already be exactly it.
    let fresh = created || stat.st_blocks == 0;
    if fresh {
        rustix::fs::ftruncate(&fd, HARNESS_IMAGE_BYTES).map_err(|e| io("ftruncate", e))?;
    } else if stat.st_size as u64 != HARNESS_IMAGE_BYTES {
        return Err(not_adoptable("its size is not the harness image's"));
    }
    Ok(OpenedImage {
        fd,
        format: fresh.then(ImageFormat::fresh),
    })
}

/// AVF's R5, the half after the pre-check: an image whose lock is released so
/// the framework can take its own, with the descriptor kept to check that the
/// framework's lock is on THIS file once the VM has started. The framework
/// attaches by path (no initializer takes a descriptor for a regular file), so
/// the path could name another file by the time it opens it.
#[cfg(target_os = "macos")]
#[derive(Debug)]
pub(crate) struct ReleasedImage(std::os::fd::OwnedFd);

#[cfg(target_os = "macos")]
impl OpenedImage {
    /// Release the lock and keep the descriptor. `LOCK_UN` rather than the
    /// close the field's doc otherwise insists on: the descriptor is
    /// `O_CLOEXEC` and never shared, so no inherited copy loses a lock.
    pub(crate) fn release_for_attach(self) -> Result<ReleasedImage, SandboxError> {
        rustix::fs::flock(&self.fd, rustix::fs::FlockOperation::Unlock)
            .map_err(|e| SandboxError::Backend(format!("harness image flock unlock: {e}")))?;
        Ok(ReleasedImage(self.fd))
    }
}

#[cfg(target_os = "macos")]
impl ReleasedImage {
    /// After the start: the framework holds its lock on the file it opened, so
    /// this descriptor must find the lock HELD on the file the pre-check judged.
    /// That shows SOME holder has the judged file, not that the holder is the
    /// framework: a same-uid process holding the judged inode's descriptor across
    /// a swap would pass it (a recorded residual of #804's review). A lock it CAN take has two readings
    /// this check cannot tell apart: the path named another file when the
    /// framework opened it, or the framework took no flock-visible lock on it.
    /// Both refuse, as `Backend` (not the caller's spec), and the lock taken drops
    /// with the descriptor. Any other answer fails closed the same way. Consumes
    /// the descriptor either way. (On macOS 27 the framework's lock is
    /// flock-visible when the start returns: the live W5 leg passes this check.)
    pub(crate) fn confirm_held_by_attach(self, path: &Path) -> Result<(), SandboxError> {
        held_by_attach(
            rustix::fs::flock(
                &self.0,
                rustix::fs::FlockOperation::NonBlockingLockExclusive,
            ),
            path,
        )
    }
}

/// The post-start check's decision over its `flock` answer, lifted so each arm is
/// table-pinned (`held_by_attach_table`): `EWOULDBLOCK` (the judged file is held)
/// passes; a lock taken refuses as "not held"; any other errno refuses as the
/// check's own failure. Both refusals are `Backend` and fail closed.
#[cfg(target_os = "macos")]
fn held_by_attach(flock: rustix::io::Result<()>, path: &Path) -> Result<(), SandboxError> {
    match flock {
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(()),
        Ok(()) => Err(SandboxError::Backend(format!(
            "the harness image {} is not held by the VM after its start: it was replaced \
             while the VM opened it, or the framework took no lock on it; the launch is \
             refused",
            path.display()
        ))),
        Err(e) => Err(SandboxError::Backend(format!(
            "harness image lock check after start: {e}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disk_token_is_one_cmdline_word() {
        let f = ImageFormat {
            fs_uuid: Uuid::from_u128(0x0f2e4c6a_8b1d_4e3f_9a5b_7c9d1e2f3a4b),
            hash_seed: Uuid::from_u128(0x11111111_2222_4333_8444_555555555555),
        };
        assert_eq!(
            disk_token(0, "/dev/vdb", Path::new("/harness"), None),
            "proxenos.disk.0=/dev/vdb:/harness:old"
        );
        let new = disk_token(0, "/dev/sdb", Path::new("/harness"), Some(&f));
        assert_eq!(
            new,
            "proxenos.disk.0=/dev/sdb:/harness:new:0f2e4c6a-8b1d-4e3f-9a5b-7c9d1e2f3a4b:\
             11111111-2222-4333-8444-555555555555"
        );
        assert!(!new.chars().any(char::is_whitespace));
    }

    #[cfg(unix)]
    mod unix {
        use super::super::*;
        use std::os::unix::fs::PermissionsExt;
        use tempfile::TempDir;

        fn image(tmp: &TempDir) -> std::path::PathBuf {
            tmp.path().join("harness_image")
        }

        /// First launch creates the file 0600 at the image's size and asks
        /// for a format; a later launch on a written file adopts it, no
        /// format; the file is never read.
        #[test]
        fn create_then_adopt() {
            let tmp = TempDir::new().unwrap();
            let path = image(&tmp);
            let first = open_and_lock(&path).unwrap();
            assert!(first.format.is_some(), "a created image is formatted");
            let meta = std::fs::metadata(&path).unwrap();
            assert_eq!(meta.len(), HARNESS_IMAGE_BYTES);
            assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
            drop(first);
            // Something wrote a block: a later launch adopts as `old`.
            {
                use std::io::{Seek, Write};
                let mut f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
                f.seek(std::io::SeekFrom::Start(4096)).unwrap();
                f.write_all(&[1u8; 4096]).unwrap();
                f.sync_all().unwrap();
            }
            let again = open_and_lock(&path).unwrap();
            assert!(
                again.format.is_none(),
                "a written image is adopted, never reformatted"
            );
        }

        /// A zero-block file (a create that crashed before the guest's
        /// format) is formatted again; the decision is the allocation, never
        /// the content.
        #[test]
        fn a_never_written_image_is_formatted_again() {
            let tmp = TempDir::new().unwrap();
            let path = image(&tmp);
            drop(open_and_lock(&path).unwrap());
            assert!(open_and_lock(&path).unwrap().format.is_some());
        }

        /// The lock is exclusive across opens (a second daemon's open is a
        /// separate open file description) and dies with its descriptor.
        #[test]
        fn a_held_image_is_refused_until_its_holder_closes() {
            let tmp = TempDir::new().unwrap();
            let path = image(&tmp);
            let held = open_and_lock(&path).unwrap();
            let err = open_and_lock(&path).unwrap_err();
            assert!(
                matches!(&err, SandboxError::ResourceUnavailable(m) if m.contains("another proxd")),
                "{err}"
            );
            drop(held);
            open_and_lock(&path).expect("free once the holder closed");
        }

        /// M2: a planted symbolic link or hard link, a directory, a loose
        /// mode or a wrong size at the image name is refused, never
        /// followed, adopted or repaired.
        #[test]
        fn a_planted_or_altered_image_is_refused() {
            let tmp = TempDir::new().unwrap();
            let target = tmp.path().join("elsewhere");
            std::fs::write(&target, b"victim").unwrap();
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();

            let link = image(&tmp);
            std::os::unix::fs::symlink(&target, &link).unwrap();
            let err = open_and_lock(&link).unwrap_err();
            assert!(
                matches!(&err, SandboxError::InvalidSpec(m) if m.contains("symbolic link")),
                "{err}"
            );
            std::fs::remove_file(&link).unwrap();

            std::fs::hard_link(&target, &link).unwrap();
            let err = open_and_lock(&link).unwrap_err();
            assert!(
                matches!(&err, SandboxError::InvalidSpec(m) if m.contains("more than one link")),
                "{err}"
            );
            std::fs::remove_file(&link).unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"victim", "never written");

            std::fs::create_dir(&link).unwrap();
            assert!(open_and_lock(&link).is_err(), "a directory is no image");
            std::fs::remove_dir(&link).unwrap();

            drop(open_and_lock(&link).unwrap());
            std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o644)).unwrap();
            let err = open_and_lock(&link).unwrap_err();
            assert!(
                matches!(&err, SandboxError::InvalidSpec(m) if m.contains("0600")),
                "{err}"
            );
            std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o600)).unwrap();

            {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().write(true).open(&link).unwrap();
                f.write_all(&[1u8; 4096]).unwrap();
                f.set_len(1 << 20).unwrap();
                f.sync_all().unwrap();
            }
            let err = open_and_lock(&link).unwrap_err();
            assert!(
                matches!(&err, SandboxError::InvalidSpec(m) if m.contains("size")),
                "{err}"
            );
        }

        /// AVF's verify-after-start (R5, Q-a). A second open file description
        /// holding the lock stands in for the framework's: while it holds the
        /// judged file, the check passes; with no holder, or a holder on a file
        /// put at the path after the release, the check refuses.
        #[cfg(target_os = "macos")]
        #[test]
        fn the_attach_check_passes_only_while_the_judged_file_is_held() {
            let tmp = TempDir::new().unwrap();
            let path = image(&tmp);

            let released = open_and_lock(&path).unwrap().release_for_attach().unwrap();
            let framework = open_and_lock(&path).expect("the release frees the lock");
            released
                .confirm_held_by_attach(&path)
                .expect("held by the stand-in on the judged file");
            drop(framework);

            let released = open_and_lock(&path).unwrap().release_for_attach().unwrap();
            let err = released.confirm_held_by_attach(&path).unwrap_err();
            assert!(
                matches!(&err, SandboxError::Backend(m) if m.contains("was replaced")),
                "nobody holds the judged file: {err}"
            );

            let released = open_and_lock(&path).unwrap().release_for_attach().unwrap();
            let other = tmp.path().join("other");
            drop(open_and_lock(&other).unwrap());
            std::fs::rename(&other, &path).unwrap();
            let framework = open_and_lock(&path).expect("the replacement is free");
            let err = released.confirm_held_by_attach(&path).unwrap_err();
            assert!(
                matches!(&err, SandboxError::Backend(m) if m.contains("was replaced")),
                "the holder holds a replacement, not the judged file: {err}"
            );
            drop(framework);
        }

        /// Each arm of the post-start decision, by the `flock` answer: held
        /// passes, a lock taken refuses "not held", any other errno refuses as the
        /// check's own failure, distinct from "not held".
        #[cfg(target_os = "macos")]
        #[test]
        fn held_by_attach_table() {
            let path = std::path::Path::new("/c/rid/harness_image");
            assert!(super::super::held_by_attach(Err(rustix::io::Errno::WOULDBLOCK), path).is_ok());
            match super::super::held_by_attach(Ok(()), path) {
                Err(SandboxError::Backend(m)) => {
                    assert!(m.contains("is not held by the VM after its start"), "{m}");
                    assert!(m.contains("/c/rid/harness_image"), "{m}");
                }
                other => panic!("a lock taken must refuse as not held: {other:?}"),
            }
            match super::super::held_by_attach(Err(rustix::io::Errno::BADF), path) {
                Err(SandboxError::Backend(m)) => {
                    assert!(m.contains("lock check after start"), "{m}");
                    assert!(!m.contains("not held"), "{m}");
                }
                other => panic!("another errno must refuse as the check's failure: {other:?}"),
            }
        }
    }
}
