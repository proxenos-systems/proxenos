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
//!   EPERM).
//! - `clone` with any `CLONE_NEW*` flag — the same namespace surface
//!   through `clone(2)`. `clone` is NOT in the flat allow rule; it has its
//!   own `ALLOW` rule that matches only when the flags word carries none of
//!   the seven namespace bits (`(flags & 0x7E020000) == 0`, the mask moby's
//!   default profile applies to callers without `CAP_SYS_ADMIN`), so a fork
//!   or a thread passes and a namespace request falls to the `EPERM`
//!   default, as `unshare` does (future/0159). See [`default_profile`].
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
//!   (`libcontainer-0.7.0/src/process/init/process.rs:404`), so
//!   denying these here doesn't break container init.
//! - `io_uring_setup`, `io_uring_enter`, `io_uring_register` — the
//!   io_uring surface area is too large to vet for 4.4b. May be
//!   added when WASM async I/O lands.
//!
//! libcontainer's seccomp init runs after pivot_root, after the
//! capability drop, and immediately before `execve`
//! (`libcontainer-0.7.0/src/process/init/process.rs:402-413` for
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
    Arch, LinuxSeccomp, LinuxSeccompAction, LinuxSeccompArgBuilder, LinuxSeccompBuilder,
    LinuxSeccompOperator, LinuxSyscall, LinuxSyscallBuilder,
};

/// Architectures the profile applies to. Adding RISC-V or x32
/// requires reviewing the syscall name list for arch-specific
/// names that don't exist on the new arch.
const ARCHITECTURES: &[Arch] = &[Arch::ScmpArchX86_64, Arch::ScmpArchAarch64];

/// The seven `CLONE_NEW*` flags of legacy `clone(2)`. The same value as
/// `proxenos_agent_entrypoint::CLONE_NAMESPACE_FLAGS`, which the in-guest
/// filter reads; this crate reaches that one only through a dev edge, so the
/// tests bind this literal to it.
const CLONE_NAMESPACE_FLAGS: u64 = 0x7E02_0000;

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
    // Docker/containerd/podman's default profiles do. The micro-VM guest's own
    // filter answers the same, which
    // `a_thread_and_a_spawn_work_under_the_armed_in_guest_stack` pins.
    let clone3_enosys: LinuxSyscall = LinuxSyscallBuilder::default()
        .names(vec!["clone3".to_string()])
        .action(LinuxSeccompAction::ScmpActErrno)
        .errno_ret(libc::ENOSYS as u32)
        .build()?;

    // `clone` is allowed only when its flags word (argument 0 on x86_64 and
    // aarch64) has no `CLONE_NEW*` bit; anything else falls to the `EPERM`
    // default, as `unshare` does. Three things about libcontainer 0.7.0's
    // loader make this exact shape load-bearing:
    // - its `MaskedEq` takes the MASK from `valueTwo` and the datum from
    //   `value` (`seccomp/mod.rs` `translate_op`, libseccomp's
    //   `ScmpArgCompare::new`), the reverse of moby's and runc's JSON, where
    //   `value` is the mask. Swapped, the loaded rule matches EVERY `clone`, a
    //   silent loosening (measured on odin, 2026-11-03: splice S3 of T13j's
    //   batches let a nested `clone(CLONE_NEWUSER)` succeed in a container).
    //   Reading `translate_op` alone suggests the opposite (`(flags & 0) ==
    //   0x7E020000`, never true, so no `clone` passes); the LOADED filter is
    //   what was measured, so trust the measurement over that reading;
    //   `default_profile_allows_clone_only_without_namespace_flags`,
    //   `profile_as_loaded_refuses_clone_namespace_flags` and
    //   `seccomp_blocks_clone_namespace_flags` catch it;
    // - it silently DROPS a rule whose action equals the default action, so
    //   a deny-shaped `ERRNO(EPERM)` rule here would load as nothing; this
    //   rule is an `ALLOW`;
    // - it ANDs `args` entries only when each names a different argument; if
    //   any two name the SAME one, every entry becomes its own rule (ORed;
    //   0.6.0 always did this), so the rule has exactly one.
    let clone_without_namespaces: LinuxSyscall = LinuxSyscallBuilder::default()
        .names(vec!["clone".to_string()])
        .action(LinuxSeccompAction::ScmpActAllow)
        .args(vec![
            LinuxSeccompArgBuilder::default()
                .index(0usize)
                .value(0u64)
                .value_two(CLONE_NAMESPACE_FLAGS)
                .op(LinuxSeccompOperator::ScmpCmpMaskedEq)
                .build()?,
        ])
        .build()?;

    LinuxSeccompBuilder::default()
        .default_action(LinuxSeccompAction::ScmpActErrno)
        .default_errno_ret(libc::EPERM as u32)
        .architectures(ARCHITECTURES.to_vec())
        .syscalls(vec![allow_syscall, clone3_enosys, clone_without_namespaces])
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
        // `clone` is not here: it has its own conditional rule in
        // `default_profile` (no `CLONE_NEW*` flag).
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

    /// `clone` has exactly one rule, in the one shape libcontainer 0.7.0
    /// loads as written: an `ALLOW` (a rule whose action equals the default
    /// is dropped at load), one arg (several on one argument would be ORed), `MaskedEq` with
    /// the mask in `valueTwo` and the datum 0 in `value` (libcontainer's
    /// operand order, the reverse of moby's JSON). Pin (i'),
    /// `profile_as_loaded_refuses_clone_namespace_flags`, proves the same
    /// against the loaded filter.
    #[test]
    fn default_profile_allows_clone_only_without_namespace_flags() {
        let p = build();
        assert!(
            !allowed_syscalls().contains(&"clone"),
            "clone must not be in the flat allow rule: there it matches with any flags"
        );
        let rules: Vec<&LinuxSyscall> = p
            .syscalls()
            .as_ref()
            .expect("profile has syscalls")
            .iter()
            .filter(|r| r.names().iter().any(|n| n == "clone"))
            .collect();
        assert_eq!(rules.len(), 1, "exactly one rule names clone");
        let rule = rules[0];
        assert_eq!(
            rule.names(),
            &vec!["clone".to_string()],
            "clone's rule names only clone"
        );
        assert!(matches!(rule.action(), LinuxSeccompAction::ScmpActAllow));
        assert_ne!(
            rule.action(),
            p.default_action(),
            "a rule with the default action is dropped by libcontainer at load"
        );
        let args = rule.args().as_ref().expect("clone's rule is conditional");
        assert_eq!(
            args.len(),
            1,
            "one arg: libcontainer ORs several on one argument"
        );
        let arg = args[0];
        assert_eq!(
            arg.index(),
            0,
            "clone's flags are argument 0 on x86_64 and aarch64"
        );
        assert_eq!(arg.op(), LinuxSeccompOperator::ScmpCmpMaskedEq);
        assert_eq!(arg.value(), 0, "libcontainer's datum: no namespace bit set");
        assert_eq!(
            arg.value_two(),
            Some(proxenos_agent_entrypoint::CLONE_NAMESPACE_FLAGS),
            "libcontainer's mask is valueTwo, and it is the in-guest filter's mask"
        );
    }

    /// The mask covers each `CLONE_NEW*` flag and none of the flags glibc
    /// and musl pass for fork, threads and posix_spawn, nor the exit-signal
    /// byte.
    #[test]
    #[allow(clippy::unnecessary_cast)] // the flags are c_int; widen to the u64 mask
    fn clone_namespace_mask_covers_each_namespace_flag_and_no_process_flag() {
        for (name, bit) in [
            ("CLONE_NEWNS", libc::CLONE_NEWNS),
            ("CLONE_NEWCGROUP", libc::CLONE_NEWCGROUP),
            ("CLONE_NEWUTS", libc::CLONE_NEWUTS),
            ("CLONE_NEWIPC", libc::CLONE_NEWIPC),
            ("CLONE_NEWUSER", libc::CLONE_NEWUSER),
            ("CLONE_NEWPID", libc::CLONE_NEWPID),
            ("CLONE_NEWNET", libc::CLONE_NEWNET),
        ] {
            assert_ne!(
                CLONE_NAMESPACE_FLAGS & bit as u32 as u64,
                0,
                "{name} outside the mask"
            );
        }
        for (name, bit) in [
            ("CLONE_VM", libc::CLONE_VM),
            ("CLONE_FS", libc::CLONE_FS),
            ("CLONE_FILES", libc::CLONE_FILES),
            ("CLONE_SIGHAND", libc::CLONE_SIGHAND),
            ("CLONE_VFORK", libc::CLONE_VFORK),
            ("CLONE_THREAD", libc::CLONE_THREAD),
            ("CLONE_SYSVSEM", libc::CLONE_SYSVSEM),
            ("CLONE_SETTLS", libc::CLONE_SETTLS),
            ("CLONE_PARENT_SETTID", libc::CLONE_PARENT_SETTID),
            ("CLONE_CHILD_CLEARTID", libc::CLONE_CHILD_CLEARTID),
            ("CLONE_CHILD_SETTID", libc::CLONE_CHILD_SETTID),
            ("CLONE_DETACHED", libc::CLONE_DETACHED),
            ("CSIGNAL", libc::CSIGNAL),
        ] {
            assert_eq!(
                CLONE_NAMESPACE_FLAGS & bit as u32 as u64,
                0,
                "{name} inside the mask"
            );
        }
    }

    /// Pin (i'): the profile AS LOADED by libcontainer refuses `clone` with
    /// any `CLONE_NEW*` flag and passes fork, thread and posix_spawn flags.
    /// The shape test above cannot see a rule libcontainer drops or reads
    /// with swapped operands; this loads the real profile through
    /// `libcontainer::seccomp::initialize_seccomp`, the production loader, in
    /// a child re-exec of this test binary (loading jails the caller, and a
    /// fork of the threaded test process could not allocate safely).
    ///
    /// The rows: `CLONE_SIGHAND` without `CLONE_VM` makes the kernel refuse
    /// `clone` with `EINVAL` in `copy_process`'s first flag checks, before
    /// any capability or namespace work and with no child created, so
    /// `clone(CLONE_NEW* | CLONE_SIGHAND)` answers `EPERM` only when the
    /// filter refuses the bit, whatever the host's userns policy; the
    /// process flag sets made invalid the same way must answer `EINVAL`
    /// (they reached the kernel). Then a real fork, a thread, and `clone3`'s
    /// `ENOSYS`.
    #[test]
    fn profile_as_loaded_refuses_clone_namespace_flags() {
        const CHILD: &str = "PROXENOS_TEST_SECCOMP_LOAD_CHILD";
        if std::env::var_os(CHILD).is_some() {
            loaded_profile_child();
        }
        let exe = std::env::current_exe().expect("test binary path");
        let out = std::process::Command::new(exe)
            .args([
                "backend::seccomp::tests::profile_as_loaded_refuses_clone_namespace_flags",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            // The profile does not allow `rseq`. A process exec'd under the
            // filter (every container workload) has glibc's startup `rseq`
            // registration refused, and glibc then never registers threads.
            // This child loads the filter AFTER glibc registered its main
            // thread, so a new thread's registration would be refused and
            // glibc would abort ("rseq registration failed"). Turning the
            // registration off restores the production order's behaviour.
            .env("GLIBC_TUNABLES", "glibc.pthread.rseq=0")
            .output()
            .expect("re-exec the test binary");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("loaded-profile: every row as expected"),
            "the child did not report every row as expected (status {:?}); stderr:\n{stderr}",
            out.status
        );
    }

    /// The re-exec'd child of `profile_as_loaded_refuses_clone_namespace_flags`:
    /// load the profile on this thread, run the rows, report, exit.
    #[allow(clippy::unnecessary_cast)] // the flags are c_int; widen to the c_ulong argument
    fn loaded_profile_child() -> ! {
        // Production loads with no_new_privileges set (`oci_spec.rs`), and
        // libcontainer clears libseccomp's own NNP attribute, so an
        // unprivileged load needs it set first.
        // SAFETY: prctl(PR_SET_NO_NEW_PRIVS, 1) takes scalar arguments only.
        assert_eq!(
            unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) },
            0
        );
        libcontainer::seccomp::initialize_seccomp(&build())
            .expect("libcontainer loads the profile");

        let sighand = libc::CLONE_SIGHAND as u32 as u64;
        let thread_set = (libc::CLONE_VM
            | libc::CLONE_FS
            | libc::CLONE_FILES
            | libc::CLONE_THREAD
            | libc::CLONE_SYSVSEM
            | libc::CLONE_SETTLS
            | libc::CLONE_PARENT_SETTID
            | libc::CLONE_CHILD_CLEARTID
            | libc::CLONE_DETACHED) as u32 as u64;
        let rows: [(&str, u64, i32); 11] = [
            (
                "CLONE_NEWNS",
                libc::CLONE_NEWNS as u32 as u64 | sighand,
                libc::EPERM,
            ),
            (
                "CLONE_NEWCGROUP",
                libc::CLONE_NEWCGROUP as u32 as u64 | sighand,
                libc::EPERM,
            ),
            (
                "CLONE_NEWUTS",
                libc::CLONE_NEWUTS as u32 as u64 | sighand,
                libc::EPERM,
            ),
            (
                "CLONE_NEWIPC",
                libc::CLONE_NEWIPC as u32 as u64 | sighand,
                libc::EPERM,
            ),
            (
                "CLONE_NEWUSER",
                libc::CLONE_NEWUSER as u32 as u64 | sighand,
                libc::EPERM,
            ),
            (
                "CLONE_NEWPID",
                libc::CLONE_NEWPID as u32 as u64 | sighand,
                libc::EPERM,
            ),
            (
                "CLONE_NEWNET",
                libc::CLONE_NEWNET as u32 as u64 | sighand,
                libc::EPERM,
            ),
            ("CLONE_SIGHAND alone", sighand, libc::EINVAL),
            ("thread set without SIGHAND", thread_set, libc::EINVAL),
            (
                "posix_spawn set with THREAD",
                (libc::CLONE_VM | libc::CLONE_VFORK | libc::CLONE_THREAD | libc::SIGCHLD) as u32
                    as u64,
                libc::EINVAL,
            ),
            (
                "fork set with SIGHAND",
                (libc::CLONE_CHILD_SETTID | libc::CLONE_CHILD_CLEARTID | libc::SIGCHLD) as u32
                    as u64
                    | sighand,
                libc::EINVAL,
            ),
        ];
        let mut ok = true;
        for (label, flags, want) in rows {
            // SAFETY: legacy clone with a null stack; every row is refused
            // (EINVAL by the kernel or EPERM by the filter), so no child is
            // created; were one created anyway, it `_exit`s at once.
            let rc = unsafe { libc::syscall(libc::SYS_clone, flags, 0usize, 0usize) };
            if rc == 0 {
                // SAFETY: async-signal-safe exit of an unexpected child.
                unsafe { libc::_exit(0) };
            }
            let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            let good = rc == -1 && errno == want;
            ok &= good;
            eprintln!("loaded-profile: {label}: rc={rc} errno={errno} want={want} ok={good}");
        }
        // SAFETY: fork-like clone (no CLONE_VM, null stack); the child only
        // `_exit`s.
        let pid = unsafe { libc::syscall(libc::SYS_clone, libc::SIGCHLD as u64, 0usize, 0usize) };
        if pid == 0 {
            // SAFETY: async-signal-safe exit of the forked child.
            unsafe { libc::_exit(0) };
        }
        let mut status = 0;
        // SAFETY: waitpid on our own child with a valid status pointer.
        let reaped = pid > 0
            && unsafe { libc::waitpid(pid as libc::pid_t, &mut status, 0) } == pid as libc::pid_t;
        ok &= reaped;
        eprintln!("loaded-profile: fork: pid={pid} reaped={reaped}");
        let thread = std::thread::spawn(|| 7).join();
        ok &= matches!(thread, Ok(7));
        eprintln!("loaded-profile: thread: {}", matches!(thread, Ok(7)));
        // SAFETY: clone3 with a null args pointer and size 0: the kernel
        // would refuse it with EINVAL before creating anything.
        let rc = unsafe { libc::syscall(libc::SYS_clone3, 0usize, 0usize) };
        let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        ok &= rc == -1 && errno == libc::ENOSYS;
        eprintln!(
            "loaded-profile: clone3: rc={rc} errno={errno} want={}",
            libc::ENOSYS
        );
        if ok {
            eprintln!("loaded-profile: every row as expected");
        }
        std::process::exit(if ok { 0 } else { 1 });
    }
}
