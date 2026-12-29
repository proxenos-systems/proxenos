// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-guest seccomp allow-list application for the Firecracker micro-VM
//! tier (byzantion/8.2, ADR 0023 decision 5).
//!
//! Inside a **Firecracker** micro-VM there is no OCI runtime — so the
//! entrypoint installs the allow-list itself, as PID 1, before dispatching any
//! exec. seccomp filters and `no_new_privs` are inherited across `execve`
//! and `clone`, so every harness child the entrypoint spawns inherits the
//! jail.
//!
//! The AVF (macOS) and HCS (Windows) guests deliberately do NOT install an
//! in-guest seccomp filter today (the VM boundary is the isolation there);
//! only the Firecracker backend emits the `proxenos.seccomp=allowlist`
//! kernel-cmdline token that arms this path (`docs/future/0011`).
//!
//! **`clone3`.** `clone3` gets a THIRD outcome —
//! `ENOSYS`, not the `EPERM` default — so glibc ≥ 2.34 `pthread_create` falls
//! back to the allow-listed `clone` instead of aborting. `seccompiler` is a
//! two-action-per-filter model, so [`apply_allowlist`] installs TWO stacked
//! filters for it (allow-list, then a `clone3`→`ENOSYS` override);
//! the ordering rationale is on that function. Note the name-set test
//! CANNOT catch a `clone3` regression (`clone3` is not in the allow-list), so
//! the `clone3_returns_enosys_after_arming` test proves it behaviorally.
//!
//! **Name↔number integrity.** [`PRESENT_SYSCALLS`] is built by the
//! [`sys_table!`] macro, which pairs `stringify!(SYS_x)` with `libc::SYS_x`
//! — both derive from a single `SYS_x` identifier token, so a mis-pairing
//! (a name bound to the wrong number) cannot compile. The 22 allow-list
//! names with no x86_64 syscall number (32-bit/compat/`*_time64`/
//! socketcall-era) are listed in `ABSENT_ON_X86_64` (test-only); a
//! Linux-only unit test asserts `PRESENT ∪ ABSENT` equals
//! [`crate::SECCOMP_ALLOWLIST`] exactly, so every canonical name is either
//! given a number or explicitly classified absent. x86_64 only (the
//! Firecracker guest is x86_64; aarch64-linux is `future/0051`).
//!
//! **`clone` namespace flags.** `clone` is not in the flat allow-list.
//! Filter A allows it only when its flags word has no `CLONE_NEW*` bit
//! ([`crate::CLONE_NAMESPACE_FLAGS`]), so a fork or a thread passes and a
//! namespace request gets Filter A's `EPERM`, as `unshare` and `setns` do
//! (future/0159), and an exec, though guest root, holds no capability
//! (`future/0182`).
//! `clone_with_a_namespace_flag_returns_eperm_after_arming` proves it
//! behaviorally.
//!
//! **Terminal ioctls.** The allow-list names `ioctl` with any arguments.
//! A third stacked filter also
//! refuses [`DENIED_TTY_IOCTLS`] with `EPERM`: `TIOCSTI` (inject
//! input into a terminal), `TIOCCONS` (take over the console) and
//! `TIOCLINUX`. It narrows an allowed syscall by one argument; it adds none.

use std::collections::BTreeMap;

use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, TargetArch,
};

/// The `ioctl` requests the in-guest filter refuses with `EPERM`, whatever
/// the descriptor. A Firecracker
/// exec holds no capability since `future/0182`; before that, #459's
/// review showed live one process typing into another's terminal
/// (`TIOCSTI`) and redirecting PID 1's console (`TIOCCONS`).
/// `TIOCLINUX` (the virtual-console multiplexer) goes with them: nothing in
/// a sandbox drives a VT.
#[allow(clippy::unnecessary_cast)] // the request type is c_int on musl, c_ulong on glibc
pub(crate) const DENIED_TTY_IOCTLS: [(&str, u64); 3] = [
    ("TIOCSTI", libc::TIOCSTI as u64),
    ("TIOCCONS", libc::TIOCCONS as u64),
    ("TIOCLINUX", libc::TIOCLINUX as u64),
];

/// Pair each `SYS_<name>` identifier with its `libc::SYS_<name>` number,
/// deriving the display name via `stringify!` from the SAME token — so the
/// name and the number can never disagree (a typo fails to compile: there
/// is no `libc::SYS_<typo>`).
macro_rules! sys_table {
    ($($id:ident),+ $(,)?) => {
        &[$((stringify!($id), ::libc::$id as i64)),+]
    };
}

/// The allow-list as `(SYS_-prefixed name, x86_64 syscall number)` pairs —
/// the 265 members of [`crate::SECCOMP_ALLOWLIST`] that have an x86_64
/// `libc::SYS_*` constant. The remaining 22 names are `ABSENT_ON_X86_64`.
/// `clone` is in neither: Filter A gives it its own conditional rule (see
/// [`build_allowlist_program`]).
///
/// `set_thread_area` / `get_thread_area` / `epoll_ctl_old` / `epoll_wait_old`
/// reserve x86_64 syscall numbers that resolve to `sys_ni_syscall`
/// (`ENOSYS`) — they are harmless allow-rules that never match a real call.
#[allow(clippy::unnecessary_cast)] // `c_long as i64` is a no-op on 64-bit but keeps the macro arch-agnostic
const PRESENT_SYSCALLS: &[(&str, i64)] = sys_table!(
    SYS_execve,
    SYS_execveat,
    SYS_exit,
    SYS_exit_group,
    SYS_fork,
    SYS_vfork,
    SYS_wait4,
    SYS_waitid,
    SYS_getpid,
    SYS_gettid,
    SYS_getppid,
    SYS_getpgrp,
    SYS_getpgid,
    SYS_setpgid,
    SYS_setsid,
    SYS_getsid,
    SYS_getuid,
    SYS_geteuid,
    SYS_getgid,
    SYS_getegid,
    SYS_setuid,
    SYS_setgid,
    SYS_setreuid,
    SYS_setregid,
    SYS_setresuid,
    SYS_setresgid,
    SYS_getresuid,
    SYS_getresgid,
    SYS_getgroups,
    SYS_setgroups,
    SYS_setpriority,
    SYS_getpriority,
    SYS_capget,
    SYS_capset,
    SYS_prctl,
    SYS_arch_prctl,
    SYS_personality,
    SYS_set_thread_area,
    SYS_get_thread_area,
    SYS_sched_getaffinity,
    SYS_sched_setaffinity,
    SYS_sched_yield,
    SYS_sched_getparam,
    SYS_sched_setparam,
    SYS_sched_getscheduler,
    SYS_sched_setscheduler,
    SYS_sched_get_priority_min,
    SYS_sched_get_priority_max,
    SYS_sched_rr_get_interval,
    SYS_sched_getattr,
    SYS_sched_setattr,
    SYS_membarrier,
    SYS_gettimeofday,
    SYS_settimeofday,
    SYS_time,
    SYS_clock_gettime,
    SYS_clock_getres,
    SYS_clock_nanosleep,
    SYS_nanosleep,
    SYS_alarm,
    SYS_getitimer,
    SYS_setitimer,
    SYS_times,
    SYS_adjtimex,
    SYS_clock_adjtime,
    SYS_getrusage,
    SYS_getrlimit,
    SYS_setrlimit,
    SYS_prlimit64,
    SYS_sysinfo,
    SYS_brk,
    SYS_mmap,
    SYS_munmap,
    SYS_mremap,
    SYS_mprotect,
    SYS_madvise,
    SYS_mlock,
    SYS_mlock2,
    SYS_munlock,
    SYS_mlockall,
    SYS_munlockall,
    SYS_msync,
    SYS_mincore,
    SYS_get_mempolicy,
    SYS_set_mempolicy,
    SYS_mbind,
    SYS_read,
    SYS_write,
    SYS_readv,
    SYS_writev,
    SYS_pread64,
    SYS_pwrite64,
    SYS_preadv,
    SYS_pwritev,
    SYS_preadv2,
    SYS_pwritev2,
    SYS_open,
    SYS_openat,
    SYS_openat2,
    SYS_close,
    SYS_close_range,
    SYS_lseek,
    SYS_dup,
    SYS_dup2,
    SYS_dup3,
    SYS_pipe,
    SYS_pipe2,
    SYS_fstat,
    SYS_lstat,
    SYS_stat,
    SYS_statx,
    SYS_newfstatat,
    SYS_faccessat,
    SYS_faccessat2,
    SYS_access,
    SYS_fcntl,
    SYS_flock,
    SYS_ioctl,
    SYS_poll,
    SYS_ppoll,
    SYS_pselect6,
    SYS_select,
    SYS_epoll_create,
    SYS_epoll_create1,
    SYS_epoll_ctl,
    SYS_epoll_ctl_old,
    SYS_epoll_pwait,
    SYS_epoll_pwait2,
    SYS_epoll_wait,
    SYS_epoll_wait_old,
    SYS_inotify_init,
    SYS_inotify_init1,
    SYS_inotify_add_watch,
    SYS_inotify_rm_watch,
    SYS_eventfd,
    SYS_eventfd2,
    SYS_signalfd,
    SYS_signalfd4,
    SYS_timerfd_create,
    SYS_timerfd_settime,
    SYS_timerfd_gettime,
    SYS_fadvise64,
    SYS_readahead,
    SYS_sync_file_range,
    SYS_splice,
    SYS_tee,
    SYS_vmsplice,
    SYS_copy_file_range,
    SYS_chdir,
    SYS_fchdir,
    SYS_getcwd,
    SYS_mkdir,
    SYS_mkdirat,
    SYS_rmdir,
    SYS_rename,
    SYS_renameat,
    SYS_renameat2,
    SYS_link,
    SYS_linkat,
    SYS_symlink,
    SYS_symlinkat,
    SYS_unlink,
    SYS_unlinkat,
    SYS_readlink,
    SYS_readlinkat,
    SYS_chmod,
    SYS_fchmod,
    SYS_fchmodat,
    SYS_chown,
    SYS_fchown,
    SYS_fchownat,
    SYS_lchown,
    SYS_umask,
    SYS_utime,
    SYS_utimes,
    SYS_futimesat,
    SYS_utimensat,
    SYS_truncate,
    SYS_ftruncate,
    SYS_sync,
    SYS_syncfs,
    SYS_fsync,
    SYS_fdatasync,
    SYS_getdents,
    SYS_getdents64,
    SYS_creat,
    SYS_memfd_create,
    SYS_name_to_handle_at,
    SYS_open_by_handle_at,
    SYS_fallocate,
    SYS_statfs,
    SYS_fstatfs,
    SYS_getxattr,
    SYS_lgetxattr,
    SYS_fgetxattr,
    SYS_listxattr,
    SYS_llistxattr,
    SYS_flistxattr,
    SYS_setxattr,
    SYS_lsetxattr,
    SYS_fsetxattr,
    SYS_removexattr,
    SYS_lremovexattr,
    SYS_fremovexattr,
    SYS_socket,
    SYS_socketpair,
    SYS_bind,
    SYS_connect,
    SYS_listen,
    SYS_accept,
    SYS_accept4,
    SYS_getsockname,
    SYS_getpeername,
    SYS_sendto,
    SYS_recvfrom,
    SYS_sendmsg,
    SYS_recvmsg,
    SYS_sendmmsg,
    SYS_recvmmsg,
    SYS_shutdown,
    SYS_getsockopt,
    SYS_setsockopt,
    SYS_kill,
    SYS_tkill,
    SYS_tgkill,
    SYS_rt_sigaction,
    SYS_rt_sigprocmask,
    SYS_rt_sigsuspend,
    SYS_rt_sigreturn,
    SYS_rt_sigpending,
    SYS_rt_sigtimedwait,
    SYS_rt_sigqueueinfo,
    SYS_rt_tgsigqueueinfo,
    SYS_sigaltstack,
    SYS_pause,
    SYS_restart_syscall,
    SYS_futex,
    SYS_futex_waitv,
    SYS_set_tid_address,
    SYS_set_robust_list,
    SYS_get_robust_list,
    SYS_shmget,
    SYS_shmat,
    SYS_shmdt,
    SYS_shmctl,
    SYS_semget,
    SYS_semop,
    SYS_semtimedop,
    SYS_semctl,
    SYS_msgget,
    SYS_msgsnd,
    SYS_msgrcv,
    SYS_msgctl,
    SYS_mq_open,
    SYS_mq_unlink,
    SYS_mq_timedsend,
    SYS_mq_timedreceive,
    SYS_mq_notify,
    SYS_mq_getsetattr,
    SYS_uname,
    SYS_getrandom,
    SYS_landlock_create_ruleset,
    SYS_landlock_add_rule,
    SYS_landlock_restrict_self,
    SYS_seccomp,
);

/// The [`crate::SECCOMP_ALLOWLIST`] names that have NO x86_64 syscall
/// number (so they get no in-guest BPF rule — they are not callable on
/// x86_64 anyway, so omitting them over-denies nothing). Verified against
/// the x86_64 syscall table + the `libc` crate's x86_64 module: 32-bit /
/// compat `*64` variants, the `*_time64` variants (x86_64 has always been
/// 64-bit-time), the socketcall-era `send`/`recv` (x86_64 has only
/// `sendto`/`recvfrom`), and `gethostname` (a libc wrapper over `uname`,
/// never an x86_64 syscall). Exists only to let the coverage test assert
/// that `PRESENT_SYSCALLS` plus this set account for exactly
/// [`crate::SECCOMP_ALLOWLIST`], so it is `#[cfg(test)]` (no runtime use —
/// the filter is built from `PRESENT_SYSCALLS` alone).
#[cfg(test)]
const ABSENT_ON_X86_64: &[&str] = &[
    "_llseek",
    "_newselect",
    "fadvise64_64",
    "fcntl64",
    "fstat64",
    "fstatat64",
    "fstatfs64",
    "ftruncate64",
    "futex_time64",
    "gethostname",
    "lstat64",
    "mmap2",
    "pselect6_time64",
    "recv",
    "send",
    "stat64",
    "statfs64",
    "timerfd_gettime64",
    "timerfd_settime64",
    "truncate64",
    "ugetrlimit",
    "utimensat_time64",
];

/// Set `PR_SET_NO_NEW_PRIVS` on the calling (PID-1, single-threaded)
/// process.
///
/// Required BEFORE [`apply_allowlist`] and before the entrypoint's landlock
/// pass: an unprivileged `landlock_restrict_self` requires NNP, and
/// `seccompiler::apply_filter` also sets NNP itself — but landlock runs
/// first (see `linux::run`), so the entrypoint sets NNP explicitly here so
/// the landlock pass finds it already set. Inherited across `execve`, so no
/// exec'd child can regain privileges via a set-uid binary. The
/// micro-VM guest has no OCI runtime that would set it, so the entrypoint does.
pub fn set_no_new_privs() -> Result<(), String> {
    // SAFETY: prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) takes only scalar
    // arguments (no pointers) and is a one-way latch. Returns 0 on success.
    let rc = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if rc != 0 {
        return Err(format!(
            "prctl(PR_SET_NO_NEW_PRIVS) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

/// Build and install the in-guest seccomp jail on the calling (PID-1,
/// single-threaded) process. After this returns, every syscall in
/// [`PRESENT_SYSCALLS`] is allowed with any arguments except `ioctl` with a
/// request in [`DENIED_TTY_IOCTLS`]; `clone`, which is not in that table, is
/// allowed only without a `CLONE_NEW*` flag; `clone3` returns `ENOSYS`; and
/// every other syscall (and those three ioctls, and `clone` with a
/// namespace flag) returns `EPERM`.
///
/// **Why two stacked filters.** `seccompiler` is a strict two-action model
/// (one match + one mismatch action per filter), but `clone3` needs a THIRD
/// outcome: `ENOSYS`, not the `EPERM` default. That distinction is load-bearing: glibc ≥ 2.34
/// `pthread_create` / `posix_spawn` probe `clone3` FIRST and fall back to the
/// allow-listed `clone` ONLY on `ENOSYS` (on `EPERM` they abort), so a Node /
/// Claude Code / git harness (all glibc, Debian-trixie) would fail to spawn
/// threads under a plain `EPERM` default. Since
/// one seccompiler filter can't express three actions, we stack two.
///
/// **Order is load-bearing** (seccomp(2): all installed filters run in
/// reverse install order — most-recent first — and for an equal-precedence
/// tie the first-seen filter's data wins):
/// 1. the ALLOW-LIST filter first — `clone3` is NOT allow-listed, so it hits
///    that filter's `EPERM` default (fails safe if step 2 aborts). `clone`
///    with a `CLONE_NEW*` flag also gets `EPERM` here, and ties with nothing:
///    the other two filters return `Allow` for every `clone`;
/// 2. the CLONE3 override after it — installed later ⇒ evaluated earlier ⇒
///    for `clone3`'s `ERRNO`-vs-`ERRNO` tie its `ENOSYS` is what the kernel
///    returns. Its `Allow` default can never re-permit anything the allow-list
///    denied — seccomp only narrows, and `ERRNO` outranks `ALLOW`;
/// 3. the terminal-ioctl override last. It ties with nothing: its `EPERM`
///    for the three requests outranks the `Allow` the other two return for
///    `ioctl`, and its `Allow` default answers `clone3` and everything else
///    below the other two filters' verdicts.
///
/// Must be called AFTER the entrypoint's landlock pass and while still
/// single-threaded (before the control loop spawns any thread), so the jail —
/// inherited across `clone`/`execve` — covers every later thread and every
/// exec'd harness child. `apply_filter` sets `no_new_privs` itself, so this
/// succeeds unprivileged; the guest entrypoint is nonetheless real root, so
/// `CAP_SYS_ADMIN` would suffice too.
pub fn apply_allowlist() -> Result<(), String> {
    // Build BOTH programs before installing EITHER, so a build error can't
    // leave a half-jailed process.
    let allowlist = build_allowlist_program()?;
    let clone3 = build_clone3_enosys_program()?;
    let tty_ioctls = build_tty_ioctl_deny_program()?;

    // Install order is load-bearing (see the doc comment): allow-list FIRST,
    // then the clone3 override. `apply_filter` also runs
    // prctl(PR_SET_NO_NEW_PRIVS, 1) before installing.
    seccompiler::apply_filter(&allowlist)
        .map_err(|e| format!("apply allow-list seccomp filter: {e}"))?;
    seccompiler::apply_filter(&clone3).map_err(|e| format!("apply clone3 seccomp filter: {e}"))?;
    seccompiler::apply_filter(&tty_ioctls)
        .map_err(|e| format!("apply terminal-ioctl seccomp filter: {e}"))?;
    Ok(())
}

/// Filter A — the allow-list. Allow-listed syscalls, and `clone` without a
/// `CLONE_NEW*` flag → `Allow`; everything else (INCLUDING `clone3`,
/// deliberately not allow-listed, and `clone` with a namespace flag) →
/// `Errno(EPERM)`. Split out so a unit test can validate assembly WITHOUT
/// installing the filter (installing it would jail the test runner).
#[allow(clippy::unnecessary_cast)] // SYS_clone is c_long == i64 on x86_64; cast stays arch-agnostic
fn build_allowlist_program() -> Result<BpfProgram, String> {
    // An empty rule vec for a syscall number means "matches regardless of
    // arguments" -> the filter's match action (Allow). Everything not in
    // the map takes the mismatch action (Errno EPERM).
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
    for (_, nr) in PRESENT_SYSCALLS {
        rules.insert(*nr, Vec::new());
    }
    // `clone` matches (Allow) only when its flags word has no `CLONE_NEW*`
    // bit; otherwise it takes the mismatch action (EPERM). A 32-bit compare,
    // because the kernel reads only the low half of legacy `clone`'s flags
    // (`lower_32_bits(clone_flags)` in `kernel/fork.c`) and the mask lies
    // there. Operand order matters: seccompiler masks the VALUE first, so
    // `MaskedEq(0)` with the mask as the value would read `(flags & 0) == 0`
    // and allow every `clone`.
    let no_namespace_flag = SeccompCondition::new(
        0,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::MaskedEq(crate::CLONE_NAMESPACE_FLAGS),
        0,
    )
    .map_err(|e| format!("clone condition: {e}"))?;
    rules.insert(
        libc::SYS_clone as i64,
        vec![SeccompRule::new(vec![no_namespace_flag]).map_err(|e| format!("clone rule: {e}"))?],
    );

    // SeccompFilter::new arg order is (rules, MISMATCH action, MATCH action,
    // arch) — the default/mismatch action comes first. It returns the
    // backend error type; `map_err` bridges it to `String`.
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Errno(libc::EPERM as u32), // default / mismatch: deny with EPERM
        SeccompAction::Allow,                     // match: allow the listed syscalls
        TargetArch::x86_64,
    )
    .map_err(|e| format!("build allow-list filter: {e}"))?;

    filter
        .try_into()
        .map_err(|e| format!("compile allow-list filter to BPF: {e}"))
}

/// Filter B — the `clone3` override. `clone3` → `Errno(ENOSYS)`; EVERYTHING
/// else → `Allow` (defer to filter A). Stacked ON TOP OF (installed AFTER)
/// the allow-list filter; see [`apply_allowlist`] for the ordering rationale.
#[allow(clippy::unnecessary_cast)] // SYS_clone3 is c_long == i64 on x86_64; cast stays arch-agnostic
fn build_clone3_enosys_program() -> Result<BpfProgram, String> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
    rules.insert(libc::SYS_clone3 as i64, Vec::new()); // 435 on x86_64 (gnu + musl)

    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Allow, // mismatch: defer to the allow-list filter
        SeccompAction::Errno(libc::ENOSYS as u32), // match: clone3 -> ENOSYS (glibc falls back to clone)
        TargetArch::x86_64,
    )
    .map_err(|e| format!("build clone3 filter: {e}"))?;

    filter
        .try_into()
        .map_err(|e| format!("compile clone3 filter to BPF: {e}"))
}

/// Filter C — the terminal-ioctl override. `ioctl` whose request is in
/// [`DENIED_TTY_IOCTLS`] → `Errno(EPERM)`; everything else → `Allow` (defer
/// to filters A and B). The request is compared as a 32-bit word: the
/// kernel's `ioctl` takes `unsigned int cmd`, so a caller setting the upper
/// half of the register (`0x1_0000_5412`) still reaches `TIOCSTI`, and a
/// 64-bit compare would let it past (flatpak's CVE-2019-10063).
#[allow(clippy::unnecessary_cast)] // SYS_ioctl is c_long == i64 on x86_64; cast stays arch-agnostic
fn build_tty_ioctl_deny_program() -> Result<BpfProgram, String> {
    let mut requests = Vec::new();
    for (name, request) in DENIED_TTY_IOCTLS {
        let condition =
            SeccompCondition::new(1, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, request)
                .map_err(|e| format!("ioctl {name} condition: {e}"))?;
        requests.push(
            SeccompRule::new(vec![condition]).map_err(|e| format!("ioctl {name} rule: {e}"))?,
        );
    }
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
    rules.insert(libc::SYS_ioctl as i64, requests); // any one rule matching is a match

    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Allow, // mismatch: defer to the allow-list filter
        SeccompAction::Errno(libc::EPERM as u32), // match: a denied terminal ioctl
        TargetArch::x86_64,
    )
    .map_err(|e| format!("build terminal-ioctl filter: {e}"))?;

    filter
        .try_into()
        .map_err(|e| format!("compile terminal-ioctl filter to BPF: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The load-bearing lockstep: every canonical allow-list name is either
    /// resolved to a number ([`PRESENT_SYSCALLS`]) or explicitly classified
    /// x86_64-absent ([`ABSENT_ON_X86_64`]), with no overlap and nothing
    /// left over. Adding a syscall to `SECCOMP_ALLOWLIST` fails this test
    /// until it is placed in exactly one of the two sets.
    #[test]
    fn present_plus_absent_covers_the_allowlist_exactly() {
        // Guard first: a duplicate in SECCOMP_ALLOWLIST would be silently
        // masked by the BTreeSet comparisons below (and by the sandbox-side
        // lockstep), so assert the raw slice has no dups before set-folding.
        let canonical_set: BTreeSet<&str> = crate::SECCOMP_ALLOWLIST.iter().copied().collect();
        assert_eq!(
            canonical_set.len(),
            crate::SECCOMP_ALLOWLIST.len(),
            "duplicate name in SECCOMP_ALLOWLIST"
        );

        let present: BTreeSet<&str> = PRESENT_SYSCALLS
            .iter()
            .map(|(name, _)| {
                name.strip_prefix("SYS_")
                    .expect("macro-derived name carries the SYS_ prefix")
            })
            .collect();
        let absent: BTreeSet<&str> = ABSENT_ON_X86_64.iter().copied().collect();

        let overlap: Vec<&&str> = present.intersection(&absent).collect();
        assert!(
            overlap.is_empty(),
            "a name is both present and absent: {overlap:?}"
        );

        let union: BTreeSet<&str> = present.union(&absent).copied().collect();
        assert_eq!(
            union,
            canonical_set,
            "PRESENT ∪ ABSENT must equal SECCOMP_ALLOWLIST exactly \
             (missing from present-or-absent: {:?}; extra: {:?})",
            canonical_set.difference(&union).collect::<Vec<_>>(),
            union.difference(&canonical_set).collect::<Vec<_>>(),
        );
    }

    #[test]
    fn present_syscalls_have_unique_names() {
        let names: BTreeSet<&str> = PRESENT_SYSCALLS.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names.len(),
            PRESENT_SYSCALLS.len(),
            "duplicate name in PRESENT_SYSCALLS"
        );
    }

    /// What the guest's list must leave out, and what a program cannot run
    /// without, as literals: the tests above compare the list only with tables
    /// of this crate, so a name added to both would pass them.
    #[test]
    fn the_allow_list_leaves_out_the_dangerous_calls_and_keeps_the_basic_ones() {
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
                !crate::SECCOMP_ALLOWLIST.contains(&denied),
                "{denied} must not be in the allow-list"
            );
        }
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
                crate::SECCOMP_ALLOWLIST.contains(&required),
                "{required} must be in the allow-list"
            );
        }
    }

    /// The whole list once more, as a literal: a call that is added to the list and to
    /// this crate's tables passes the tests above, and it fails here until somebody
    /// writes it down a second time. Adding one is a security review.
    #[test]
    fn the_allow_list_is_exactly_this_one() {
        let reviewed: BTreeSet<&str> = "
            _llseek _newselect accept accept4 access adjtimex alarm arch_prctl bind
            brk capget capset chdir chmod chown clock_adjtime clock_getres
            clock_gettime clock_nanosleep close close_range connect copy_file_range
            creat dup dup2 dup3 epoll_create epoll_create1 epoll_ctl epoll_ctl_old
            epoll_pwait epoll_pwait2 epoll_wait epoll_wait_old eventfd eventfd2
            execve execveat exit exit_group faccessat faccessat2 fadvise64
            fadvise64_64 fallocate fchdir fchmod fchmodat fchown fchownat fcntl
            fcntl64 fdatasync fgetxattr flistxattr flock fork fremovexattr fsetxattr
            fstat fstat64 fstatat64 fstatfs fstatfs64 fsync ftruncate ftruncate64
            futex futex_time64 futex_waitv futimesat get_mempolicy get_robust_list
            get_thread_area getcwd getdents getdents64 getegid geteuid getgid
            getgroups gethostname getitimer getpeername getpgid getpgrp getpid
            getppid getpriority getrandom getresgid getresuid getrlimit getrusage
            getsid getsockname getsockopt gettid gettimeofday getuid getxattr
            inotify_add_watch inotify_init inotify_init1 inotify_rm_watch ioctl
            kill landlock_add_rule landlock_create_ruleset landlock_restrict_self
            lchown lgetxattr link linkat listen listxattr llistxattr lremovexattr
            lseek lsetxattr lstat lstat64 madvise mbind membarrier memfd_create
            mincore mkdir mkdirat mlock mlock2 mlockall mmap mmap2 mprotect
            mq_getsetattr mq_notify mq_open mq_timedreceive mq_timedsend mq_unlink
            mremap msgctl msgget msgrcv msgsnd msync munlock munlockall munmap
            name_to_handle_at nanosleep newfstatat open open_by_handle_at openat
            openat2 pause personality pipe pipe2 poll ppoll prctl pread64 preadv
            preadv2 prlimit64 pselect6 pselect6_time64 pwrite64 pwritev pwritev2
            read readahead readlink readlinkat readv recv recvfrom recvmmsg recvmsg
            removexattr rename renameat renameat2 restart_syscall rmdir rt_sigaction
            rt_sigpending rt_sigprocmask rt_sigqueueinfo rt_sigreturn rt_sigsuspend
            rt_sigtimedwait rt_tgsigqueueinfo sched_get_priority_max
            sched_get_priority_min sched_getaffinity sched_getattr sched_getparam
            sched_getscheduler sched_rr_get_interval sched_setaffinity sched_setattr
            sched_setparam sched_setscheduler sched_yield seccomp select semctl
            semget semop semtimedop send sendmmsg sendmsg sendto set_mempolicy
            set_robust_list set_thread_area set_tid_address setgid setgroups
            setitimer setpgid setpriority setregid setresgid setresuid setreuid
            setrlimit setsid setsockopt settimeofday setuid setxattr shmat shmctl
            shmdt shmget shutdown sigaltstack signalfd signalfd4 socket socketpair
            splice stat stat64 statfs statfs64 statx symlink symlinkat sync
            sync_file_range syncfs sysinfo tee tgkill time timerfd_create
            timerfd_gettime timerfd_gettime64 timerfd_settime timerfd_settime64
            times tkill truncate truncate64 ugetrlimit umask uname unlink unlinkat
            utime utimensat utimensat_time64 utimes vfork vmsplice wait4 waitid
            write writev
        "
        .split_whitespace()
        .collect();
        let listed: BTreeSet<&str> = crate::SECCOMP_ALLOWLIST.iter().copied().collect();
        assert_eq!(
            listed,
            reviewed,
            "not reviewed: {:?}; gone: {:?}",
            listed.difference(&reviewed).collect::<Vec<_>>(),
            reviewed.difference(&listed).collect::<Vec<_>>(),
        );
    }

    /// `clone3` must stay OUT of the allow-list: the `clone3` override filter
    /// relies on the allow-list denying it (its `EPERM` default is the
    /// fail-safe if the override never installs). Allow-listing `clone3` would
    /// open its namespace-flag surface.
    #[test]
    fn clone3_is_not_allow_listed() {
        assert!(
            !crate::SECCOMP_ALLOWLIST.contains(&"clone3"),
            "clone3 must not be in SECCOMP_ALLOWLIST (it is denied with ENOSYS, not allowed)"
        );
        assert!(
            !PRESENT_SYSCALLS.iter().any(|(n, _)| *n == "SYS_clone3"),
            "clone3 must not be in PRESENT_SYSCALLS"
        );
    }

    /// Both filters assemble to non-empty BPF programs. Deliberately does NOT
    /// call `apply_filter` — installing a filter would jail the test runner
    /// thread and break every subsequent test.
    #[test]
    fn both_filters_assemble_to_bpf() {
        let allowlist =
            build_allowlist_program().expect("allow-list must assemble to a BPF program");
        assert!(
            !allowlist.is_empty(),
            "compiled allow-list BPF program is empty (would be rejected by apply_filter)"
        );
        let clone3 =
            build_clone3_enosys_program().expect("clone3 override must assemble to a BPF program");
        assert!(
            !clone3.is_empty(),
            "compiled clone3 BPF program is empty (would be rejected by apply_filter)"
        );
        let tty_ioctls = build_tty_ioctl_deny_program()
            .expect("terminal-ioctl override must assemble to a BPF program");
        assert!(!tty_ioctls.is_empty());
    }

    /// The three denied requests are the kernel's numbers (x86_64 and the
    /// asm-generic table agree), and `ioctl` itself stays allow-listed: the
    /// override narrows a syscall, it adds none.
    #[test]
    fn denied_tty_ioctls_are_the_kernel_numbers_and_ioctl_stays_allowed() {
        assert_eq!(
            DENIED_TTY_IOCTLS,
            [
                ("TIOCSTI", 0x5412),
                ("TIOCCONS", 0x541D),
                ("TIOCLINUX", 0x541C)
            ]
        );
        assert!(crate::SECCOMP_ALLOWLIST.contains(&"ioctl"));
    }

    /// Hermetic proof (no tty needed): after arming all three filters, each
    /// denied request returns `EPERM`, also with the upper half of the
    /// request register set, while another `ioctl` still works. On a pipe
    /// an unfiltered `TIOCSTI` returns `ENOTTY`, so `EPERM` can only come
    /// from the filter. Forked, like `clone3_returns_enosys_after_arming`,
    /// and alloc-free after the fork.
    #[test]
    fn denied_tty_ioctls_return_eperm_and_other_ioctls_pass() {
        let allowlist = build_allowlist_program().expect("allow-list assembles");
        let clone3 = build_clone3_enosys_program().expect("clone3 filter assembles");
        let tty_ioctls = build_tty_ioctl_deny_program().expect("terminal-ioctl filter assembles");
        let mut fds: [libc::c_int; 2] = [0; 2];
        // SAFETY: pipe(2) writes two descriptors into a valid 2-element array.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let requests: [u64; 4] = [0x5412, 0x1_0000_5412, 0x541D, 0x541C];

        // SAFETY: fork() in a test process; the child performs only
        // async-signal-safe operations (seccomp/prctl via apply_filter over
        // pre-built programs, raw ioctl syscalls, errno reads, _exit) and
        // never returns to the test harness.
        match unsafe { libc::fork() } {
            0 => {
                let armed = seccompiler::apply_filter(&allowlist).is_ok()
                    && seccompiler::apply_filter(&clone3).is_ok()
                    && seccompiler::apply_filter(&tty_ioctls).is_ok();
                if !armed {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(70) };
                }
                let mut byte: libc::c_char = b'x' as libc::c_char;
                for (i, request) in requests.iter().enumerate() {
                    // SAFETY: a raw ioctl on our own pipe with a valid
                    // one-byte argument; the filter refuses it first.
                    let rc = unsafe {
                        libc::syscall(libc::SYS_ioctl, fds[0], *request, &mut byte as *mut _)
                    };
                    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                    if rc != -1 || errno != libc::EPERM {
                        // SAFETY: async-signal-safe process exit.
                        unsafe { libc::_exit(80 + i as libc::c_int) };
                    }
                }
                let mut queued: libc::c_int = -1;
                // SAFETY: FIONREAD writes one c_int into `queued`.
                let rc = unsafe { libc::ioctl(fds[0], libc::FIONREAD, &mut queued) };
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(if rc == 0 && queued == 0 { 0 } else { 90 }) };
            }
            -1 => panic!("fork failed: {}", std::io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                // SAFETY: closing the two pipe descriptors this test opened.
                unsafe {
                    libc::close(fds[0]);
                    libc::close(fds[1]);
                }
                assert!(libc::WIFEXITED(status), "child did not exit normally");
                let code = libc::WEXITSTATUS(status);
                assert_eq!(
                    code, 0,
                    "child exit {code}: 0=ok, 70=arming failed, 80+i=request i of \
                     {requests:x?} not EPERM, 90=FIONREAD refused"
                );
            }
        }
    }

    /// The definitive behavioral proof, hermetic (no KVM): after arming the
    /// full stack, `clone3` returns `ENOSYS` (the override) — NOT `EPERM` (the
    /// allow-list default, which would break glibc thread creation) and NOT
    /// `EINVAL` (which would mean the syscall reached the kernel, i.e. was not
    /// filtered at all). Runs in a forked child because installing the filter
    /// jails the caller; the child is alloc-free after `fork` (both programs
    /// are built in the parent) and uses only async-signal-safe calls, so it
    /// is safe under both the process-per-test nextest runner and the
    /// `cargo test` fallback. `read`/`clone`/`exit` staying allowed is proven
    /// implicitly — the child reads its own result and `_exit`s under the jail.
    #[test]
    fn clone3_returns_enosys_after_arming() {
        // Build both programs in the PARENT so the child does no heap
        // allocation after fork.
        let allowlist = build_allowlist_program().expect("allow-list assembles");
        let clone3 = build_clone3_enosys_program().expect("clone3 filter assembles");

        // SAFETY: fork() in a single-threaded-at-this-point test process; the
        // child performs only async-signal-safe operations (seccomp/prctl
        // syscalls via apply_filter over pre-built slices, one raw syscall,
        // errno read, _exit) and never returns to the test harness.
        match unsafe { libc::fork() } {
            0 => {
                // Child: arm the jail, then probe clone3.
                let armed = seccompiler::apply_filter(&allowlist).is_ok()
                    && seccompiler::apply_filter(&clone3).is_ok();
                if !armed {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(70) };
                }
                // clone3(NULL, 0): if filtered by the override -> ENOSYS; if
                // only the allow-list applied -> EPERM; if unfiltered -> the
                // kernel rejects the zero-size args with EINVAL (no process is
                // ever created — size 0 fails before any clone work).
                // SAFETY: raw clone3 syscall with a null args pointer + size 0;
                // the kernel copies args first and returns EINVAL for size 0,
                // so nothing is spawned even if the call were permitted.
                let rc = unsafe { libc::syscall(libc::SYS_clone3, 0usize, 0usize) };
                let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                let code = if rc == -1 && errno == libc::ENOSYS {
                    0 // correct: the override converted clone3 to ENOSYS
                } else if rc == -1 && errno == libc::EPERM {
                    71 // wrong: only the allow-list default applied (order bug)
                } else if rc == -1 && errno == libc::EINVAL {
                    72 // wrong: clone3 reached the kernel — not filtered at all
                } else {
                    73 // wrong: unexpected outcome
                };
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(code) };
            }
            -1 => panic!("fork failed: {}", std::io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                assert!(libc::WIFEXITED(status), "child did not exit normally");
                let code = libc::WEXITSTATUS(status);
                assert_eq!(
                    code, 0,
                    "clone3 must return ENOSYS after arming \
                     (child exit {code}: 0=ENOSYS ok, 71=EPERM/order-bug, \
                     72=EINVAL/not-filtered, 73=other, 70=arming-failed)"
                );
            }
        }
    }
    /// The all-targets literal is exactly the seven `CLONE_NEW*` flags of
    /// legacy `clone`, and keeps `CLONE_NEWTIME` and the exit-signal byte out.
    #[test]
    #[allow(clippy::unnecessary_cast)] // the flags are c_int; cast to the u64 mask
    fn clone_namespace_flags_are_the_seven_clone_new_bits() {
        let bits = [
            libc::CLONE_NEWNS,
            libc::CLONE_NEWCGROUP,
            libc::CLONE_NEWUTS,
            libc::CLONE_NEWIPC,
            libc::CLONE_NEWUSER,
            libc::CLONE_NEWPID,
            libc::CLONE_NEWNET,
        ];
        let or = bits.iter().fold(0u64, |acc, b| acc | *b as u32 as u64);
        assert_eq!(crate::CLONE_NAMESPACE_FLAGS, or);
        assert_eq!(or.count_ones(), 7, "the seven flags are distinct bits");
        assert_eq!(
            crate::CLONE_NAMESPACE_FLAGS & (libc::CSIGNAL as u64 | libc::CLONE_NEWTIME as u64),
            0,
            "the exit-signal byte (and CLONE_NEWTIME inside it) stays outside the mask"
        );
    }

    /// After arming the full stack, `clone` with any `CLONE_NEW*` flag
    /// returns `EPERM`, while the flag sets glibc and musl use for fork,
    /// threads and posix_spawn still reach the kernel and a real fork works.
    /// Host-independent: `CLONE_SIGHAND` without `CLONE_VM` makes the kernel
    /// refuse the call with `EINVAL` in `copy_process`'s first flag checks,
    /// before any capability or namespace work and without creating a child,
    /// so `EPERM` can only come from the filter, whatever this process's
    /// capabilities or the host's userns policy. Forked and alloc-free after
    /// the fork, like `clone3_returns_enosys_after_arming`.
    #[test]
    #[allow(clippy::unnecessary_cast)] // the flags are c_int; widen to the c_ulong argument
    fn clone_with_a_namespace_flag_returns_eperm_after_arming() {
        let allowlist = build_allowlist_program().expect("allow-list assembles");
        let clone3 = build_clone3_enosys_program().expect("clone3 filter assembles");
        let tty_ioctls = build_tty_ioctl_deny_program().expect("terminal-ioctl filter assembles");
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
        let spawn_set =
            (libc::CLONE_VM | libc::CLONE_VFORK | libc::CLONE_THREAD | libc::SIGCHLD) as u32 as u64;
        let fork_set = (libc::CLONE_CHILD_SETTID | libc::CLONE_CHILD_CLEARTID | libc::SIGCHLD)
            as u32 as u64
            | sighand;
        // Every low-32 flag bit outside the mask except CLONE_VM (SIGHAND
        // included): bounds the mask from above, since a mask widened by any
        // of these bits answers EPERM here. A mask widened by CLONE_VM reds
        // the thread-set row instead.
        let every_other_flag =
            0xFFFF_FFFF & !crate::CLONE_NAMESPACE_FLAGS & !(libc::CLONE_VM as u32 as u64);
        // (flags, the errno the armed stack must return); rows 0-6 are the
        // namespace bits, 7-11 the non-namespace sets.
        let rows: [(u64, i32); 12] = [
            (libc::CLONE_NEWNS as u32 as u64 | sighand, libc::EPERM),
            (libc::CLONE_NEWCGROUP as u32 as u64 | sighand, libc::EPERM),
            (libc::CLONE_NEWUTS as u32 as u64 | sighand, libc::EPERM),
            (libc::CLONE_NEWIPC as u32 as u64 | sighand, libc::EPERM),
            (libc::CLONE_NEWUSER as u32 as u64 | sighand, libc::EPERM),
            (libc::CLONE_NEWPID as u32 as u64 | sighand, libc::EPERM),
            (libc::CLONE_NEWNET as u32 as u64 | sighand, libc::EPERM),
            (sighand, libc::EINVAL),
            (thread_set, libc::EINVAL),
            (spawn_set, libc::EINVAL),
            (fork_set, libc::EINVAL),
            (every_other_flag, libc::EINVAL),
        ];

        // SAFETY: fork() in a test process; the child performs only
        // async-signal-safe operations (seccomp/prctl via apply_filter over
        // pre-built programs, raw clone/wait syscalls on a stack array, errno
        // reads, _exit) and never returns to the test harness.
        match unsafe { libc::fork() } {
            0 => {
                let armed = seccompiler::apply_filter(&allowlist).is_ok()
                    && seccompiler::apply_filter(&clone3).is_ok()
                    && seccompiler::apply_filter(&tty_ioctls).is_ok();
                if !armed {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(70) };
                }
                for (i, (flags, want)) in rows.iter().enumerate() {
                    // SAFETY: legacy clone with a null stack; every row is a
                    // flag set the kernel refuses (EINVAL) or the filter
                    // refuses (EPERM), so no child is created. Were one
                    // created anyway, it would `_exit` at once below.
                    let rc = unsafe { libc::syscall(libc::SYS_clone, *flags, 0usize, 0usize) };
                    if rc == 0 {
                        // SAFETY: async-signal-safe exit of an unexpected child.
                        unsafe { libc::_exit(0) };
                    }
                    let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                    if rc != -1 || errno != *want {
                        // SAFETY: async-signal-safe process exit.
                        unsafe { libc::_exit(10 + i as libc::c_int) };
                    }
                }
                // A real fork through legacy clone still works under the jail.
                // SAFETY: fork-like clone (no CLONE_VM, null stack); the child
                // only `_exit`s.
                let pid =
                    unsafe { libc::syscall(libc::SYS_clone, libc::SIGCHLD as u64, 0usize, 0usize) };
                if pid == 0 {
                    // SAFETY: async-signal-safe exit of the forked child.
                    unsafe { libc::_exit(0) };
                }
                if pid < 0 {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(30) };
                }
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid as libc::pid_t, &mut status, 0) };
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(0) };
            }
            -1 => panic!("fork failed: {}", std::io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                assert!(libc::WIFEXITED(status), "child did not exit normally");
                let code = libc::WEXITSTATUS(status);
                assert_eq!(
                    code, 0,
                    "child exit {code}: 0=ok, 70=arming failed, 10+i=row i of \
                     {rows:x?} not its errno (0-6 a namespace bit not EPERM, 7-11 a \
                     non-namespace set not EINVAL), 30=fork refused"
                );
            }
        }
    }

    /// After arming the full stack, `keyctl` returns `EPERM`: the kernel's
    /// keyrings are out of reach. The operation number does not exist, which a
    /// kernel answers with another error (`EOPNOTSUPP`, or `ENOSYS` without
    /// keyrings), so `EPERM` can only come from the filter. Forked and
    /// alloc-free after the fork, like the test above.
    #[test]
    fn keyctl_returns_eperm_after_arming() {
        let allowlist = build_allowlist_program().expect("allow-list assembles");
        let clone3 = build_clone3_enosys_program().expect("clone3 filter assembles");
        let tty_ioctls = build_tty_ioctl_deny_program().expect("terminal-ioctl filter assembles");
        // SAFETY: fork() in a test process; the child performs only
        // async-signal-safe operations (seccomp/prctl via apply_filter over
        // pre-built programs, one raw syscall with scalar arguments, an errno
        // read, _exit) and never returns to the test harness.
        match unsafe { libc::fork() } {
            0 => {
                let armed = seccompiler::apply_filter(&allowlist).is_ok()
                    && seccompiler::apply_filter(&clone3).is_ok()
                    && seccompiler::apply_filter(&tty_ioctls).is_ok();
                if !armed {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(70) };
                }
                // SAFETY: scalar arguments; no such operation, so nothing is
                // read or written.
                let rc = unsafe { libc::syscall(libc::SYS_keyctl, i32::MAX, 0, 0, 0, 0) };
                let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                let code = if rc == -1 && errno == libc::EPERM {
                    0
                } else {
                    10
                };
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(code) };
            }
            -1 => panic!("fork failed: {}", std::io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                assert!(libc::WIFEXITED(status), "child did not exit normally");
                assert_eq!(
                    libc::WEXITSTATUS(status),
                    0,
                    "0=EPERM, 70=arming failed, 10=the call reached the kernel"
                );
            }
        }
    }

    /// After arming the full stack, a program can watch files: each of the four
    /// inotify calls succeeds. A coding tool that watches its folder stops, or
    /// waits without end, when one is refused. `inotify_init` is the older form
    /// that glibc's function of that name calls on x86_64 (`tail -f`). Forked
    /// and alloc-free after the fork, like the tests above.
    #[test]
    fn the_four_inotify_calls_work_after_arming() {
        let allowlist = build_allowlist_program().expect("allow-list assembles");
        let clone3 = build_clone3_enosys_program().expect("clone3 filter assembles");
        let tty_ioctls = build_tty_ioctl_deny_program().expect("terminal-ioctl filter assembles");
        // SAFETY: fork() in a test process; the child performs only
        // async-signal-safe operations (seccomp/prctl via apply_filter over
        // pre-built programs, raw syscalls over scalars and one static C
        // string, _exit) and never returns to the test harness.
        match unsafe { libc::fork() } {
            0 => {
                let armed = seccompiler::apply_filter(&allowlist).is_ok()
                    && seccompiler::apply_filter(&clone3).is_ok()
                    && seccompiler::apply_filter(&tty_ioctls).is_ok();
                if !armed {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(70) };
                }
                // SAFETY: scalar argument; the descriptor ends with the child.
                let fd = unsafe { libc::syscall(libc::SYS_inotify_init1, libc::IN_CLOEXEC) };
                if fd < 0 {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(10) };
                }
                // SAFETY: our own descriptor and a static NUL-terminated path.
                let watch = unsafe {
                    libc::syscall(
                        libc::SYS_inotify_add_watch,
                        fd,
                        c"/".as_ptr(),
                        libc::IN_CREATE,
                    )
                };
                if watch < 0 {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(11) };
                }
                // SAFETY: our own descriptor and the watch made on it.
                let removed = unsafe { libc::syscall(libc::SYS_inotify_rm_watch, fd, watch) };
                if removed != 0 {
                    // SAFETY: async-signal-safe process exit.
                    unsafe { libc::_exit(12) };
                }
                // SAFETY: no argument; the descriptor ends with the child.
                let older = unsafe { libc::syscall(libc::SYS_inotify_init) };
                // SAFETY: async-signal-safe process exit.
                unsafe { libc::_exit(if older < 0 { 13 } else { 0 }) };
            }
            -1 => panic!("fork failed: {}", std::io::Error::last_os_error()),
            pid => {
                let mut status = 0;
                // SAFETY: waitpid on our own child with a valid status pointer.
                unsafe { libc::waitpid(pid, &mut status, 0) };
                assert!(libc::WIFEXITED(status), "child did not exit normally");
                assert_eq!(
                    libc::WEXITSTATUS(status),
                    0,
                    "0=all four work, 70=arming failed, refused: 10=inotify_init1, \
                     11=inotify_add_watch, 12=inotify_rm_watch, 13=inotify_init"
                );
            }
        }
    }

    /// A real thread and a real spawn work under the PRODUCTION in-guest
    /// stack (`apply_allowlist`, the call `run` makes on the Firecracker
    /// tier): glibc ≥ 2.34 tries `clone3`, gets `ENOSYS` from the override,
    /// and falls back to `clone` with its thread flags (a thread) and with
    /// `CLONE_VM | CLONE_VFORK` (a spawn), which Filter A's `clone` rule must
    /// let through. The forked row test above proves the flag arithmetic;
    /// this observes the fallback itself, as the byzantion/phase-8 close's
    /// `node --version` in a live guest did. Arming jails the caller and a
    /// thread needs the allocator, so it runs in a child re-exec of this test
    /// binary rather than a fork. It observes glibc's fallback only on a glibc
    /// ≥ 2.34 test host (CI's Linux lane and odin; no lane runs these tests on a
    /// musl target, whose `pthread_create` calls `clone` directly and never
    /// tries `clone3`).
    ///
    /// `keyctl` shows that the call installs the allow-list and not only the two
    /// filters beside it: it is on no list and no other filter answers it, and a
    /// kernel without the filter knows no such operation (`EOPNOTSUPP`, or
    /// `ENOSYS` without keyrings).
    #[test]
    fn a_thread_and_a_spawn_work_under_the_armed_in_guest_stack() {
        const CHILD: &str = "PROXENOS_TEST_IN_GUEST_ARMED_CHILD";
        if std::env::var_os(CHILD).is_some() {
            armed_thread_and_spawn_child();
        }
        let exe = std::env::current_exe().expect("test binary path");
        let out = std::process::Command::new(exe)
            .args([
                "seccomp_filter::tests::a_thread_and_a_spawn_work_under_the_armed_in_guest_stack",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            // `rseq` is not on the allow-list. A process exec'd under the
            // filter (every harness in the guest) has glibc's startup `rseq`
            // registration refused and never registers threads; this child
            // arms AFTER glibc registered its main thread, so a new thread's
            // refused registration would abort glibc. Turning registration
            // off restores the production order's behaviour.
            .env("GLIBC_TUNABLES", "glibc.pthread.rseq=0")
            .output()
            .expect("re-exec the test binary");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("armed-in-guest: thread, spawn and keyctl ok"),
            "the armed child did not report a working thread and spawn and a refused keyctl \
             (status {:?}); stderr:\n{stderr}",
            out.status
        );
    }

    /// The re-exec'd child of
    /// `a_thread_and_a_spawn_work_under_the_armed_in_guest_stack`.
    fn armed_thread_and_spawn_child() -> ! {
        set_no_new_privs().expect("no_new_privs");
        apply_allowlist().expect("the production in-guest stack arms");
        let thread = std::thread::spawn(|| 7).join();
        eprintln!("armed-in-guest: thread: {thread:?}");
        let spawn = std::process::Command::new("/bin/true").status();
        eprintln!("armed-in-guest: spawn /bin/true: {spawn:?}");
        // SAFETY: scalar arguments; no such operation, so nothing is read or
        // written.
        let rc = unsafe { libc::syscall(libc::SYS_keyctl, i32::MAX, 0, 0, 0, 0) };
        let keyctl = (rc == -1).then(|| std::io::Error::last_os_error().raw_os_error());
        eprintln!("armed-in-guest: keyctl errno: {keyctl:?}");
        let ok = matches!(thread, Ok(7))
            && matches!(spawn, Ok(status) if status.success())
            && keyctl == Some(Some(libc::EPERM));
        if ok {
            eprintln!("armed-in-guest: thread, spawn and keyctl ok");
        }
        std::process::exit(if ok { 0 } else { 1 });
    }
}
