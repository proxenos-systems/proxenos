// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The VM configuration build and the console that closes with it.

use crate::error::AvfError;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSError, NSFileHandle, NSString, NSURL};
use objc2_virtualization::{
    VZDiskImageCachingMode, VZDiskImageStorageDeviceAttachment, VZDiskImageSynchronizationMode,
    VZFileHandleSerialPortAttachment, VZGenericPlatformConfiguration, VZLinuxBootLoader,
    VZSharedDirectory, VZSingleDirectoryShare, VZVirtioBlockDeviceConfiguration,
    VZVirtioConsoleDeviceSerialPortConfiguration, VZVirtioEntropyDeviceConfiguration,
    VZVirtioFileSystemDeviceConfiguration, VZVirtioSocketDeviceConfiguration,
    VZVirtualMachineConfiguration,
};
use std::fs::File;
use std::os::fd::{IntoRawFd, OwnedFd};
use std::path::Path;

/// What a VM boots with.
pub struct VmSpec<'a> {
    /// Names the VM's dispatch queue in crash reports and `sample` output.
    pub label: &'a str,
    /// The Linux kernel image.
    pub kernel: &'a Path,
    /// The initial ramdisk.
    pub initrd: &'a Path,
    /// The root disk, attached read-only.
    pub rootdisk: &'a Path,
    /// The fully-formed kernel command line.
    pub cmdline: &'a str,
    /// Whole virtual CPUs.
    pub cpus: usize,
    /// Guest memory.
    pub memory_bytes: u64,
    /// The virtio-fs shares, one device per entry.
    pub shares: &'a [DirectoryShare<'a>],
    /// The recipe's harness image, attached read-write as the second virtio-blk
    /// device (the guest's `/dev/vdb`).
    pub harness_image: Option<DiskImage<'a>>,
}

/// A read-write disk image and the modes it is attached with. Both modes are named
/// at every attach rather than left to the initializer's defaults, so a change of
/// mode is a visible change at the one call site that builds this.
pub struct DiskImage<'a> {
    /// The image file, attached by path: the framework picks its container format
    /// from its content (owed release-readiness/t4/15), so this crate cannot
    /// promise RAW.
    pub path: &'a Path,
    /// What a guest flush reaches on the host.
    pub sync: SyncMode,
    /// Whether the host caches the image's data.
    pub caching: CachingMode,
}

/// `VZDiskImageSynchronizationMode`, limited to the modes the daemon may attach with.
/// Only `Full` (`F_FULLFSYNC` on a guest flush): any other mode waits on owed
/// `release-readiness/t4/09`'s host-crash durability test. No `Default`, so every
/// attach names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Synchronized data survives a host panic or power loss (the framework's words).
    Full,
}

impl SyncMode {
    pub(crate) fn binding(self) -> VZDiskImageSynchronizationMode {
        match self {
            Self::Full => VZDiskImageSynchronizationMode::Full,
        }
    }
}

/// `VZDiskImageCachingMode`, limited to the modes the daemon may attach with. No
/// `Default`, so every attach names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachingMode {
    /// The framework decides (its default, and the mode R2's AVF flush bound was
    /// measured under).
    Automatic,
}

impl CachingMode {
    pub(crate) fn binding(self) -> VZDiskImageCachingMode {
        match self {
            Self::Automatic => VZDiskImageCachingMode::Automatic,
        }
    }
}

/// One host directory exposed to the guest under a virtio-fs tag.
pub struct DirectoryShare<'a> {
    /// The tag the guest mounts.
    pub tag: &'a str,
    /// The host directory.
    pub host: &'a Path,
    /// A read-only share rejects guest writes on the host side.
    pub read_only: bool,
}

/// The host's read end of the guest console. It reaches EOF once the VM
/// is released and the framework's service has exited, which is what ends a
/// drainer thread; dropping it unread closes the descriptor.
#[derive(Debug)]
pub struct ConsoleOutput(File);

impl ConsoleOutput {
    /// The reader as a `File`, for a drainer thread to own.
    #[must_use]
    pub fn into_file(self) -> File {
        self.0
    }
}

/// The console once attached: the host's reader, and (for the close pin only) the
/// guest-facing descriptor numbers, which nothing else may observe because the
/// framework objects own them.
pub(crate) struct AttachedConsole {
    pub(crate) output: ConsoleOutput,
    #[cfg(test)]
    pub(crate) guest_fds: [std::os::fd::RawFd; 2],
}

pub(crate) fn describe(err: &NSError) -> String {
    format!(
        "{} (domain {} code {})",
        err.localizedDescription(),
        err.domain(),
        err.code()
    )
}

/// A file URL, refusing a path the framework could only receive mangled.
fn file_url(step: &'static str, path: &Path) -> Result<Retained<NSURL>, AvfError> {
    let Some(text) = path.to_str() else {
        return Err(AvfError::Config {
            step,
            detail: format!("path is not UTF-8: {}", path.display()),
        });
    };
    Ok(NSURL::fileURLWithPath(&NSString::from_str(text)))
}

/// An `NSFileHandle` that owns `fd` and closes it on dealloc. `closeOnDealloc`
/// is the whole of `future/0323`'s two guest-facing descriptors: the handle is the
/// only owner from here on, and it dies with the objects that retain it.
fn owning_handle(fd: OwnedFd) -> Retained<NSFileHandle> {
    // `into_raw_fd` ends the `OwnedFd`'s ownership, so the handle's dealloc is the
    // descriptor's single close.
    NSFileHandle::initWithFileDescriptor_closeOnDealloc(
        NSFileHandle::alloc(),
        fd.into_raw_fd(),
        true,
    )
}

/// The one disk attach: every image goes through the initializer that names both modes.
/// The no-mode `initWithURL:readOnly:error:` reads back the same `Full`/`Automatic`
/// (measured, macOS 27), so a pin of the product's modes alone could not tell the two
/// initializers apart; `a_named_mode_reads_back` drives this with modes the product
/// never uses for that.
pub(crate) fn disk_attachment(
    path: &Path,
    read_only: bool,
    caching: VZDiskImageCachingMode,
    sync: VZDiskImageSynchronizationMode,
) -> Result<Retained<VZDiskImageStorageDeviceAttachment>, AvfError> {
    let url = file_url("disk image", path)?;
    // SAFETY: the designated initializer on a fresh allocation, with a live URL and
    // two values of the framework's own enums.
    unsafe {
        VZDiskImageStorageDeviceAttachment::initWithURL_readOnly_cachingMode_synchronizationMode_error(
            VZDiskImageStorageDeviceAttachment::alloc(),
            &url,
            read_only,
            caching,
            sync,
        )
    }
    .map_err(|e| AvfError::Config {
        step: "disk image",
        detail: format!("{}: {}", path.display(), describe(&e)),
    })
}

/// The shared root disk's attach: READ-ONLY, the one fact the guest's isolation from
/// the digest-pinned rootfs rests on, so it has its own fn and pin
/// (`the_root_disk_attaches_read_only`) rather than a positional `true` beside the
/// image's `false`. Its synchronization mode never acts on a read-only disk; it is
/// named anyway, as the defaults it had (measured), so every attach takes one path.
pub(crate) fn root_disk_attachment(
    path: &Path,
) -> Result<Retained<VZDiskImageStorageDeviceAttachment>, AvfError> {
    disk_attachment(
        path,
        true,
        CachingMode::Automatic.binding(),
        SyncMode::Full.binding(),
    )
}

/// Builds the virtio console onto `config`: two pipes, whose guest-facing ends the
/// framework objects own and whose host ends are adopted here, before anything
/// fallible can run. The unused input writer closes at once, so the guest-facing read
/// end sees EOF; the output reader goes back to the caller as [`ConsoleOutput`].
///
/// The one limit on those ends: macOS has no `pipe2`, so `std::io::pipe` sets `FD_CLOEXEC`
/// after `pipe()`, and a child another thread spawns in that gap inherits them for its life.
/// If it holds the output writer, the reader reaches EOF only when that child exits.
///
/// # Safety
///
/// `config` is a live configuration not yet handed to a VM, and the caller is the
/// only thread touching it.
pub(crate) unsafe fn attach_console(
    config: &VZVirtualMachineConfiguration,
) -> Result<AttachedConsole, AvfError> {
    let pipe_error = |e: std::io::Error| AvfError::Config {
        step: "serial port",
        detail: format!("pipe: {e}"),
    };
    let (input_read, input_write) = std::io::pipe().map_err(pipe_error)?;
    let (output_read, output_write) = std::io::pipe().map_err(pipe_error)?;
    drop(input_write);

    let input_read = OwnedFd::from(input_read);
    let output_write = OwnedFd::from(output_write);
    #[cfg(test)]
    let guest_fds = {
        use std::os::fd::AsRawFd;
        [input_read.as_raw_fd(), output_write.as_raw_fd()]
    };
    let read_handle = owning_handle(input_read);
    let write_handle = owning_handle(output_write);

    // SAFETY: the designated initializer on a fresh allocation, with the two live
    // handles it retains ("Data written to fileHandleForReading goes to the guest.
    // Data sent from the guest appears on fileHandleForWriting."); `setAttachment:`
    // and `setSerialPorts:` take live objects, and the function's contract says
    // `config` is unshared.
    unsafe {
        let attachment =
            VZFileHandleSerialPortAttachment::initWithFileHandleForReading_fileHandleForWriting(
                VZFileHandleSerialPortAttachment::alloc(),
                Some(&read_handle),
                Some(&write_handle),
            );
        let serial = VZVirtioConsoleDeviceSerialPortConfiguration::new();
        serial.setAttachment(Some(&attachment));
        config.setSerialPorts(&NSArray::from_retained_slice(&[Retained::into_super(
            serial,
        )]));
    }

    Ok(AttachedConsole {
        output: ConsoleOutput(File::from(OwnedFd::from(output_read))),
        #[cfg(test)]
        guest_fds,
    })
}

/// Builds and validates the configuration. On an error everything built so far
/// drops here, the console's four descriptors included.
pub(crate) fn build_configuration(
    spec: &VmSpec<'_>,
) -> Result<(Retained<VZVirtualMachineConfiguration>, ConsoleOutput), AvfError> {
    let kernel = file_url("boot loader", spec.kernel)?;
    let initrd = file_url("boot loader", spec.initrd)?;

    // SAFETY: documented constructors and setters on objects this function created
    // and has not shared; `Retained` balances each allocation. Each array setter
    // copies its array and retains the device, and each device retains what it was
    // initialized with, so nothing here outlives the configuration by accident.
    unsafe {
        let config = VZVirtualMachineConfiguration::new();
        config.setCPUCount(spec.cpus);
        config.setMemorySize(spec.memory_bytes);
        config.setPlatform(&VZGenericPlatformConfiguration::new());

        let boot = VZLinuxBootLoader::initWithKernelURL(VZLinuxBootLoader::alloc(), &kernel);
        boot.setInitialRamdiskURL(Some(&initrd));
        boot.setCommandLine(&NSString::from_str(spec.cmdline));
        config.setBootLoader(Some(&boot));

        let root = root_disk_attachment(spec.rootdisk)?;
        let mut disks = vec![Retained::into_super(
            VZVirtioBlockDeviceConfiguration::initWithAttachment(
                VZVirtioBlockDeviceConfiguration::alloc(),
                &root,
            ),
        )];
        if let Some(image) = &spec.harness_image {
            let attachment = disk_attachment(
                image.path,
                false,
                image.caching.binding(),
                image.sync.binding(),
            )?;
            disks.push(Retained::into_super(
                VZVirtioBlockDeviceConfiguration::initWithAttachment(
                    VZVirtioBlockDeviceConfiguration::alloc(),
                    &attachment,
                ),
            ));
        }
        config.setStorageDevices(&NSArray::from_retained_slice(&disks));

        let socket = VZVirtioSocketDeviceConfiguration::new();
        config.setSocketDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            socket,
        )]));

        let entropy = VZVirtioEntropyDeviceConfiguration::new();
        config.setEntropyDevices(&NSArray::from_retained_slice(&[Retained::into_super(
            entropy,
        )]));

        let console = attach_console(&config)?;

        let mut shares = Vec::with_capacity(spec.shares.len());
        for share in spec.shares {
            let host = file_url("shared directory", share.host)?;
            let tag = NSString::from_str(share.tag);
            VZVirtioFileSystemDeviceConfiguration::validateTag_error(&tag).map_err(|e| {
                AvfError::Config {
                    step: "virtio-fs tag",
                    detail: format!("{}: {}", share.tag, describe(&e)),
                }
            })?;
            let directory = VZSharedDirectory::initWithURL_readOnly(
                VZSharedDirectory::alloc(),
                &host,
                share.read_only,
            );
            let single = VZSingleDirectoryShare::initWithDirectory(
                VZSingleDirectoryShare::alloc(),
                &directory,
            );
            let device = VZVirtioFileSystemDeviceConfiguration::initWithTag(
                VZVirtioFileSystemDeviceConfiguration::alloc(),
                &tag,
            );
            device.setShare(Some(&single));
            shares.push(Retained::into_super(device));
        }
        config.setDirectorySharingDevices(&NSArray::from_retained_slice(&shares));

        config.validateWithError().map_err(|e| AvfError::Config {
            step: "config validate",
            detail: describe(&e),
        })?;

        Ok((config, console.output))
    }
}
