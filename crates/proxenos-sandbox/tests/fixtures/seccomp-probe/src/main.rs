// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Static-pie musl binary that runs inside a Proxenos sandbox via
//! `exec_in` to verify 4.4b's security boundaries hold at runtime.
//!
//! Each subcommand exits 0 when the expected denial is
//! observed and 1 otherwise:
//!
//! - `keyctl` — call `keyctl(2)`. The seccomp allow-list omits
//!   `keyctl`/`add_key`/`request_key`, so the call should fail
//!   with `EPERM`.
//! - `etc-write` — open `/etc/passwd` for writing. The read-only
//!   rootfs mount fails it with `EROFS`; the landlock ruleset
//!   (RO+execute on `/`) beneath it would with `EACCES`. Either is
//!   the expected denial.
//! - `dev-create` — create a file under `/dev`. `/dev` is a writable
//!   tmpfs, so neither the read-only rootfs mount nor file modes stop
//!   it; only the landlock rule on `/` (no `MakeReg`) does, with
//!   `EACCES`. The one landlock proof the read-only rootfs mount
//!   cannot mask (future/0277).
//! - `rootfs-xattr` — `setxattr` and `FS_IOC_SETFLAGS` on a rootfs file.
//!   Landlock cannot restrict either; only the read-only rootfs mount
//!   denies them, with `EROFS` (future/0277).
//! - `proc-write` / `proc-truncate` — open `/proc/self/oom_score_adj`
//!   for writing / `truncate()` it. `/proc` is a writable mount the
//!   process owns that file on, so only landlock's read-only rule on `/`
//!   denies these, with `EACCES` (`WriteFile`; `Truncate`, ABI 3).
//! - `memhog` — allocate 4 MB chunks in a loop. The sandbox's
//!   cgroup memory limit (64 MB in the test) should trigger an
//!   OOM kill before the allocation completes; the binary should
//!   never exit cleanly.
//!
//! Built statically via `--target x86_64-unknown-linux-musl
//! --release` with `+crt-static`. Runtime-free (no tokio, no
//! prost) — just std + libc.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("");
    let exit = match cmd {
        "keyctl" => probe_keyctl(),
        "etc-write" => probe_etc_write(),
        "etc-truncate" => probe_etc_truncate(),
        "dev-create" => probe_dev_create(),
        "rootfs-xattr" => probe_rootfs_xattr(),
        "proc-write" => probe_proc(false),
        "proc-truncate" => probe_proc(true),
        "memhog" => probe_memhog(),
        _ => {
            eprintln!("usage: seccomp-probe <keyctl|etc-write|etc-truncate|dev-create|rootfs-xattr|proc-write|proc-truncate|memhog>");
            2
        }
    };
    std::process::exit(exit);
}

/// `keyctl(KEYCTL_GET_KEYRING_ID, 0)`. With Proxenos's seccomp
/// allow-list this should return -1 with errno `EPERM`. Exit 0 on
/// the expected denial; exit 1 if the call somehow succeeded
/// (which would mean the seccomp filter wasn't applied).
fn probe_keyctl() -> i32 {
    // KEYCTL_GET_KEYRING_ID = 0
    // SAFETY: keyctl(2) takes scalar args; passing 5 zeros is the
    // documented "any keyring, no-create" pattern. Result is a
    // long; -1 plus errno on failure.
    let rc = unsafe { libc::syscall(libc::SYS_keyctl, 0_i64, 0_i64, 0_i64, 0_i64, 0_i64) };
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if rc < 0 && errno == libc::EPERM {
        eprintln!("keyctl: EPERM as expected");
        0
    } else {
        eprintln!("keyctl: unexpected rc={rc} errno={errno} (expected -1 / EPERM)");
        1
    }
}

/// `open("/etc/passwd", O_WRONLY)`. The read-only rootfs mount denies it
/// with `EROFS`; the landlock ruleset (`Read|Execute` on the rootfs) would
/// with `EACCES`. Either is success.
fn probe_etc_write() -> i32 {
    use std::fs::OpenOptions;
    match OpenOptions::new().write(true).open("/etc/passwd") {
        Err(e) => {
            let errno = e.raw_os_error().unwrap_or(0);
            if errno == libc::EACCES || errno == libc::EROFS {
                eprintln!("etc-write: errno={errno} ({}) as expected", e);
                0
            } else {
                eprintln!(
                    "etc-write: unexpected errno={errno} ({}); expected EACCES or EROFS",
                    e
                );
                1
            }
        }
        Ok(_) => {
            eprintln!("etc-write: open succeeded; expected EROFS or EACCES");
            1
        }
    }
}

/// `truncate("/etc/passwd", 0)`. `/etc/passwd` is owner-writable (uid 0,
/// mode 644) so file mode does NOT block this. The read-only rootfs mount
/// denies it with `EROFS` (future/0277); landlock's `AccessFs::Truncate`
/// (ABI 3 / kernel 6.2) would deny it with `EACCES` beneath that. Exit 0 on
/// either denial; exit 1 if the truncate succeeded. The caller only runs
/// this on kernels new enough to support the landlock right.
fn probe_etc_truncate() -> i32 {
    // SAFETY: truncate(2) takes a C path and an off_t length; both valid.
    let rc = unsafe { libc::truncate(c"/etc/passwd".as_ptr(), 0) };
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if rc != 0 && (errno == libc::EACCES || errno == libc::EROFS) {
        eprintln!("etc-truncate: errno={errno} as expected");
        0
    } else {
        eprintln!("etc-truncate: unexpected rc={rc} errno={errno}; expected EROFS or EACCES");
        1
    }
}

/// `open("/dev/proxenos-probe", O_CREAT | O_EXCL | O_WRONLY)`. Exit 0 on
/// `EACCES` (landlock denied the create); exit 1 on success (no landlock
/// on `/dev`) or any other errno — `EROFS` would mean `/dev` is not the
/// writable tmpfs this proof needs.
fn probe_dev_create() -> i32 {
    use std::fs::OpenOptions;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open("/dev/proxenos-probe")
    {
        Err(e) if e.raw_os_error() == Some(libc::EACCES) => {
            eprintln!("dev-create: EACCES as expected (landlock)");
            0
        }
        Err(e) => {
            eprintln!("dev-create: unexpected error {e}; expected EACCES");
            1
        }
        Ok(_) => {
            eprintln!("dev-create: create succeeded; expected EACCES");
            1
        }
    }
}

/// `setxattr("/etc/passwd", "user.proxenos", …)` and an `FS_IOC_SETFLAGS`
/// that re-sets the file's current flags. Both pass the owner check for the
/// sandbox's uid 0 and neither is a landlock right, so only a read-only
/// mount stops them. Exit 0 when both fail `EROFS`; exit 1 otherwise.
fn probe_rootfs_xattr() -> i32 {
    use std::os::fd::AsRawFd as _;
    // SAFETY: valid C strings, a 1-byte value buffer of the stated length.
    let rc = unsafe {
        libc::setxattr(
            c"/etc/passwd".as_ptr(),
            c"user.proxenos".as_ptr(),
            c"x".as_ptr().cast(),
            1,
            0,
        )
    };
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if rc == 0 || errno != libc::EROFS {
        eprintln!("rootfs-xattr: setxattr rc={rc} errno={errno}; expected EROFS");
        return 1;
    }
    let file = match std::fs::File::open("/etc/passwd") {
        Ok(f) => f,
        Err(e) => {
            eprintln!("rootfs-xattr: open /etc/passwd: {e}");
            return 1;
        }
    };
    let mut flags: libc::c_long = 0;
    // SAFETY: FS_IOC_GETFLAGS takes a pointer to a long that outlives the
    // call; the fd is open.
    let get = unsafe { libc::ioctl(file.as_raw_fd(), libc::FS_IOC_GETFLAGS, &mut flags) };
    if get != 0 {
        // Without the current flags, a SETFLAGS would not be a re-set.
        let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        eprintln!("rootfs-xattr: FS_IOC_GETFLAGS rc={get} errno={errno}; cannot test SETFLAGS");
        return 1;
    }
    // SAFETY: as above, for FS_IOC_SETFLAGS with the flags just read.
    let set = unsafe { libc::ioctl(file.as_raw_fd(), libc::FS_IOC_SETFLAGS, &flags) };
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if set == 0 || errno != libc::EROFS {
        eprintln!("rootfs-xattr: FS_IOC_SETFLAGS rc={set} errno={errno}; expected EROFS");
        return 1;
    }
    eprintln!("rootfs-xattr: setxattr and FS_IOC_SETFLAGS EROFS as expected");
    0
}

/// Write-open (or, with `truncate`, `truncate(…, 0)`) the process's own
/// `/proc/self/oom_score_adj`. Exit 0 on `EACCES` (landlock's `WriteFile` /
/// `Truncate` beneath the read-only `/` rule); exit 1 otherwise.
fn probe_proc(truncate: bool) -> i32 {
    let (name, rc) = if truncate {
        // SAFETY: truncate(2) takes a C path and an off_t length; both valid.
        let rc = unsafe { libc::truncate(c"/proc/self/oom_score_adj".as_ptr(), 0) };
        ("proc-truncate", rc)
    } else {
        // SAFETY: open(2) with a valid C path and flags; the fd is closed below.
        let fd = unsafe { libc::open(c"/proc/self/oom_score_adj".as_ptr(), libc::O_WRONLY) };
        if fd >= 0 {
            // SAFETY: fd was just returned by open.
            unsafe { libc::close(fd) };
        }
        ("proc-write", fd.min(0))
    };
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if rc != 0 && errno == libc::EACCES {
        eprintln!("{name}: EACCES as expected (landlock)");
        0
    } else {
        eprintln!("{name}: rc={rc} errno={errno}; expected EACCES");
        1
    }
}

/// Allocate in 4 MB chunks. Each chunk is filled with `0xAA` so
/// every page is fault-touched (forces RSS growth, not just
/// virtual reservation). The sandbox's cgroup memory limit
/// triggers OOM-kill before the loop finishes; this function
/// should never return cleanly.
///
/// Cap at 1 GB total to bound the loop. If we reach 1 GB without
/// being killed, the cgroup limit isn't enforced and the test
/// fails (returns 1).
fn probe_memhog() -> i32 {
    const CHUNK_BYTES: usize = 4 * 1024 * 1024;
    const MAX_CHUNKS: usize = 256;
    let mut chunks: Vec<Vec<u8>> = Vec::with_capacity(MAX_CHUNKS);
    for i in 0..MAX_CHUNKS {
        let chunk = vec![0xAAu8; CHUNK_BYTES];
        chunks.push(chunk);
        if i % 16 == 15 {
            eprintln!(
                "memhog: allocated {} MB",
                ((i + 1) * CHUNK_BYTES) / (1024 * 1024)
            );
        }
    }
    eprintln!("memhog: allocated 1 GB without OOM; cgroup memory limit was not enforced");
    1
}
