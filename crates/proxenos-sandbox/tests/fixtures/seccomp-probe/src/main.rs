// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Static-pie musl binary that runs inside a Proxenos sandbox via
//! `exec_in` to verify 4.4b's security boundaries hold at runtime.
//!
//! Three subcommands; each exits 0 when the expected denial is
//! observed and 1 otherwise:
//!
//! - `keyctl` — call `keyctl(2)`. The seccomp allow-list omits
//!   `keyctl`/`add_key`/`request_key`, so the call should fail
//!   with `EPERM`.
//! - `etc-write` — open `/etc/passwd` for writing. The landlock
//!   ruleset grants only RO+execute on `/`, so the open should
//!   fail with `EACCES` (or `EROFS` on some kernels — both are
//!   acceptable as denial).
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
        "memhog" => probe_memhog(),
        _ => {
            eprintln!("usage: seccomp-probe <keyctl|etc-write|etc-truncate|memhog>");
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

/// `open("/etc/passwd", O_WRONLY)`. The landlock ruleset grants
/// only `Read|Execute` on the rootfs, so the open should fail
/// with `EACCES`. (Some kernels report `EROFS` instead on a
/// landlock-restricted ro rootfs; treat either as success.)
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
            eprintln!("etc-write: open succeeded; expected EACCES");
            1
        }
    }
}

/// `truncate("/etc/passwd", 0)`. `/etc/passwd` is owner-writable (uid 0,
/// mode 644) so file mode does NOT block this; only landlock's
/// `AccessFs::Truncate` (ABI 3 / kernel 6.2) denies it, with `EACCES`.
/// This is the right that, when ABSENT, lets a "read-only" rootfs file be
/// modified — so a passing probe proves rootless rootfs-RO has mount-RO
/// parity on this kernel. Exit 0 on the expected `EACCES` denial; exit 1
/// if the truncate succeeded (TRUNCATE not enforced). The caller only
/// runs this on kernels new enough to support the right.
fn probe_etc_truncate() -> i32 {
    // SAFETY: truncate(2) takes a C path and an off_t length; both valid.
    let rc = unsafe { libc::truncate(c"/etc/passwd".as_ptr(), 0) };
    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if rc != 0 && (errno == libc::EACCES || errno == libc::EROFS) {
        eprintln!("etc-truncate: errno={errno} as expected (landlock TRUNCATE)");
        0
    } else {
        eprintln!("etc-truncate: unexpected rc={rc} errno={errno}; expected EACCES");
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
