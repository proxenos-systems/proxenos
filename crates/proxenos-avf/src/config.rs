// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The VM configuration build and the console that closes with it.

use crate::error::AvfError;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSError, NSFileHandle, NSString, NSURL};
use objc2_virtualization::{
    VZDiskImageStorageDeviceAttachment, VZFileHandleSerialPortAttachment,
    VZGenericPlatformConfiguration, VZLinuxBootLoader, VZSharedDirectory, VZSingleDirectoryShare,
    VZVirtioBlockDeviceConfiguration, VZVirtioConsoleDeviceSerialPortConfiguration,
    VZVirtioEntropyDeviceConfiguration, VZVirtioFileSystemDeviceConfiguration,
    VZVirtioSocketDeviceConfiguration, VZVirtualMachineConfiguration,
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

/// The host's read end of the guest console (`hvc0`). It reaches EOF once the VM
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

fn describe(err: &NSError) -> String {
    format!(
        "{} (domain {} code {})",
        err.localizedDescription(),
        err.domain(),
        err.code()
    )
}

pub(crate) fn describe_error(err: &NSError) -> String {
    describe(err)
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

/// Builds the virtio console onto `config`: two pipes, whose guest-facing ends the
/// framework objects own and whose host ends are adopted here, before anything
/// fallible can run. The unused input writer closes at once, so the guest reads EOF
/// on `hvc0`; the output reader goes back to the caller as [`ConsoleOutput`].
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
    let rootdisk = file_url("disk image", spec.rootdisk)?;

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

        let attachment = VZDiskImageStorageDeviceAttachment::initWithURL_readOnly_error(
            VZDiskImageStorageDeviceAttachment::alloc(),
            &rootdisk,
            true,
        )
        .map_err(|e| AvfError::Config {
            step: "disk image",
            detail: describe(&e),
        })?;
        let disk = VZVirtioBlockDeviceConfiguration::initWithAttachment(
            VZVirtioBlockDeviceConfiguration::alloc(),
            &attachment,
        );
        config.setStorageDevices(&NSArray::from_retained_slice(&[Retained::into_super(disk)]));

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
