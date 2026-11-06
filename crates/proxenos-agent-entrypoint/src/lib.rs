// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos agent entrypoint: PID 1 of every native-Linux sandbox.
//!
//! The real logic lives in the `linux` module (Linux-only); `main.rs`
//! is a thin shim that calls `run` (cfg-gated with the module, so no
//! doc link — the item does not exist on non-Linux doc builds). This
//! crate is compiled BOTH as a
//! binary (the sandbox-internal PID 1, cross-built to
//! `{x86_64,aarch64}-unknown-linux-musl`) AND as a library — the library
//! target exists solely to export four all-targets items,
//! [`SECCOMP_ALLOWLIST`], [`CLONE_NAMESPACE_FLAGS`], [`EGRESS_RELAY_ADDR`]
//! and [`AGENT_REFUSAL_FILENAME`], so `proxenos-sandbox`
//! can dev-depend on it for lockstep tests without pulling this crate's
//! Linux-only dependencies (landlock / seccompiler / prost) into its own
//! build. On Linux it also exports the `/run/proxenos` writer
//! (`publish_run_file`, hidden from the docs), for ONE test there: the
//! guest run dir's tmpfs size is pinned against this writer's own page use,
//! not a model of it.
//!
//! Everything that touches those dependencies stays behind
//! `#[cfg(target_os = "linux")]`, so the library still compiles on macOS
//! and Windows hosts (where only the bare `SECCOMP_ALLOWLIST` slice is
//! materialized).

/// The canonical in-guest seccomp allow-list, by syscall NAME.
///
/// This is the single source of truth for the allow-list *names* on the
/// entrypoint side of the boundary. Two lockstep tests keep it honest:
///
/// - `proxenos-sandbox`'s `seccomp::tests` asserts this set equals the
///   OCI-path allow-list `seccomp::allowed_syscalls()` — so the container
///   tier (libseccomp via the OCI spec) and the micro-VM tier (this crate's
///   in-guest `seccomp_filter`) can never drift apart.
/// - This crate's own `seccomp_filter` tests (Linux-only) assert that the
///   x86_64-resolvable subset plus the known-x86_64-absent names together
///   account for exactly this list — so a name added here is either given a
///   `libc::SYS_*` number or explicitly classified as x86_64-absent.
///
/// The names mirror `crates/proxenos-sandbox/src/backend/seccomp.rs`'s
/// `allowed_syscalls()` verbatim (a name leaves only by a recorded
/// tightening: future/0159 moved `clone` to the conditional rule both
/// filters give it, keyed on [`CLONE_NAMESPACE_FLAGS`]; the lockstep test is
/// the guard). The entrypoint applies this same allow-list itself inside a
/// Firecracker micro-VM guest, where there is no OCI runtime to install the
/// filter (byzantion/8.2, ADR 0023 decision 5 — the full in-guest MAC
/// stack). On the container tier libcontainer/youki applies the equivalent
/// filter from the OCI spec, so the entrypoint does NOT self-apply there.
pub const SECCOMP_ALLOWLIST: &[&str] = &[
    "execve",
    "execveat",
    "exit",
    "exit_group",
    "fork",
    "vfork",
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
    "getrusage",
    "getrlimit",
    "ugetrlimit",
    "setrlimit",
    "prlimit64",
    "sysinfo",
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
    "futex",
    "futex_time64",
    "futex_waitv",
    "set_tid_address",
    "set_robust_list",
    "get_robust_list",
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
    "uname",
    "gethostname",
    "getrandom",
    "landlock_create_ruleset",
    "landlock_add_rule",
    "landlock_restrict_self",
    "seccomp",
];

/// The seven `CLONE_NEW*` flags of legacy `clone(2)`: `NEWNS` (0x0002_0000),
/// `NEWCGROUP`, `NEWUTS`, `NEWIPC`, `NEWUSER`, `NEWPID` and `NEWNET`
/// (0x0200_0000 through 0x4000_0000). Both Linux seccomp filters allow
/// `clone` only when its flags word has none of these bits, so `clone`
/// cannot create a namespace where `unshare` and `setns` are already denied
/// (future/0159; the mask moby's default profile applies to callers without
/// `CAP_SYS_ADMIN`).
///
/// `CLONE_NEWTIME` (0x80) is deliberately outside it: legacy `clone` reads
/// its low byte as the exit signal (`kernel/fork.c`: `.flags =
/// lower_32_bits(clone_flags) & ~CSIGNAL`), so that bit never reaches the
/// kernel as a flag. Only `clone3` and `unshare` can ask for a time
/// namespace, and both are closed. The kernel reads only the low 32 bits of
/// the flags word, and every bit here is in that half.
///
/// A literal, because this item is all-targets and the crate's `libc`
/// dependency is Linux-only; the in-guest filter's tests assert it equals
/// the OR of the seven `libc::CLONE_NEW*` constants. The in-guest filter
/// reads it; the container tier's OCI profile repeats it as a literal
/// (`proxenos-sandbox` reaches this crate only through a dev edge), and the
/// profile's tests bind that literal to this constant.
pub const CLONE_NAMESPACE_FLAGS: u64 = 0x7E02_0000;

/// The in-sandbox address of the egress relay — the loopback listener
/// this binary's `--daemon` mode binds and the harness's `http(s)_proxy`
/// points at. The `--egress-connect` ProxyCommand mode dials it by this
/// constant rather than by env: an env-sanitizing harness losing
/// `PROXENOS_EGRESS_PROXY` is exactly the case the injected ssh_config
/// stanza exists for (ADR 0037 clause 4). The daemon side defines the
/// same value as `proxenos_sandbox::egress::EGRESS_RELAY_ADDR`; the
/// lockstep test there keeps the two from drifting.
pub const EGRESS_RELAY_ADDR: &str = "127.0.0.2:3128";

/// The refusal notice's file name under the guest's `/run/proxenos`
/// (gortyn/6.2): the entrypoint writes it there from a tag-18 frame on the
/// VM tiers. The container tier's daemon writes the same name into the
/// sandbox's control directory as `proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME`;
/// the lockstep test there keeps the two from drifting.
pub const AGENT_REFUSAL_FILENAME: &str = "agent-refusal";

/// The egress refusal notice's file name under the guest's `/run/proxenos`
/// (`future/0214`): the entrypoint writes it there from a tag-21 frame on the
/// VM tiers. The container tier's daemon writes the same name into the
/// sandbox's control directory as
/// `proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME`; the lockstep test
/// there keeps the two from drifting. Never the SSH notice's file.
pub const EGRESS_REFUSAL_FILENAME: &str = "egress-refusal";

// The production handshake is portable; compile its parser tests on every
// host without pulling in the Linux-only sandbox dependencies.
#[cfg(any(target_os = "linux", test))]
mod egress_connect;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
mod reaper;

// x86_64-only: the seccomp allow-list is an x86_64 syscall-number table
// (the macro references `libc::SYS_*` constants that do not all exist on
// aarch64). The applier is needed only by the Firecracker tier, which is
// x86_64 (aarch64-linux Firecracker is future/0051); the aarch64-musl AVF
// guest build never emits the seccomp token, so gating it out is correct and
// keeps that cross-build compiling.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod seccomp_filter;

/// PID-1 entrypoint (Linux-only); the `main.rs` shim provides a stub on
/// other targets. Defined in the crate's `linux` module.
#[cfg(target_os = "linux")]
pub use linux::run;

/// The ONE writer for every file the daemon publishes into a VM guest's
/// `/run/proxenos` (tags 17 and 18), exported for `proxenos-sandbox`'s
/// sizing test only (the gortyn/phase-6 security review's S8): the guest run
/// dir's tmpfs is sized for the largest client files plus a notice REWRITE,
/// whose staging sibling holds a page beside the old notice until the
/// rename, and the test runs this writer at exactly that size. Nothing else
/// outside the crate calls it.
#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use linux::publish_run_file;
