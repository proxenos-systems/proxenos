// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos's default seccomp profile for native-Linux sandboxes.
//!
//! [`default_profile`] returns a [`LinuxSeccomp`] value with
//! `default_action = SCMP_ACT_ERRNO(EPERM)` and an explicit allow
//! list of syscalls a sandboxed Rust process needs. **Allow-list,
//! not deny-list:** any syscall not named here returns `EPERM`,
//! which means future kernel additions are denied by default.
//!
//! The list is a Proxenos-tightened subset of Docker's default
//! profile. Notable absences (i.e. denied):
//!
//! - `keyctl`, `add_key`, `request_key` — kernel keyring is a
//!   well-known sandbox-escape vector.
//! - `bpf` — eBPF program loading.
//! - `unshare`, `setns` — namespace manipulation; omitted (denied,
//!   EPERM) since Proxenos uses a flat allow-list rather than
//!   clone/unshare namespace-flag filtering.
//! - `clone3` — NOT allow-listed (it stays unusable), but given an
//!   explicit `ENOSYS` rule rather than the default `EPERM`: glibc's
//!   `pthread_create` (≥2.34) tries `clone3` first and falls back to
//!   the allow-listed `clone` ONLY on `ENOSYS`, so without this a
//!   multithreaded glibc tool (e.g. `git`) dies with `EPERM`. The
//!   clone3 namespace-flag surface stays closed (clone3 never
//!   succeeds). See [`default_profile`].
//! - `ptrace` — debugger attachment.
//! - `kexec_load`, `kexec_file_load`, `init_module`,
//!   `finit_module`, `delete_module`, `swapon`, `swapoff`,
//!   `reboot` — administrative operations.
//! - `mount`, `umount`, `umount2`, `pivot_root` — mount-namespace
//!   manipulation. libcontainer applies the seccomp filter
//!   POST-mount-setup
//!   (`libcontainer-0.6.0/src/process/init/process.rs:387`), so
//!   denying these here doesn't break container init.
//! - `io_uring_setup`, `io_uring_enter`, `io_uring_register` — the
//!   io_uring surface area is too large to vet for 4.4b. May be
//!   added when WASM async I/O lands.
//!
//! libcontainer's seccomp init runs after pivot_root, after the
//! capability drop, and immediately before `execve`
//! (`libcontainer-0.6.0/src/process/init/process.rs:387-399` for
//! the `no_new_privileges = true` path Proxenos uses). The filter
//! therefore restricts the sandboxed process and any of its
//! descendants — the container init has already finished its
//! setup work by the time the filter takes effect.
//!
//! Architectures: x86_64 + aarch64. No `x32` (we don't ship for
//! the 32-bit-userspace-on-x86_64 ABI) and no RISC-V (no Proxenos
//! build for that arch yet). If a new arch arrives, expand the
//! private `ARCHITECTURES` constant AND verify each syscall name
//! maps cleanly on that arch.

use oci_spec::OciSpecError;
use oci_spec::runtime::{
    Arch, LinuxSeccomp, LinuxSeccompAction, LinuxSeccompBuilder, LinuxSyscall, LinuxSyscallBuilder,
};

/// Architectures the profile applies to. Adding RISC-V or x32
/// requires reviewing the syscall name list for arch-specific
/// names that don't exist on the new arch.
const ARCHITECTURES: &[Arch] = &[Arch::ScmpArchX86_64, Arch::ScmpArchAarch64];

/// Build the Proxenos default seccomp profile.
///
/// Default action is `EPERM`; the allow list returns `ALLOW`. See
/// the module-level doc for the omission rationale.
pub fn default_profile() -> Result<LinuxSeccomp, OciSpecError> {
    let allow_syscall: LinuxSyscall = LinuxSyscallBuilder::default()
        .names(
            allowed_syscalls()
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        )
        .action(LinuxSeccompAction::ScmpActAllow)
        .build()?;

    // `clone3` returns ENOSYS (not the default EPERM). This does NOT allow
    // `clone3` — it stays unusable — but glibc's `pthread_create` (≥2.34)
    // tries `clone3` first and falls back to the allow-listed `clone` ONLY on
    // ENOSYS; on EPERM it propagates the failure, so multithreaded glibc tools
    // (git's sideband demultiplexer, any worker-thread program) die with
    // "Operation not permitted". Returning ENOSYS makes the fallback fire while
    // keeping the clone3 namespace-flag surface closed. This is exactly what
    // Docker/containerd/podman's default profiles do, and resolves the
    // `live_glibc_fork_pipeline_clone3` watch-item for the THREAD path.
    let clone3_enosys: LinuxSyscall = LinuxSyscallBuilder::default()
        .names(vec!["clone3".to_string()])
        .action(LinuxSeccompAction::ScmpActErrno)
        .errno_ret(libc::ENOSYS as u32)
        .build()?;

    LinuxSeccompBuilder::default()
        .default_action(LinuxSeccompAction::ScmpActErrno)
        .default_errno_ret(libc::EPERM as u32)
        .architectures(ARCHITECTURES.to_vec())
        .syscalls(vec![allow_syscall, clone3_enosys])
        .build()
}

/// The allow list. Sourced from Docker's default profile, with
/// Proxenos additions/removals documented at the module level. The
/// list is intentionally flat: one allow rule with many `names`
/// entries — much faster to load than one rule per name.
fn allowed_syscalls() -> &'static [&'static str] {
    &[
        // ── Process control ──────────────────────────────────────
        "execve",
        "execveat",
        "exit",
        "exit_group",
        "fork",
        "vfork",
        "clone",
        "wait4",
        "waitid",
        "getpid",
        "gettid",
        "getppid",
        "getpgrp",
        "getpgid",
        "setpgid",
        "setsid",
        "getsid",
        "getuid",
        "geteuid",
        "getgid",
        "getegid",
        "setuid",
        "setgid",
        "setreuid",
        "setregid",
        "setresuid",
        "setresgid",
        "getresuid",
        "getresgid",
        "getgroups",
        "setgroups",
        "setpriority",
        "getpriority",
        "capget",
        "capset",
        "prctl",
        "arch_prctl",
        "personality",
        "set_thread_area",
        "get_thread_area",
        // ── Scheduling ───────────────────────────────────────────
        "sched_getaffinity",
        "sched_setaffinity",
        "sched_yield",
        "sched_getparam",
        "sched_setparam",
        "sched_getscheduler",
        "sched_setscheduler",
        "sched_get_priority_min",
        "sched_get_priority_max",
        "sched_rr_get_interval",
        "sched_getattr",
        "sched_setattr",
        "membarrier",
        // ── Time ─────────────────────────────────────────────────
        "gettimeofday",
        "settimeofday",
        "time",
        "clock_gettime",
        "clock_getres",
        "clock_nanosleep",
        "nanosleep",
        "alarm",
        "getitimer",
        "setitimer",
        "times",
        "adjtimex",
        "clock_adjtime",
        // ── Resource limits ──────────────────────────────────────
        "getrusage",
        "getrlimit",
        "ugetrlimit",
        "setrlimit",
        "prlimit64",
        "sysinfo",
        // ── Memory ───────────────────────────────────────────────
        "brk",
        "mmap",
        "mmap2",
        "munmap",
        "mremap",
        "mprotect",
        "madvise",
        "mlock",
        "mlock2",
        "munlock",
        "mlockall",
        "munlockall",
        "msync",
        "mincore",
        "get_mempolicy",
        "set_mempolicy",
        "mbind",
        // ── File I/O ─────────────────────────────────────────────
        "read",
        "write",
        "readv",
        "writev",
        "pread64",
        "pwrite64",
        "preadv",
        "pwritev",
        "preadv2",
        "pwritev2",
        "open",
        "openat",
        "openat2",
        "close",
        "close_range",
        "lseek",
        "_llseek",
        "dup",
        "dup2",
        "dup3",
        "pipe",
        "pipe2",
        "fstat",
        "fstat64",
        "lstat",
        "lstat64",
        "stat",
        "stat64",
        "statx",
        "newfstatat",
        "fstatat64",
        "faccessat",
        "faccessat2",
        "access",
        "fcntl",
        "fcntl64",
        "flock",
        "ioctl",
        "poll",
        "ppoll",
        "pselect6",
        "pselect6_time64",
        "select",
        "_newselect",
        "epoll_create",
        "epoll_create1",
        "epoll_ctl",
        "epoll_ctl_old",
        "epoll_pwait",
        "epoll_pwait2",
        "epoll_wait",
        "epoll_wait_old",
        "eventfd",
        "eventfd2",
        "signalfd",
        "signalfd4",
        "timerfd_create",
        "timerfd_settime",
        "timerfd_settime64",
        "timerfd_gettime",
        "timerfd_gettime64",
        "fadvise64",
        "fadvise64_64",
        "readahead",
        "sync_file_range",
        "splice",
        "tee",
        "vmsplice",
        "copy_file_range",
        // ── Filesystem ───────────────────────────────────────────
        "chdir",
        "fchdir",
        "getcwd",
        "mkdir",
        "mkdirat",
        "rmdir",
        "rename",
        "renameat",
        "renameat2",
        "link",
        "linkat",
        "symlink",
        "symlinkat",
        "unlink",
        "unlinkat",
        "readlink",
        "readlinkat",
        "chmod",
        "fchmod",
        "fchmodat",
        "chown",
        "fchown",
        "fchownat",
        "lchown",
        "umask",
        "utime",
        "utimes",
        "futimesat",
        "utimensat",
        "utimensat_time64",
        "truncate",
        "ftruncate",
        "truncate64",
        "ftruncate64",
        "sync",
        "syncfs",
        "fsync",
        "fdatasync",
        "getdents",
        "getdents64",
        "creat",
        "memfd_create",
        "name_to_handle_at",
        "open_by_handle_at",
        "fallocate",
        "statfs",
        "statfs64",
        "fstatfs",
        "fstatfs64",
        // ── xattr ────────────────────────────────────────────────
        "getxattr",
        "lgetxattr",
        "fgetxattr",
        "listxattr",
        "llistxattr",
        "flistxattr",
        "setxattr",
        "lsetxattr",
        "fsetxattr",
        "removexattr",
        "lremovexattr",
        "fremovexattr",
        // ── Sockets ──────────────────────────────────────────────
        "socket",
        "socketpair",
        "bind",
        "connect",
        "listen",
        "accept",
        "accept4",
        "getsockname",
        "getpeername",
        "sendto",
        "recvfrom",
        "sendmsg",
        "recvmsg",
        "sendmmsg",
        "recvmmsg",
        "send",
        "recv",
        "shutdown",
        "getsockopt",
        "setsockopt",
        // ── Signals ──────────────────────────────────────────────
        "kill",
        "tkill",
        "tgkill",
        "rt_sigaction",
        "rt_sigprocmask",
        "rt_sigsuspend",
        "rt_sigreturn",
        "rt_sigpending",
        "rt_sigtimedwait",
        "rt_sigqueueinfo",
        "rt_tgsigqueueinfo",
        "sigaltstack",
        "pause",
        "restart_syscall",
        // ── Threading ────────────────────────────────────────────
        "futex",
        "futex_time64",
        "futex_waitv",
        "set_tid_address",
        "set_robust_list",
        "get_robust_list",
        // ── IPC ──────────────────────────────────────────────────
        "shmget",
        "shmat",
        "shmdt",
        "shmctl",
        "semget",
        "semop",
        "semtimedop",
        "semctl",
        "msgget",
        "msgsnd",
        "msgrcv",
        "msgctl",
        "mq_open",
        "mq_unlink",
        "mq_timedsend",
        "mq_timedreceive",
        "mq_notify",
        "mq_getsetattr",
        // ── System info / misc ───────────────────────────────────
        "uname",
        "gethostname",
        "getrandom",
        "landlock_create_ruleset",
        "landlock_add_rule",
        "landlock_restrict_self",
        // The seccomp(2) syscall itself: allow it so the
        // entrypoint may apply its own filter on top of ours
        // (defense-in-depth). Cannot be used to weaken the kernel
        // filter chain — additive only.
        "seccomp",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build() -> LinuxSeccomp {
        default_profile().expect("default profile must build")
    }

    fn allow_rule_names(profile: &LinuxSeccomp) -> Vec<String> {
        profile
            .syscalls()
            .as_ref()
            .expect("profile has syscalls")
            .iter()
            .filter(|r| matches!(r.action(), LinuxSeccompAction::ScmpActAllow))
            .flat_map(|r| r.names().iter().cloned())
            .collect()
    }

    #[test]
    fn default_profile_returns_errno_default_action() {
        let p = build();
        assert!(matches!(
            p.default_action(),
            LinuxSeccompAction::ScmpActErrno
        ));
        assert_eq!(p.default_errno_ret(), Some(libc::EPERM as u32));
    }

    #[test]
    fn default_profile_returns_enosys_for_clone3() {
        let p = build();
        // clone3 stays OUT of the allow-list (unusable)...
        assert!(
            !allow_rule_names(&p).iter().any(|n| n == "clone3"),
            "clone3 must not be allow-listed"
        );
        // ...but carries an explicit ENOSYS rule (not the default EPERM) so
        // glibc's pthread_create falls back to the allow-listed clone. Without
        // this, multithreaded glibc tools (git) fail with EPERM.
        let clone3 = p
            .syscalls()
            .as_ref()
            .expect("profile has syscalls")
            .iter()
            .find(|r| r.names().iter().any(|n| n == "clone3"))
            .expect("clone3 must have an explicit rule");
        assert!(matches!(clone3.action(), LinuxSeccompAction::ScmpActErrno));
        assert_eq!(clone3.errno_ret(), Some(libc::ENOSYS as u32));
    }

    #[test]
    fn default_profile_includes_x86_64_and_aarch64() {
        let p = build();
        let archs = p.architectures().as_ref().expect("archs set");
        assert!(archs.contains(&Arch::ScmpArchX86_64));
        assert!(archs.contains(&Arch::ScmpArchAarch64));
        assert!(!archs.contains(&Arch::ScmpArchX32), "x32 must not appear");
    }

    #[test]
    fn default_profile_does_not_allow_keyctl() {
        let p = build();
        let allowed = allow_rule_names(&p);
        for denied in [
            "keyctl",
            "add_key",
            "request_key",
            "bpf",
            "unshare",
            "setns",
            "ptrace",
            "kexec_load",
            "init_module",
            "delete_module",
            "swapon",
            "swapoff",
            "reboot",
            "mount",
            "umount2",
            "pivot_root",
        ] {
            assert!(
                !allowed.iter().any(|n| n == denied),
                "{denied} must not appear in the allow-list"
            );
        }
    }

    #[test]
    fn default_profile_allows_read_and_clock_nanosleep() {
        let p = build();
        let allowed = allow_rule_names(&p);
        for required in [
            "read",
            "write",
            "openat",
            "close",
            "mmap",
            "mprotect",
            "munmap",
            "futex",
            "clock_nanosleep",
            "epoll_wait",
            "execve",
            "exit_group",
            "rt_sigaction",
            "rt_sigprocmask",
            "set_tid_address",
            "landlock_restrict_self",
        ] {
            assert!(
                allowed.iter().any(|n| n == required),
                "{required} must appear in the allow-list"
            );
        }
    }

    /// Lockstep (byzantion/8.2): the container-tier OCI allow-list
    /// (`allowed_syscalls()`, installed by libcontainer/youki from the OCI
    /// spec) and the micro-VM-tier in-guest allow-list
    /// (`proxenos_agent_entrypoint::SECCOMP_ALLOWLIST`, installed by the
    /// entrypoint itself inside a Firecracker guest — there is no OCI runtime
    /// there) MUST name exactly the same syscalls: a Firecracker sandbox must
    /// be neither more nor less seccomp-confined than a youki container. This
    /// binds the two lists so neither can drift — adding a syscall to one
    /// side fails this test until it is added to the other. (The entrypoint
    /// crate separately asserts, Linux-only, that its list partitions into
    /// the x86_64-resolvable subset plus the known-x86_64-absent names.)
    #[test]
    fn in_guest_allowlist_matches_the_oci_allowlist() {
        use std::collections::BTreeSet;
        let oci: BTreeSet<&str> = allowed_syscalls().iter().copied().collect();
        assert_eq!(
            allowed_syscalls().len(),
            oci.len(),
            "duplicate syscall name in allowed_syscalls()"
        );
        let in_guest: BTreeSet<&str> = proxenos_agent_entrypoint::SECCOMP_ALLOWLIST
            .iter()
            .copied()
            .collect();
        assert_eq!(
            oci,
            in_guest,
            "the OCI (container) and in-guest (Firecracker) seccomp allow-lists diverged \
             (only in OCI: {:?}; only in-guest: {:?})",
            oci.difference(&in_guest).collect::<Vec<_>>(),
            in_guest.difference(&oci).collect::<Vec<_>>(),
        );
    }
}
